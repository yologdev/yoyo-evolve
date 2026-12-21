//! #1336, census rows 4 and 5: the bash confirm prompt and the "always" →
//! offer-to-save-pattern question that follows it (src/tools.rs,
//! `build_bash_tool` and `offer_persist_pattern`). The owner's symptom (#1276
//! era) was "two prompts for one answer"; these tests run the built binary
//! interactively on a real pty and count each question, so a duplicate shows
//! as a count of 2 where `contains` would pass.
//!
//! The model is a local stub server: POST 1 answers with one `tool_use` block
//! for `bash`, POST 2 onwards with plain text. Nothing reaches a provider.
//! `HOME`, the XDG dirs and the cwd are temp dirs, so no user config or allow
//! list is read; the command is not on any allow list, so it reaches the
//! confirm question (the tests wait for that question, so an auto-approve
//! would fail them, not pass them).
#![cfg(unix)]

#[path = "common/pty.rs"]
mod pty;

use pty::{Pty, STEP_BOUND};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;

/// The command the stub asks to run. Its output (`PROBE-RAN`) is not a
/// substring of the command, so seeing the output in POST 2's tool result is
/// evidence the command ran, not an echo of the question.
const COMMAND: &str = "echo probe-ran | tr a-z A-Z";
const OUTPUT: &str = "PROBE-RAN";
/// The confirm question's stem, as drawn by `build_bash_tool`.
const CONFIRM: &str = "⚠ Allow: ";
/// The end of the confirm question as drawn (choices with colour stripped).
/// The plain command is not on any allow list and has no nested `--yes`, so
/// the `always` choice is offered.
const CHOICES: &str = "(y/n/always)";
/// The save question's stem, as drawn by `offer_persist_pattern`.
const SAVE: &str = "to .yoyo.toml allow list?";
/// The pattern `simplify_command_pattern` builds from `COMMAND`.
const SAVE_PATTERN: &str = "Save 'echo probe-ran*'";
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

/// One `tool_use` block asking `bash` to run `COMMAND`.
fn bash_tool_use() -> String {
    let input = serde_json::json!({ "command": COMMAND }).to_string();
    let partial = serde_json::to_string(&input).unwrap();
    let mut ev = vec![
        message_start(),
        (
            "content_block_start",
            r#"{"type":"content_block_start","index":0,"content_block":{"type":"tool_use","id":"toolu_stub_1","name":"bash","input":{}}}"#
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
    tmp: tempfile::TempDir,
    requests: Arc<Mutex<Vec<String>>>,
}

impl Session {
    fn proj(&self) -> std::path::PathBuf {
        self.tmp.path().join("proj")
    }
    fn requests(&self) -> Vec<String> {
        self.requests.lock().unwrap().clone()
    }
}

/// An interactive REPL (no `-p`, no `--yes`) against the stub, tools on.
fn repl() -> Session {
    let (port, requests) = start_stub(vec![bash_tool_use(), final_text()]);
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
        tmp,
        requests,
    }
}

/// Type a prompt and wait for the confirm question. Counting the question
/// stem, never the `🐙 › ` prompt: rustyline redraws its prompt (on resize,
/// on refresh), so a prompt count over-counts and proves nothing.
fn ask_and_reach_confirm(s: &mut Session) {
    s.t.wait_for("🐙 › ", STEP_BOUND);
    s.t.send(b"run the probe\r");
    s.t.wait_for(CONFIRM, STEP_BOUND);
    // Type only once the whole question, choices included, is drawn: keys
    // sent the instant the stem appears are echoed by the pty mid-draw (seen
    // once in 60 runs as `(a` + newline + `y/n/always)`), a test artifact no
    // reader of the question could produce.
    s.t.wait_for(CHOICES, STEP_BOUND);
}

/// After the turn: the stub's final text is drawn, then `/quit` must end the
/// session. If the answer to a question were left in the line editor (or a
/// second question consumed `/quit`), the typed line would not be exactly
/// `/quit`: it would go to the model as a third POST instead of quitting, and
/// `wait_exit` would time out.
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

/// The command ran exactly once: two POSTs, and the second carries one tool
/// result with the command's output.
fn assert_ran_once(s: &Session) {
    let reqs = s.requests();
    assert_eq!(
        reqs.len(),
        2,
        "expected 2 POSTs (tool call, then the result); screen:\n{}",
        s.t.screen()
    );
    assert!(
        !reqs[0].contains(OUTPUT),
        "POST 1 already holds the output?"
    );
    assert_eq!(
        reqs[1].matches(OUTPUT).count(),
        1,
        "POST 2 should carry the command's output once; body:\n{}",
        reqs[1]
    );
}

/// The text between the end of the confirm question (its `(y/n/always)`
/// choices) and the end of the echoed answer line, as drawn. Anything other
/// than the typed answer (a spinner frame, a `▶ bash` line, a redrawn
/// prompt) is something drawn inside the question: the shape of the
/// `ask_user` race (tests/repl_ask_user_pty.rs, `drawn_after_question`).
/// No timing of its own: it reads the screen after `finish`, whose waits are
/// each bounded by `STEP_BOUND` (20 s, tests/common/pty.rs).
fn drawn_after_confirm(s: &Session) -> String {
    let screen = s.t.screen();
    let at = screen
        .find(CONFIRM)
        .unwrap_or_else(|| panic!("confirm question not drawn; screen:\n{screen}"));
    let rest = &screen[at + CONFIRM.len()..];
    let choices = rest
        .find(CHOICES)
        .unwrap_or_else(|| panic!("no {CHOICES} after the question; screen:\n{screen}"));
    let rest = &rest[choices + CHOICES.len()..];
    let end = rest.find('\n').unwrap_or(rest.len());
    rest[..end].trim().to_string()
}

#[test]
fn yes_answer_asks_once_and_runs_once() {
    let mut s = repl();
    ask_and_reach_confirm(&mut s);
    s.t.send(b"y\r");
    finish(&mut s);

    let screen = s.t.screen();
    // The whole session, for the #1336 record (`--nocapture` shows it).
    eprintln!("screen:\n{screen}");
    assert_eq!(
        s.t.count(CONFIRM),
        1,
        "the confirm question must be drawn exactly once for one answer; screen:\n{screen}"
    );
    assert_eq!(
        drawn_after_confirm(&s),
        "y",
        "only the echoed answer may follow the confirm question; screen:\n{screen}"
    );
    assert_eq!(
        s.t.count(SAVE),
        0,
        "a plain `y` must not offer to save a pattern; screen:\n{screen}"
    );
    assert_ran_once(&s);
}

#[test]
fn always_answer_asks_the_save_question_once() {
    let mut s = repl();
    ask_and_reach_confirm(&mut s);
    s.t.send(b"a\r");
    s.t.wait_for(SAVE, STEP_BOUND);
    s.t.send(b"n\r");
    finish(&mut s);

    let screen = s.t.screen();
    // The whole session, for the #1336 record (`--nocapture` shows it).
    eprintln!("screen:\n{screen}");
    assert_eq!(
        s.t.count(CONFIRM),
        1,
        "the confirm question must be drawn exactly once; screen:\n{screen}"
    );
    assert_eq!(
        drawn_after_confirm(&s),
        "a",
        "only the echoed answer may follow the confirm question; screen:\n{screen}"
    );
    assert_eq!(
        s.t.count(SAVE),
        1,
        "the save question must be drawn exactly once for one `always`; screen:\n{screen}"
    );
    assert_eq!(
        s.t.count(SAVE_PATTERN),
        1,
        "the save question should offer the command's own pattern; screen:\n{screen}"
    );
    assert_eq!(
        s.t.count("All subsequent operations will be auto-approved this session."),
        1,
        "screen:\n{screen}"
    );
    assert!(
        !s.proj().join(".yoyo.toml").exists(),
        "answering `n` must not write .yoyo.toml; screen:\n{screen}"
    );
    assert_ran_once(&s);
}

/// Row 5's other branch: `always`, then `y` to the save question. The
/// pattern lands in the cwd's `.yoyo.toml` (`config::append_allow_pattern`
/// writes `./.yoyo.toml`), the "Saved" line is drawn once, and the `y` is
/// consumed by the save question, not left for the next prompt.
#[test]
fn always_then_save_writes_the_pattern_once() {
    let mut s = repl();
    ask_and_reach_confirm(&mut s);
    s.t.send(b"a\r");
    s.t.wait_for(SAVE, STEP_BOUND);
    s.t.send(b"y\r");
    finish(&mut s);

    let screen = s.t.screen();
    eprintln!("screen:\n{screen}");
    assert_eq!(s.t.count(CONFIRM), 1, "screen:\n{screen}");
    assert_eq!(s.t.count(SAVE), 1, "screen:\n{screen}");
    assert_eq!(
        drawn_after_confirm(&s),
        "a",
        "only the echoed answer may follow the confirm question; screen:\n{screen}"
    );
    assert_eq!(
        s.t.count("✓ Saved to .yoyo.toml"),
        1,
        "the save should be reported once; screen:\n{screen}"
    );
    let toml = std::fs::read_to_string(s.proj().join(".yoyo.toml")).unwrap_or_else(|e| {
        panic!("answering `y` should write .yoyo.toml ({e}); screen:\n{screen}")
    });
    assert_eq!(
        toml.matches("\"echo probe-ran*\"").count(),
        1,
        "the pattern should be saved once; .yoyo.toml:\n{toml}"
    );
    assert_ran_once(&s);
}
