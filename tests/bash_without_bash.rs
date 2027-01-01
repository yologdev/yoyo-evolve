//! #1456: the bash tool on a machine with no `bash` (python:3.12-alpine has
//! only busybox `sh`). Runs the real binary against a stub provider whose
//! model asks `bash` for one command, with PATH pointed at a folder that
//! holds only an `sh` link, and reads the `toolExecutionEnd` the model got.
//! The stub pattern is copied from tests/stream_json_update_bound.rs.
//! The no-shell-at-all case needs `/bin/sh` absent, so it is tested on the
//! resolver in src/shell_resolve.rs, where that path is an argument.

#![cfg(unix)]

#[allow(dead_code)] // only `yoyo_command` is used here
mod common;

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::path::Path;
use std::process::Stdio;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

const NOTE: &str = "note: bash is not installed (not on PATH); this ran under ";

fn sse_events(events: Vec<(&str, String)>) -> String {
    let mut out = String::new();
    for (name, data) in events {
        out.push_str(&format!("event: {name}\ndata: {data}\n\n"));
    }
    out
}

/// An assistant turn that streams one text delta, then asks for `bash`.
fn sse_bash_tool_body(command: &str) -> String {
    let input = serde_json::json!({ "command": command }).to_string();
    let partial = serde_json::to_string(&input).unwrap();
    sse_events(vec![
        (
            "message_start",
            r#"{"type":"message_start","message":{"id":"msg_tool","type":"message","role":"assistant","model":"claude-stub","content":[],"stop_reason":null,"stop_sequence":null,"usage":{"input_tokens":5,"output_tokens":1}}}"#.to_string(),
        ),
        (
            "content_block_start",
            r#"{"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}"#.to_string(),
        ),
        (
            "content_block_delta",
            r#"{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Running it."}}"#.to_string(),
        ),
        (
            "content_block_stop",
            r#"{"type":"content_block_stop","index":0}"#.to_string(),
        ),
        (
            "content_block_start",
            r#"{"type":"content_block_start","index":1,"content_block":{"type":"tool_use","id":"toolu_stub_1","name":"bash","input":{}}}"#.to_string(),
        ),
        (
            "content_block_delta",
            format!(
                r#"{{"type":"content_block_delta","index":1,"delta":{{"type":"input_json_delta","partial_json":{partial}}}}}"#
            ),
        ),
        (
            "content_block_stop",
            r#"{"type":"content_block_stop","index":1}"#.to_string(),
        ),
        (
            "message_delta",
            r#"{"type":"message_delta","delta":{"stop_reason":"tool_use","stop_sequence":null},"usage":{"output_tokens":7}}"#.to_string(),
        ),
        ("message_stop", r#"{"type":"message_stop"}"#.to_string()),
    ])
}

/// A plain final answer, served to any request after the first.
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

/// A stub on 127.0.0.1:0: the first POST gets the bash tool call, every later
/// POST the plain answer. Returns the port and the POST count.
fn start_stub(command: &str) -> (u16, Arc<AtomicUsize>) {
    let command = command.to_string();
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind stub");
    let port = listener.local_addr().unwrap().port();
    let hits = Arc::new(AtomicUsize::new(0));
    let hits_thread = Arc::clone(&hits);
    thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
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
            let n = hits_thread.fetch_add(1, Ordering::SeqCst);
            let body = if n == 0 {
                sse_bash_tool_body(&command)
            } else {
                sse_text_body()
            };
            let resp = format!(
                "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\ncache-control: no-cache\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = stream.write_all(resp.as_bytes());
            let _ = stream.flush();
        }
    });
    (port, hits)
}

/// Run yoyo with `path` as PATH; the model runs `command` once. Returns the
/// text of the bash tool's end event, and whether it was an error.
fn run_bash_once(cwd: &Path, path: &std::ffi::OsStr, command: &str) -> (String, bool) {
    let home = cwd.join("home");
    std::fs::create_dir_all(&home).unwrap();
    let (port, _hits) = start_stub(command);
    let base_url = format!("http://127.0.0.1:{port}/v1");
    let mut child = common::yoyo_command()
        .args(["--provider", "anthropic", "--model", "claude-sonnet-4-5"])
        .args(["--base-url", &base_url, "--max-turns", "4"])
        .args(["-p", "run it", "--output-format", "stream-json"])
        .current_dir(cwd)
        .env("PATH", path)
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
    let mut lines = Vec::new();
    for line in BufReader::new(child.stdout.take().unwrap()).lines() {
        let Ok(line) = line else { break };
        lines.push(line);
    }
    let status = child.wait().unwrap();
    let stderr = err_reader.join().unwrap();
    let why = format!(
        "exit={status:?}\nstderr:\n{stderr}\nstdout:\n{}",
        lines.join("\n")
    );
    for l in lines.iter().filter(|l| !l.trim().is_empty()) {
        let Ok(v) = serde_json::from_str::<serde_json::Value>(l) else {
            continue;
        };
        if v["type"] == "toolExecutionEnd" && v["toolName"] == "bash" {
            let text = v["result"]["content"][0]["text"]
                .as_str()
                .unwrap_or_default()
                .to_string();
            return (text, v["isError"] == true);
        }
    }
    panic!("no bash toolExecutionEnd\n{why}");
}

#[test]
fn without_bash_the_command_runs_under_sh_and_says_so() {
    let tmp = tempfile::tempdir().unwrap();
    let bin = tmp.path().join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    std::os::unix::fs::symlink("/bin/sh", bin.join("sh")).unwrap();
    let out = tmp.path().join("out.txt");
    let cmd = format!("echo hi > '{}'", out.display());
    let (text, is_error) = run_bash_once(tmp.path(), bin.as_os_str(), &cmd);
    eprintln!("#1456 ROW sh-only: {text:?}");
    assert!(!is_error, "{text}");
    assert_eq!(std::fs::read_to_string(&out).unwrap(), "hi\n", "{text}");
    assert!(text.starts_with(NOTE), "{text}");
    assert!(text.contains("Exit code: 0"), "{text}");
    assert!(!text.contains("Failed to spawn"), "{text}");
}

/// The issue's other half: a shell that starts, running a command that fails,
/// is an ordinary command failure with no interpreter text.
#[test]
fn with_bash_a_failing_command_is_a_plain_failure() {
    let tmp = tempfile::tempdir().unwrap();
    let path = std::env::var_os("PATH").unwrap_or_default();
    let (text, _is_error) = run_bash_once(tmp.path(), &path, "exit 3");
    eprintln!("#1456 ROW bash exit 3: {text:?}");
    assert!(text.contains("Exit code: 3"), "{text}");
    assert!(!text.contains("bash is not installed"), "{text}");
    assert!(!text.contains("Cannot run shell commands"), "{text}");
    assert!(!text.contains("Failed to spawn"), "{text}");
}
