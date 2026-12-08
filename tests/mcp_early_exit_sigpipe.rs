//! #1302: a write into a dead pipe must not kill yoyo silently.
//!
//! yoyo used to reset SIGPIPE to `SIG_DFL` in `main`, so `yoyo … | head`
//! died quietly like `cat`. But that disposition is process-wide: when
//! yoagent wrote JSON-RPC to an MCP stdio server that had already closed its
//! stdin, the same signal killed the whole session (status 141, no message,
//! stderr ending at `mcp: connecting to …`). That was also the
//! `tests/hostile_project_trust.rs` flake (#1301).
//!
//! Pinned here, against the real binary:
//! 1. a server that answers `initialize` and then closes its stdin makes
//!    yoyo's next write (the `initialized` notification) hit a pipe with no
//!    reader, **deterministically**: yoyo must print its `✗ mcp:` line and go
//!    on to the request (a closed local port), exiting normally;
//! 2. servers that exit at once (`true`), the race shape of the issue;
//! 3. a closed stdout still ends yoyo the way it always did and the way `cat`
//!    does (terminated by SIGPIPE, which a shell reports as 141), with no
//!    panic text, both for `println!` output (`--help`) and for a `-p`
//!    answer, and a `-p` run whose reader has gone does not go on to spend
//!    another turn.
//!
//! Every fixture lives under a tempdir with its own HOME/XDG, and provider
//! keys are scrubbed except a dummy one. No vendor host is reached.
#![cfg(unix)]

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::os::unix::process::ExitStatusExt;
use std::path::Path;
use std::process::{Command, Output, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

const SIGPIPE: i32 = 13;

/// A server that reads the `initialize` request, closes its stdin, answers
/// with the request's own id, then stays alive. `read` in sh consumes exactly
/// one line, so nothing yoyo writes later has a reader.
const CLOSE_AFTER_HANDSHAKE: &str = r#"read -r line
id=$(printf '%s' "$line" | sed -n 's/.*"id":\([0-9]*\).*/\1/p')
exec 0<&-
printf '{"jsonrpc":"2.0","id":%s,"result":{"protocolVersion":"2024-11-05","capabilities":{},"serverInfo":{"name":"closer","version":"1"}}}\n' "$id"
sleep 3
"#;

fn base_command(home: &Path) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_yoyo"));
    cmd.env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap_or_default())
        .env("HOME", home)
        .env("XDG_CONFIG_HOME", home.join(".config"))
        .env("XDG_DATA_HOME", home.join(".local/share"))
        .env("XDG_STATE_HOME", home.join(".local/state"))
        .env("XDG_CACHE_HOME", home.join(".cache"))
        .env("ANTHROPIC_API_KEY", "sk-ant-dummy-test-key")
        .env("NO_COLOR", "1")
        .stdin(Stdio::null());
    cmd
}

/// Wait for `child` with a deadline, so a hang fails instead of stalling CI.
fn wait_bounded(mut child: std::process::Child, what: &str) -> Output {
    let deadline = Instant::now() + Duration::from_secs(60);
    while child.try_wait().unwrap().is_none() {
        if Instant::now() > deadline {
            let _ = child.kill();
            panic!("{what}: yoyo did not exit within 60s");
        }
        thread::sleep(Duration::from_millis(25));
    }
    child.wait_with_output().unwrap()
}

/// `yoyo --mcp <server> -p hi` against a closed local port.
fn run_with_mcp(server: &str, home: &Path, proj: &Path) -> Output {
    let child = base_command(home)
        .args([
            "--provider",
            "anthropic",
            "--model",
            "claude-sonnet-4-5",
            "--base-url",
            "http://127.0.0.1:1",
            "--max-turns",
            "1",
            "--mcp",
            server,
            "-p",
            "hi",
        ])
        .current_dir(proj)
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn yoyo");
    wait_bounded(child, server)
}

fn dirs() -> (tempfile::TempDir, std::path::PathBuf, std::path::PathBuf) {
    let tmp = tempfile::tempdir().expect("tempdir");
    let home = tmp.path().join("home");
    let proj = tmp.path().join("proj");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&proj).unwrap();
    (tmp, home, proj)
}

fn ctx(out: &Output) -> String {
    format!(
        "status={:?} signal={:?}\nstderr:\n{}",
        out.status.code(),
        out.status.signal(),
        String::from_utf8_lossy(&out.stderr)
    )
}

/// The session went on past the MCP failure: it reached the closed port.
fn assert_survived_to_request(out: &Output) {
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        out.status.code().is_some(),
        "yoyo was killed by a signal instead of exiting (#1302)\n{}",
        ctx(out)
    );
    assert!(
        stderr.contains("127.0.0.1:1"),
        "the session never reached its request\n{}",
        ctx(out)
    );
    assert!(!stderr.contains("panicked"), "{}", ctx(out));
}

#[test]
fn a_server_that_closes_stdin_after_the_handshake_fails_to_connect_and_yoyo_goes_on() {
    let (tmp, home, proj) = dirs();
    let script = tmp.path().join("closer.sh");
    std::fs::write(&script, CLOSE_AFTER_HANDSHAKE).unwrap();
    // `--mcp` splits on whitespace, so the tempdir path must not contain any.
    assert!(!script.display().to_string().contains(char::is_whitespace));
    let out = run_with_mcp(&format!("sh {}", script.display()), &home, &proj);
    assert_survived_to_request(&out);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("✗ mcp:") && stderr.contains("closer.sh"),
        "no `✗ mcp:` failure line naming the server\n{}",
        ctx(&out)
    );
}

#[test]
fn servers_that_exit_at_once_never_kill_yoyo() {
    let (_tmp, home, proj) = dirs();
    for i in 0..2 {
        let out = run_with_mcp("true", &home, &proj);
        assert_survived_to_request(&out);
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(stderr.contains("✗ mcp:"), "run {i}\n{}", ctx(&out));
    }
}

/// A pipe whose read end is already closed: yoyo's first stdout write has no
/// reader, with no timing involved.
fn closed_stdout() -> std::io::PipeWriter {
    let (reader, writer) = std::io::pipe().expect("pipe");
    drop(reader);
    writer
}

fn assert_quiet_sigpipe_death(out: &Output) {
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(
        out.status.signal(),
        Some(SIGPIPE),
        "a closed stdout ends yoyo by SIGPIPE, as it always did and as `cat` does \
         (a shell shows 141)\n{}",
        ctx(out)
    );
    assert!(!stderr.contains("panicked"), "{}", ctx(out));
    assert!(
        !stderr.contains("failed printing to stdout"),
        "{}",
        ctx(out)
    );
    assert!(!stderr.contains("Broken pipe"), "{}", ctx(out));
}

#[test]
fn help_into_a_closed_pipe_dies_quietly_by_sigpipe() {
    let (_tmp, home, proj) = dirs();
    let child = base_command(&home)
        .arg("--help")
        .current_dir(&proj)
        .stdout(closed_stdout())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn yoyo");
    let out = wait_bounded(child, "--help");
    assert_quiet_sigpipe_death(&out);
}

fn sse(events: &[(&str, String)]) -> String {
    events
        .iter()
        .map(|(e, d)| format!("event: {e}\ndata: {d}\n\n"))
        .collect()
}

/// One assistant message: some text, then a bash call, so a yoyo that kept
/// going after its reader left would run the tool and POST a second turn.
fn text_then_bash_call() -> String {
    let args = r#"{\"command\":\"echo hi\"}"#;
    sse(&[
        ("message_start", r#"{"type":"message_start","message":{"id":"msg_s","type":"message","role":"assistant","content":[],"model":"claude-sonnet-4-5","stop_reason":null,"stop_sequence":null,"usage":{"input_tokens":10,"output_tokens":1}}}"#.to_string()),
        ("content_block_start", r#"{"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}"#.to_string()),
        ("content_block_delta", r#"{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"hello reader"}}"#.to_string()),
        ("content_block_stop", r#"{"type":"content_block_stop","index":0}"#.to_string()),
        ("content_block_start", r#"{"type":"content_block_start","index":1,"content_block":{"type":"tool_use","id":"toolu_1","name":"bash","input":{}}}"#.to_string()),
        ("content_block_delta", format!(r#"{{"type":"content_block_delta","index":1,"delta":{{"type":"input_json_delta","partial_json":"{args}"}}}}"#)),
        ("content_block_stop", r#"{"type":"content_block_stop","index":1}"#.to_string()),
        ("message_delta", r#"{"type":"message_delta","delta":{"stop_reason":"tool_use","stop_sequence":null},"usage":{"output_tokens":1}}"#.to_string()),
        ("message_stop", r#"{"type":"message_stop"}"#.to_string()),
    ])
}

/// A stub on 127.0.0.1:0 that answers every POST with the same reply and
/// counts the POSTs.
fn start_stub() -> (u16, Arc<Mutex<usize>>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind stub");
    let port = listener.local_addr().unwrap().port();
    let posts = Arc::new(Mutex::new(0usize));
    let count = Arc::clone(&posts);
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
            if request_line.starts_with("POST") {
                *count.lock().unwrap() += 1;
            }
            let payload = text_then_bash_call();
            let resp = format!(
                "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\ncache-control: no-cache\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{}",
                payload.len(),
                payload
            );
            let _ = stream.write_all(resp.as_bytes());
            let _ = stream.flush();
        }
    });
    (port, posts)
}

#[test]
fn a_prompt_answer_into_a_closed_pipe_dies_quietly_and_spends_no_second_turn() {
    let (_tmp, home, proj) = dirs();
    let (port, posts) = start_stub();
    let base_url = format!("http://127.0.0.1:{port}/v1");
    let child = base_command(&home)
        .args([
            "--provider",
            "anthropic",
            "--model",
            "claude-sonnet-4-5",
            "--base-url",
            &base_url,
            "--yes",
            "--max-turns",
            "4",
            "-p",
            "say hello",
        ])
        .current_dir(&proj)
        .stdout(closed_stdout())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn yoyo");
    let out = wait_bounded(child, "-p");
    let posts = *posts.lock().unwrap();
    assert_eq!(
        posts,
        1,
        "the reader was gone after the first answer, so no second turn\n{}",
        ctx(&out)
    );
    assert_quiet_sigpipe_death(&out);
}
