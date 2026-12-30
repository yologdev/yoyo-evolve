//! Day 305: one `edit_file` call prints its diff once, not twice.
//!
//! `src/prompt.rs` drew the edit's diff under the `▶` line when the tool
//! started, and then printed the same diff again with `eprintln!` after the
//! tool succeeded, built from the same cached arguments (so not "what actually
//! changed", whatever its comment said). At a terminal stdout and stderr share
//! the screen, so every edit showed its `- old` / `+ new` pair twice.
//!
//! These rows drive the real binary against a local stub of the Anthropic
//! Messages API: turn 1 asks for one `edit_file` on `calc.py`, turn 2 answers.
//! Stdout and stderr are counted together, because that is what a person at a
//! terminal reads. The anti-vacuous half of each row checks the edit really
//! happened on disk, so a run where the tool never ran cannot pass on zero.
//!
//! Not covered here: the REPL at a real tty. It goes through the same
//! `handle_tool_execution_start` / `_end` code, but no pty row drives an edit.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::process::Stdio;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

#[allow(dead_code)] // only `yoyo_command` is used here
mod common;

const OLD_LINE: &str = "    return a-b";
const NEW_LINE: &str = "    return a+b";
const FILE: &str = "calc.py";
const ANSWER: &str = "fixed the sign";

fn sse(events: Vec<(&str, String)>) -> String {
    let mut out = String::new();
    for (name, data) in events {
        out.push_str(&format!("event: {name}\ndata: {data}\n\n"));
    }
    out
}

fn message_start(id: &str) -> (&'static str, String) {
    (
        "message_start",
        format!(
            r#"{{"type":"message_start","message":{{"id":"{id}","type":"message","role":"assistant","model":"claude-stub","content":[],"stop_reason":null,"stop_sequence":null,"usage":{{"input_tokens":5,"output_tokens":1}}}}}}"#
        ),
    )
}

fn turn_end(stop: &str) -> Vec<(&'static str, String)> {
    vec![
        (
            "content_block_stop",
            r#"{"type":"content_block_stop","index":0}"#.to_string(),
        ),
        (
            "message_delta",
            format!(
                r#"{{"type":"message_delta","delta":{{"stop_reason":"{stop}","stop_sequence":null}},"usage":{{"output_tokens":7}}}}"#
            ),
        ),
        ("message_stop", r#"{"type":"message_stop"}"#.to_string()),
    ]
}

/// Turn 1: one `edit_file` call replacing `OLD_LINE` with `NEW_LINE`.
fn edit_turn() -> String {
    let input = serde_json::json!({
        "path": FILE,
        "old_text": OLD_LINE,
        "new_text": NEW_LINE,
    })
    .to_string();
    let partial = serde_json::to_string(&input).unwrap();
    let mut events = vec![
        message_start("msg_edit"),
        (
            "content_block_start",
            r#"{"type":"content_block_start","index":0,"content_block":{"type":"tool_use","id":"toolu_edit_1","name":"edit_file","input":{}}}"#.to_string(),
        ),
        (
            "content_block_delta",
            format!(
                r#"{{"type":"content_block_delta","index":0,"delta":{{"type":"input_json_delta","partial_json":{partial}}}}}"#
            ),
        ),
    ];
    events.extend(turn_end("tool_use"));
    sse(events)
}

/// Turn 2: the final answer.
fn answer_turn() -> String {
    let text = serde_json::to_string(ANSWER).unwrap();
    let mut events = vec![
        message_start("msg_answer"),
        (
            "content_block_start",
            r#"{"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}"#
                .to_string(),
        ),
        (
            "content_block_delta",
            format!(
                r#"{{"type":"content_block_delta","index":0,"delta":{{"type":"text_delta","text":{text}}}}}"#
            ),
        ),
    ];
    events.extend(turn_end("end_turn"));
    sse(events)
}

/// A stub that serves `bodies[N]` to the Nth POST (the last repeats).
fn start_stub(bodies: Vec<String>) -> (u16, Arc<AtomicUsize>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind stub");
    let port = listener.local_addr().unwrap().port();
    let hits = Arc::new(AtomicUsize::new(0));
    let hits_thread = Arc::clone(&hits);
    thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
            let mut reader = BufReader::new(stream.try_clone().unwrap());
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
            let served = if request_line.starts_with("POST") {
                hits_thread.fetch_add(1, Ordering::SeqCst)
            } else {
                0
            };
            let payload = bodies[served.min(bodies.len() - 1)].clone();
            let resp = format!(
                "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\ncache-control: no-cache\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{}",
                payload.len(),
                payload
            );
            let _ = stream.write_all(resp.as_bytes());
            let _ = stream.flush();
        }
    });
    (port, hits)
}

struct Run {
    stdout: String,
    stderr: String,
    file_after: String,
    success: bool,
    requests: usize,
}

fn run_edit(extra: &[&str]) -> Run {
    let (port, hits) = start_stub(vec![edit_turn(), answer_turn()]);
    let home = tempfile::tempdir().unwrap();
    let cwd = tempfile::tempdir().unwrap();
    let file = cwd.path().join(FILE);
    std::fs::write(&file, format!("def sub(a, b):\n{OLD_LINE}\n")).unwrap();
    let base_url = format!("http://127.0.0.1:{port}/v1");
    let mut cmd = common::yoyo_command();
    cmd.args([
        "--provider",
        "anthropic",
        "--model",
        "claude-sonnet-4-5",
        "--base-url",
        &base_url,
        "--max-turns",
        "4",
        "--yes",
    ])
    .args(extra)
    .current_dir(cwd.path())
    .env("HOME", home.path())
    .env("XDG_CONFIG_HOME", home.path().join(".config"))
    .env("XDG_DATA_HOME", home.path().join(".local/share"))
    .env("XDG_STATE_HOME", home.path().join(".local/state"))
    .env("XDG_CACHE_HOME", home.path().join(".cache"))
    .env("ANTHROPIC_API_KEY", "sk-ant-dummy-test-key")
    .env_remove("API_KEY")
    .env_remove("MODEL")
    .env("NO_COLOR", "1")
    .stdout(Stdio::piped())
    .stderr(Stdio::piped())
    .stdin(Stdio::null());
    let mut child = cmd.spawn().expect("spawn yoyo");
    let deadline = Instant::now() + Duration::from_secs(30);
    while child.try_wait().unwrap().is_none() {
        if Instant::now() > deadline {
            let _ = child.kill();
            let out = child.wait_with_output().unwrap();
            panic!(
                "yoyo did not exit within 30s; stdout={:?} stderr={}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            );
        }
        thread::sleep(Duration::from_millis(50));
    }
    let out = child.wait_with_output().unwrap();
    Run {
        stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
        file_after: std::fs::read_to_string(&file).unwrap_or_default(),
        success: out.status.success(),
        requests: hits.load(Ordering::SeqCst),
    }
}

/// How many diff lines carry `text` after a `marker` (`+` or `-`).
fn diff_lines(hay: &str, marker: char, text: &str) -> usize {
    hay.lines()
        .filter(|l| {
            l.trim_start()
                .strip_prefix(marker)
                .is_some_and(|rest| rest.contains(text.trim()))
        })
        .count()
}

fn assert_edit_ran(run: &Run) {
    assert!(run.success, "yoyo exited non-zero; stderr={}", run.stderr);
    assert!(
        run.requests >= 2,
        "anti-vacuous: the stub must serve the edit turn and the answer turn; got {} POSTs; stderr={}",
        run.requests,
        run.stderr
    );
    assert!(
        run.file_after.contains(NEW_LINE.trim()) && !run.file_after.contains(OLD_LINE.trim()),
        "anti-vacuous: the edit must have landed on disk; file={:?} stderr={}",
        run.file_after,
        run.stderr
    );
}

fn assert_one_diff(run: &Run, mode: &str) {
    let merged = format!("{}\n{}", run.stdout, run.stderr);
    let added = diff_lines(&merged, '+', NEW_LINE);
    let removed = diff_lines(&merged, '-', OLD_LINE);
    assert_eq!(
        (added, removed),
        (1, 1),
        "{mode}: one edit must print its diff exactly once (counted `+`/`-` lines across stdout+stderr); stdout={:?} stderr={:?}",
        run.stdout,
        run.stderr
    );
}

#[test]
fn plain_prompt_mode_prints_the_edit_diff_once() {
    let run = run_edit(&["-p", "fix the sign in calc.py"]);
    assert_edit_ran(&run);
    assert_one_diff(&run, "plain -p");
}

#[test]
fn print_mode_prints_the_edit_diff_once_and_keeps_it_off_stdout() {
    let run = run_edit(&["--print", "-p", "fix the sign in calc.py"]);
    assert_edit_ran(&run);
    assert_one_diff(&run, "--print");
    let chrome = diff_lines(&run.stdout, '+', NEW_LINE) + diff_lines(&run.stdout, '-', OLD_LINE);
    assert!(
        chrome == 0 && !run.stdout.contains('\u{25b6}') && run.stdout.contains(ANSWER),
        "--print stdout must carry the answer and no tool chrome; stdout={:?}",
        run.stdout
    );
}

#[test]
fn json_mode_prints_the_edit_diff_once_and_keeps_stdout_one_value() {
    let run = run_edit(&["--output-format", "json", "-p", "fix the sign in calc.py"]);
    assert_edit_ran(&run);
    assert_one_diff(&run, "--output-format json");
    let value: Result<serde_json::Value, _> = serde_json::from_str(run.stdout.trim());
    assert!(
        value.is_ok(),
        "json stdout must be exactly one JSON value; stdout={:?}",
        run.stdout
    );
}
