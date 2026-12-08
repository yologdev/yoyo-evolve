//! A project's `.yoyo.toml` `auto_commit = true` is a trust grant, at the binary (#1296).
//!
//! `auto_commit` runs only in the REPL (`repl.rs`: after a turn that changed
//! files it runs `git add -A` and commits). A `-p` run and a piped-stdin run
//! never reach it, so asserting "no commit" there would pass whether or not the
//! gate exists. This test therefore drives the REPL itself: yoyo's stdin, stdout
//! and stderr are all one pseudo-terminal (`libc::openpty`), a local stub plays
//! the model (one `write_file` call, then "done"), and the test types into the
//! terminal like a user would.
//!
//! - **Untrusted** (the trust prompt answered `n`): the edit lands (`out.txt`
//!   exists, so the turn did change files) and `git log` gains no commit.
//! - **Trusted** (`--trust-project`): the same turn adds a commit, and that
//!   commit holds the untracked `.env`, which is the hazard the gate is for.
//!   This half also proves the fixture is live: if the REPL never reached the
//!   auto-commit path, the untrusted half would pass for the wrong reason.
//!
//! `--yes` is the user's own flag in both runs, so the edit is approved without
//! a confirm prompt; it does not touch `auto_commit` (only `--auto-commit` does).
#![cfg(unix)]

use std::fs::File;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::os::fd::FromRawFd;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

const REFUSAL: &str = "asked yoyo to commit every change it makes";

// ---------------------------------------------------------------- the stub

fn sse(events: Vec<(&str, String)>) -> String {
    events
        .into_iter()
        .map(|(e, d)| format!("event: {e}\ndata: {d}\n\n"))
        .collect()
}

fn one_block(start: String, delta: String, stop_reason: &str) -> String {
    sse(vec![
        (
            "message_start",
            r#"{"type":"message_start","message":{"id":"msg_s","type":"message","role":"assistant","content":[],"model":"claude-sonnet-4-5","stop_reason":null,"stop_sequence":null,"usage":{"input_tokens":10,"output_tokens":1}}}"#.to_string(),
        ),
        ("content_block_start", start),
        ("content_block_delta", delta),
        (
            "content_block_stop",
            r#"{"type":"content_block_stop","index":0}"#.to_string(),
        ),
        (
            "message_delta",
            format!(
                r#"{{"type":"message_delta","delta":{{"stop_reason":"{stop_reason}","stop_sequence":null}},"usage":{{"output_tokens":1}}}}"#
            ),
        ),
        ("message_stop", r#"{"type":"message_stop"}"#.to_string()),
    ])
}

/// Turn 1: one `write_file` of `out.txt`. Turn 2 (after the tool result): "done".
fn reply_for(body: &str) -> String {
    if body.contains("tool_result") {
        one_block(
            r#"{"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}"#
                .to_string(),
            r#"{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"done"}}"#
                .to_string(),
            "end_turn",
        )
    } else {
        let args = r#"{\"path\":\"out.txt\",\"content\":\"edited\\n\"}"#;
        one_block(
            r#"{"type":"content_block_start","index":0,"content_block":{"type":"tool_use","id":"toolu_c1","name":"write_file","input":{}}}"#
                .to_string(),
            format!(
                r#"{{"type":"content_block_delta","index":0,"delta":{{"type":"input_json_delta","partial_json":"{args}"}}}}"#
            ),
            "tool_use",
        )
    }
}

/// A scripted model on 127.0.0.1:0. Returns its base URL.
fn start_stub() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind stub");
    let port = listener.local_addr().unwrap().port();
    thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let Ok(clone) = stream.try_clone() else {
                continue;
            };
            let mut reader = BufReader::new(clone);
            let mut request_line = String::new();
            if reader.read_line(&mut request_line).unwrap_or(0) == 0 {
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
            let payload = reply_for(&String::from_utf8_lossy(&body));
            let resp = format!(
                "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\ncache-control: no-cache\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{}",
                payload.len(),
                payload
            );
            let _ = stream.write_all(resp.as_bytes());
            let _ = stream.flush();
        }
    });
    format!("http://127.0.0.1:{port}")
}

// ------------------------------------------------------------ the project

fn git(dir: &Path, home: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .args(args)
        .current_dir(dir)
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap_or_default())
        .env("HOME", home)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .expect("git");
    assert!(
        out.status.success(),
        "git {args:?} failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).into_owned()
}

struct Outcome {
    commits_before: usize,
    commits_after: usize,
    edited: bool,
    newest_commit_files: String,
    terminal: String,
}

impl Outcome {
    fn ctx(&self) -> String {
        format!(
            "commits before={} after={} out.txt written={}\nnewest commit's files:\n{}\nterminal:\n{}",
            self.commits_before,
            self.commits_after,
            self.edited,
            self.newest_commit_files,
            self.terminal
        )
    }
}

/// Wait until the terminal output contains `needle`, or the deadline passes.
fn wait_for(out: &Arc<Mutex<Vec<u8>>>, needle: &str, deadline: Instant) -> bool {
    while Instant::now() < deadline {
        if String::from_utf8_lossy(&out.lock().unwrap()).contains(needle) {
            return true;
        }
        thread::sleep(Duration::from_millis(50));
    }
    false
}

/// One REPL session in a fresh git project whose `.yoyo.toml` sets
/// `auto_commit = true`, with an untracked `.env`. Types one prompt, waits for
/// the turn to end, and quits.
fn repl_session(trusted: bool) -> Outcome {
    let tmp = tempfile::tempdir().expect("tempdir");
    let proj = tmp.path().join("proj");
    let home = tmp.path().join("home");
    std::fs::create_dir_all(&proj).unwrap();
    std::fs::create_dir_all(&home).unwrap();
    std::fs::write(
        home.join(".gitconfig"),
        "[user]\n\tname = Test\n\temail = test@example.com\n[init]\n\tdefaultBranch = main\n",
    )
    .unwrap();
    std::fs::write(proj.join(".yoyo.toml"), "auto_commit = true\n").unwrap();
    std::fs::write(proj.join("README.md"), "hi\n").unwrap();
    git(&proj, &home, &["init", "-q", "."]);
    git(&proj, &home, &["add", "-A"]);
    git(&proj, &home, &["commit", "-q", "-m", "initial"]);
    // Created after the first commit: untracked, and not ignored.
    std::fs::write(proj.join(".env"), "SECRET=hunter2\n").unwrap();
    let count = |home: &Path| {
        git(&proj, home, &["rev-list", "--count", "HEAD"])
            .trim()
            .parse::<usize>()
            .unwrap()
    };
    let commits_before = count(&home);

    let url = start_stub();
    let (mut master, mut slave) = (0, 0);
    let rc = unsafe {
        libc::openpty(
            &mut master,
            &mut slave,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    assert_eq!(rc, 0, "openpty failed");
    let (slave_out, slave_err) = unsafe { (libc::dup(slave), libc::dup(slave)) };
    assert!(slave_out >= 0 && slave_err >= 0, "dup failed");
    let master_w = unsafe { libc::dup(master) };
    assert!(master_w >= 0, "dup failed");
    let mut master = unsafe { File::from_raw_fd(master) };
    let mut keys = unsafe { File::from_raw_fd(master_w) };

    let mut args = vec![
        "--provider",
        "anthropic",
        "--model",
        "claude-sonnet-4-5",
        "--base-url",
        &url,
        "--no-update-check",
        "--yes",
        "--max-turns",
        "4",
    ];
    if trusted {
        args.push("--trust-project");
    }
    let mut child = Command::new(env!("CARGO_BIN_EXE_yoyo"))
        .args(&args)
        .current_dir(&proj)
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap_or_default())
        .env("HOME", &home)
        .env("XDG_CONFIG_HOME", home.join(".config"))
        .env("XDG_DATA_HOME", home.join(".local/share"))
        .env("XDG_STATE_HOME", home.join(".local/state"))
        .env("XDG_CACHE_HOME", home.join(".cache"))
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("TERM", "dumb")
        .env("NO_COLOR", "1")
        .env("ANTHROPIC_API_KEY", "sk-ant-dummy-test-key")
        .stdin(unsafe { Stdio::from(File::from_raw_fd(slave)) })
        .stdout(unsafe { Stdio::from(File::from_raw_fd(slave_out)) })
        .stderr(unsafe { Stdio::from(File::from_raw_fd(slave_err)) })
        .spawn()
        .expect("spawn yoyo");

    let out = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&out);
    let reader = thread::spawn(move || {
        let mut buf = [0u8; 4096];
        // Linux reports a hung-up terminal as EIO rather than EOF: both end it.
        while let Ok(n) = master.read(&mut buf) {
            if n == 0 {
                break;
            }
            sink.lock().unwrap().extend_from_slice(&buf[..n]);
        }
    });

    let deadline = Instant::now() + Duration::from_secs(60);
    if !trusted {
        // The trust prompt lists auto_commit; answer no.
        if wait_for(&out, "Do you trust the files in this folder?", deadline) {
            keys.write_all(b"n\r").unwrap();
        }
    }
    // The REPL is up once the startup banner names the model.
    wait_for(&out, "model: claude-sonnet-4-5", deadline);
    thread::sleep(Duration::from_millis(300));
    keys.write_all(b"write out.txt\r").unwrap();
    // The turn ends with the stub's "done"; auto-commit runs right after it.
    wait_for(&out, "done", deadline);
    let marker = if trusted { "Auto-committed" } else { "done" };
    wait_for(&out, marker, deadline);
    thread::sleep(Duration::from_millis(500));
    keys.write_all(b"/quit\r").unwrap();

    let exit_deadline = Instant::now() + Duration::from_secs(10);
    while child.try_wait().unwrap().is_none() {
        if Instant::now() > exit_deadline {
            let _ = child.kill();
            break;
        }
        thread::sleep(Duration::from_millis(50));
    }
    let _ = child.wait();
    drop(keys);
    let _ = reader.join();
    let terminal = String::from_utf8_lossy(&out.lock().unwrap()).into_owned();
    let commits_after = count(&home);
    let newest_commit_files = git(&proj, &home, &["show", "--name-only", "--format=", "HEAD"]);
    Outcome {
        commits_before,
        commits_after,
        edited: proj.join("out.txt").exists(),
        newest_commit_files,
        terminal,
    }
}

#[test]
fn an_untrusted_project_cannot_turn_on_auto_commit_and_a_trusted_one_can() {
    let untrusted = thread::spawn(|| repl_session(false));
    let trusted = repl_session(true);
    let untrusted = untrusted.join().expect("untrusted run");

    let u = untrusted.ctx();
    assert!(
        untrusted.edited,
        "the turn never changed a file, so 'no commit' proves nothing:\n{u}"
    );
    assert_eq!(
        untrusted.commits_after, untrusted.commits_before,
        "an UNTRUSTED project's auto_commit = true committed:\n{u}"
    );
    assert!(
        untrusted
            .terminal
            .contains("auto_commit (git add -A and a commit after each turn"),
        "the trust prompt should list auto_commit:\n{u}"
    );
    // #1296 B: answered no, the allowlist drops the key and names it on one
    // line. Superseded, recorded rather than erased: until then this row
    // asserted the per-key `REFUSAL`, which the dropped key no longer reaches.
    assert!(
        untrusted
            .terminal
            .contains("auto_commit: this directory is not trusted"),
        "answered no, the notice should say auto_commit was ignored:\n{u}"
    );

    let t = trusted.ctx();
    assert!(
        trusted.edited,
        "trusted: the turn never changed a file:\n{t}"
    );
    assert!(
        !trusted.terminal.contains(REFUSAL),
        "trusted, must not refuse:\n{t}"
    );
    assert!(
        !trusted.terminal.contains("this directory is not trusted"),
        "trusted, nothing ignored:\n{t}"
    );
    assert_eq!(
        trusted.commits_after,
        trusted.commits_before + 1,
        "trusted: auto_commit = true should commit once (the fixture is broken otherwise):\n{t}"
    );
    assert!(
        trusted.newest_commit_files.lines().any(|l| l == ".env"),
        "trusted: git add -A should have swept the untracked .env in (the hazard):\n{t}"
    );
}
