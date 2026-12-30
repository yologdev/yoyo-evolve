//! #1384 slice 1 at the wire: `--time-budget` is stated in the first
//! request's system prompt, a remaining-time notice rides on a later tool
//! result once a threshold is crossed, nothing changes without the flag, and
//! a bad value is refused before any request is sent.
//!
//! A scripted stub on 127.0.0.1 answers the first request with one `bash`
//! tool call and anything carrying a `tool_result` with plain text, so every
//! successful run makes exactly two requests. The thresholds themselves are
//! unit-tested on the pure `notice_for` in `src/time_budget.rs`; this file
//! checks only that the notice reaches the provider.

#![cfg(unix)]

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

const TOOL_USE_ID: &str = "toolu_tb_1";

fn sse(events: Vec<(&str, String)>) -> String {
    events
        .into_iter()
        .map(|(e, d)| format!("event: {e}\ndata: {d}\n\n"))
        .collect()
}

fn message_start() -> (&'static str, String) {
    (
        "message_start",
        r#"{"type":"message_start","message":{"id":"msg_s","type":"message","role":"assistant","content":[],"model":"claude-sonnet-4-5","stop_reason":null,"stop_sequence":null,"usage":{"input_tokens":10,"output_tokens":1}}}"#.to_string(),
    )
}

fn text_reply() -> String {
    sse(vec![
        message_start(),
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
            r#"{"type":"message_delta","delta":{"stop_reason":"end_turn","stop_sequence":null},"usage":{"output_tokens":1}}"#.to_string(),
        ),
        ("message_stop", r#"{"type":"message_stop"}"#.to_string()),
    ])
}

fn bash_call(command: &str) -> String {
    let args = format!(r#"{{\"command\":\"{command}\"}}"#);
    sse(vec![
        message_start(),
        (
            "content_block_start",
            format!(
                r#"{{"type":"content_block_start","index":0,"content_block":{{"type":"tool_use","id":"{TOOL_USE_ID}","name":"bash","input":{{}}}}}}"#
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

/// Records every POST body; turn 1 gets `bash -c <command>`, later turns text.
fn start_stub(command: &'static str) -> (u16, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind stub");
    let port = listener.local_addr().unwrap().port();
    let bodies = Arc::new(Mutex::new(Vec::new()));
    let store = Arc::clone(&bodies);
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
            let payload = if body.contains("tool_result") {
                text_reply()
            } else {
                bash_call(command)
            };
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
    (port, bodies)
}

struct Run {
    bodies: Vec<String>,
    stdout: String,
    stderr: String,
    exit: Option<i32>,
}

impl Run {
    fn ctx(&self) -> String {
        format!(
            "posts={} exit={:?}\nstderr:\n{}\nbodies:\n{}",
            self.bodies.len(),
            self.exit,
            self.stderr,
            self.bodies.join("\n---\n")
        )
    }

    fn system(&self, i: usize) -> String {
        let req: serde_json::Value = serde_json::from_str(&self.bodies[i]).expect("JSON body");
        match &req["system"] {
            serde_json::Value::String(s) => s.clone(),
            other => other.to_string(),
        }
    }

    /// The text of the bash tool result, as the provider received it.
    fn tool_result(&self) -> String {
        assert!(self.bodies.len() >= 2, "no second request\n{}", self.ctx());
        let req: serde_json::Value = serde_json::from_str(&self.bodies[1]).expect("JSON body");
        let result = req["messages"]
            .as_array()
            .expect("messages")
            .iter()
            .filter_map(|m| m["content"].as_array())
            .flatten()
            .find(|b| b["type"] == "tool_result" && b["tool_use_id"] == TOOL_USE_ID)
            .unwrap_or_else(|| panic!("no tool_result\n{}", self.ctx()))
            .clone();
        match &result["content"] {
            serde_json::Value::String(s) => s.clone(),
            other => other.to_string(),
        }
    }
}

fn run(budget: Option<&str>, command: &'static str) -> Run {
    run_with(budget, command, &[])
}

fn run_with(budget: Option<&str>, command: &'static str, extra: &[&str]) -> Run {
    let tmp = tempfile::tempdir().expect("tempdir");
    let proj = tmp.path().join("proj");
    let home = tmp.path().join("home");
    std::fs::create_dir_all(&proj).unwrap();
    std::fs::create_dir_all(&home).unwrap();
    let (port, bodies) = start_stub(command);
    let base_url = format!("http://127.0.0.1:{port}/v1");
    let mut args = vec![
        "--provider".to_string(),
        "anthropic".into(),
        "--model".into(),
        "claude-sonnet-4-5".into(),
        "--base-url".into(),
        base_url,
        "--yes".into(),
        "--max-turns".into(),
        "4".into(),
    ];
    if let Some(b) = budget {
        args.push("--time-budget".into());
        args.push(b.into());
    }
    args.extend(extra.iter().map(|a| a.to_string()));
    args.extend(["-p".to_string(), "do the thing".into()]);
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_yoyo"));
    cmd.args(&args)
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
        "YOYO_SESSION_BUDGET_SECS",
    ] {
        cmd.env_remove(var);
    }
    let mut child = cmd
        .env("ANTHROPIC_API_KEY", "sk-ant-dummy-test-key")
        .env("NO_COLOR", "1")
        // The final-check pass (#1401) adds one request after a run that
        // called `bash`; these tests count requests to pin the time budget,
        // so they run with its documented off switch.
        .env("YOYO_NO_FINAL_CHECK", "1")
        .env("YOYO_NO_REVIEW", "1")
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
    let bodies = bodies.lock().unwrap().clone();
    Run {
        bodies,
        stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
        exit: out.status.code(),
    }
}

/// The budget is stated in the system prompt (chosen over the first user
/// turn: it is stable for the run, so caching holds, and compaction cannot
/// drop it), and on every request, not only the first.
#[test]
fn the_budget_is_stated_in_the_system_prompt() {
    let r = run(Some("600"), "echo hi");
    assert_eq!(r.bodies.len(), 2, "{}", r.ctx());
    for i in 0..2 {
        let sys = r.system(i);
        assert!(
            sys.contains("Time budget: this run has 10m of wall-clock time in total"),
            "request {i}\n{}",
            r.ctx()
        );
    }
    // 600s with a run of a few seconds crosses no threshold: no notice.
    assert!(!r.tool_result().contains("[time budget]"), "{}", r.ctx());
}

/// Timing bound: the tool sleeps 2s of a 3s budget, so when it returns at
/// least 2/3 of the budget has elapsed and the 50% threshold is crossed
/// however fast the machine is; a slow machine only reaches a later
/// threshold, whose notice carries the same `[time budget]` tag.
#[test]
fn a_crossed_threshold_rides_on_the_next_tool_result() {
    let r = run(Some("3s"), "sleep 2; echo slept");
    let result = r.tool_result();
    assert!(result.contains("slept"), "the output is kept\n{}", r.ctx());
    assert_eq!(
        result.matches("[time budget]").count(),
        1,
        "exactly one notice\n{}",
        r.ctx()
    );
    assert!(
        r.system(0).contains("this run has 3s of wall-clock time"),
        "{}",
        r.ctx()
    );
}

/// A long-running tool call. Not a bare `sleep 30`: a long `sleep` opening a
/// foreground bash call is refused by the blind-sleep guard
/// (`src/tools/blind_sleep.rs`, #1429), so it would not run at all.
const LONG_CMD: &str = "true && sleep 30";

/// Slice 2: a 2s budget stops itself at 1.9s, while the model's `sleep 30`
/// is still running. The command's process group is killed (the run does
/// not wait for it), one `stopped:` line is printed, and the exit is 124.
#[test]
fn the_run_stops_itself_before_the_limit_and_exits_124() {
    let started = Instant::now();
    let r = run(Some("2s"), LONG_CMD);
    let took = started.elapsed();
    assert_eq!(r.exit, Some(124), "{}", r.ctx());
    assert!(
        r.stderr.contains(
            "stopped: time budget of 2s nearly spent; yoyo ended the run itself (exit 124)"
        ),
        "{}",
        r.ctx()
    );
    assert!(took < Duration::from_secs(10), "took {took:?}\n{}", r.ctx());
    assert_eq!(r.bodies.len(), 1, "no request after the stop\n{}", r.ctx());
}

/// The machine formats end the way a signal ends them: `json` writes its
/// envelope with `is_error: true`; `stream-json` ends on yoagent's agentEnd.
#[test]
fn the_self_stop_keeps_the_machine_output_contracts() {
    let r = run_with(Some("2s"), LONG_CMD, &["--output-format", "json"]);
    assert_eq!(r.exit, Some(124), "{}", r.ctx());
    let env: serde_json::Value = serde_json::from_str(r.stdout.trim())
        .unwrap_or_else(|e| panic!("{e}: stdout {:?}\n{}", r.stdout, r.ctx()));
    assert_eq!(env["is_error"], true, "{env}");

    let r = run_with(Some("2s"), LONG_CMD, &["--output-format", "stream-json"]);
    assert_eq!(r.exit, Some(124), "{}", r.ctx());
    assert!(r.stderr.contains("stopped: time budget"), "{}", r.ctx());
    let last = r
        .stdout
        .lines()
        .rfind(|l| !l.is_empty())
        .unwrap_or_default();
    let v: serde_json::Value = serde_json::from_str(last)
        .unwrap_or_else(|e| panic!("{e}: last line {last:?}\n{}", r.ctx()));
    assert_eq!(v["type"], "agentEnd", "last line {last}\n{}", r.ctx());
}

#[test]
fn no_flag_no_budget_text_anywhere() {
    let r = run(None, "echo hi");
    assert_eq!(r.exit, Some(0), "{}", r.ctx());
    assert!(!r.stderr.contains("stopped:"), "{}", r.ctx());
    assert_eq!(r.bodies.len(), 2, "{}", r.ctx());
    for body in &r.bodies {
        assert!(!body.contains("Time budget"), "{}", r.ctx());
        assert!(!body.contains("[time budget]"), "{}", r.ctx());
    }
}

#[test]
fn bad_values_are_refused_before_any_request() {
    for bad in ["0", "-5", "abc", "10d"] {
        let r = run(Some(bad), "echo hi");
        assert_eq!(r.exit, Some(2), "{bad}\n{}", r.ctx());
        assert!(
            r.bodies.is_empty(),
            "{bad}: a request was sent\n{}",
            r.ctx()
        );
        assert!(
            r.stderr.contains("--time-budget value"),
            "{bad}\n{}",
            r.ctx()
        );
        assert!(r.stderr.contains("Nothing was sent"), "{bad}\n{}", r.ctx());
    }
}
