//! #1287, llama.cpp slice, at the wire: with no `--context-window` and no
//! `--max-tokens`, yoyo asks an OpenAI-compatible server it has no preset for
//! for its loaded context (`GET <root>/v1/props`, then `<root>/props`,
//! reading `default_generation_settings.n_ctx`) and sizes the output cap from
//! it exactly as a user-given window does: a quarter, at most 32000, never
//! below the 4096 guess.
//!
//! Each row runs the built binary with a cleared environment and a temp HOME
//! against a stub that records every request line (and the props request's
//! headers) and answers POSTs with a minimal Chat Completions stream. The cap
//! is read from the recorded request body, so a probe that never ran shows
//! up as 4096 on the wire, not as a parse miss.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

fn sse_reply(finish_reason: &str) -> String {
    format!(
        "data: {{\"id\":\"c\",\"object\":\"chat.completion.chunk\",\"choices\":[{{\"index\":0,\"delta\":{{\"role\":\"assistant\",\"content\":\"ok\"}},\"finish_reason\":null}}]}}\n\n\
data: {{\"id\":\"c\",\"object\":\"chat.completion.chunk\",\"choices\":[{{\"index\":0,\"delta\":{{}},\"finish_reason\":\"{finish_reason}\"}}],\"usage\":{{\"prompt_tokens\":1,\"completion_tokens\":1,\"total_tokens\":2}}}}\n\n\
data: [DONE]\n\n"
    )
}

/// The real llama.cpp `/props` shape (trimmed): `n_ctx` sits directly under
/// `default_generation_settings`, beside fields yoyo must ignore.
fn props_body(n_ctx: u64) -> String {
    format!(
        "{{\"default_generation_settings\":{{\"n_ctx\":{n_ctx},\"params\":{{\"n_predict\":-1,\"temperature\":0.8}}}},\
\"total_slots\":1,\"model_path\":\"/models/zz.gguf\",\"chat_template\":\"{{{{ x }}}}\"}}"
    )
}

#[derive(Default, Clone)]
struct Seen {
    /// Every request line, in arrival order ("GET /v1/props HTTP/1.1").
    lines: Vec<String>,
    /// Headers of every props request, lowercased names.
    props_headers: Vec<Vec<(String, String)>>,
    /// Headers of every POST, lowercased names.
    post_headers: Vec<Vec<(String, String)>>,
    /// Every POST body.
    posts: Vec<String>,
}

/// A stub on 127.0.0.1:0. `props` maps a GET path to the n_ctx it answers;
/// any other GET is a 404.
fn start_stub(props: &'static [(&'static str, u64)]) -> (u16, Arc<Mutex<Seen>>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind stub");
    let port = listener.local_addr().unwrap().port();
    let seen = Arc::new(Mutex::new(Seen::default()));
    let store = Arc::clone(&seen);
    let reply = sse_reply("stop");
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
            let mut headers = Vec::new();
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
                    headers.push((k.trim().to_ascii_lowercase(), v.trim().to_string()));
                }
            }
            let mut body = vec![0u8; content_length];
            let _ = reader.read_exact(&mut body);
            let line = request_line.trim_end().to_string();
            let path = line.split_whitespace().nth(1).unwrap_or("").to_string();
            let resp = if line.starts_with("POST") {
                store
                    .lock()
                    .unwrap()
                    .posts
                    .push(String::from_utf8_lossy(&body).into_owned());
                format!(
                    "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{}",
                    reply.len(),
                    reply
                )
            } else if let Some((_, n)) = props.iter().find(|(p, _)| *p == path) {
                let b = props_body(*n);
                format!(
                    "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{}",
                    b.len(),
                    b
                )
            } else {
                let b = "{\"error\":{\"code\":404,\"message\":\"File Not Found\"}}";
                format!(
                    "HTTP/1.1 404 Not Found\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{}",
                    b.len(),
                    b
                )
            };
            {
                let mut s = store.lock().unwrap();
                if path.ends_with("props") {
                    s.props_headers.push(headers);
                } else if line.starts_with("POST") {
                    s.post_headers.push(headers);
                }
                s.lines.push(line);
            }
            let _ = stream.write_all(resp.as_bytes());
            let _ = stream.flush();
        }
    });
    (port, seen)
}

struct Run {
    seen: Seen,
    stderr: String,
    exit: Option<i32>,
}

impl Run {
    fn ctx(&self) -> String {
        format!(
            "exit={:?}\nrequest lines: {:?}\nstderr:\n{}\nposts:\n{}",
            self.exit,
            self.seen.lines,
            self.stderr,
            self.seen.posts.join("\n---\n")
        )
    }

    fn max_tokens(&self) -> serde_json::Value {
        let ctx = self.ctx();
        let body = self
            .seen
            .posts
            .first()
            .unwrap_or_else(|| panic!("yoyo never reached the stub\n{ctx}"));
        let req: serde_json::Value = serde_json::from_str(body)
            .unwrap_or_else(|e| panic!("request body is not JSON ({e})\n{ctx}"));
        assert!(
            req["messages"].is_array(),
            "not a Chat Completions body\n{ctx}"
        );
        if req.get("max_completion_tokens").is_some() {
            req["max_completion_tokens"].clone()
        } else {
            req["max_tokens"].clone()
        }
    }

    fn props_requests(&self) -> Vec<&String> {
        self.seen
            .lines
            .iter()
            .filter(|l| l.contains("props"))
            .collect()
    }
}

fn run(props: &'static [(&'static str, u64)], extra: &[&str]) -> Run {
    let tmp = tempfile::tempdir().expect("tempdir");
    let proj = tmp.path().join("proj");
    let home = tmp.path().join("home");
    std::fs::create_dir_all(&proj).unwrap();
    std::fs::create_dir_all(&home).unwrap();
    run_in(&proj, &home, "custom", props, extra)
}

fn run_in(
    proj: &Path,
    home: &Path,
    provider: &str,
    props: &'static [(&'static str, u64)],
    extra: &[&str],
) -> Run {
    let (port, seen) = start_stub(props);
    let base_url = format!("http://127.0.0.1:{port}/v1");
    let mut args: Vec<&str> = vec![
        "--provider",
        provider,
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
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap_or_default())
        .env("HOME", home)
        .env("XDG_CONFIG_HOME", home.join(".config"))
        .env("XDG_DATA_HOME", home.join(".local/share"))
        .env("XDG_STATE_HOME", home.join(".local/state"))
        .env("XDG_CACHE_HOME", home.join(".cache"))
        .env("OPENAI_API_KEY", "dummy-test-key")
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
    let seen = seen.lock().unwrap().clone();
    Run {
        seen,
        stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
        exit: out.status.code(),
    }
}

/// Row (a): `/v1/props` answers n_ctx 32768, so the cap is a quarter of it,
/// and the probe carried the same bearer key the chat request does.
#[test]
fn a_v1_props_window_sizes_max_tokens() {
    let run = run(&[("/v1/props", 32768)], &[]);
    let ctx = run.ctx();
    assert_eq!(run.max_tokens(), serde_json::json!(8192), "{ctx}");
    assert_eq!(
        run.props_requests().first().map(|s| s.as_str()),
        Some("GET /v1/props HTTP/1.1"),
        "{ctx}"
    );
    // The probe sends exactly the auth header the chat request to this host
    // sends (custom's own key, whatever the arm resolves it to).
    let auth = |hs: &Vec<(String, String)>| {
        hs.iter()
            .find(|(k, _)| k == "authorization")
            .map(|(_, v)| v.clone())
    };
    let chat_auth = auth(&run.seen.post_headers[0]);
    assert!(chat_auth.is_some(), "{ctx}");
    assert_eq!(auth(&run.seen.props_headers[0]), chat_auth, "{ctx}");
}

/// Row (b): older llama.cpp serves only `/props`; 404 on `/v1/props` falls
/// through to it, and a big window hits the 32000 ceiling.
#[test]
fn b_root_props_is_tried_after_a_v1_404() {
    let run = run(&[("/props", 131072)], &[]);
    let ctx = run.ctx();
    assert_eq!(run.max_tokens(), serde_json::json!(32000), "{ctx}");
    assert_eq!(
        run.props_requests(),
        vec!["GET /v1/props HTTP/1.1", "GET /props HTTP/1.1"],
        "{ctx}"
    );
}

/// Row (c): a server with no props endpoint (Ollama, vLLM, a gateway) leaves
/// today's behaviour unchanged: the 4096 guess, nothing printed about it.
#[test]
fn c_no_props_keeps_the_blind_guess() {
    let run = run(&[], &[]);
    let ctx = run.ctx();
    assert_eq!(run.max_tokens(), serde_json::json!(4096), "{ctx}");
    assert!(
        !run.stderr.contains("props"),
        "a failed probe must be silent\n{ctx}"
    );
    assert!(
        !run.stderr.contains("n_ctx"),
        "a failed probe must be silent\n{ctx}"
    );
}

/// Row (d): a user cap wins and the server is not asked at all.
#[test]
fn d_a_user_max_tokens_skips_the_probe() {
    let run = run(&[("/v1/props", 32768)], &["--max-tokens", "1234"]);
    let ctx = run.ctx();
    assert_eq!(run.max_tokens(), serde_json::json!(1234), "{ctx}");
    assert!(run.props_requests().is_empty(), "probe ran\n{ctx}");
}

/// Row (e): a user window wins and the server is not asked at all.
#[test]
fn e_a_user_context_window_skips_the_probe() {
    let run = run(&[("/v1/props", 32768)], &["--context-window", "131072"]);
    let ctx = run.ctx();
    assert_eq!(run.max_tokens(), serde_json::json!(32000), "{ctx}");
    assert!(run.props_requests().is_empty(), "probe ran\n{ctx}");
}

/// Row (g): on the openai arm behind --base-url (which, unlike custom,
/// warns about an id with no preset) the startup note credits the server.
#[test]
fn g_the_guessed_limits_note_names_the_server_window() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let proj = tmp.path().join("proj");
    let home = tmp.path().join("home");
    std::fs::create_dir_all(&proj).unwrap();
    std::fs::create_dir_all(&home).unwrap();
    let run = run_in(&proj, &home, "openai", &[("/v1/props", 32768)], &[]);
    let ctx = run.ctx();
    assert_eq!(run.max_tokens(), serde_json::json!(8192), "{ctx}");
    assert!(
        run.stderr.contains(
            "max_tokens = 8192, sized from the server's reported context (n_ctx = 32768;"
        ),
        "{ctx}"
    );
    assert!(
        !run.stderr.contains("sized from your context window"),
        "{ctx}"
    );
}

/// Row (f): a reply cut at the probed cap names the server as the source,
/// never "your context window".
#[test]
fn f_a_cut_names_the_server_window() {
    let (port, seen) = start_cut_stub();
    let tmp = tempfile::tempdir().expect("tempdir");
    let home = tmp.path().join("home");
    std::fs::create_dir_all(&home).unwrap();
    let base_url = format!("http://127.0.0.1:{port}/v1");
    let out = Command::new(env!("CARGO_BIN_EXE_yoyo"))
        .args([
            "--provider",
            "custom",
            "--model",
            "zz-local-reasoner",
            "--base-url",
            &base_url,
            "--max-turns",
            "1",
            "-p",
            "hi",
        ])
        .current_dir(tmp.path())
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap_or_default())
        .env("HOME", &home)
        .env("XDG_CONFIG_HOME", home.join(".config"))
        .env("OPENAI_API_KEY", "dummy-test-key")
        .env("NO_COLOR", "1")
        .stdin(Stdio::null())
        .output()
        .expect("run yoyo");
    let stderr = String::from_utf8_lossy(&out.stderr);
    let lines = seen.lock().unwrap().clone();
    let ctx = format!("lines={lines:?}\nstderr:\n{stderr}");
    assert!(
        stderr.contains(
            "max_tokens = 8192, sized from the server's reported context (n_ctx = 32768)"
        ),
        "{ctx}"
    );
    assert!(!stderr.contains("sized from your context window"), "{ctx}");
}

/// Answers `/v1/props` with 32768 and every POST with a `length` stop.
fn start_cut_stub() -> (u16, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind stub");
    let port = listener.local_addr().unwrap().port();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let store = Arc::clone(&seen);
    let reply = sse_reply("length");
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
            let line = request_line.trim_end().to_string();
            store.lock().unwrap().push(line.clone());
            let (status, ctype, b) = if line.starts_with("POST") {
                ("200 OK", "text/event-stream", reply.clone())
            } else if line.starts_with("GET /v1/props ") {
                ("200 OK", "application/json", props_body(32768))
            } else {
                ("404 Not Found", "application/json", "{}".to_string())
            };
            let resp = format!(
                "HTTP/1.1 {status}\r\ncontent-type: {ctype}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{b}",
                b.len()
            );
            let _ = stream.write_all(resp.as_bytes());
            let _ = stream.flush();
        }
    });
    (port, seen)
}
