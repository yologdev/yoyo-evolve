//! #1432: a stream-json `toolExecutionUpdate` line carries a bounded tail of
//! the tool's output, not the cumulative output so far.
//!
//! Measured before the fix: terminal-bench run 52070916754 (dna-assembly)
//! wrote a 417 MB `yoyo.jsonl`, ~1,300 of 1,624 updates about 265 KB each,
//! because `StreamingBashTool` sends the whole output so far every 20 lines.
//! This drives a real `yoyo -p --output-format stream-json` run against a stub
//! provider whose one tool call prints 20,000 lines, and pins (a) every update
//! line is within the cap plus envelope slack, (b) at least one update was cut
//! and says so, (c) `toolExecutionEnd` still carries the output's last line.
//! The stub pattern is copied from tests/stream_json_drain_bound.rs.

#![cfg(unix)]

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

/// Mirrors `UPDATE_TEXT_CAP_BYTES` in src/prompt/stream_json_update.rs.
const CAP: usize = 8 * 1024;
/// Room for the JSON envelope around the text (type, ids, details) and for
/// JSON escaping of the newlines in the tail (`\n` is two bytes per line).
const ENVELOPE_SLACK: usize = 4 * 1024;

/// The command the stub's model asks `bash` to run: ~109 KB over 20,000
/// lines, so ~1,000 updates whose cumulative text far exceeds the cap.
const SEQ_CMD: &str = "seq 1 20000";

fn sse_events(events: Vec<(&str, String)>) -> String {
    let mut out = String::new();
    for (name, data) in events {
        out.push_str(&format!("event: {name}\ndata: {data}\n\n"));
    }
    out
}

/// An assistant turn that streams one text delta, then asks for `bash`.
fn sse_bash_tool_body() -> String {
    let input = serde_json::json!({ "command": SEQ_CMD }).to_string();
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
            r#"{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Printing numbers."}}"#.to_string(),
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
fn start_stub() -> (u16, Arc<AtomicUsize>) {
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
                sse_bash_tool_body()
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

#[test]
fn stream_json_tool_updates_are_bounded_tails() {
    let tmp = tempfile::tempdir().unwrap();
    let cwd = tmp.path();
    let home = cwd.join("home");
    std::fs::create_dir_all(&home).unwrap();
    let (port, _hits) = start_stub();
    let base_url = format!("http://127.0.0.1:{port}/v1");
    let mut child = Command::new(env!("CARGO_BIN_EXE_yoyo"))
        .args(["--provider", "anthropic", "--model", "claude-sonnet-4-5"])
        .args(["--base-url", &base_url, "--max-turns", "4"])
        .args(["-p", "print numbers", "--output-format", "stream-json"])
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
    let mut lines = Vec::new();
    for line in BufReader::new(child.stdout.take().unwrap()).lines() {
        let Ok(line) = line else { break };
        lines.push(line);
    }
    let status = child.wait().unwrap();
    let stderr = err_reader.join().unwrap_or_default();
    let total: usize = lines.iter().map(|l| l.len() + 1).sum();
    let why = format!("exit={status:?} stdout bytes={total}\nstderr:\n{stderr}");

    let mut updates = 0usize;
    let mut cut = 0usize;
    let mut end_text: Option<String> = None;
    for l in lines.iter().filter(|l| !l.trim().is_empty()) {
        let v: serde_json::Value =
            serde_json::from_str(l).unwrap_or_else(|_| panic!("not JSON: {l}\n{why}"));
        if v["type"] == "toolExecutionUpdate" && v["toolName"] == "bash" {
            updates += 1;
            assert!(
                l.len() <= CAP + ENVELOPE_SLACK,
                "a toolExecutionUpdate line is {} bytes, over the {CAP}-byte cap + slack\n{why}",
                l.len()
            );
            if v["partialResult"]["details"]["tailOnly"] == true {
                cut += 1;
                assert!(
                    v["partialResult"]["details"]["omittedBytes"]
                        .as_u64()
                        .unwrap()
                        > 0
                );
                assert_eq!(v["partialResult"]["details"]["streaming"], true, "{why}");
            }
        }
        if v["type"] == "toolExecutionEnd" && v["toolName"] == "bash" {
            end_text = v["result"]["content"][0]["text"].as_str().map(String::from);
            assert!(v["result"]["details"].get("tailOnly").is_none(), "{why}");
        }
    }
    eprintln!("#1432 ROW: updates={updates} cut={cut} stdout bytes={total}");
    assert!(updates > 0, "no bash updates at all\n{why}");
    assert!(
        cut > 0,
        "no update was over the cap, so nothing was tested\n{why}"
    );
    let end_text = end_text.unwrap_or_else(|| panic!("no bash toolExecutionEnd\n{why}"));
    assert!(
        end_text.contains("20000"),
        "toolExecutionEnd lost the output's last line\n{why}"
    );
    // The end result is whatever the tool layers already gave the model (a
    // head + tail digest for a long output); this change must not touch it, so
    // it keeps the output's first lines too (a tail would have lost them).
    assert!(end_text.contains("\n1\n2\n3\n"), "{end_text}\n{why}");
}
