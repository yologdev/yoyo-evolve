//! #1336, census row 8: the `ask_user` question (`AskUserTool` in
//! src/tools.rs: `show_question` draws it, then one `read_line` on stdin takes
//! the answer). A person at a terminal meets it whenever the model asks
//! something, and the evolve loop never drives it (it runs piped, where the
//! tool is not even registered). The tests run the built binary interactively
//! on a real pty and count what is drawn and what is sent, so a question drawn
//! twice, or an answer that is both returned to the model and submitted as the
//! next turn, shows as a count of 2 where `contains` would pass.
//!
//! The model is a local stub server: POST 1 answers with one `tool_use` block
//! for `ask_user`, POST 2 onwards with plain text. Nothing reaches a provider.
//! `HOME`, the XDG dirs and the cwd are temp dirs, so no user config is read.
//!
//! The stub server and SSE builders are a copy of tests/repl_file_confirm_pty.rs's
//! (every stub-model test in tests/ carries its own; ~150 lines of fixture
//! with no logic any test asserts on). The pty harness is shared:
//! tests/common/pty.rs.
#![cfg(unix)]

#[path = "common/pty.rs"]
mod pty;

use pty::{Pty, STEP_BOUND};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;

/// The question the stub's `ask_user` call carries.
const QUESTION: &str = "Which colour?";
/// The question as `show_question` draws it (the `❓` line).
const DRAWN: &str = "❓ Which colour?";
/// The answer typed at the question. Chosen so it appears nowhere in POST 1
/// (asserted), so its count in POST 2 is the tool result's alone.
const ANSWER: &str = "cerulean-42";
/// What `AskUserTool` returns to the model for an empty answer (just Enter).
const EMPTY_RESULT: &str = "(user provided empty response)";
/// The user's prompt that starts the turn.
const PROMPT: &str = "ask me something";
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

/// One `tool_use` block asking `ask_user` the `QUESTION`.
fn ask_user_tool_use() -> String {
    let input = serde_json::json!({ "question": QUESTION }).to_string();
    let partial = serde_json::to_string(&input).unwrap();
    let mut ev = vec![
        message_start(),
        (
            "content_block_start",
            r#"{"type":"content_block_start","index":0,"content_block":{"type":"tool_use","id":"toolu_stub_1","name":"ask_user","input":{}}}"#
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

/// An interactive REPL (no `-p`, no `--yes`) against the stub, tools on.
fn repl() -> Session {
    let (port, requests) = start_stub(vec![ask_user_tool_use(), final_text()]);
    let tmp = tempfile::tempdir().expect("tempdir");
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
    Session {
        t: Pty::spawn(cmd),
        _tmp: tmp,
        requests,
    }
}

/// Type the prompt and wait for the question. Counting the `❓` line, never
/// the `🐙 › ` prompt: rustyline redraws its prompt, so a prompt count
/// over-counts and proves nothing.
fn ask_and_reach_question(s: &mut Session) {
    s.t.wait_for("🐙 › ", STEP_BOUND);
    s.t.send(format!("{PROMPT}\r").as_bytes());
    s.t.wait_for(DRAWN, STEP_BOUND);
}

/// After the turn: the stub's final text is drawn, then `/quit` must end the
/// session cleanly. An answer left in rustyline's buffer would be submitted
/// as a third turn (a third POST, which `assert_posts` catches) or sit in
/// front of `/quit`, and `wait_exit` would time out.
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

/// One turn, one tool call: exactly two POSTs (the call, then its result),
/// and POST 2 carries `result` exactly once while POST 1 has none of it.
/// Returns POST 2's body for further checks.
fn assert_posts(s: &Session, result: &str) -> String {
    let reqs = s.requests();
    assert_eq!(
        reqs.len(),
        2,
        "expected 2 POSTs (tool call, then the result): a third is an answer \
         that was also submitted as a turn; screen:\n{}",
        s.t.screen()
    );
    assert_eq!(
        reqs[0].matches(result).count(),
        0,
        "POST 1 already holds {result:?}, so its count in POST 2 proves nothing"
    );
    assert_eq!(
        reqs[1].matches(result).count(),
        1,
        "POST 2's tool result should carry {result:?} exactly once; body:\n{}",
        reqs[1]
    );
    // The answer is a tool result, not a new user message: POST 2 holds the
    // user's prompt once (the original turn), as POST 1 did.
    assert_eq!(reqs[1].matches(PROMPT).count(), 1, "body:\n{}", reqs[1]);
    reqs[1].clone()
}

/// The text between the question's `→` and the end of the echoed answer line,
/// as drawn. Anything other than the answer itself (a spinner frame, a `▶`
/// line, a redrawn prompt) is something drawn inside the question.
fn drawn_after_question(s: &Session) -> String {
    let screen = s.t.screen();
    let at = screen
        .find(DRAWN)
        .unwrap_or_else(|| panic!("question not drawn; screen:\n{screen}"));
    let rest = &screen[at + DRAWN.len()..];
    let arrow = rest
        .find('→')
        .unwrap_or_else(|| panic!("no → after the question; screen:\n{screen}"));
    let rest = &rest[arrow + '→'.len_utf8()..];
    let end = rest.find('\n').unwrap_or(rest.len());
    rest[..end].trim().to_string()
}

/// Row 8, an answer: the question is drawn once, the typed answer reaches the
/// model once as the tool result, and is not also submitted as the next turn.
#[test]
fn answer_is_asked_once_and_returned_once() {
    let mut s = repl();
    ask_and_reach_question(&mut s);
    s.t.send(format!("{ANSWER}\r").as_bytes());
    finish(&mut s);

    let screen = s.t.screen();
    // The whole session, for the #1336 record (`--nocapture` shows it).
    eprintln!("screen:\n{screen}");
    assert_eq!(
        s.t.count(DRAWN),
        1,
        "the question must be drawn exactly once for one answer; screen:\n{screen}"
    );
    assert_eq!(
        drawn_after_question(&s),
        ANSWER,
        "only the echoed answer may follow the question's →; screen:\n{screen}"
    );
    assert_posts(&s, ANSWER);
}

/// Row 8, an empty answer (just Enter): the model is told
/// "(user provided empty response)", once, and the turn ends normally.
#[test]
fn empty_answer_returns_the_empty_marker_once() {
    let mut s = repl();
    ask_and_reach_question(&mut s);
    s.t.send(b"\r");
    finish(&mut s);

    let screen = s.t.screen();
    eprintln!("screen:\n{screen}");
    assert_eq!(s.t.count(DRAWN), 1, "screen:\n{screen}");
    assert_eq!(
        drawn_after_question(&s),
        "",
        "nothing but the (empty) answer may follow the question's →; screen:\n{screen}"
    );
    let post2 = assert_posts(&s, EMPTY_RESULT);
    assert_eq!(
        post2.matches("(user provided no response)").count(),
        0,
        "an Enter is an empty answer, not end-of-input; body:\n{post2}"
    );
}
