//! #1336, census row 12: Ctrl-C at the idle REPL prompt (`src/repl.rs`, the
//! `ReadlineError::Interrupted` arm of the main loop). What a person sees:
//! one Ctrl-C draws `(press Ctrl+C again to exit)` once and re-prompts; a
//! second consecutive Ctrl-C ends the session through the same `break` as
//! Ctrl-D and `/quit` (so it prints `bye` and exits 0); a typed line between
//! the two disarms the exit, so the next Ctrl-C is a hint again.
//!
//! The REPL runs on a real pty (shared harness `tests/common/pty.rs`) against
//! a local stub that counts POSTs, with a dummy key: no provider is called.
//! `\x03` is sent as a key byte; the pty's line discipline is in raw mode
//! while rustyline reads, so it reaches rustyline as Ctrl-C rather than as a
//! SIGINT to the process group. Every wait is bounded by `STEP_BOUND`.
#![cfg(unix)]

#[path = "common/pty.rs"]
mod pty;

use pty::{Pty, STEP_BOUND};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;

/// The hint the first Ctrl-C draws.
const HINT: &str = "(press Ctrl+C again to exit)";
/// What the REPL prints when the session ends (Ctrl-D, `/quit`, Ctrl-C twice).
const BYE: &str = "bye";
/// The line typed after the first Ctrl-C. Appears nowhere else.
const PROMPT: &str = "after-ctrl-c-77";
/// The stub's whole answer.
const DONE: &str = "stub-turn-done";
const IDLE_PROMPT: &str = "🐙 › ";

fn final_text() -> String {
    let text = serde_json::to_string(DONE).unwrap();
    let events = [
        (
            "message_start",
            r#"{"type":"message_start","message":{"id":"msg_stub","type":"message","role":"assistant","model":"claude-stub","content":[],"stop_reason":null,"stop_sequence":null,"usage":{"input_tokens":5,"output_tokens":1}}}"#.to_string(),
        ),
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
        (
            "content_block_stop",
            r#"{"type":"content_block_stop","index":0}"#.to_string(),
        ),
        (
            "message_delta",
            r#"{"type":"message_delta","delta":{"stop_reason":"end_turn","stop_sequence":null},"usage":{"output_tokens":7}}"#.to_string(),
        ),
        ("message_stop", r#"{"type":"message_stop"}"#.to_string()),
    ];
    let mut out = String::new();
    for (name, data) in events {
        out.push_str(&format!("event: {name}\ndata: {data}\n\n"));
    }
    out
}

/// A stub answering every POST with `final_text()` and recording each body.
/// Same shape as `start_stub` in tests/repl_ask_user_pty.rs.
fn start_stub() -> (u16, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind stub");
    let port = listener.local_addr().unwrap().port();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let seen_thread = Arc::clone(&seen);
    let hits = AtomicUsize::new(0);
    let payload = final_text();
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
            hits.fetch_add(1, Ordering::SeqCst);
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

/// An interactive REPL against the stub, waited until its first prompt.
fn repl() -> Session {
    let (port, requests) = start_stub();
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path().join("home");
    let proj = tmp.path().join("proj");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&proj).unwrap();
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
    let mut s = Session {
        t: Pty::spawn(cmd),
        _tmp: tmp,
        requests,
    };
    s.t.wait_for(IDLE_PROMPT, STEP_BOUND);
    s
}

/// Wait until the idle prompt has been drawn after the last `marker` on the
/// screen, i.e. rustyline is reading again after the hint (or the turn's last
/// text). A Ctrl-C sent before that would land in the turn, not at the prompt.
/// Bounded by `STEP_BOUND`; panics with the screen.
fn wait_prompt_after(s: &mut Session, marker: &str) {
    let deadline = std::time::Instant::now() + STEP_BOUND;
    loop {
        let screen = s.t.screen();
        if let Some(i) = screen.rfind(marker) {
            if screen[i + marker.len()..].contains(IDLE_PROMPT) {
                return;
            }
        }
        if std::time::Instant::now() > deadline {
            panic!("no prompt drawn after {marker:?} within {STEP_BOUND:?}; screen:\n{screen}");
        }
        thread::sleep(std::time::Duration::from_millis(20));
    }
}

/// (a) One Ctrl-C: the hint is drawn exactly once, yoyo is still running, and
/// a line typed afterwards reaches the stub as one request carrying it.
#[test]
fn one_ctrl_c_draws_the_hint_once_and_the_repl_keeps_reading() {
    let mut s = repl();
    assert_eq!(
        s.t.count(HINT),
        0,
        "hint before any Ctrl-C:\n{}",
        s.t.screen()
    );
    s.t.send(b"\x03");
    s.t.wait_for(HINT, STEP_BOUND);
    wait_prompt_after(&mut s, HINT);

    s.t.send(format!("{PROMPT}\r").as_bytes());
    s.t.wait_for(DONE, STEP_BOUND);
    wait_prompt_after(&mut s, DONE);
    assert_eq!(
        s.t.count(HINT),
        1,
        "one Ctrl-C must draw the hint exactly once; screen:\n{}",
        s.t.screen()
    );
    let reqs = s.requests();
    assert_eq!(
        reqs.len(),
        1,
        "the typed line must reach the stub as one request; got {}",
        reqs.len()
    );
    assert!(
        reqs[0].contains(PROMPT),
        "the request does not carry the typed line: {}",
        reqs[0]
    );
    assert_eq!(
        s.t.count(BYE),
        0,
        "the session ended after one Ctrl-C; screen:\n{}",
        s.t.screen()
    );

    s.t.send(b"/quit\r");
    let status = s.t.wait_exit(STEP_BOUND);
    assert!(
        status.success(),
        "yoyo did not exit cleanly after /quit ({}); screen:\n{}",
        pty::describe(status),
        s.t.screen()
    );
}

/// (b) Two consecutive Ctrl-Cs: the hint once, then a clean exit (status 0,
/// `bye` drawn once), and nothing was ever sent to the provider.
#[test]
fn second_consecutive_ctrl_c_exits_cleanly_without_a_request() {
    let mut s = repl();
    s.t.send(b"\x03");
    s.t.wait_for(HINT, STEP_BOUND);
    wait_prompt_after(&mut s, HINT);
    s.t.send(b"\x03");
    let status = s.t.wait_exit(STEP_BOUND);
    let screen = s.t.screen();
    eprintln!("#1336 row 12 (b): exit {}", pty::describe(status));
    assert!(
        status.success(),
        "second Ctrl-C: expected exit code 0, got {}; screen:\n{screen}",
        pty::describe(status)
    );
    assert_eq!(s.t.count(HINT), 1, "hint count; screen:\n{screen}");
    assert_eq!(
        s.t.count(BYE),
        1,
        "the exit is the shared session end, so `bye` is drawn once; screen:\n{screen}"
    );
    assert!(
        s.requests().is_empty(),
        "Ctrl-C reached the provider: {:?}",
        s.requests()
    );
}

/// (c) A line between two Ctrl-Cs disarms the exit: the second Ctrl-C draws a
/// second hint and the REPL keeps running (the `ctrl_c_armed = false` on Ok).
#[test]
fn a_typed_line_between_ctrl_cs_disarms_the_exit() {
    let mut s = repl();
    s.t.send(b"\x03");
    s.t.wait_for(HINT, STEP_BOUND);
    wait_prompt_after(&mut s, HINT);
    s.t.send(format!("{PROMPT}\r").as_bytes());
    s.t.wait_for(DONE, STEP_BOUND);
    wait_prompt_after(&mut s, DONE);
    s.t.send(b"\x03");
    s.t.wait_for_nth(HINT, 2, STEP_BOUND);
    assert_eq!(
        s.t.count(BYE),
        0,
        "a Ctrl-C after a typed line ended the session; screen:\n{}",
        s.t.screen()
    );
    assert_eq!(s.requests().len(), 1, "requests: {:?}", s.requests());

    s.t.send(b"/quit\r");
    let status = s.t.wait_exit(STEP_BOUND);
    assert!(
        status.success(),
        "yoyo did not exit cleanly after /quit ({}); screen:\n{}",
        pty::describe(status),
        s.t.screen()
    );
}
