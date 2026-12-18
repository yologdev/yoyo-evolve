//! #1326 (split from #991 item 4a): does the REPL with stdout redirected
//! (`yoyo > out.txt`, stdin a terminal) leak a retried attempt's text into
//! `out.txt` before `handle_provider_retry` aborts the agent?
//!
//! That door is the only one where `handle_provider_retry` (src/prompt.rs)
//! returns true and calls `agent.abort()`: a terminal stdout retries on
//! purpose, `-p` to a pipe reads through yoagent's `retry_safe` filter, and
//! `--print`/json reserve stdout. The in-process test
//! `provider_retry_abort_keeps_the_provider_error_not_the_aborted_stop`
//! ran on a current-thread runtime; this runs the built binary, which uses
//! the multi-threaded runtime, on a real pty (`libc::openpty`, the harness
//! `tests/project_auto_watch_trust.rs` already uses, so no dependency on
//! `script(1)` being on PATH).
//!
//! **What the wire can produce (read from yoagent 0.28.1, not assumed):** the
//! issue's worst case is "partial text, then a retried error whose wait is 0".
//! A `Retry-After: 0` header can only come with an HTTP status, which is sent
//! before any body byte, so it cannot follow streamed text; that case has no
//! partial and does not reach the abort. An error *after* text arrives as an
//! in-stream SSE `error` event, classified by `classify_sse_error_event`
//! (`src/provider/traits.rs:407`), whose wait comes from `wait_named_in`
//! (`traits.rs:430`), which reports nothing under 1000 ms. So the retry waits
//! `RetryConfig::default`'s backoff, 1000 ms × jitter 0.8–1.2
//! (`agent_loop.rs:2419-2422`, `retry.rs:52-60`): at least ~800 ms. The
//! zero-wait race exists only for an in-process provider that builds
//! `RateLimited { retry_after_ms: Some(0) }` itself, which is what the
//! in-process test does. This file measures the shortest wait a server can
//! cause after text.
//!
//! **Tally (Day 293, 2026-12-18, Linux x86_64, 4 cores, debug build):**
//! 20 runs: 0 leaked SECOND_, requests seen: 1 in every run; `PARTIAL_` in
//! out.txt and the provider error plus the "not retrying" note on the
//! terminal in every run.

#![cfg(unix)]

use std::fs::File;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::os::unix::io::FromRawFd;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

/// How many binary runs the measurement makes, so a multi-thread race has a
/// chance to show.
const RUNS: usize = 20;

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

fn text_events(text: &str) -> Vec<(&'static str, String)> {
    let text = serde_json::to_string(text).unwrap();
    vec![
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
    ]
}

/// First attempt: `PARTIAL_`, then an in-stream `rate_limit_error`, which
/// yoagent classifies as a retried `RateLimited` with the shortest wait a
/// server can cause after text (see the module doc).
fn partial_then_rate_limited() -> String {
    let mut ev = text_events("PARTIAL_");
    ev.push((
        "error",
        r#"{"type":"error","error":{"type":"rate_limit_error","message":"slow down"}}"#.to_string(),
    ));
    sse_events(ev)
}

/// Second attempt: `SECOND_`, ended normally. Its text in out.txt is the leak.
fn second_attempt() -> String {
    let mut ev = text_events("SECOND_");
    ev.extend([
        (
            "content_block_stop",
            r#"{"type":"content_block_stop","index":0}"#.to_string(),
        ),
        (
            "message_delta",
            r#"{"type":"message_delta","delta":{"stop_reason":"end_turn","stop_sequence":null},"usage":{"output_tokens":7}}"#.to_string(),
        ),
        ("message_stop", r#"{"type":"message_stop"}"#.to_string()),
    ]);
    sse_events(ev)
}

/// A stub serving the Nth POST `bodies[N]` (the last repeats); counts POSTs.
/// The same shape as `start_stub_seq` in tests/print_stdout_contract.rs.
fn start_stub(bodies: Vec<String>) -> (u16, Arc<AtomicUsize>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind stub");
    let port = listener.local_addr().unwrap().port();
    let hits = Arc::new(AtomicUsize::new(0));
    let hits_thread = Arc::clone(&hits);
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
            let n = hits_thread.fetch_add(1, Ordering::SeqCst);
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
    (port, hits)
}

struct ReplRun {
    /// What yoyo wrote to the redirected stdout (out.txt).
    out: String,
    /// What reached the terminal (stderr and anything else on the pty).
    terminal: String,
    requests: usize,
}

fn wait_for(deadline: Instant, mut done: impl FnMut() -> bool) -> bool {
    while Instant::now() < deadline {
        if done() {
            return true;
        }
        thread::sleep(Duration::from_millis(20));
    }
    done()
}

/// One REPL session: stdin and stderr on a pty, stdout to a file. Types `hi`,
/// waits for the turn to end, then waits past the
/// longest backoff (1.2 s) so a second attempt would have been requested,
/// then types `/quit`.
fn run_repl_once() -> ReplRun {
    let (port, hits) = start_stub(vec![partial_then_rate_limited(), second_attempt()]);
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path().join("home");
    let cwd = tmp.path().join("proj");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&cwd).unwrap();
    let out_path = tmp.path().join("out.txt");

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
    let slave_err = unsafe { libc::dup(slave) };
    assert!(slave_err >= 0, "dup failed");
    let master = unsafe { File::from_raw_fd(master) };
    let mut master_w = master.try_clone().unwrap();
    let mut master_r = master;

    let base_url = format!("http://127.0.0.1:{port}/v1");
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_yoyo"));
    cmd.current_dir(&cwd)
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap_or_default())
        .env("HOME", &home)
        .env("XDG_CONFIG_HOME", home.join(".config"))
        .env("XDG_DATA_HOME", home.join(".local/share"))
        .env("XDG_STATE_HOME", home.join(".local/state"))
        .env("XDG_CACHE_HOME", home.join(".cache"))
        .env("TERM", "dumb")
        .env("NO_COLOR", "1")
        .env("ANTHROPIC_API_KEY", "sk-ant-dummy-test-key")
        .args([
            "--provider",
            "anthropic",
            "--model",
            "claude-sonnet-4-5",
            "--base-url",
            &base_url,
            "--no-tools",
            "--no-update-check",
        ])
        .stdin(unsafe { Stdio::from(File::from_raw_fd(slave)) })
        .stdout(File::create(&out_path).unwrap())
        .stderr(unsafe { Stdio::from(File::from_raw_fd(slave_err)) });
    let mut child = cmd.spawn().expect("spawn yoyo");
    // Drop our copies of the slave fds so the reader ends when yoyo exits.
    drop(cmd);

    let terminal = Arc::new(Mutex::new(Vec::<u8>::new()));
    let term_thread = Arc::clone(&terminal);
    let reader = thread::spawn(move || {
        let mut buf = [0u8; 4096];
        // Linux reports a hung-up terminal as EIO rather than EOF: both end it.
        while let Ok(n) = master_r.read(&mut buf) {
            if n == 0 {
                break;
            }
            term_thread.lock().unwrap().extend_from_slice(&buf[..n]);
        }
    });
    let term_text = || String::from_utf8_lossy(&terminal.lock().unwrap()).into_owned();

    let deadline = Instant::now() + Duration::from_secs(30);
    master_w.write_all(b"hi\r").unwrap();
    // The turn has ended when the abort's note reaches the terminal, or (the
    // leak case) when the context-usage line that closes every turn reaches
    // out.txt.
    let turn_ended = wait_for(deadline, || {
        term_text().contains("not retrying")
            || std::fs::read_to_string(&out_path)
                .unwrap_or_default()
                .contains("of context window used")
            || child.try_wait().unwrap().is_some()
    });
    // Past the longest default backoff (1.2 s): a retry that was not aborted
    // would have made its second request by now.
    thread::sleep(Duration::from_millis(2000));
    let _ = master_w.write_all(b"/quit\r");
    let exited = wait_for(Instant::now() + Duration::from_secs(10), || {
        child.try_wait().unwrap().is_some()
    });
    if !exited {
        let _ = child.kill();
    }
    let _ = child.wait();
    drop(master_w);
    let _ = reader.join();
    let run = ReplRun {
        out: std::fs::read_to_string(&out_path).unwrap_or_default(),
        terminal: term_text(),
        requests: hits.load(Ordering::SeqCst),
    };
    assert!(
        turn_ended,
        "the turn never ended on the not-retrying note; requests={} out={:?}\nterminal:\n{}",
        run.requests, run.out, run.terminal
    );
    assert!(
        exited,
        "yoyo did not exit on /quit; out={:?}\nterminal:\n{}",
        run.out, run.terminal
    );
    run
}

/// The measurement: `RUNS` REPL sessions on the binary, stdout redirected.
/// The leak would be `SECOND_` in out.txt (or a 2nd request). Deterministic
/// rather than racy on the wire's shortest post-text wait (>= ~800 ms of
/// backoff against an abort that runs as soon as the event loop reads the
/// `ProviderRetry`), so it runs by default.
#[test]
fn repl_with_redirected_stdout_never_prints_the_retried_attempt() {
    let mut leaked = 0usize;
    let mut requests = Vec::with_capacity(RUNS);
    let mut runs = Vec::with_capacity(RUNS);
    for _ in 0..RUNS {
        let run = run_repl_once();
        if run.out.contains("SECOND_") {
            leaked += 1;
        }
        requests.push(run.requests);
        runs.push(run);
    }
    eprintln!("#1326 tally: {RUNS} runs: {leaked} leaked SECOND_, requests seen: {requests:?}");
    let first = &runs[0];
    eprintln!(
        "#1326 first run: out.txt={:?}\nterminal:\n{}",
        first.out, first.terminal
    );
    for (i, run) in runs.iter().enumerate() {
        // Anti-vacuous: the stub was reached and the partial was printed.
        assert!(
            run.out.contains("PARTIAL_"),
            "run {i}: out.txt lacks the partial: {:?}\nterminal:\n{}",
            run.out,
            run.terminal
        );
        assert!(
            run.terminal.contains("error: Rate limited"),
            "run {i}: no provider error on the terminal:\n{}",
            run.terminal
        );
    }
    assert_eq!(leaked, 0, "requests seen: {requests:?}");
    assert!(
        requests.iter().all(|&n| n == 1),
        "a second attempt was requested: {requests:?}"
    );
}
