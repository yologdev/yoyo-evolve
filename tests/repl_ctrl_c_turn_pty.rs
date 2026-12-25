//! #1336, census row 13: Ctrl-C while a REPL turn is running (`src/prompt.rs`'s
//! `select!` arms on `tokio::signal::ctrl_c()` → `interrupt::finish_interrupted_turn`).
//!
//! Row 12 (`tests/repl_ctrl_c_prompt_pty.rs`) covers Ctrl-C at the idle prompt,
//! where rustyline has the terminal in raw mode and reads `^C` as a key. During a
//! turn the terminal is back in cooked mode, so the same `\x03` byte becomes a
//! real SIGINT from the pty's line discipline to yoyo's process group, which is
//! the path a person takes and the one no other test reaches (the others send
//! SIGINT over pipes).
//!
//! The stub's first answer streams one text chunk (`PARTIAL`) and then holds the
//! stream open, so the turn is still running when the Ctrl-C arrives; the test
//! waits for `PARTIAL` on the screen, never a sleep. Every later answer is a
//! whole reply (`DONE`). No provider is called: dummy key, local stub. Every
//! wait is bounded by `STEP_BOUND`.
#![cfg(unix)]

#[path = "common/pty.rs"]
mod pty;

use pty::{Pty, STEP_BOUND};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

/// The note `interrupt::interrupt_note(false)` draws for a REPL turn. Until
/// Day 300 it said "press Ctrl+C again to exit", which case (b) showed false.
const NOTE: &str = "(interrupted — press Ctrl+C twice to exit)";
/// Row 12's idle-prompt hint. The leading `(` keeps it from matching inside
/// `NOTE`, whose text has `— press` there.
const HINT: &str = "(press Ctrl+C again to exit)";
/// What the REPL prints when the session ends.
const BYE: &str = "bye";
/// The first prompt: starts the turn that is interrupted.
const FIRST: &str = "first-turn-41";
/// The line typed after the interrupt. Appears nowhere else.
const SECOND: &str = "after-interrupt-93";
/// The text chunk the held-open first answer streams before going quiet.
const PARTIAL: &str = "PARTIAL-MARKER";
/// Every later answer, whole.
const DONE: &str = "stub-turn-done";
const IDLE_PROMPT: &str = "🐙 › ";
/// How long the stub keeps the first answer's stream open after `PARTIAL`.
/// 30 s: longer than `STEP_BOUND` (20 s), so the turn cannot end by itself
/// before the test's Ctrl-C (a test that waited the bound out fails anyway);
/// bounded, so a stub thread never outlives the test binary by much.
const HOLD: Duration = Duration::from_secs(30);

fn sse(events: &[(&str, String)]) -> String {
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

fn text_block(text: &str) -> Vec<(&'static str, String)> {
    let text = serde_json::to_string(text).unwrap();
    vec![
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
    ]
}

/// The first answer's head: a message and one text chunk, nothing that ends it.
fn partial_head() -> String {
    let mut events = vec![message_start()];
    // A whole line: the REPL's markdown renderer draws text a line at a time.
    events.extend(text_block(&format!("{PARTIAL}\n")));
    sse(&events)
}

/// A whole answer: `DONE`, then the events that end the turn.
fn final_text() -> String {
    let mut events = vec![message_start()];
    events.extend(text_block(DONE));
    events.push((
        "content_block_stop",
        r#"{"type":"content_block_stop","index":0}"#.to_string(),
    ));
    events.push((
        "message_delta",
        r#"{"type":"message_delta","delta":{"stop_reason":"end_turn","stop_sequence":null},"usage":{"output_tokens":7}}"#.to_string(),
    ));
    events.push(("message_stop", r#"{"type":"message_stop"}"#.to_string()));
    sse(&events)
}

/// Read one request; `Some(body)` for a POST.
fn read_post(stream: &TcpStream) -> Option<String> {
    let mut reader = BufReader::new(stream.try_clone().ok()?);
    let mut request_line = String::new();
    reader.read_line(&mut request_line).ok()?;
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
    request_line
        .starts_with("POST")
        .then(|| String::from_utf8_lossy(&body).into_owned())
}

/// A stub recording every POST body. The first POST gets `partial_head()` on a
/// stream with no length that stays open for `HOLD`; every later POST gets
/// `final_text()`. Each connection has its own thread, so the held one never
/// blocks the next request.
fn start_stub() -> (u16, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind stub");
    let port = listener.local_addr().unwrap().port();
    let seen = Arc::new(Mutex::new(Vec::<String>::new()));
    let seen_thread = seen.clone();
    thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let seen = seen_thread.clone();
            thread::spawn(move || {
                let Some(body) = read_post(&stream) else {
                    return;
                };
                let first = {
                    let mut seen = seen.lock().unwrap();
                    seen.push(body);
                    seen.len() == 1
                };
                if first {
                    let head = "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\ncache-control: no-cache\r\nconnection: close\r\n\r\n";
                    let _ = stream.write_all(head.as_bytes());
                    let _ = stream.write_all(partial_head().as_bytes());
                    let _ = stream.flush();
                    // Held open: the turn is still running. Ends early when
                    // yoyo drops the connection (a write then fails).
                    let deadline = std::time::Instant::now() + HOLD;
                    while std::time::Instant::now() < deadline {
                        thread::sleep(Duration::from_millis(200));
                        if stream.write_all(b": keep-alive\n\n").is_err() {
                            break;
                        }
                    }
                } else {
                    let payload = final_text();
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\ncache-control: no-cache\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{}",
                        payload.len(),
                        payload
                    );
                    let _ = stream.write_all(resp.as_bytes());
                    let _ = stream.flush();
                }
            });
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

/// Wait until the idle prompt has been drawn after the last `marker`.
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
            panic!("no idle prompt after {marker:?} within {STEP_BOUND:?}; screen:\n{screen}");
        }
        thread::sleep(Duration::from_millis(20));
    }
}

/// Start the first turn, wait for its partial text, Ctrl-C it, and wait for
/// the note and the prompt after it.
fn interrupt_first_turn(s: &mut Session) {
    s.t.send(format!("{FIRST}\r").as_bytes());
    s.t.wait_for(PARTIAL, STEP_BOUND);
    assert_eq!(
        s.t.count(NOTE),
        0,
        "note before any Ctrl-C:\n{}",
        s.t.screen()
    );
    s.t.send(b"\x03");
    s.t.wait_for(NOTE, STEP_BOUND);
    wait_prompt_after(s, NOTE);
}

/// (a) One Ctrl-C mid-turn: the note once, the prompt back, the process alive,
/// and the next typed line reaches the stub as exactly one new request that
/// carries it, with the interrupted turn's prompt and partial text kept in the
/// history (yoagent 0.24: "a cancelled or failed turn keeps the text it had
/// streamed (in `MessageEnd`, `AgentEnd` and the history)").
#[test]
fn one_ctrl_c_mid_turn_draws_the_note_once_and_the_next_line_is_one_clean_request() {
    let mut s = repl();
    interrupt_first_turn(&mut s);
    assert_eq!(
        s.t.count(NOTE),
        1,
        "one Ctrl-C must draw the note exactly once; screen:\n{}",
        s.t.screen()
    );
    assert_eq!(
        s.t.count(HINT),
        0,
        "idle hint drawn mid-turn:\n{}",
        s.t.screen()
    );
    assert_eq!(s.requests().len(), 1, "requests: {:?}", s.requests());

    s.t.send(format!("{SECOND}\r").as_bytes());
    s.t.wait_for(DONE, STEP_BOUND);
    wait_prompt_after(&mut s, DONE);
    let reqs = s.requests();
    assert_eq!(
        reqs.len(),
        2,
        "the typed line must reach the stub as one new request; got {}: {reqs:?}",
        reqs.len()
    );
    let body: serde_json::Value = serde_json::from_str(&reqs[1]).expect("request is JSON");
    let messages = body["messages"].as_array().expect("messages array");
    let last = messages.last().expect("a message");
    assert_eq!(last["role"], "user", "last message: {last}");
    let last_text = last.to_string();
    assert!(
        last_text.contains(SECOND),
        "last message lacks the line: {last}"
    );
    assert!(
        !last_text.contains("^C") && !last_text.contains('\u{3}'),
        "a Ctrl-C leaked into the typed line: {last}"
    );
    assert_eq!(
        reqs[1].matches(SECOND).count(),
        1,
        "the line was sent more than once: {}",
        reqs[1]
    );
    assert!(
        reqs[1].contains(FIRST),
        "the interrupted turn's prompt is missing from the history: {}",
        reqs[1]
    );
    assert!(
        reqs[1].contains(PARTIAL),
        "the interrupted turn's partial text is missing from the history: {}",
        reqs[1]
    );
    assert_eq!(s.t.count(BYE), 0, "session ended:\n{}", s.t.screen());

    s.t.send(b"/quit\r");
    let status = s.t.wait_exit(STEP_BOUND);
    assert!(
        status.success(),
        "yoyo did not exit cleanly after /quit ({}); screen:\n{}",
        pty::describe(status),
        s.t.screen()
    );
}

/// (b) Ctrl-C mid-turn, then Ctrl-C at the prompt: the mid-turn press is not
/// the first of a double-press (the turn began from a typed line, which
/// disarms it), so the idle press draws row 12's hint and the REPL keeps
/// reading; the next press then exits cleanly. Losing the session to a
/// double-tap meant to stop a turn would be the worse failure, so this pins
/// HEAD's behaviour, and the note was changed to match it (it promised that
/// one more press exits).
#[test]
fn ctrl_c_mid_turn_does_not_arm_the_double_press_exit() {
    let mut s = repl();
    interrupt_first_turn(&mut s);
    s.t.send(b"\x03");
    s.t.wait_for(HINT, STEP_BOUND);
    wait_prompt_after(&mut s, HINT);
    assert_eq!(
        s.t.count(BYE),
        0,
        "the first Ctrl-C at the prompt after an interrupted turn ended the session; screen:\n{}",
        s.t.screen()
    );
    assert_eq!(s.t.count(HINT), 1, "hint count; screen:\n{}", s.t.screen());
    assert_eq!(s.t.count(NOTE), 1, "note count; screen:\n{}", s.t.screen());

    s.t.send(b"\x03");
    let status = s.t.wait_exit(STEP_BOUND);
    let screen = s.t.screen();
    assert!(
        status.success(),
        "second Ctrl-C at the prompt: expected exit code 0, got {}; screen:\n{screen}",
        pty::describe(status)
    );
    assert_eq!(s.t.count(BYE), 1, "`bye` count; screen:\n{screen}");
    assert_eq!(s.t.count(HINT), 1, "hint count at exit; screen:\n{screen}");
    assert_eq!(
        s.requests().len(),
        1,
        "no Ctrl-C may reach the provider: {:?}",
        s.requests()
    );
}
