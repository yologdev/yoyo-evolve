//! #1336, row 10 of the census: one byte that is not UTF-8, typed or pasted
//! at the REPL prompt, used to end the session with a silent `bye` (rustyline
//! 15 returns `Io(InvalidData)` and src/repl.rs broke out of the loop on every
//! error). Now the line is discarded with one note and the prompt comes back.
//!
//! No model call happens: the key is a dummy, the base URL is a closed local
//! port, and the only things submitted are the bad line (discarded before it
//! reaches the agent) and `/quit`. `HOME`, the XDG dirs and the cwd are temp
//! dirs, so no user config is read.
#![cfg(unix)]

#[path = "common/pty.rs"]
mod pty;

use pty::{Pty, STEP_BOUND};

/// The note printed by `discard_invalid_utf8_input` in src/repl.rs.
const NOTE: &str = "input contained bytes that aren't valid UTF-8; the line was discarded";
/// The REPL prompt's tail (no git branch in a temp cwd).
const PROMPT: &str = "🐙 › ";

fn repl() -> (Pty, tempfile::TempDir) {
    let tmp = tempfile::tempdir().expect("tempdir");
    let home = tmp.path().join("home");
    let proj = tmp.path().join("proj");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&proj).unwrap();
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
            "http://127.0.0.1:1/v1",
            "--no-tools",
            "--no-update-check",
        ]);
    (Pty::spawn(cmd), tmp)
}

/// Quit with `/quit` and require that it, not the bad byte, ended the run.
fn quit(t: &mut Pty) {
    t.send(b"/quit\r");
    let status = t.wait_exit(STEP_BOUND);
    assert!(
        status.success(),
        "yoyo did not exit cleanly after /quit ({}); screen:\n{}",
        pty::describe(status),
        t.screen()
    );
}

#[test]
fn lone_invalid_byte_keeps_the_repl_alive() {
    let (mut t, _tmp) = repl();
    t.wait_for(PROMPT, STEP_BOUND);
    let prompts = t.count(PROMPT);

    t.send(b"\xff\r");
    t.wait_for(NOTE, STEP_BOUND);
    // The prompt is drawn again after the note: the session is still alive.
    t.wait_for_nth(PROMPT, prompts + 1, STEP_BOUND);
    assert_eq!(
        t.count(NOTE),
        1,
        "the note should be drawn exactly once; screen:\n{}",
        t.screen()
    );

    quit(&mut t);
    assert_eq!(t.count(NOTE), 1, "screen:\n{}", t.screen());
}

#[test]
fn pasted_remainder_after_an_invalid_byte_is_not_submitted() {
    let (mut t, _tmp) = repl();
    t.wait_for(PROMPT, STEP_BOUND);
    let prompts = t.count(PROMPT);

    // One write: a bracketed paste whose first line holds a Latin-1 `é`.
    // The second line must not reach the screen, let alone the agent.
    t.send(b"\x1b[200~caf\xe9\rsecond-line-marker\x1b[201~");
    t.wait_for(NOTE, STEP_BOUND);
    t.wait_for_nth(PROMPT, prompts + 1, STEP_BOUND);

    quit(&mut t);
    let screen = t.screen();
    assert_eq!(t.count(NOTE), 1, "screen:\n{screen}");
    assert_eq!(
        screen.matches("second-line-marker").count(),
        0,
        "the rest of the paste was replayed after the bad byte; screen:\n{screen}"
    );
}

/// The paste above fits in one read of rustyline's 1024-byte per-call buffer,
/// so its remainder is dropped with the reader whether or not yoyo flushes
/// (measured: that test still passes with the `tcflush` removed). This one is
/// longer than the buffer, so the rest is still in the kernel's tty queue when
/// the error comes back; only the flush keeps it from being read as typed keys
/// at the next prompt.
#[test]
fn long_paste_remainder_past_the_line_editor_buffer_is_flushed() {
    let (mut t, _tmp) = repl();
    t.wait_for(PROMPT, STEP_BOUND);
    let prompts = t.count(PROMPT);

    let mut paste = b"\x1b[200~caf\xe9".to_vec();
    paste.extend(std::iter::repeat_n(b'x', 3000));
    paste.extend_from_slice(b"\rsecond-line-marker\x1b[201~");
    t.send(&paste);
    t.wait_for(NOTE, STEP_BOUND);
    t.wait_for_nth(PROMPT, prompts + 1, STEP_BOUND);

    quit(&mut t);
    let screen = t.screen();
    assert_eq!(t.count(NOTE), 1, "screen:\n{screen}");
    assert_eq!(
        screen.matches("second-line-marker").count(),
        0,
        "the rest of a long paste was replayed after the bad byte; screen:\n{screen}"
    );
    assert!(
        !screen.contains("xxxxxxxx"),
        "the paste's filler reached the prompt; screen:\n{screen}"
    );
}
