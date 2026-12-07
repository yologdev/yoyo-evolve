//! #1287 at the wire: the `max_tokens` yoyo sends for an OpenAI-compatible
//! model with no preset (provider `custom`, the LM Studio / llama.cpp / any
//! base_url route), and what the output-limit note says when a reply hits it.
//!
//! Rows:
//! (a) `--context-window 131072`, no `--max-tokens` -> 32000 (a quarter of the
//!     window, capped at 32000) goes out.
//! (b) no window, no `--max-tokens` -> yoagent's blind 4096 goes out, as before.
//! (c) a user `--max-tokens` always wins over the window.
//! (d) a reply cut at the window-sized cap: the note names that cap and does
//!     not call it "the model's default".
//! (e) a reply cut at the blind guess: the note names both fixes.
//!
//! Row (b) is also the control for (a): the stub reads the same field, so a
//! derivation that never ran shows up as 4096, not as a parse miss.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

/// A minimal Chat Completions SSE reply ending with `finish_reason`.
fn sse_reply(finish_reason: &str) -> String {
    format!(
        "data: {{\"id\":\"c\",\"object\":\"chat.completion.chunk\",\"choices\":[{{\"index\":0,\"delta\":{{\"role\":\"assistant\",\"content\":\"ok\"}},\"finish_reason\":null}}]}}\n\n\
data: {{\"id\":\"c\",\"object\":\"chat.completion.chunk\",\"choices\":[{{\"index\":0,\"delta\":{{}},\"finish_reason\":\"{finish_reason}\"}}],\"usage\":{{\"prompt_tokens\":1,\"completion_tokens\":1,\"total_tokens\":2}}}}\n\n\
data: [DONE]\n\n"
    )
}

/// A stub on 127.0.0.1:0 that records every POST body and answers each with
/// [`sse_reply`] ending in `finish_reason`.
fn start_capturing_stub(finish_reason: &str) -> (u16, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind stub");
    let port = listener.local_addr().unwrap().port();
    let posts = Arc::new(Mutex::new(Vec::new()));
    let store = Arc::clone(&posts);
    let reply = sse_reply(finish_reason);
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
                store
                    .lock()
                    .unwrap()
                    .push(String::from_utf8_lossy(&body).into_owned());
            }
            let resp = format!(
                "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\ncache-control: no-cache\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{}",
                reply.len(),
                reply
            );
            let _ = stream.write_all(resp.as_bytes());
            let _ = stream.flush();
        }
    });
    (port, posts)
}

struct Run {
    posts: Vec<String>,
    stderr: String,
    exit: Option<i32>,
}

impl Run {
    fn ctx(&self) -> String {
        format!(
            "posts={} exit={:?}\nstderr:\n{}\nrequests:\n{}",
            self.posts.len(),
            self.exit,
            self.stderr,
            self.posts.join("\n---\n")
        )
    }

    /// The first request's output cap, whichever field the arm uses.
    fn max_tokens(&self) -> serde_json::Value {
        let ctx = self.ctx();
        let body = self
            .posts
            .first()
            .unwrap_or_else(|| panic!("yoyo never reached the stub\n{ctx}"));
        let req: serde_json::Value = serde_json::from_str(body)
            .unwrap_or_else(|e| panic!("request body is not JSON ({e})\n{ctx}"));
        assert!(
            req["messages"].is_array(),
            "request body has no `messages`; not a Chat Completions body\n{ctx}"
        );
        if req.get("max_completion_tokens").is_some() {
            req["max_completion_tokens"].clone()
        } else {
            req["max_tokens"].clone()
        }
    }
}

fn run_custom(finish_reason: &str, extra: &[&str]) -> Run {
    let tmp = tempfile::tempdir().expect("tempdir");
    let proj = tmp.path().join("proj");
    let home = tmp.path().join("home");
    std::fs::create_dir_all(&proj).unwrap();
    std::fs::create_dir_all(&home).unwrap();
    run_in(&proj, &home, finish_reason, extra)
}

fn run_in(proj: &Path, home: &Path, finish_reason: &str, extra: &[&str]) -> Run {
    let (port, posts) = start_capturing_stub(finish_reason);
    let base_url = format!("http://127.0.0.1:{port}/v1");
    let mut args: Vec<&str> = vec![
        "--provider",
        "custom",
        "--model",
        "zz-local-reasoner",
        "--base-url",
        &base_url,
        "--max-turns",
        "1",
    ];
    args.extend_from_slice(extra);
    args.extend_from_slice(&["-p", "hi"]);
    let mut child = Command::new(env!("CARGO_BIN_EXE_yoyo"))
        .args(&args)
        .current_dir(proj)
        .env("HOME", home)
        .env("XDG_CONFIG_HOME", home.join(".config"))
        .env("XDG_DATA_HOME", home.join(".local/share"))
        .env("XDG_STATE_HOME", home.join(".local/state"))
        .env("XDG_CACHE_HOME", home.join(".cache"))
        .env("OPENAI_API_KEY", "dummy-test-key")
        .env_remove("API_KEY")
        .env_remove("ANTHROPIC_API_KEY")
        .env_remove("DEEPSEEK_API_KEY")
        .env_remove("MODEL")
        .env_remove("YOYO_AUDIT")
        .env_remove("YOYO_RESTRICTED")
        .env("NO_COLOR", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn yoyo");
    let deadline = Instant::now() + Duration::from_secs(60);
    while child.try_wait().unwrap().is_none() {
        if Instant::now() > deadline {
            let _ = child.kill();
            break;
        }
        thread::sleep(Duration::from_millis(50));
    }
    let out = child.wait_with_output().unwrap();
    let posts = posts.lock().unwrap().clone();
    Run {
        posts,
        stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
        exit: out.status.code(),
    }
}

/// Row (a): a user window sizes the cap.
#[test]
fn a_user_window_sizes_max_tokens_on_the_wire() {
    let run = run_custom("stop", &["--context-window", "131072"]);
    assert_eq!(
        run.max_tokens(),
        serde_json::json!(32000),
        "--context-window 131072 did not size max_tokens\n{}",
        run.ctx()
    );
    let run = run_custom("stop", &["--context-window", "32768"]);
    assert_eq!(run.max_tokens(), serde_json::json!(8192), "{}", run.ctx());
}

/// Row (b): no window keeps the blind guess (the control for row (a)).
#[test]
fn no_window_keeps_the_blind_guess_on_the_wire() {
    let run = run_custom("stop", &[]);
    assert_eq!(run.max_tokens(), serde_json::json!(4096), "{}", run.ctx());
}

/// Row (c): a user cap always wins.
#[test]
fn a_user_max_tokens_beats_the_window() {
    let run = run_custom(
        "stop",
        &["--context-window", "131072", "--max-tokens", "1000"],
    );
    assert_eq!(run.max_tokens(), serde_json::json!(1000), "{}", run.ctx());
}

/// Row (d): a cut at the window-sized cap names it, and still fails the run
/// (#1026: only a cap the user set by `--max-tokens` is a chosen end).
#[test]
fn a_cut_at_the_window_sized_cap_says_so() {
    let run = run_custom("length", &["--context-window", "131072"]);
    let ctx = run.ctx();
    // The note's number must be the one on the wire, not only the record.
    assert_eq!(run.max_tokens(), serde_json::json!(32000), "{ctx}");
    assert!(
        run.stderr.contains(
            "reply stopped at the output limit (max_tokens = 32000, sized from your context window"
        ),
        "{ctx}"
    );
    assert!(
        !run.stderr.contains("the model's default max_tokens"),
        "{ctx}"
    );
    assert_ne!(
        run.exit,
        Some(0),
        "an unchosen cap must still fail the run\n{ctx}"
    );
}

/// Row (e): a cut at the blind guess names both fixes.
#[test]
fn a_cut_at_the_blind_guess_names_both_fixes() {
    let run = run_custom("length", &[]);
    let ctx = run.ctx();
    assert!(
        run.stderr
            .contains("(max_tokens = 4096, a guess: no preset is known for this model)"),
        "{ctx}"
    );
    assert!(
        run.stderr
            .contains("raise --max-tokens, or give --context-window and yoyo sizes the output"),
        "{ctx}"
    );
}
