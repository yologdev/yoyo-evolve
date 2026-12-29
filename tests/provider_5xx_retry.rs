//! Does a provider's pre-stream HTTP 502/504 get retried per call? (Day 297, #1365.)
//!
//! A local OpenAI-compatible stub answers the FIRST POST with a bare status
//! (`502 Bad Gateway`, empty body) and every later POST with a valid streamed
//! completion saying "pong". The built binary runs against it with
//! `--base-url`, HOME and cwd in a tempdir, and a dummy key.
//!
//! Before `src/agent_builder/transient_5xx.rs`, yoagent 0.28.3 classified a
//! 502/504 as `ProviderError::Api` (only 429/503/529 are retryable there), so
//! its per-call retry never fired: a stream-json run ended in 0 s after one
//! request with exit 1. The near-miss rows pin what must still NOT be
//! retried: a 400 (a request the server rejects every time) and a 500 (the
//! 5xx most often a repeatable server bug).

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

fn pong_body() -> String {
    format!(
        "{}\n\n{}\n\ndata: [DONE]\n\n",
        chunk(r#"{"role":"assistant","content":"pong"}"#, "null"),
        chunk("{}", r#""stop""#)
    )
}

/// A bare status with an empty body (the pre-stream shape, #1365).
fn status_response(status: &str) -> String {
    format!("HTTP/1.1 {status}\r\ncontent-length: 0\r\nconnection: close\r\n\r\n")
}

/// A `200` SSE response carrying `body` (already `data:`-framed).
fn sse_response(body: &str) -> String {
    format!(
        "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\ncache-control: no-cache\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{}",
        body.len(),
        body
    )
}

/// A stub whose first POST gets `first` (a whole HTTP response) and every
/// later POST gets the "pong" stream. Returns the port and the POST counter.
fn start_stub(first: String) -> (u16, Arc<AtomicUsize>) {
    start_scripted_stub(move |n, _body| {
        if n == 0 {
            first.clone()
        } else {
            sse_response(&pong_body())
        }
    })
}

/// A stub that answers the `n`-th POST (0-based, in arrival order) with
/// `respond(n, body)`. Returns the port and the POST counter.
fn start_scripted_stub(
    respond: impl Fn(usize, &str) -> String + Send + 'static,
) -> (u16, Arc<AtomicUsize>) {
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
                respond(n, &String::from_utf8_lossy(&body))
            } else {
                // GETs (a model-list probe for an unknown id) get a 404.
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
}

fn run(first_status: &'static str, stream_json: bool) -> Run {
    run_with(status_response(first_status), stream_json)
}

fn run_with(first: String, stream_json: bool) -> Run {
    run_stub(start_stub(first), stream_json, Some("1"))
}

/// Run `yoyo -p x` against an already-started stub. `max_turns` of `None`
/// leaves yoyo's default (a sub-agent round trip needs more than one turn).
fn run_stub(stub: (u16, Arc<AtomicUsize>), stream_json: bool, max_turns: Option<&str>) -> Run {
    run_stub_window(stub, stream_json, max_turns, "0")
}

/// [`run_stub`] with `YOYO_RATE_LIMIT_WINDOW_SECS` set to `window` (the
/// other rows pin `0`; the 429 notice row needs yoyo's wait switched on).
fn run_stub_window(
    stub: (u16, Arc<AtomicUsize>),
    stream_json: bool,
    max_turns: Option<&str>,
    window: &str,
) -> Run {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path().join("home");
    let proj = tmp.path().join("proj");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&proj).unwrap();
    let (port, posts) = stub;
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
    ]);
    if let Some(turns) = max_turns {
        cmd.args(["--max-turns", turns]);
    }
    if stream_json {
        cmd.args(["--output-format", "stream-json"]);
    }
    let mut child = cmd
        .args(["-p", "x"])
        .current_dir(&proj)
        .env("OPENAI_API_KEY", "sk-dummy-test-key")
        .env("HOME", &home)
        .env("XDG_CONFIG_HOME", home.join(".config"))
        .env("XDG_DATA_HOME", home.join(".local/share"))
        .env("XDG_STATE_HOME", home.join(".local/state"))
        .env("XDG_CACHE_HOME", home.join(".cache"))
        .env_remove("MODEL")
        .env_remove("PROVIDER")
        .env_remove("YOYO_MODEL")
        // The 429/503 control rows check yoagent's own per-call retry (two
        // POSTs and a `providerRetry` event). Since Day 298 (#1374 shape 2)
        // yoyo waits out 429/503/529 itself first by default; `0` keeps these
        // rows on the route they name (tests/provider_429_retry.rs covers
        // the window).
        .env("YOYO_RATE_LIMIT_WINDOW_SECS", window)
        .env("NO_COLOR", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn yoyo");
    let deadline = Instant::now() + Duration::from_secs(90);
    while child.try_wait().unwrap().is_none() {
        if Instant::now() > deadline {
            let _ = child.kill();
            panic!("yoyo did not exit within 90s");
        }
        thread::sleep(Duration::from_millis(50));
    }
    let out = child.wait_with_output().unwrap();
    Run {
        code: out.status.code(),
        stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
        posts: posts.load(Ordering::SeqCst),
    }
}

fn describe(r: &Run) -> String {
    format!(
        "exit {:?}, {} POSTs\n--- stdout\n{}\n--- stderr\n{}",
        r.code, r.posts, r.stdout, r.stderr
    )
}

/// The NDJSON lines of a stream-json run.
fn events(r: &Run) -> Vec<serde_json::Value> {
    r.stdout
        .lines()
        .filter_map(|l| serde_json::from_str(l).ok())
        .collect()
}

/// A stream-json run that recovered by yoagent's per-call retry: exit 0, two
/// POSTs, a `providerRetry` event between them, and "pong" as the answer.
/// `names_status`: the event's `error` carries the HTTP status. True for
/// the 502/504 this file is about (they go out as `Network error: HTTP 502
/// …`); false for 429/503, which yoagent words as a bare "Rate limited".
fn assert_stream_json_retried(first_status: &'static str, names_status: bool) {
    let r = run(first_status, true);
    let d = describe(&r);
    assert_eq!(r.code, Some(0), "{d}");
    assert_eq!(r.posts, 2, "one failed call, one retried call: {d}");
    let evs = events(&r);
    let retry = evs
        .iter()
        .find(|e| e.get("type").and_then(|t| t.as_str()) == Some("providerRetry"))
        .unwrap_or_else(|| panic!("no providerRetry event on the wire: {d}"));
    if names_status {
        let code = first_status.split_whitespace().next().unwrap();
        let error = retry["error"].as_str().unwrap_or_default();
        assert!(
            error.contains(&format!("HTTP {code}")),
            "the retry event names the status it retried ({code}): {retry}"
        );
    }
    assert!(
        r.stdout.contains("pong"),
        "the retried answer reached stdout: {d}"
    );
}

#[test]
fn stream_json_retries_a_pre_stream_502_per_call() {
    assert_stream_json_retried("502 Bad Gateway", true);
}

#[test]
fn stream_json_retries_a_pre_stream_504_per_call() {
    assert_stream_json_retried("504 Gateway Timeout", true);
}

/// Control: 503 was already retryable in yoagent; it must stay so.
#[test]
fn stream_json_retries_a_pre_stream_503_as_before() {
    assert_stream_json_retried("503 Service Unavailable", false);
}

/// Control: 429 was already retryable in yoagent; it must stay so.
#[test]
fn stream_json_retries_a_pre_stream_429_as_before() {
    assert_stream_json_retried("429 Too Many Requests", false);
}

/// Text `-p`: the 502 is retried per call (two POSTs, exit 0, "pong"), not
/// by yoyo's whole-prompt retry. Before the fix this run also made two POSTs
/// and printed "pong", but through that outer loop, which restarts the
/// prompt from turn 1 and prints `⚡ retrying (attempt 2/6 …`; the absence of
/// that line is what tells the two routes apart.
#[test]
fn text_mode_retries_a_pre_stream_502_per_call() {
    let r = run("502 Bad Gateway", false);
    let d = describe(&r);
    assert_eq!(r.code, Some(0), "{d}");
    assert_eq!(r.posts, 2, "{d}");
    assert!(r.stdout.contains("pong"), "{d}");
    assert!(
        !r.stderr.contains("retrying (attempt 2/"),
        "the 502 went through the whole-prompt retry, not the per-call one: {d}"
    );
}

// ---- #1365: text mode says on stderr that a call is being retried (Day 298) ----

/// The stderr lines that announce a wait before re-sending: yoyo's per-call
/// retry notice and the rate-limit wrapper's own wait line.
fn wait_lines(r: &Run) -> Vec<&str> {
    r.stderr
        .lines()
        .filter(|l| l.contains("retrying in ") || l.contains("rate limited by the provider"))
        .collect()
}

/// Text `-p`: yoagent's per-call retry of a 502 prints ONE stderr line that
/// names the status, the wait and the attempt, so a slow run does not look
/// hung. Before the fix that wait was silent (stream-json had its event,
/// text mode nothing). The notice must not reach stdout, which scripts read.
#[test]
fn text_mode_says_on_stderr_that_a_502_is_being_retried() {
    let r = run("502 Bad Gateway", false);
    let d = describe(&r);
    assert_eq!(r.code, Some(0), "{d}");
    assert_eq!(r.posts, 2, "{d}");
    let lines = wait_lines(&r);
    assert_eq!(lines.len(), 1, "exactly one retry line on stderr: {d}");
    let line = lines[0];
    assert!(line.contains("HTTP 502"), "names the status: {d}");
    assert!(
        line.contains("retrying in ") && line.contains("s (attempt 1 of "),
        "names the wait and the attempt: {d}"
    );
    assert_eq!(
        r.stdout.trim(),
        "pong",
        "stdout carries only the reply: {d}"
    );
}

/// Near-miss: a 429 with yoyo's rate-limit wait on (the default) is waited
/// out by the wrapper, which already prints its own line. The new notice
/// must not add a second one for the same wait.
#[test]
fn text_mode_prints_one_wait_line_for_a_429() {
    let r = run_stub_window(
        start_stub(status_response("429 Too Many Requests")),
        false,
        Some("1"),
        "30",
    );
    let d = describe(&r);
    assert_eq!(r.code, Some(0), "{d}");
    assert_eq!(r.posts, 2, "{d}");
    assert_eq!(wait_lines(&r).len(), 1, "one wait line, not two: {d}");
    assert_eq!(r.stdout.trim(), "pong", "{d}");
}

/// stream-json: the same 429, waited out under yoagent's rate-limit window
/// (#1377; until Day 304 by yoyo's own wrapper loop), emits exactly ONE
/// `providerRetry` event naming the rate limit, so a script can tell the wait
/// from a hang (#1365). Every stdout line stays valid NDJSON: the stderr wait
/// line stays on stderr.
#[test]
fn stream_json_emits_one_provider_retry_for_a_waited_429() {
    let r = run_stub_window(
        start_stub(status_response("429 Too Many Requests")),
        true,
        Some("1"),
        "30",
    );
    let d = describe(&r);
    assert_eq!(r.code, Some(0), "{d}");
    assert_eq!(r.posts, 2, "{d}");
    for line in r.stdout.lines().filter(|l| !l.trim().is_empty()) {
        assert!(
            serde_json::from_str::<serde_json::Value>(line).is_ok(),
            "a non-JSON line reached stdout ({line:?}): {d}"
        );
    }
    let evs = events(&r);
    let retries: Vec<_> = evs
        .iter()
        .filter(|e| e["type"].as_str() == Some("providerRetry"))
        .collect();
    assert_eq!(retries.len(), 1, "one providerRetry for one wait: {d}");
    let retry = retries[0];
    // yoagent's text for a `RateLimited` (no Retry-After on this stub):
    // "Rate limited". Until Day 304 yoyo's own line named "HTTP 429".
    assert!(
        retry["error"]
            .as_str()
            .unwrap_or_default()
            .starts_with("Rate limited"),
        "the event names the rate limit: {retry}"
    );
    assert_eq!(retry["attempt"], 1, "{retry}");
    // Re-derived from yoagent 0.28.4 (docs/concepts/retry.md): under the
    // window there is no fixed total, and a rate limit's event reports
    // `attempt + 1`. Until Day 304 yoyo's own event sent 0 here.
    assert_eq!(
        retry["maxAttempts"], 2,
        "attempt + 1 = no fixed count, the window bounds it: {retry}"
    );
    // No Retry-After: yoagent's default backoff, 1 s with +-20% jitter.
    let delay = retry["delayMs"].as_u64().unwrap_or(0);
    assert!((800..=1200).contains(&delay), "{retry}");
    assert_eq!(wait_lines(&r).len(), 1, "the stderr line still prints: {d}");
    assert!(r.stdout.contains("pong"), "{d}");
}

/// Near-miss: a 400 is the server rejecting this request, every time. It
/// must still fail on the first call, never re-sent.
#[test]
fn stream_json_does_not_retry_a_400() {
    let r = run("400 Bad Request", true);
    let d = describe(&r);
    assert_ne!(r.code, Some(0), "{d}");
    assert_eq!(r.posts, 1, "a 400 is not retried: {d}");
}

/// Near-miss: a 500 stays permanent (most often a repeatable server bug).
#[test]
fn stream_json_does_not_retry_a_500() {
    let r = run("500 Internal Server Error", true);
    let d = describe(&r);
    assert_ne!(r.code, Some(0), "{d}");
    assert_eq!(r.posts, 1, "a 500 is not retried per call: {d}");
}

// ---- #1374 shape 1: a transient 5xx carried in the stream (Day 298) ----

/// The exact first SSE chunk a flaky OpenRouter host sent (#1374): no
/// choices, an `error` object with code 502 and `provider_unavailable`.
const OPENROUTER_502_CHUNK: &str = r#"{"id":"gen-x","object":"chat.completion.chunk","created":1797985602,"model":"unknown","provider":"Cohere","choices":[],"error":{"code":502,"message":"internal server error, this has been reported to our developers.","metadata":{"error_type":"provider_unavailable","provider_code":"500"}}}"#;

/// An in-stream 502 before anything of the reply arrived is retried per
/// call: two POSTs, exit 0, a `providerRetry` event, "pong" on stdout.
#[test]
fn stream_json_retries_an_in_stream_502_chunk_before_any_content() {
    let r = run_with(
        sse_response(&format!("data: {OPENROUTER_502_CHUNK}\n\n")),
        true,
    );
    let d = describe(&r);
    assert_eq!(r.code, Some(0), "{d}");
    assert_eq!(r.posts, 2, "one failed call, one retried call: {d}");
    assert!(
        events(&r)
            .iter()
            .any(|e| e.get("type").and_then(|t| t.as_str()) == Some("providerRetry")),
        "no providerRetry event on the wire: {d}"
    );
    assert!(r.stdout.contains("pong"), "{d}");
}

/// Text `-p` takes the same per-call route (not the whole-prompt retry).
#[test]
fn text_mode_retries_an_in_stream_502_chunk_before_any_content() {
    let r = run_with(
        sse_response(&format!("data: {OPENROUTER_502_CHUNK}\n\n")),
        false,
    );
    let d = describe(&r);
    assert_eq!(r.code, Some(0), "{d}");
    assert_eq!(r.posts, 2, "{d}");
    assert!(r.stdout.contains("pong"), "{d}");
    assert!(
        !r.stderr.contains("retrying (attempt 2/"),
        "the in-stream 502 went through the whole-prompt retry: {d}"
    );
}

/// Part of the reply ("par") was already delivered when the 502 chunk
/// arrived. Superseded claim, recorded rather than erased: until Day 301 this
/// row was `stream_json_does_not_retry_an_in_stream_502_after_content` and
/// asserted exit 1 after one POST, because yoyo's wrapper only retried before
/// content. yoagent 0.28.4 (#495) makes a numeric in-stream 502 `Network`
/// itself and retries it whether or not content was shown (the owner's third
/// difference on #1367); the bump alone, wrapper unchanged, flipped this row.
/// What a stream-json consumer gets instead: the dying attempt's message is
/// closed with `stopReason: "error"` BEFORE the `providerRetry` cue (so it
/// can drop "par"), and the run's final messages carry only the retry's text.
#[test]
fn stream_json_retries_an_in_stream_502_after_content_and_closes_the_dying_attempt() {
    let body = format!(
        "{}\n\ndata: {OPENROUTER_502_CHUNK}\n\n",
        chunk(r#"{"role":"assistant","content":"par"}"#, "null")
    );
    let r = run_with(sse_response(&body), true);
    let d = describe(&r);
    assert_eq!(r.code, Some(0), "{d}");
    assert_eq!(r.posts, 2, "yoagent re-sends the call: {d}");
    let evs = events(&r);
    let ty = |e: &serde_json::Value| e.get("type").and_then(|t| t.as_str()).map(str::to_owned);
    let retry_at = evs
        .iter()
        .position(|e| ty(e).as_deref() == Some("providerRetry"))
        .unwrap_or_else(|| panic!("no providerRetry: {d}"));
    let closed = evs[..retry_at]
        .iter()
        .rev()
        .find(|e| ty(e).as_deref() == Some("messageEnd"))
        .unwrap_or_else(|| panic!("no messageEnd before providerRetry: {d}"));
    assert_eq!(
        closed["message"]["stopReason"].as_str(),
        Some("error"),
        "the dying attempt is not closed as an error: {d}"
    );
    let end = evs
        .iter()
        .rev()
        .find(|e| ty(e).as_deref() == Some("agentEnd"))
        .unwrap_or_else(|| panic!("no agentEnd: {d}"));
    let kept = end["messages"].to_string();
    assert!(kept.contains("pong"), "{d}");
    assert!(!kept.contains("\"par\""), "the dying partial was kept: {d}");
}

/// The same 502-after-"par" in text `-p` with stdout a pipe: the retry runs
/// per call and the dying partial never reaches stdout (`RetrySafeGate`,
/// #991), so a script reads "pong" once and never "par".
#[test]
fn text_mode_retries_an_in_stream_502_after_content_without_printing_the_partial() {
    let body = format!(
        "{}\n\ndata: {OPENROUTER_502_CHUNK}\n\n",
        chunk(r#"{"role":"assistant","content":"par"}"#, "null")
    );
    let r = run_with(sse_response(&body), false);
    let d = describe(&r);
    assert_eq!(r.code, Some(0), "{d}");
    assert_eq!(r.posts, 2, "{d}");
    assert!(r.stdout.contains("pong"), "{d}");
    assert!(
        !r.stdout.contains("par"),
        "the dying partial reached stdout: {d}"
    );
}

/// Near-miss: an in-stream 400 (no provider_unavailable) is the server
/// rejecting this request; it stays permanent.
#[test]
fn stream_json_does_not_retry_an_in_stream_400_chunk() {
    let err = r#"{"id":"gen-x","object":"chat.completion.chunk","created":0,"model":"unknown","choices":[],"error":{"code":400,"message":"bad request"}}"#;
    let r = run_with(sse_response(&format!("data: {err}\n\n")), true);
    let d = describe(&r);
    assert_eq!(r.code, Some(1), "{d}");
    assert_eq!(r.posts, 1, "an in-stream 400 is not retried: {d}");
}

/// A reply that calls the `sub_agent` tool once.
fn sub_agent_call_body() -> String {
    format!(
        "{}\n\n{}\n\ndata: [DONE]\n\n",
        chunk(
            r#"{"role":"assistant","tool_calls":[{"index":0,"id":"call_1","type":"function","function":{"name":"sub_agent","arguments":"{\"task\":\"say pong\"}"}}]}"#,
            "null"
        ),
        chunk("{}", r#""tool_calls""#)
    )
}

/// A sub-agent's provider gets the same wrapper as the main agent (#1374):
/// the sub-agent's first POST gets a pre-stream 502 and that same request is
/// retried. Before the fix `sub_agent_tool_for` built a bare provider, the
/// 502 was terminal for the sub-agent and the server saw 3 POSTs, not 4.
/// Requests are told apart by the sub-agent's system prompt in the body.
#[test]
fn sub_agent_retries_a_pre_stream_502_per_call() {
    use std::sync::Mutex;
    let sub_posts = Arc::new(Mutex::new(Vec::<usize>::new()));
    let seen = Arc::clone(&sub_posts);
    let parent_posts = Arc::new(AtomicUsize::new(0));
    let parents = Arc::clone(&parent_posts);
    let stub = start_scripted_stub(move |n, body| {
        if body.contains("You are a focused sub-agent") {
            let mut subs = seen.lock().unwrap();
            subs.push(n);
            if subs.len() == 1 {
                status_response("502 Bad Gateway")
            } else {
                sse_response(&pong_body())
            }
        } else if parents.fetch_add(1, Ordering::SeqCst) == 0 {
            sse_response(&sub_agent_call_body())
        } else {
            sse_response(&pong_body())
        }
    });
    let r = run_stub(stub, true, None);
    let d = describe(&r);
    let subs = sub_posts.lock().unwrap().clone();
    assert_eq!(
        subs.len(),
        2,
        "the sub-agent's 502 was retried (sub-agent POSTs at {subs:?}): {d}"
    );
    assert_eq!(parent_posts.load(Ordering::SeqCst), 2, "{d}");
    assert_eq!(r.posts, 4, "{d}");
    assert_eq!(r.code, Some(0), "{d}");
}

// ---- #1374 shape 4: a 404 after the same model answered is retried (Day 298) ----

/// OpenRouter's answer when every endpoint its allow-list permits is
/// filtered out (Runta job 0d4abb33, turn 62): the id is valid, the host blinked.
const OPENROUTER_NO_PROVIDERS_404: &str = r#"{"error":{"message":"No allowed providers are available for the selected model.","code":404}}"#;

/// A `404` carrying OpenRouter's JSON body.
fn not_found_response() -> String {
    format!(
        "HTTP/1.1 404 Not Found\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{}",
        OPENROUTER_NO_PROVIDERS_404.len(),
        OPENROUTER_NO_PROVIDERS_404
    )
}

/// A reply that calls the read-only `list_files` tool once, so the model
/// is asked again (a second call to the same wrapper).
fn list_files_call_body() -> String {
    format!(
        "{}\n\n{}\n\ndata: [DONE]\n\n",
        chunk(
            r#"{"role":"assistant","tool_calls":[{"index":0,"id":"call_1","type":"function","function":{"name":"list_files","arguments":"{\"path\":\".\"}"}}]}"#,
            "null"
        ),
        chunk("{}", r#""tool_calls""#)
    )
}

/// A 404 on the very first call is a wrong model id or a wrong allow-list:
/// final, one request on the wire, no retry.
#[test]
fn a_first_call_404_stays_final() {
    let r = run_stub(start_scripted_stub(|_, _| not_found_response()), true, None);
    let d = describe(&r);
    assert_eq!(r.code, Some(1), "{d}");
    assert_eq!(r.posts, 1, "a first-call 404 is not retried: {d}");
    assert!(
        !events(&r)
            .iter()
            .any(|e| e.get("type").and_then(|t| t.as_str()) == Some("providerRetry")),
        "a first-call 404 announced a retry: {d}"
    );
}

/// The same model already answered (call 1, a tool call), so a 404 on
/// call 2 is the one allowed host blinking: retried per call, and call 3
/// answers.
fn a_404_after_an_answer(stream_json: bool) -> Run {
    let stub = start_scripted_stub(|n, _| match n {
        0 => sse_response(&list_files_call_body()),
        1 => not_found_response(),
        _ => sse_response(&pong_body()),
    });
    run_stub(stub, stream_json, None)
}

#[test]
fn a_404_after_the_model_answered_is_retried() {
    let r = a_404_after_an_answer(true);
    let d = describe(&r);
    assert_eq!(r.code, Some(0), "{d}");
    assert_eq!(r.posts, 3, "answer, 404, retried answer: {d}");
    let evs = events(&r);
    let retry = evs
        .iter()
        .find(|e| e.get("type").and_then(|t| t.as_str()) == Some("providerRetry"))
        .unwrap_or_else(|| panic!("no providerRetry event on the wire: {d}"));
    assert!(
        retry["error"].as_str().unwrap_or_default().contains("404"),
        "the retry event names the 404 it retried: {retry}"
    );
    assert!(r.stdout.contains("pong"), "{d}");
}

#[test]
fn text_mode_retries_a_404_after_the_model_answered() {
    let r = a_404_after_an_answer(false);
    let d = describe(&r);
    assert_eq!(r.code, Some(0), "{d}");
    assert_eq!(r.posts, 3, "{d}");
    assert!(r.stdout.contains("pong"), "{d}");
    assert!(
        r.stderr.contains('⟳'),
        "the per-call retry is announced: {d}"
    );
}

/// Cost of being wrong (the model really was removed mid-session): the
/// retry budget is spent, then the same 404 ends the run as before.
#[test]
fn a_404_that_persists_after_an_answer_still_ends_the_run() {
    let stub = start_scripted_stub(|n, _| match n {
        0 => sse_response(&list_files_call_body()),
        _ => not_found_response(),
    });
    let r = run_stub(stub, false, None);
    let d = describe(&r);
    assert_eq!(r.code, Some(1), "{d}");
    assert!(r.posts > 2 && r.posts <= 6, "a bounded per-call retry: {d}");
    assert!(
        r.stderr.contains("HTTP 404"),
        "the 404 is what the user reads: {d}"
    );
}
