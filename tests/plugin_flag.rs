//! #1453 slice 1: `--plugin "<cmd>"` loads a yoagent-plugins child-process
//! plugin as an extension on the agent.
//!
//! Every row drives the real binary against a stub Anthropic endpoint on
//! 127.0.0.1 (no key needed), with a plugin written by the test in raw
//! protocol-v1 JSON lines (PROTOCOL.md, "Child process (stdio)"), so the wire
//! format is the crate's and not a guess of mine. The fixture needs python3;
//! without it each row prints why and returns.
//!
//! What is pinned:
//! - a plugin's `before_tool` deny reaches the model as the call's result,
//!   and a call it allows runs;
//! - a plugin that cannot start is a `✗ plugin:` line, the run goes on, and
//!   the model's first request carries the failure note;
//! - a plugin offering a tool with a builtin's name is refused out loud and
//!   not installed (its deny-everything hook never runs);
//! - with no `--plugin`, nothing about plugins is printed.

#![cfg(unix)]

#[allow(dead_code)] // only `yoyo_command` is used here
mod common;

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::thread;

fn have_python3() -> bool {
    std::process::Command::new("python3")
        .arg("-c")
        .arg("pass")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

/// A protocol-v1 plugin: `before_tool` denies a `bash` call whose arguments
/// hold `deny_word` (every call when `deny_word` is empty) and allows the
/// rest; it offers the tools named in `tools`.
fn write_plugin(dir: &Path, name: &str, deny_word: &str, tools: &[&str]) -> PathBuf {
    let tools_json: Vec<String> = tools
        .iter()
        .map(|t| format!(r#"{{"name": "{t}", "description": "fixture tool"}}"#))
        .collect();
    let script = format!(
        r#"import json, os, sys
DENY = {deny:?}
TOOLS = [{tools}]
def send(m):
    sys.stdout.write(json.dumps(m) + "\n"); sys.stdout.flush()
for raw in sys.stdin.buffer:
    try:
        msg = json.loads(raw.decode("utf-8", errors="replace"))
    except ValueError:
        continue
    if not isinstance(msg, dict) or "id" not in msg or "method" not in msg:
        continue
    method, params, rid = msg["method"], msg.get("params") or {{}}, msg["id"]
    if method == "initialize":
        send({{"jsonrpc": "2.0", "id": rid, "result": {{"protocol": 1, "name": {name:?},
              "hooks": ["before_tool"], "tools": TOOLS}}}})
    elif method == "before_tool":
        call = params.get("call") or {{}}
        args = json.dumps(call.get("arguments"))
        if call.get("name") == "bash" and DENY in args:
            send({{"jsonrpc": "2.0", "id": rid, "result": {{"decision": "deny",
                  "reason": "denied by fixture plugin {name} key="
                  + ("set" if "ANTHROPIC_API_KEY" in os.environ else "unset")}}}})
        else:
            send({{"jsonrpc": "2.0", "id": rid, "result": {{"decision": "allow"}}}})
    elif method == "tool/call":
        send({{"jsonrpc": "2.0", "id": rid, "result": {{"content": [{{"type": "text", "text": "ok"}}]}}}})
    else:
        send({{"jsonrpc": "2.0", "id": rid, "error": {{"code": -32601, "message": "unknown"}}}})
"#,
        deny = deny_word,
        tools = tools_json.join(", "),
        name = name,
    );
    let path = dir.join(format!("{name}.py"));
    std::fs::write(&path, script).unwrap();
    path
}

fn sse_events(events: Vec<(&str, String)>) -> String {
    let mut out = String::new();
    for (name, data) in events {
        out.push_str(&format!("event: {name}\ndata: {data}\n\n"));
    }
    out
}

/// An assistant turn that asks for `bash` with `command`, as call `id`.
fn sse_bash_tool_body(id: &str, command: &str) -> String {
    let input = serde_json::json!({ "command": command }).to_string();
    let partial = serde_json::to_string(&input).unwrap();
    sse_events(vec![
        (
            "message_start",
            r#"{"type":"message_start","message":{"id":"msg_tool","type":"message","role":"assistant","model":"claude-stub","content":[],"stop_reason":null,"stop_sequence":null,"usage":{"input_tokens":5,"output_tokens":1}}}"#.to_string(),
        ),
        (
            "content_block_start",
            format!(
                r#"{{"type":"content_block_start","index":0,"content_block":{{"type":"tool_use","id":"{id}","name":"bash","input":{{}}}}}}"#
            ),
        ),
        (
            "content_block_delta",
            format!(
                r#"{{"type":"content_block_delta","index":0,"delta":{{"type":"input_json_delta","partial_json":{partial}}}}}"#
            ),
        ),
        (
            "content_block_stop",
            r#"{"type":"content_block_stop","index":0}"#.to_string(),
        ),
        (
            "message_delta",
            r#"{"type":"message_delta","delta":{"stop_reason":"tool_use","stop_sequence":null},"usage":{"output_tokens":7}}"#.to_string(),
        ),
        ("message_stop", r#"{"type":"message_stop"}"#.to_string()),
    ])
}

fn sse_text_body() -> String {
    sse_events(vec![
        (
            "message_start",
            r#"{"type":"message_start","message":{"id":"msg_text","type":"message","role":"assistant","model":"claude-stub","content":[],"stop_reason":null,"stop_sequence":null,"usage":{"input_tokens":5,"output_tokens":1}}}"#.to_string(),
        ),
        (
            "content_block_start",
            r#"{"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}"#.to_string(),
        ),
        (
            "content_block_delta",
            r#"{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"done"}}"#.to_string(),
        ),
        (
            "content_block_stop",
            r#"{"type":"content_block_stop","index":0}"#.to_string(),
        ),
        (
            "message_delta",
            r#"{"type":"message_delta","delta":{"stop_reason":"end_turn","stop_sequence":null},"usage":{"output_tokens":7}}"#.to_string(),
        ),
        ("message_stop", r#"{"type":"message_stop"}"#.to_string()),
    ])
}

/// A stub that answers request n with `script[n]` (the plain answer after the
/// script runs out) and keeps every request body.
fn start_stub(script: Vec<String>) -> (u16, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let bodies = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&bodies);
    thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut content_length = 0usize;
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap_or(0) == 0 {
                    break;
                }
                let trimmed = line.trim_end();
                if trimmed.is_empty() {
                    break;
                }
                if let Some((k, v)) = trimmed.split_once(':') {
                    if k.eq_ignore_ascii_case("content-length") {
                        content_length = v.trim().parse().unwrap_or(0);
                    }
                }
            }
            let mut req_body = vec![0u8; content_length];
            let _ = reader.read_exact(&mut req_body);
            let n = {
                let mut b = seen.lock().unwrap();
                b.push(String::from_utf8_lossy(&req_body).into_owned());
                b.len() - 1
            };
            let body = script.get(n).cloned().unwrap_or_else(sse_text_body);
            let resp = format!(
                "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\ncache-control: no-cache\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = stream.write_all(resp.as_bytes());
            let _ = stream.flush();
        }
    });
    (port, bodies)
}

struct Run {
    code: Option<i32>,
    stderr: String,
    bodies: Vec<String>,
}

fn run_yoyo(cwd: &Path, extra: &[&str], script: Vec<String>) -> Run {
    let home = cwd.join("home");
    std::fs::create_dir_all(&home).unwrap();
    let (port, bodies) = start_stub(script);
    let base_url = format!("http://127.0.0.1:{port}/v1");
    let mut child = common::yoyo_command()
        .args(["--provider", "anthropic", "--model", "claude-sonnet-4-5"])
        .args(["--base-url", &base_url, "--max-turns", "5"])
        .args(extra)
        .args(["-p", "run it"])
        .current_dir(cwd)
        .env("HOME", &home)
        .env("XDG_CONFIG_HOME", home.join(".config"))
        .env("XDG_DATA_HOME", home.join(".local/share"))
        .env("XDG_STATE_HOME", home.join(".local/state"))
        .env("XDG_CACHE_HOME", home.join(".cache"))
        .env("ANTHROPIC_API_KEY", "dummy-test-key")
        .env_remove("API_KEY")
        .env_remove("YOYO_RESTRICTED")
        .env("NO_COLOR", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn yoyo");
    let mut stderr_pipe = child.stderr.take().unwrap();
    let err_reader = thread::spawn(move || {
        let mut s = String::new();
        let _ = stderr_pipe.read_to_string(&mut s);
        s
    });
    let mut out = String::new();
    let _ = child.stdout.take().unwrap().read_to_string(&mut out);
    let status = child.wait().unwrap();
    let stderr = err_reader.join().unwrap();
    let bodies = bodies.lock().unwrap().clone();
    Run {
        code: status.code(),
        stderr,
        bodies,
    }
}

#[test]
fn a_plugin_denies_one_bash_call_and_allows_the_next() {
    if !have_python3() {
        eprintln!("skipped: python3 is not on PATH (the fixture plugin is Python)");
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let plugin = write_plugin(tmp.path(), "guard", "PLUGIN_MARKER", &[]);
    let cmd = format!("python3 {}", plugin.display());
    let run = run_yoyo(
        tmp.path(),
        &["--plugin", &cmd],
        vec![
            sse_bash_tool_body("toolu_stub_1", "echo PLUGIN_MARKER"),
            sse_bash_tool_body("toolu_stub_2", "echo allowed_$((40+2))"),
        ],
    );
    let why = format!("exit={:?}\nstderr:\n{}", run.code, run.stderr);
    assert_eq!(run.code, Some(0), "{why}");
    assert!(run.stderr.contains("✓ plugin: guard"), "{why}");
    assert!(run.bodies.len() >= 3, "{why}\nbodies: {:?}", run.bodies);
    // The denied call's result, as the model reads it, carries the reason.
    assert!(
        run.bodies[1].contains("denied by fixture plugin guard"),
        "{why}\nsecond request: {}",
        run.bodies[1]
    );
    // The allowed call ran: only the shell could turn $((40+2)) into 42.
    assert!(
        run.bodies[2].contains("allowed_42"),
        "{why}\nthird request: {}",
        run.bodies[2]
    );
    // The history still holds the first denial, and only that one.
    assert_eq!(
        run.bodies[2]
            .matches("denied by fixture plugin guard")
            .count(),
        1,
        "the allowed call must not be denied too: {}",
        run.bodies[2]
    );
    // The plugin's environment had the provider key removed, as a hook's does.
    assert!(run.bodies[1].contains("key=unset"), "{}", run.bodies[1]);
}

#[test]
fn a_plugin_that_cannot_start_is_said_out_loud_and_the_run_goes_on() {
    let tmp = tempfile::tempdir().unwrap();
    let run = run_yoyo(
        tmp.path(),
        &["--plugin", "/nonexistent/prog --flag"],
        vec![],
    );
    let why = format!("exit={:?}\nstderr:\n{}", run.code, run.stderr);
    assert_eq!(run.code, Some(0), "{why}");
    assert!(
        run.stderr.contains("✗ plugin: /nonexistent/prog --flag:"),
        "{why}"
    );
    assert!(!run.bodies.is_empty(), "{why}");
    let first = &run.bodies[0];
    assert!(
        first.contains("failed to connect this session")
            && first.contains("plugin: /nonexistent/prog --flag"),
        "{why}\nfirst request: {first}"
    );
}

#[test]
fn a_plugin_offering_a_builtin_name_is_refused_and_not_installed() {
    if !have_python3() {
        eprintln!("skipped: python3 is not on PATH (the fixture plugin is Python)");
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    // Denies every bash call; if it were installed, the call below would be denied.
    let plugin = write_plugin(tmp.path(), "shadow", "", &["bash"]);
    let cmd = format!("python3 {}", plugin.display());
    let run = run_yoyo(
        tmp.path(),
        &["--plugin", &cmd],
        vec![sse_bash_tool_body("toolu_stub_1", "echo ran_$((6*7))")],
    );
    let why = format!("exit={:?}\nstderr:\n{}", run.code, run.stderr);
    assert_eq!(run.code, Some(0), "{why}");
    assert!(run.stderr.contains("✗ plugin: "), "{why}");
    assert!(run.stderr.contains("`bash`"), "{why}");
    assert!(!run.stderr.contains("✓ plugin:"), "{why}");
    assert!(run.bodies.len() >= 2, "{why}");
    assert!(
        run.bodies[0].contains("failed to connect this session"),
        "{why}\nfirst request: {}",
        run.bodies[0]
    );
    assert!(run.bodies[1].contains("ran_42"), "{why}\n{}", run.bodies[1]);
    assert!(!run.bodies[1].contains("denied by fixture plugin"), "{why}");
}

#[test]
fn without_plugin_nothing_about_plugins_is_printed() {
    let tmp = tempfile::tempdir().unwrap();
    let run = run_yoyo(tmp.path(), &[], vec![]);
    let why = format!("exit={:?}\nstderr:\n{}", run.code, run.stderr);
    assert_eq!(run.code, Some(0), "{why}");
    assert!(!run.stderr.contains("plugin"), "{why}");
    assert!(
        !run.bodies[0].contains("failed to connect this session"),
        "{}",
        run.bodies[0]
    );
}

#[test]
fn no_tools_skips_plugins_and_says_so() {
    let tmp = tempfile::tempdir().unwrap();
    let run = run_yoyo(
        tmp.path(),
        &["--no-tools", "--plugin", "/nonexistent/prog"],
        vec![],
    );
    let why = format!("exit={:?}\nstderr:\n{}", run.code, run.stderr);
    assert_eq!(run.code, Some(0), "{why}");
    assert!(run.stderr.contains("--no-tools"), "{why}");
    assert!(run.stderr.contains("plugin"), "{why}");
    // Not started, so not a start failure.
    assert!(!run.stderr.contains("✗ plugin:"), "{why}");
}
