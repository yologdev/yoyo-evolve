//! #1336, census row 9: the question `src/outside_read.rs` asks before a
//! `read_file` (or `search`/`list_files`) outside the directory yoyo was
//! launched in. The fence is on by default when stdin is a terminal, so an
//! interactive REPL on a pty asks it with no flag or env var.
//!
//! The stub model asks `read_file` for a file in a sibling of the launch
//! directory. Three things are checked per answer, mirroring
//! tests/repl_bash_confirm_pty.rs: the question is drawn exactly once (a
//! count: `contains` cannot see a duplicate), only the typed answer follows it
//! on the screen (nothing — a spinner frame, the `▶` tool line — is drawn
//! between the question and the answer), and the stub's second POST carries
//! the file's bytes (`y`) or the refusal without them (`n`).
#![cfg(unix)]

#[path = "common/pty.rs"]
mod pty;

use pty::{Pty, STEP_BOUND};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;

/// The outside file's content. Not a substring of its path, so seeing it in
/// POST 2 is evidence the file was read, not an echo of the question.
const CONTENT: &str = "OUTSIDE-BYTES-7Q";
/// The question's stem, as drawn by `show_outside_prompt`.
const QUESTION: &str = "⚠ read_file wants '";
/// The end of the question as drawn (choices with colour stripped).
const CHOICES: &str = "(y/n)";
/// The declined refusal's tail (`declined_refusal`).
const REFUSED: &str = "(outside the directory yoyo was launched in)";
/// The final text the stub answers with after the tool result.
const DONE: &str = "stub-turn-done";

fn sse_events(events: Vec<(&str, String)>) -> String {
    let mut out = String::new();
    for (name, data) in events {
        out.push_str(&format!("event: {name}\ndata: {data}\n\n"));
    }
    out
}

fn message_start() -> (&'static str, String) {
    (
        "message_start",
        r#"{"type":"message_start","message":{"id":"msg_stub","type":"message","role":"assistant","model":"claude-stub","content":[],"stop_reason":null,"stop_sequence":null,"usage":{"input_tokens":5,"output_tokens":1}}}"#.to_string(),
    )
}

fn message_end(stop_reason: &str) -> Vec<(&'static str, String)> {
    vec![
        (
            "content_block_stop",
            r#"{"type":"content_block_stop","index":0}"#.to_string(),
        ),
        (
            "message_delta",
            format!(
                r#"{{"type":"message_delta","delta":{{"stop_reason":"{stop_reason}","stop_sequence":null}},"usage":{{"output_tokens":7}}}}"#
            ),
        ),
        ("message_stop", r#"{"type":"message_stop"}"#.to_string()),
    ]
}

/// One `tool_use` block asking `read_file` for `path`.
fn read_file_tool_use(path: &str) -> String {
    let input = serde_json::json!({ "path": path }).to_string();
    let partial = serde_json::to_string(&input).unwrap();
    let mut ev = vec![
        message_start(),
        (
            "content_block_start",
            r#"{"type":"content_block_start","index":0,"content_block":{"type":"tool_use","id":"toolu_stub_1","name":"read_file","input":{}}}"#
                .to_string(),
        ),
        (
            "content_block_delta",
            format!(
                r#"{{"type":"content_block_delta","index":0,"delta":{{"type":"input_json_delta","partial_json":{partial}}}}}"#
            ),
        ),
    ];
    ev.extend(message_end("tool_use"));
    sse_events(ev)
}

fn final_text() -> String {
    let text = serde_json::to_string(DONE).unwrap();
    let mut ev = vec![
        message_start(),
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
    ev.extend(message_end("end_turn"));
    sse_events(ev)
}

/// A stub serving the Nth POST `bodies[N]` (the last repeats). Returns the
/// port and the request bodies it received, in order (their count is the
/// POST count). The same shape as `start_stub` in
/// tests/repl_retry_after_zero_pty.rs, plus the bodies.
fn start_stub(bodies: Vec<String>) -> (u16, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind stub");
    let port = listener.local_addr().unwrap().port();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let seen_thread = Arc::clone(&seen);
    let hits = AtomicUsize::new(0);
    thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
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
            if !request_line.starts_with("POST") {
                continue;
            }
            seen_thread
                .lock()
                .unwrap()
                .push(String::from_utf8_lossy(&body).into_owned());
            let n = hits.fetch_add(1, Ordering::SeqCst);
            let payload = &bodies[n.min(bodies.len() - 1)];
            let resp = format!(
                "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\ncache-control: no-cache\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{}",
                payload.len(),
                payload
            );
            let _ = stream.write_all(resp.as_bytes());
            let _ = stream.flush();
        }
    });
    (port, seen)
}

struct Session {
    t: Pty,
    _tmp: tempfile::TempDir,
    requests: Arc<Mutex<Vec<String>>>,
}

impl Session {
    fn requests(&self) -> Vec<String> {
        self.requests.lock().unwrap().clone()
    }
}

/// An interactive REPL (no `-p`, no `--yes`) launched in `proj`, whose stub
/// model reads `outside/secret.txt`, a sibling of `proj`.
fn repl() -> Session {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path().join("home");
    let proj = tmp.path().join("proj");
    let outside = tmp.path().join("outside");
    for d in [&home, &proj, &outside] {
        std::fs::create_dir_all(d).unwrap();
    }
    let secret = outside.join("secret.txt");
    std::fs::write(&secret, format!("{CONTENT}\n")).unwrap();
    let (port, requests) = start_stub(vec![
        read_file_tool_use(&secret.display().to_string()),
        final_text(),
    ]);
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
        ]);
    Session {
        t: Pty::spawn(cmd),
        _tmp: tmp,
        requests,
    }
}

/// Type a prompt and wait for the whole question, choices included, before
/// answering: keys sent mid-draw are echoed by the pty mid-line, which is a
/// test artifact (tests/repl_bash_confirm_pty.rs, Day 296).
fn ask_and_reach_question(s: &mut Session) {
    s.t.wait_for("🐙 › ", STEP_BOUND);
    s.t.send(b"read the outside file\r");
    s.t.wait_for(QUESTION, STEP_BOUND);
    s.t.wait_for(CHOICES, STEP_BOUND);
}

/// After the turn: the stub's final text is drawn, then `/quit` must end the
/// session cleanly (a leftover keystroke would have been submitted as a turn).
fn finish(s: &mut Session) {
    s.t.wait_for(DONE, STEP_BOUND);
    s.t.send(b"/quit\r");
    let status = s.t.wait_exit(STEP_BOUND);
    assert!(
        status.success(),
        "yoyo did not exit cleanly after /quit ({}); screen:\n{}",
        pty::describe(status),
        s.t.screen()
    );
}

/// Two POSTs (tool call, then its result); returns the second body.
fn second_post(s: &Session) -> String {
    let reqs = s.requests();
    assert_eq!(
        reqs.len(),
        2,
        "expected 2 POSTs (tool call, then the result); screen:\n{}",
        s.t.screen()
    );
    assert!(
        !reqs[0].contains(CONTENT),
        "POST 1 already holds the file's content?"
    );
    reqs[1].clone()
}

/// The text between the question's `(y/n)` and the end of that line, as
/// drawn. Anything other than the typed answer (a spinner frame, a `▶` line,
/// a redrawn prompt) was drawn inside the question.
fn drawn_after_question(s: &Session) -> String {
    let screen = s.t.screen();
    let at = screen
        .find(QUESTION)
        .unwrap_or_else(|| panic!("question not drawn; screen:\n{screen}"));
    let rest = &screen[at + QUESTION.len()..];
    let choices = rest
        .find(CHOICES)
        .unwrap_or_else(|| panic!("no {CHOICES} after the question; screen:\n{screen}"));
    let rest = &rest[choices + CHOICES.len()..];
    let end = rest.find('\n').unwrap_or(rest.len());
    rest[..end].trim().to_string()
}

#[test]
fn yes_answer_asks_once_and_reads_once() {
    let mut s = repl();
    ask_and_reach_question(&mut s);
    s.t.send(b"y\r");
    finish(&mut s);

    let screen = s.t.screen();
    // The whole session, for the #1336 record (`--nocapture` shows it).
    eprintln!("screen:\n{screen}");
    assert_eq!(
        s.t.count(QUESTION),
        1,
        "the question must be drawn exactly once for one answer; screen:\n{screen}"
    );
    assert_eq!(
        drawn_after_question(&s),
        "y",
        "only the echoed answer may follow the question; screen:\n{screen}"
    );
    let body = second_post(&s);
    assert_eq!(
        body.matches(CONTENT).count(),
        1,
        "POST 2 should carry the file's content once; body:\n{body}"
    );
    assert!(
        !body.contains(REFUSED),
        "a `y` must not be refused; body:\n{body}"
    );
}

#[test]
fn no_answer_refuses_and_does_not_read() {
    let mut s = repl();
    ask_and_reach_question(&mut s);
    s.t.send(b"n\r");
    finish(&mut s);

    let screen = s.t.screen();
    eprintln!("screen:\n{screen}");
    assert_eq!(
        s.t.count(QUESTION),
        1,
        "the question must be drawn exactly once for one answer; screen:\n{screen}"
    );
    assert_eq!(
        drawn_after_question(&s),
        "n",
        "only the echoed answer may follow the question; screen:\n{screen}"
    );
    let body = second_post(&s);
    assert_eq!(
        body.matches(REFUSED).count(),
        1,
        "POST 2 should carry the refusal once; body:\n{body}"
    );
    assert!(
        !body.contains(CONTENT),
        "a `n` must not read the file; body:\n{body}"
    );
    assert!(
        !screen.contains(CONTENT),
        "a `n` must not draw the file's content; screen:\n{screen}"
    );
}
