//! Does a provider's rate limit (429) get waited out, honouring
//! Retry-After, within `YOYO_RATE_LIMIT_WINDOW_SECS`? (Day 298, #1374 shape 2.)
//!
//! Before this, a 429 went straight to yoagent's per-call retry: one budget
//! (`RetryConfig`, 3 retries, ~1/2/4 s backoff) shared with transport errors,
//! so a run that was rate limited for longer than ~7 s died (#1374: the
//! `hf-model-inference` run, delays 1125/2122/3533 ms, four requests). Now
//! the `Transient5xxRetry` wrapper waits and re-sends a `RateLimited` call
//! itself, inside a window (default 300 s, `0` = off).
//!
//! Built binary against a local stub; every row has a hard exit bound so a
//! hang fails instead of stalling CI. The child runs with a cleared
//! environment (only `PATH` kept) so no provider key, model override or
//! retry variable from the caller's shell leaks in.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

fn chunk(delta: &str, finish: &str) -> String {
    format!(
        r#"data: {{"id":"c1","object":"chat.completion.chunk","created":0,"model":"gpt-4o","choices":[{{"index":0,"delta":{delta},"finish_reason":{finish}}}]}}"#
    )
}

fn pong_response() -> String {
    let body = format!(
        "{}\n\n{}\n\ndata: [DONE]\n\n",
        chunk(r#"{"role":"assistant","content":"pong"}"#, "null"),
        chunk("{}", r#""stop""#)
    );
    format!(
        "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\ncache-control: no-cache\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{}",
        body.len(),
        body
    )
}

fn too_many(retry_after: Option<&str>) -> String {
    let header = retry_after
        .map(|v| format!("retry-after: {v}\r\n"))
        .unwrap_or_default();
    format!(
        "HTTP/1.1 429 Too Many Requests\r\n{header}content-length: 0\r\nconnection: close\r\n\r\n"
    )
}

/// A stub whose first `limited` POSTs get a 429 (with `retry_after` as the
/// header, if any) and every later POST gets "pong".
fn start_stub(limited: usize, retry_after: Option<&'static str>) -> (u16, Arc<AtomicUsize>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind stub");
    let port = listener.local_addr().unwrap().port();
    let posts = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&posts);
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
            let resp = if request_line.starts_with("POST") {
                let n = counter.fetch_add(1, Ordering::SeqCst);
                if n < limited {
                    too_many(retry_after)
                } else {
                    pong_response()
                }
            } else {
                "HTTP/1.1 404 Not Found\r\ncontent-length: 0\r\nconnection: close\r\n\r\n"
                    .to_string()
            };
            let _ = stream.write_all(resp.as_bytes());
            let _ = stream.flush();
        }
    });
    (port, posts)
}

struct Run {
    code: Option<i32>,
    stdout: String,
    stderr: String,
    posts: usize,
    elapsed: Duration,
}

fn describe(r: &Run) -> String {
    format!(
        "exit {:?}, {} POSTs, {:.1}s\n--- stdout\n{}\n--- stderr\n{}",
        r.code,
        r.posts,
        r.elapsed.as_secs_f64(),
        r.stdout,
        r.stderr
    )
}

/// Run `yoyo --output-format stream-json -p x` against the stub, killed
/// (and the test failed) after `bound`.
fn run(
    limited: usize,
    retry_after: Option<&'static str>,
    window: Option<&str>,
    bound: Duration,
) -> Run {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path().join("home");
    let proj = tmp.path().join("proj");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&proj).unwrap();
    let (port, posts) = start_stub(limited, retry_after);
    let base_url = format!("http://127.0.0.1:{port}/v1");
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_yoyo"));
    cmd.env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap_or_default())
        .env("OPENAI_API_KEY", "sk-dummy-test-key")
        .env("HOME", &home)
        .env("XDG_CONFIG_HOME", home.join(".config"))
        .env("XDG_DATA_HOME", home.join(".local/share"))
        .env("XDG_STATE_HOME", home.join(".local/state"))
        .env("XDG_CACHE_HOME", home.join(".cache"))
        .env("NO_COLOR", "1");
    if let Some(w) = window {
        cmd.env("YOYO_RATE_LIMIT_WINDOW_SECS", w);
    }
    let start = Instant::now();
    let mut child = cmd
        .args([
            "--provider",
            "openai",
            "--model",
            "gpt-4o",
            "--base-url",
            &base_url,
            "--max-turns",
            "1",
            "--output-format",
            "stream-json",
            "-p",
            "x",
        ])
        .current_dir(&proj)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn yoyo");
    while child.try_wait().unwrap().is_none() {
        if start.elapsed() > bound {
            let _ = child.kill();
            let out = child.wait_with_output().unwrap();
            panic!(
                "yoyo did not exit within {bound:?} ({} POSTs)\n--- stderr\n{}",
                posts.load(Ordering::SeqCst),
                String::from_utf8_lossy(&out.stderr)
            );
        }
        thread::sleep(Duration::from_millis(50));
    }
    let elapsed = start.elapsed();
    let out = child.wait_with_output().unwrap();
    Run {
        code: out.status.code(),
        stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
        posts: posts.load(Ordering::SeqCst),
        elapsed,
    }
}

/// (a) Five 429s with `Retry-After: 1`, then pong. yoagent's budget alone
/// stops at four requests; the window carries the run through to the sixth.
#[test]
fn five_rate_limits_in_a_row_are_waited_out() {
    let r = run(5, Some("1"), None, Duration::from_secs(60));
    let d = describe(&r);
    assert_eq!(r.code, Some(0), "{d}");
    assert_eq!(r.posts, 6, "five 429s, then the answer: {d}");
    assert!(r.stdout.contains("pong"), "{d}");
    assert!(
        r.stderr.contains("rate limited by the provider")
            && r.stderr.contains("YOYO_RATE_LIMIT_WINDOW_SECS"),
        "each wait says so on stderr and names the knob: {d}"
    );
}

/// (b) One 429 with `Retry-After: 2`: the wait is the server's 2 s, not a
/// shorter backoff.
#[test]
fn retry_after_is_honoured() {
    let r = run(1, Some("2"), None, Duration::from_secs(60));
    let d = describe(&r);
    assert_eq!(r.code, Some(0), "{d}");
    assert_eq!(r.posts, 2, "{d}");
    assert!(
        r.elapsed >= Duration::from_secs(2),
        "the run waited the server's Retry-After: {d}"
    );
    assert!(r.stderr.contains("(Retry-After)"), "{d}");
}

/// (c) `0` turns the window off: a 429 forever ends exactly as before,
/// after yoagent's own four requests, with no wait line.
#[test]
fn window_zero_keeps_the_old_behaviour() {
    let r = run(usize::MAX, Some("1"), Some("0"), Duration::from_secs(60));
    let d = describe(&r);
    assert_eq!(r.code, Some(1), "{d}");
    assert_eq!(r.posts, 4, "yoagent's 1 + 3 retries, nothing more: {d}");
    assert!(!r.stderr.contains("rate limited by the provider"), "{d}");
}

/// (d) A 3 s window against a 429 that never lifts: the run gives up
/// within a bound (window + yoagent's own three short retries), names the
/// knob, and does not get a fresh window on each of yoagent's re-calls.
#[test]
fn a_spent_window_gives_up_within_a_bound() {
    let r = run(usize::MAX, Some("2"), Some("3"), Duration::from_secs(45));
    let d = describe(&r);
    assert_eq!(r.code, Some(1), "{d}");
    assert!(
        r.elapsed < Duration::from_secs(30),
        "window 3 s + yoagent's 3 retries of 2 s each stays well under 30 s: {d}"
    );
    assert!(r.stderr.contains("YOYO_RATE_LIMIT_WINDOW_SECS"), "{d}");
    // Day 304 (#1377): the window is yoagent's now. The first request, a
    // 2 s wait (the server's, which fits the 3 s), the second request; its
    // 2 s no longer fits what is left, so the turn ends there, not retried,
    // and yoagent adds no counted retries on top: 2. Until Day 304 this row
    // was 6: yoyo's loop capped the second wait to the 1 s left (3 posts),
    // then handed the 429 to yoagent's 3 counted retries (3 + 3).
    assert_eq!(r.posts, 2, "{d}");
}
