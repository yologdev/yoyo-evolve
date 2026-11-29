//! #1238: a stream-json `-p` run whose wind-down outlasts `sigterm::Drain`'s
//! 2 s bound. The route is a tool call still running when the signal lands:
//! the stub's first reply asks for `bash` with a long `sleep`, the test sends
//! the signal ~1 s after `toolExecutionStart` reaches stdout, and records what
//! the stream ends with (last NDJSON line, exit code, elapsed).
//!
//! Row (Day 274): SIGTERM -> 143, SIGINT -> 130, ~0.02 s from signal to exit,
//! last line `agentEnd`. The bash tool honours the cancel, so this route does
//! not outlast the bound; a tool that ignores the cancel is still unprobed.
//!
//! Fixtures touch nothing outside a tempdir: cwd and HOME (and the XDG dirs)
//! live in it, the stub is on 127.0.0.1:0, and every wait has a hard timeout
//! with the child killed on every path.

#![cfg(unix)]

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

/// The command the stub's model asks `bash` to run: far longer than the
/// drain bound plus the watcher's grace, so a run that waits for it shows.
const SLEEP_CMD: &str = "sleep 20";

fn sse_events(events: Vec<(&str, String)>) -> String {
    let mut out = String::new();
    for (name, data) in events {
        out.push_str(&format!("event: {name}\ndata: {data}\n\n"));
    }
    out
}

/// An assistant turn that streams one text delta, then asks for `bash`.
fn sse_bash_tool_body() -> String {
    let input = serde_json::json!({ "command": SLEEP_CMD }).to_string();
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
            r#"{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Waiting a bit."}}"#.to_string(),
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

/// Kills the child on drop, so a panicking assertion cannot leak it.
struct Reaper(Option<Child>);

impl Drop for Reaper {
    fn drop(&mut self) {
        if let Some(child) = self.0.as_mut() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

struct Row {
    code: Option<i32>,
    signal: Option<i32>,
    lines: Vec<String>,
    stderr: String,
    /// From sending the signal to the process exiting.
    elapsed: Duration,
}

impl Row {
    fn last_line(&self) -> &str {
        self.lines
            .iter()
            .rfind(|l| !l.trim().is_empty())
            .map(String::as_str)
            .unwrap_or("")
    }

    fn describe(&self) -> String {
        format!(
            "exit={:?} signal={:?} elapsed={:.2}s\nlast line: {}\nstderr:\n{}",
            self.code,
            self.signal,
            self.elapsed.as_secs_f64(),
            self.last_line(),
            self.stderr
        )
    }
}

/// Run `yoyo -p ... --output-format stream-json` with tools on, wait for the
/// bash `toolExecutionStart` line, sleep ~1 s, send `signal`, and record.
fn run_signalled_mid_tool(signal: &str) -> Row {
    use std::os::unix::process::ExitStatusExt;
    let tmp = tempfile::tempdir().unwrap();
    let cwd = tmp.path();
    let home = cwd.join("home");
    std::fs::create_dir_all(&home).unwrap();
    let (port, hits) = start_stub();
    let base_url = format!("http://127.0.0.1:{port}/v1");
    let child = Command::new(env!("CARGO_BIN_EXE_yoyo"))
        .args(["--provider", "anthropic", "--model", "claude-sonnet-4-5"])
        .args(["--base-url", &base_url, "--max-turns", "4"])
        .args(["-p", "wait a bit", "--output-format", "stream-json"])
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
    let mut reaper = Reaper(Some(child));
    let child = reaper.0.as_mut().unwrap();
    let pid = child.id();

    // Read stdout line by line on a thread so the test can watch for the
    // tool's start while the run is live.
    let lines = Arc::new(Mutex::new(Vec::<String>::new()));
    let stdout = child.stdout.take().unwrap();
    let lines_thread = Arc::clone(&lines);
    let out_reader = thread::spawn(move || {
        for line in BufReader::new(stdout).lines() {
            let Ok(line) = line else { break };
            lines_thread.lock().unwrap().push(line);
        }
    });
    let mut stderr_pipe = child.stderr.take().unwrap();
    let err_reader = thread::spawn(move || {
        let mut s = String::new();
        let _ = stderr_pipe.read_to_string(&mut s);
        s
    });

    let tool_started = |ls: &[String]| {
        ls.iter().any(|l| {
            serde_json::from_str::<serde_json::Value>(l)
                .map(|v| v["type"] == "toolExecutionStart" && v["toolName"] == "bash")
                .unwrap_or(false)
        })
    };
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        if tool_started(&lines.lock().unwrap()) {
            break;
        }
        if Instant::now() > deadline || child.try_wait().unwrap().is_some() {
            drop(reaper);
            let _ = out_reader.join();
            panic!(
                "bash never started (stub POSTs: {}); stdout:\n{}\nstderr:\n{}",
                hits.load(Ordering::SeqCst),
                lines.lock().unwrap().join("\n"),
                err_reader.join().unwrap_or_default()
            );
        }
        thread::sleep(Duration::from_millis(20));
    }
    // The tool is running; let `sleep` really be under way.
    thread::sleep(Duration::from_millis(1000));
    let status = Command::new("kill")
        .args([signal, &pid.to_string()])
        .status()
        .expect("run kill");
    assert!(status.success(), "kill {signal} failed");
    let sent = Instant::now();
    let deadline = sent + Duration::from_secs(10);
    let exit = loop {
        if let Some(st) = child.try_wait().unwrap() {
            break Some(st);
        }
        if Instant::now() > deadline {
            break None;
        }
        thread::sleep(Duration::from_millis(20));
    };
    let elapsed = sent.elapsed();
    let exit = match exit {
        Some(st) => st,
        None => {
            let _ = child.kill();
            child.wait().unwrap()
        }
    };
    reaper.0 = None;
    let _ = out_reader.join();
    let stderr = err_reader.join().unwrap_or_default();
    let lines = lines.lock().unwrap().clone();
    Row {
        code: exit.code(),
        signal: exit.signal(),
        lines,
        stderr,
        elapsed,
    }
}

/// #1238 row: SIGTERM while `bash` runs `sleep 20`. Prints the row, then pins it.
#[test]
fn stream_json_sigterm_mid_tool_ends_with_agent_end_within_the_bound() {
    let row = run_signalled_mid_tool("-TERM");
    eprintln!("#1238 ROW (SIGTERM mid-tool):\n{}", row.describe());
    assert_closing_row(&row, 143);
}

/// #1238 row: Ctrl+C (SIGINT) while `bash` runs `sleep 20`.
#[test]
fn stream_json_sigint_mid_tool_ends_with_agent_end_within_the_bound() {
    let row = run_signalled_mid_tool("-INT");
    eprintln!("#1238 ROW (SIGINT mid-tool):\n{}", row.describe());
    assert_closing_row(&row, 130);
}

/// What the row pins (taken Day 274, posted on #1238 before any edit):
/// the bash tool honours the cancel, so the stream closes on yoagent's own
/// `agentEnd` well inside the drain bound, not by `Drain` giving up. The
/// cancel shows in the `toolResult` (`Cancelled`, `isError`) and a trailing
/// `[Agent stopped: cancelled]` user message; the final assistant message
/// says `toolUse`, NOT `aborted` (docs/src/usage/piped-mode.md says so).
fn assert_closing_row(row: &Row, code: i32) {
    let why = row.describe();
    assert_eq!(row.code, Some(code), "{why}");
    // Every line is whole JSON (no half-written event).
    for l in row.lines.iter().filter(|l| !l.trim().is_empty()) {
        assert!(
            serde_json::from_str::<serde_json::Value>(l).is_ok(),
            "not JSON: {l}\n{why}"
        );
    }
    let v: serde_json::Value = serde_json::from_str(row.last_line()).unwrap();
    assert_eq!(v["type"], "agentEnd", "{why}");
    // Closed by the event, not by the 2 s bound running out (that path also
    // exits with the signal's code, so the code alone cannot tell them apart).
    assert!(
        row.elapsed < Duration::from_secs(2),
        "the run took the drain bound to end, so the tool did not honour the cancel\n{why}"
    );
    let msgs = v["messages"].as_array().expect("messages");
    let assistant = msgs
        .iter()
        .rev()
        .find(|m| m["role"] == "assistant")
        .expect("assistant message");
    assert_eq!(assistant["stopReason"], "toolUse", "{why}");
    let result = msgs
        .iter()
        .find(|m| m["role"] == "toolResult" && m["toolCallId"] == "toolu_stub_1")
        .unwrap_or_else(|| panic!("no toolResult for the bash call\n{why}"));
    assert_eq!(result["isError"], true, "{why}");
    assert_eq!(result["content"][0]["text"], "Cancelled", "{why}");
    let tail = msgs.last().unwrap();
    assert_eq!(tail["role"], "user", "{why}");
    assert_eq!(
        tail["content"][0]["text"], "[Agent stopped: cancelled]",
        "{why}"
    );
    assert!(row.stderr.contains("(interrupted)"), "{why}");
}
