//! Does a provider stream that goes silent get cut at the idle limit?
//! (Day 298, #1374 shape 3.)
//!
//! The shape from terminal-bench's `pytorch-model-cli__syTYjji`: the server
//! answers `200` with SSE headers, then sends nothing and keeps the socket
//! open. Before `YOYO_STREAM_IDLE_TIMEOUT_SECS` (src/agent_builder/
//! transient_5xx.rs) nothing in yoagent 0.28.3 or yoyo bounded that wait, so
//! the run hung until something outside killed it.
//!
//! A local OpenAI-compatible stub holds the FIRST POST open (headers, and
//! optionally one content chunk, then silence) and answers every later POST
//! with a streamed "pong". The built binary runs against it with
//! `YOYO_STREAM_IDLE_TIMEOUT_SECS=2`. The harness shape follows
//! tests/provider_5xx_retry.rs; its stub answers whole responses and closes,
//! so it cannot hold a socket open, and this file carries its own.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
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

/// Headers of a streamed `200` with no length: the body is open-ended.
const SILENT_HEADERS: &str =
    "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\ncache-control: no-cache\r\nconnection: keep-alive\r\n\r\n";

/// Read one HTTP request off `stream`; true if it was a POST.
fn read_request(stream: &TcpStream) -> bool {
    let Ok(clone) = stream.try_clone() else {
        return false;
    };
    let mut reader = BufReader::new(clone);
    let mut request_line = String::new();
    if reader.read_line(&mut request_line).is_err() {
        return false;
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
    request_line.starts_with("POST")
}

/// The first POST gets `SILENT_HEADERS` + `first_body`, then silence for
/// a minute (far past the 2 s limit, and past the test's own bound); later
/// POSTs get "pong". Each connection is served on its own thread, so the
/// held one does not block the retry.
fn start_stub(first_body: &'static str, silent_posts: usize) -> (u16, Arc<AtomicUsize>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind stub");
    let port = listener.local_addr().unwrap().port();
    let posts = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&posts);
    thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let counter = Arc::clone(&counter);
            thread::spawn(move || {
                if !read_request(&stream) {
                    let _ = stream.write_all(
                        b"HTTP/1.1 404 Not Found\r\ncontent-length: 0\r\nconnection: close\r\n\r\n",
                    );
                    return;
                }
                if counter.fetch_add(1, Ordering::SeqCst) < silent_posts {
                    let _ = stream.write_all(SILENT_HEADERS.as_bytes());
                    let _ = stream.write_all(first_body.as_bytes());
                    let _ = stream.flush();
                    thread::sleep(Duration::from_secs(60));
                } else {
                    let _ = stream.write_all(pong_response().as_bytes());
                    let _ = stream.flush();
                }
            });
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

/// The bound on a whole run. With a 2 s limit, the cut plus yoagent's first
/// retry backoff (about 1 s) plus a pong reply take a few seconds; the
/// stub holds the silent socket 60 s, so a run that never cuts it exceeds
/// this bound, and finishing under it is the evidence the limit fired.
const RUN_BOUND: Duration = Duration::from_secs(30);

fn run(first_body: &'static str, stream_json: bool) -> Run {
    run_with(first_body, stream_json, 1, "2")
}

/// [`run`], with the first `silent_posts` POSTs held silent and the idle
/// limit set to `idle_secs`.
fn run_with(
    first_body: &'static str,
    stream_json: bool,
    silent_posts: usize,
    idle_secs: &str,
) -> Run {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path().join("home");
    let proj = tmp.path().join("proj");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&proj).unwrap();
    let (port, posts) = start_stub(first_body, silent_posts);
    let base_url = format!("http://127.0.0.1:{port}/v1");
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_yoyo"));
    for (name, _) in std::env::vars() {
        if name == "API_KEY" || name.ends_with("_API_KEY") {
            cmd.env_remove(name);
        }
    }
    cmd.args([
        "--provider",
        "openai",
        "--model",
        "gpt-4o",
        "--base-url",
        &base_url,
        "--max-turns",
        "1",
    ]);
    if stream_json {
        cmd.args(["--output-format", "stream-json"]);
    }
    let started = Instant::now();
    let mut child = cmd
        .args(["-p", "x"])
        .current_dir(&proj)
        .env("OPENAI_API_KEY", "sk-dummy-test-key")
        .env("YOYO_STREAM_IDLE_TIMEOUT_SECS", idle_secs)
        .env("HOME", &home)
        .env("XDG_CONFIG_HOME", home.join(".config"))
        .env("XDG_DATA_HOME", home.join(".local/share"))
        .env("XDG_STATE_HOME", home.join(".local/state"))
        .env("XDG_CACHE_HOME", home.join(".cache"))
        .env_remove("MODEL")
        .env_remove("PROVIDER")
        .env_remove("YOYO_MODEL")
        .env("NO_COLOR", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn yoyo");
    while child.try_wait().unwrap().is_none() {
        if started.elapsed() > RUN_BOUND {
            let _ = child.kill();
            let out = child.wait_with_output().unwrap();
            panic!(
                "yoyo did not exit within {RUN_BOUND:?}: the silent stream was not cut\n--- stdout\n{}\n--- stderr\n{}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            );
        }
        thread::sleep(Duration::from_millis(50));
    }
    let elapsed = started.elapsed();
    let out = child.wait_with_output().unwrap();
    Run {
        code: out.status.code(),
        stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
        posts: posts.load(Ordering::SeqCst),
        elapsed,
    }
}

fn describe(r: &Run) -> String {
    format!(
        "exit {:?}, {} POSTs, {:?}\n--- stdout\n{}\n--- stderr\n{}",
        r.code, r.posts, r.elapsed, r.stdout, r.stderr
    )
}

fn events(r: &Run) -> Vec<serde_json::Value> {
    r.stdout
        .lines()
        .filter_map(|l| serde_json::from_str(l).ok())
        .collect()
}

/// Silence before any content: the call is cut at 2 s and re-sent per call.
/// Exit 0, two POSTs, a `providerRetry` event naming the limit, "pong".
#[test]
fn stream_json_retries_a_silent_stream_before_any_content() {
    let r = run("", true);
    let d = describe(&r);
    assert_eq!(r.code, Some(0), "{d}");
    assert_eq!(r.posts, 2, "one silent call, one retried call: {d}");
    let evs = events(&r);
    let retry = evs
        .iter()
        .find(|e| e.get("type").and_then(|t| t.as_str()) == Some("providerRetry"))
        .unwrap_or_else(|| panic!("no providerRetry event on the wire: {d}"));
    let error = retry["error"].as_str().unwrap_or_default();
    assert!(
        error.contains("stream idle for 2s with no reply (YOYO_STREAM_IDLE_TIMEOUT_SECS)"),
        "the retry event names the idle limit: {retry}"
    );
    assert!(r.stdout.contains("pong"), "{d}");
    assert!(
        r.elapsed >= Duration::from_secs(2),
        "finished before the 2 s limit could have fired: {d}"
    );
}

/// Text `-p` takes the same per-call route, not yoyo's whole-prompt retry
/// (which would print `retrying (attempt 2/`).
#[test]
fn text_mode_retries_a_silent_stream_before_any_content() {
    let r = run("", false);
    let d = describe(&r);
    assert_eq!(r.code, Some(0), "{d}");
    assert_eq!(r.posts, 2, "{d}");
    assert!(r.stdout.contains("pong"), "{d}");
    assert!(
        !r.stderr.contains("retrying (attempt 2/"),
        "the idle cut went through the whole-prompt retry: {d}"
    );
}

/// Near-miss: "par" was already delivered when the stream went silent.
/// Re-sending would repeat it, so the call ends (no hang) and is NOT re-sent.
#[test]
fn stream_json_does_not_resend_a_stream_silent_after_content() {
    const PAR: &str = "data: {\"id\":\"c1\",\"object\":\"chat.completion.chunk\",\"created\":0,\"model\":\"gpt-4o\",\"choices\":[{\"index\":0,\"delta\":{\"role\":\"assistant\",\"content\":\"par\"},\"finish_reason\":null}]}\n\n";
    let r = run(PAR, true);
    let d = describe(&r);
    assert_eq!(r.code, Some(1), "{d}");
    assert_eq!(
        r.posts, 1,
        "a stream silent after content is not re-sent: {d}"
    );
    let all = format!("{}{}", r.stdout, r.stderr);
    assert!(
        all.contains("silent for 2s") && all.contains("YOYO_STREAM_IDLE_TIMEOUT_SECS"),
        "the failure names the idle limit: {d}"
    );
}

/// #1374: a provider that stays silent on EVERY call (hidden reasoning on a
/// hard prompt is silent for the same reason each time). The first cut is
/// re-sent; the second in a row ends the call, not retried, with an error
/// that names the variable. Before Day 298 yoagent re-sent it 3 times: 4
/// POSTs, each costing a whole idle window.
#[test]
fn stream_json_gives_up_after_a_second_silent_call_in_a_row() {
    let r = run_with("", true, usize::MAX, "1");
    let d = describe(&r);
    assert_eq!(
        r.posts, 2,
        "one silent call, re-sent once, then given up: {d}"
    );
    assert_ne!(r.code, Some(0), "{d}");
    let all = format!("{}{}", r.stdout, r.stderr);
    assert!(
        all.contains("YOYO_STREAM_IDLE_TIMEOUT_SECS") && all.contains("twice in a row"),
        "the failure names the variable and says it was cut twice: {d}"
    );
    assert!(
        r.elapsed >= Duration::from_secs(2),
        "finished before two 1 s limits could have fired: {d}"
    );
}

/// Text `-p` gives up at the same place: yoyo's whole-prompt retry used to
/// read `timeout` inside the variable's name as transient and re-run the
/// prompt (`retrying (attempt 2/6`), one more idle window each.
#[test]
fn text_mode_gives_up_after_a_second_silent_call_in_a_row() {
    let r = run_with("", false, usize::MAX, "1");
    let d = describe(&r);
    assert_eq!(r.posts, 2, "{d}");
    assert_ne!(r.code, Some(0), "{d}");
    assert!(!r.stderr.contains("retrying (attempt 2/"), "{d}");
    assert!(r.stderr.contains("YOYO_STREAM_IDLE_TIMEOUT_SECS"), "{d}");
}
