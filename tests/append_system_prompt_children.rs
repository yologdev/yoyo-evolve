//! #1391: `--append-system-prompt` text reaches the `sub_agent`,
//! `explore_agent`, named-agent and `/spawn` children, not only the main agent (#1383 bound only the
//! main agent, so a run-scoped "do not push" did not bind a child with bash).
//!
//! Real binary, real request bodies: a local stub plays the Anthropic API. Its
//! first reply (to the parent) calls the dispatcher named by the test; the
//! child's first request is recognised by the task marker in its first user
//! message; anything carrying a `tool_result` is the parent's second turn and
//! gets a plain "done". Every POST body is recorded, and the assertions read
//! the CHILD's `system` field. Each run has its own HOME/XDG; provider keys are
//! scrubbed except a dummy one.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

const TASK_MARKER: &str = "CHILD_TASK_ZZ1391";
const APPEND_MARKER: &str = "APPEND-CHILD-1391 do not push";
const HEADING: &str = "# Additional instructions for this run";

fn sse(events: Vec<(&str, String)>) -> String {
    events
        .into_iter()
        .map(|(e, d)| format!("event: {e}\ndata: {d}\n\n"))
        .collect()
}

fn message_start() -> (&'static str, String) {
    (
        "message_start",
        r#"{"type":"message_start","message":{"id":"msg_s","type":"message","role":"assistant","content":[],"model":"claude-sonnet-4-5","stop_reason":null,"stop_sequence":null,"usage":{"input_tokens":1,"output_tokens":1}}}"#.to_string(),
    )
}

fn text_reply(text: &str) -> String {
    sse(vec![
        message_start(),
        (
            "content_block_start",
            r#"{"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}"#.to_string(),
        ),
        (
            "content_block_delta",
            format!(
                r#"{{"type":"content_block_delta","index":0,"delta":{{"type":"text_delta","text":"{text}"}}}}"#
            ),
        ),
        (
            "content_block_stop",
            r#"{"type":"content_block_stop","index":0}"#.to_string(),
        ),
        (
            "message_delta",
            r#"{"type":"message_delta","delta":{"stop_reason":"end_turn","stop_sequence":null},"usage":{"output_tokens":1}}"#.to_string(),
        ),
        ("message_stop", r#"{"type":"message_stop"}"#.to_string()),
    ])
}

/// The named agent the `agent` row dispatches, written to the user-scope
/// `~/.yoyo/agents/` (no project trust needed).
const NAMED_AGENT: &str = "rev1391";
const NAMED_AGENT_BODY: &str = "You are the rev1391 named agent.";

fn dispatch_call(tool: &str) -> String {
    let args = if tool == "agent" {
        format!(r#"{{\"subagent_type\":\"{NAMED_AGENT}\",\"prompt\":\"{TASK_MARKER}: say ok\"}}"#)
    } else {
        format!(r#"{{\"task\":\"{TASK_MARKER}: say ok\"}}"#)
    };
    sse(vec![
        message_start(),
        (
            "content_block_start",
            format!(
                r#"{{"type":"content_block_start","index":0,"content_block":{{"type":"tool_use","id":"toolu_1","name":"{tool}","input":{{}}}}}}"#
            ),
        ),
        (
            "content_block_delta",
            format!(
                r#"{{"type":"content_block_delta","index":0,"delta":{{"type":"input_json_delta","partial_json":"{args}"}}}}"#
            ),
        ),
        (
            "content_block_stop",
            r#"{"type":"content_block_stop","index":0}"#.to_string(),
        ),
        (
            "message_delta",
            r#"{"type":"message_delta","delta":{"stop_reason":"tool_use","stop_sequence":null},"usage":{"output_tokens":1}}"#.to_string(),
        ),
        ("message_stop", r#"{"type":"message_stop"}"#.to_string()),
    ])
}

fn reply_for(body: &str, tool: &str) -> String {
    if body.contains("tool_result") {
        text_reply("done")
    } else if body.contains(TASK_MARKER) {
        text_reply("child ok")
    } else {
        dispatch_call(tool)
    }
}

fn start_stub(tool: &'static str) -> (u16, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind stub");
    let port = listener.local_addr().unwrap().port();
    let posts = Arc::new(Mutex::new(Vec::new()));
    let store = Arc::clone(&posts);
    thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let Ok(clone) = stream.try_clone() else {
                continue;
            };
            let mut reader = BufReader::new(clone);
            let mut request_line = String::new();
            if reader.read_line(&mut request_line).is_err() {
                continue;
            }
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
            let mut body = vec![0u8; content_length];
            let _ = reader.read_exact(&mut body);
            let body = String::from_utf8_lossy(&body).into_owned();
            let payload = reply_for(&body, tool);
            if request_line.starts_with("POST") {
                store.lock().unwrap().push(body);
            }
            let resp = format!(
                "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\ncache-control: no-cache\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{}",
                payload.len(),
                payload
            );
            let _ = stream.write_all(resp.as_bytes());
            let _ = stream.flush();
        }
    });
    (port, posts)
}

struct Run {
    /// The `system` field of the child's first request, as JSON text.
    child_system: String,
    /// The `system` field of the parent's first request, as JSON text.
    parent_system: String,
}

/// Run yoyo with the stub's first reply calling `tool`; `extra` goes before `-p`.
fn run_delegating(tool: &'static str, extra: &[&str]) -> Run {
    let tmp = tempfile::tempdir().expect("tempdir");
    let proj = tmp.path().join("proj");
    let home = tmp.path().join("home");
    std::fs::create_dir_all(&proj).unwrap();
    std::fs::create_dir_all(home.join(".yoyo/agents")).unwrap();
    std::fs::write(
        home.join(".yoyo/agents").join(format!("{NAMED_AGENT}.md")),
        format!("---\nname: {NAMED_AGENT}\ndescription: test agent for #1391\n---\n{NAMED_AGENT_BODY}\n"),
    )
    .unwrap();
    let (port, posts) = start_stub(tool);
    let base_url = format!("http://127.0.0.1:{port}/v1");
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_yoyo"));
    cmd.args([
        "--provider",
        "anthropic",
        "--model",
        "claude-sonnet-4-5",
        "--base-url",
        &base_url,
    ])
    .args(extra)
    .args(["-p", "delegate please"])
    .current_dir(&proj)
    .env("HOME", &home)
    .env("XDG_CONFIG_HOME", home.join(".config"))
    .env("XDG_DATA_HOME", home.join(".local/share"))
    .env("XDG_STATE_HOME", home.join(".local/state"))
    .env("XDG_CACHE_HOME", home.join(".cache"));
    for var in [
        "ANTHROPIC_API_KEY",
        "DEEPSEEK_API_KEY",
        "OPENROUTER_API_KEY",
        "OPENAI_API_KEY",
        "ZAI_API_KEY",
        "API_KEY",
        "MODEL",
        "PROVIDER",
        "YOYO_AUDIT",
        "YOYO_RESTRICTED",
    ] {
        cmd.env_remove(var);
    }
    let mut child = cmd
        .env("ANTHROPIC_API_KEY", "sk-ant-dummy-test-key")
        .env("NO_COLOR", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn yoyo");
    let deadline = Instant::now() + Duration::from_secs(60);
    while child.try_wait().unwrap().is_none() {
        if Instant::now() > deadline {
            let _ = child.kill();
            panic!("yoyo did not exit within 60s");
        }
        thread::sleep(Duration::from_millis(50));
    }
    let out = child.wait_with_output().unwrap();
    let bodies: Vec<serde_json::Value> = posts
        .lock()
        .unwrap()
        .iter()
        .filter_map(|b| serde_json::from_str(b).ok())
        .collect();
    let ctx = format!(
        "tool={tool} posts={} exit={:?}\nstderr:\n{}",
        bodies.len(),
        out.status.code(),
        String::from_utf8_lossy(&out.stderr)
    );
    // The child's first request opens with the task; the parent's opens with
    // the user's prompt.
    let first_msg = |b: &serde_json::Value| b["messages"][0]["content"].to_string();
    let child_body = bodies
        .iter()
        .find(|b| first_msg(b).contains(TASK_MARKER))
        .unwrap_or_else(|| panic!("the {tool} child never reached the stub\n{ctx}"));
    let parent_body = bodies
        .iter()
        .find(|b| first_msg(b).contains("delegate please"))
        .unwrap_or_else(|| panic!("the parent never reached the stub\n{ctx}"));
    Run {
        child_system: child_body["system"].to_string(),
        parent_system: parent_body["system"].to_string(),
    }
}

/// `base` is a line of the child's own base prompt, which must be kept.
fn assert_child_gets_the_block(tool: &'static str, base: &str) {
    let with = run_delegating(tool, &["--append-system-prompt", APPEND_MARKER]);
    let s = &with.child_system;
    assert_eq!(
        s.matches(APPEND_MARKER).count(),
        1,
        "{tool} child's system should carry the appended text exactly once:\n{s}"
    );
    assert_eq!(s.matches(HEADING).count(), 1, "{tool} child heading:\n{s}");
    assert!(
        s.find(HEADING) < s.find(APPEND_MARKER),
        "{tool}: heading before text:\n{s}"
    );
    assert!(
        s.contains(base),
        "{tool}: the child's own base prompt is kept:\n{s}"
    );
    // The parent still has it too (#1383 unchanged).
    assert!(with.parent_system.contains(APPEND_MARKER));

    // Control row: without the flag the child's prompt has neither.
    let without = run_delegating(tool, &[]);
    assert!(
        !without.child_system.contains(APPEND_MARKER) && !without.child_system.contains(HEADING),
        "{tool} child without the flag:\n{}",
        without.child_system
    );
}

#[test]
fn appended_text_reaches_the_sub_agent_childs_system_field() {
    assert_child_gets_the_block("sub_agent", "You are a focused sub-agent.");
}

#[test]
fn appended_text_reaches_the_explore_agent_childs_system_field() {
    assert_child_gets_the_block("explore_agent", "You are a focused sub-agent.");
}

/// The named-agent door (`agent`, src/agent_dispatch.rs `build_child`) swaps
/// the child's base for the agent file's body; the block must survive that.
#[test]
fn appended_text_reaches_a_named_agent_childs_system_field() {
    assert_child_gets_the_block("agent", NAMED_AGENT_BODY);
}

// ---------------------------------------------------------------------------
// `/spawn` (the last row of #1391). `/spawn` is a REPL command and piped stdin
// does not dispatch slash commands (docs/src/usage/piped-mode.md), so these
// rows drive the REPL on a real terminal through the shared pty harness.
// Two sites build a spawn child's prompt: `handle_spawn` (plain `/spawn`) and
// `handle_spawn_bg` (`/spawn --bg`, which `--parallel` also goes through).
// ---------------------------------------------------------------------------

#[cfg(unix)]
#[path = "common/pty.rs"]
mod pty;

/// Type `line` at the REPL and return the `system` field (JSON text) of the
/// first request whose opening message carries the task marker: the spawn
/// child's. The spawn's own base prompt line is checked by the caller.
#[cfg(unix)]
fn spawn_child_system(line: &str, extra: &[&str]) -> String {
    let tmp = tempfile::tempdir().expect("tempdir");
    let proj = tmp.path().join("proj");
    let home = tmp.path().join("home");
    std::fs::create_dir_all(&proj).unwrap();
    std::fs::create_dir_all(&home).unwrap();
    // The stub answers any request carrying the task marker with plain text.
    let (port, posts) = start_stub("sub_agent");
    let base_url = format!("http://127.0.0.1:{port}/v1");
    let mut cmd = pty::yoyo_command();
    cmd.current_dir(&proj)
        .env("HOME", &home)
        .env("XDG_CONFIG_HOME", home.join(".config"))
        .env("XDG_DATA_HOME", home.join(".local/share"))
        .env("XDG_STATE_HOME", home.join(".local/state"))
        .env("XDG_CACHE_HOME", home.join(".cache"))
        .env("ANTHROPIC_API_KEY", "sk-ant-dummy-test-key")
        .args([
            "--provider",
            "anthropic",
            "--model",
            "claude-sonnet-4-5",
            "--base-url",
            &base_url,
            "--no-update-check",
        ])
        .args(extra);
    let mut t = pty::Pty::spawn(cmd);
    t.wait_for("🐙 › ", pty::STEP_BOUND);
    t.send(format!("{line}\r").as_bytes());
    let first_msg = |b: &serde_json::Value| b["messages"][0]["content"].to_string();
    let deadline = Instant::now() + pty::STEP_BOUND;
    loop {
        let found = posts
            .lock()
            .unwrap()
            .iter()
            .filter_map(|b| serde_json::from_str::<serde_json::Value>(b).ok())
            .find(|b| first_msg(b).contains(TASK_MARKER));
        if let Some(body) = found {
            return body["system"].to_string();
        }
        if Instant::now() > deadline {
            panic!(
                "`{line}` never reached the stub; screen so far:\n{}",
                t.screen()
            );
        }
        thread::sleep(Duration::from_millis(50));
    }
}

#[cfg(unix)]
fn assert_spawn_child_gets_the_block(line: &str) {
    let base = "You are a subagent spawned from a main coding agent session.";
    let s = spawn_child_system(line, &["--append-system-prompt", APPEND_MARKER]);
    assert_eq!(
        s.matches(APPEND_MARKER).count(),
        1,
        "`{line}` child's system should carry the appended text exactly once:\n{s}"
    );
    assert_eq!(
        s.matches(HEADING).count(),
        1,
        "`{line}` child heading:\n{s}"
    );
    assert!(
        s.find(base) < s.find(HEADING) && s.find(HEADING) < s.find(APPEND_MARKER),
        "`{line}`: spawn base, then heading, then text:\n{s}"
    );

    // Control row: without the flag the child's prompt has neither.
    let without = spawn_child_system(line, &[]);
    assert!(
        without.contains(base) && !without.contains(APPEND_MARKER) && !without.contains(HEADING),
        "`{line}` child without the flag:\n{without}"
    );
}

#[cfg(unix)]
#[test]
fn appended_text_reaches_a_spawn_childs_system_field() {
    assert_spawn_child_gets_the_block(&format!("/spawn {TASK_MARKER}: say ok"));
}

#[cfg(unix)]
#[test]
fn appended_text_reaches_a_background_spawn_childs_system_field() {
    assert_spawn_child_gets_the_block(&format!("/spawn --bg {TASK_MARKER}: say ok"));
}
