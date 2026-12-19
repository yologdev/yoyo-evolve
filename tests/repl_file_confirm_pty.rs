//! #1336, census rows 6 and 7: the file write/edit confirm question
//! (`confirm_file_operation` in src/tool_wrappers.rs) and the "always" →
//! offer-to-save-path-pattern question that follows it
//! (`offer_persist_file_pattern`). They are the file-side twins of rows 4/5
//! (tests/repl_bash_confirm_pty.rs), and the same symptom class applies: one
//! answer must be asked for once and consumed once. The tests run the built
//! binary interactively on a real pty and count each question, so a duplicate
//! shows as a count of 2 where `contains` would pass.
//!
//! The model is a local stub server: POST 1 answers with one `tool_use` block
//! for `write_file`, POST 2 onwards with plain text. Nothing reaches a
//! provider. `HOME`, the XDG dirs and the cwd are temp dirs, so no user config
//! or allow list is read; the path is not on any allow list, so it reaches the
//! confirm question (the tests wait for that question, so an auto-approve
//! would fail them, not pass them).
//!
//! The stub server and SSE builders are a copy of the bash test's, not a shared
//! helper: that file is outside this slice's scope, and the copy is ~150 lines
//! of fixture with no logic either test asserts on.
#![cfg(unix)]

#[path = "common/pty.rs"]
mod pty;

use pty::{Pty, STEP_BOUND};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;

/// The file the stub asks to write, relative to the project dir. A root-level
/// `.txt`, so `file_path_to_allow_pattern` offers `*.txt`.
const PATH: &str = "probe-written.txt";
/// What the stub asks to write. Checked byte for byte on disk after `y`/`a`.
const CONTENT: &str = "written-by-the-stub\n";
/// The confirm question's stem, as drawn by `confirm_file_operation` with the
/// description `describe_file_operation` builds for this `write_file`.
const CONFIRM: &str = "⚠ Allow write: probe-written.txt (1 line) ?";
/// The save question's stem, as drawn by `offer_persist_file_pattern`.
const SAVE: &str = "to .yoyo.toml allow list?";
/// The pattern `file_path_to_allow_pattern` builds from `PATH`.
const SAVE_PATTERN: &str = "Save '*.txt'";
/// What the refusal of a declined write starts with (`REFUSAL_STEM_PATH_DENIED`
/// plus the tool name), as the model reads it in POST 2.
const DENIED: &str = "User denied write_file on 'probe-written.txt'";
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

/// One `tool_use` block asking `write_file` to write `CONTENT` to `PATH`.
fn write_file_tool_use() -> String {
    let input = serde_json::json!({ "path": PATH, "content": CONTENT }).to_string();
    let partial = serde_json::to_string(&input).unwrap();
    let mut ev = vec![
        message_start(),
        (
            "content_block_start",
            r#"{"type":"content_block_start","index":0,"content_block":{"type":"tool_use","id":"toolu_stub_1","name":"write_file","input":{}}}"#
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
    let (port, requests) = start_stub(vec![write_file_tool_use(), final_text()]);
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
    s.t.send(b"write the probe file\r");
    s.t.wait_for(CONFIRM, STEP_BOUND);
}

/// After the turn: the stub's final text is drawn, then `/quit` must end the
/// session cleanly. If an answer had been left in the input buffer, it would
/// be submitted as a third turn (a third POST, which `assert_two_posts`
/// catches) or sit in front of `/quit` so it is not read as a command, and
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

/// One turn, one tool call: two POSTs (the tool call, then its result), and
/// the result in POST 2 is the refusal exactly when `denied`.
fn assert_two_posts(s: &Session, denied: bool) {
    let reqs = s.requests();
    assert_eq!(
        reqs.len(),
        2,
        "expected 2 POSTs (tool call, then the result) — a third is an answer \
         that leaked into the next prompt; screen:\n{}",
        s.t.screen()
    );
    assert!(!reqs[0].contains(DENIED), "POST 1 already holds a refusal?");
    assert_eq!(
        reqs[1].matches(DENIED).count(),
        usize::from(denied),
        "POST 2's tool result should {}be the refusal; body:\n{}",
        if denied { "" } else { "not " },
        reqs[1]
    );
}

fn written(s: &Session) -> Option<String> {
    std::fs::read_to_string(s.proj().join(PATH)).ok()
}

/// Row 6, decline: `n` refuses the write. The question is asked once, the
/// file does not exist, the model is told "User denied", and the `n` is not
/// left behind for the next prompt.
#[test]
fn no_answer_asks_once_and_writes_nothing() {
    let mut s = repl();
    ask_and_reach_confirm(&mut s);
    s.t.send(b"n\r");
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
        s.t.count(SAVE),
        0,
        "a `n` must not offer to save a pattern; screen:\n{screen}"
    );
    assert_eq!(
        written(&s),
        None,
        "answering `n` must not create the file; screen:\n{screen}"
    );
    assert!(
        !s.proj().join(".yoyo.toml").exists(),
        "answering `n` must not write .yoyo.toml; screen:\n{screen}"
    );
    assert_two_posts(&s, true);
}

/// Row 6, approve: `y` writes the file once and does not offer to save.
#[test]
fn yes_answer_asks_once_and_writes_once() {
    let mut s = repl();
    ask_and_reach_confirm(&mut s);
    s.t.send(b"y\r");
    finish(&mut s);

    let screen = s.t.screen();
    eprintln!("screen:\n{screen}");
    assert_eq!(s.t.count(CONFIRM), 1, "screen:\n{screen}");
    assert_eq!(
        s.t.count(SAVE),
        0,
        "a plain `y` must not offer to save a pattern; screen:\n{screen}"
    );
    assert_eq!(
        written(&s).as_deref(),
        Some(CONTENT),
        "answering `y` should write the stub's content; screen:\n{screen}"
    );
    assert_two_posts(&s, false);
}

/// Row 7: `a` (always), then `y` to "Save '*.txt' to .yoyo.toml allow
/// list?". Both questions drawn once, the file written, the pattern saved
/// once to the project's .yoyo.toml (cwd is the temp project, `HOME` a temp
/// dir, so no real config is touched), and the `y` consumed by the save
/// question rather than left for the next prompt.
#[test]
fn always_then_save_writes_the_path_pattern_once() {
    let mut s = repl();
    ask_and_reach_confirm(&mut s);
    s.t.send(b"a\r");
    s.t.wait_for(SAVE, STEP_BOUND);
    s.t.send(b"y\r");
    finish(&mut s);

    let screen = s.t.screen();
    eprintln!("screen:\n{screen}");
    assert_eq!(
        s.t.count(CONFIRM),
        1,
        "the confirm question must be drawn exactly once; screen:\n{screen}"
    );
    assert_eq!(
        s.t.count(SAVE),
        1,
        "the save question must be drawn exactly once for one `always`; screen:\n{screen}"
    );
    assert_eq!(
        s.t.count(SAVE_PATTERN),
        1,
        "the save question should offer the path's own pattern; screen:\n{screen}"
    );
    assert_eq!(
        s.t.count("All subsequent operations will be auto-approved this session."),
        1,
        "screen:\n{screen}"
    );
    assert_eq!(
        s.t.count("✓ Saved to .yoyo.toml"),
        1,
        "the save should be reported once; screen:\n{screen}"
    );
    assert_eq!(
        written(&s).as_deref(),
        Some(CONTENT),
        "answering `a` should write the stub's content; screen:\n{screen}"
    );
    let toml = std::fs::read_to_string(s.proj().join(".yoyo.toml")).unwrap_or_else(|e| {
        panic!("answering `y` should write .yoyo.toml ({e}); screen:\n{screen}")
    });
    assert_eq!(
        toml.matches("\"*.txt\"").count(),
        1,
        "the pattern should be saved once; .yoyo.toml:\n{toml}"
    );
    assert!(
        !s.tmp.path().join("home/.yoyo.toml").exists()
            && !s.tmp.path().join("home/.config/yoyo").exists(),
        "the save must go to the project, never the user's config"
    );
    assert_two_posts(&s, false);
}
