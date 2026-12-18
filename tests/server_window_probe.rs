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
    /// Every POST body, except Ollama's load call.
    posts: Vec<String>,
    /// Every `POST /api/generate` body (Ollama's load call), apart from the
    /// chat posts so `Run::max_tokens` still reads the chat request.
    loads: Vec<String>,
}

/// A stub on 127.0.0.1:0 that answers each GET path in `routes` with its
/// JSON body; any other GET is a 404. With `ps_after_load` set it is also a
/// cold Ollama: `GET /api/ps` answers its route until a `POST /api/generate`
/// (Ollama's load call, answered with Ollama's documented load reply) has
/// arrived, and `ps_after_load` from then on.
fn start_stub(
    routes: Vec<(String, String)>,
    ps_after_load: Option<String>,
) -> (u16, Arc<Mutex<Seen>>) {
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
            let loaded = !store.lock().unwrap().loads.is_empty();
            let resp = if line.starts_with("POST /api/generate ") {
                store
                    .lock()
                    .unwrap()
                    .loads
                    .push(String::from_utf8_lossy(&body).into_owned());
                let b = "{\"model\":\"zz-local-reasoner\",\"created_at\":\"2026-12-18T08:55:00Z\",\"response\":\"\",\"done\":true}";
                format!(
                    "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{}",
                    b.len(),
                    b
                )
            } else if let (true, "/api/ps", Some(b)) = (loaded, path.as_str(), &ps_after_load) {
                format!(
                    "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{}",
                    b.len(),
                    b
                )
            } else if line.starts_with("POST") {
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
            } else if let Some((_, b)) = routes.iter().find(|(p, _)| *p == path) {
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
                if path.ends_with("props") || path == "/api/ps" {
                    s.props_headers.push(headers);
                } else if line.starts_with("POST") && path != "/api/generate" {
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
    let routes = props
        .iter()
        .map(|(p, n)| (p.to_string(), props_body(*n)))
        .collect();
    run_routes(proj, home, provider, "zz-local-reasoner", routes, extra)
}

fn run_routes(
    proj: &Path,
    home: &Path,
    provider: &str,
    model: &str,
    routes: Vec<(String, String)>,
    extra: &[&str],
) -> Run {
    run_stub(proj, home, provider, model, (routes, None), extra, true)
}

/// The run itself: `one_shot` passes the prompt with `-p`; otherwise it is
/// piped on stdin (piped mode, which like the REPL is not `-p`).
fn run_stub(
    proj: &Path,
    home: &Path,
    provider: &str,
    model: &str,
    (routes, ps_after_load): (Vec<(String, String)>, Option<String>),
    extra: &[&str],
    one_shot: bool,
) -> Run {
    let (port, seen) = start_stub(routes, ps_after_load);
    let base_url = format!("http://127.0.0.1:{port}/v1");
    let mut args: Vec<&str> = vec![
        "--provider",
        provider,
        "--model",
        model,
        "--base-url",
        &base_url,
        "--max-turns",
        "1",
    ];
    args.extend_from_slice(extra);
    if one_shot {
        args.extend_from_slice(&["-p", "hi"]);
    }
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
        .stdin(if one_shot {
            Stdio::null()
        } else {
            Stdio::piped()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn yoyo");
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(b"hi");
    }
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
    let (stderr, ctx) = run_cut("custom");
    assert!(
        stderr.contains(
            "max_tokens = 8192, sized from the server's reported context (n_ctx = 32768)"
        ),
        "{ctx}"
    );
    assert!(!stderr.contains("sized from your context window"), "{ctx}");
}

/// Row (f) on the ollama arm: the note quotes Ollama's own field name
/// (`context_length`), not llama.cpp's `n_ctx`.
#[test]
fn f_ollama_a_cut_names_context_length() {
    let (stderr, ctx) = run_cut("ollama");
    assert!(
        stderr.contains(
            "max_tokens = 8192, sized from the server's reported context (context_length = 32768)"
        ),
        "{ctx}"
    );
    assert!(!stderr.contains("n_ctx"), "{ctx}");
}

/// One prompt against [`start_cut_stub`] on `provider`: (stderr, context).
fn run_cut(provider: &str) -> (String, String) {
    let (port, seen) = start_cut_stub();
    let tmp = tempfile::tempdir().expect("tempdir");
    let home = tmp.path().join("home");
    std::fs::create_dir_all(&home).unwrap();
    let base_url = format!("http://127.0.0.1:{port}/v1");
    let out = Command::new(env!("CARGO_BIN_EXE_yoyo"))
        .args([
            "--provider",
            provider,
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
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    let lines = seen.lock().unwrap().clone();
    let ctx = format!("lines={lines:?}\nstderr:\n{stderr}");
    (stderr, ctx)
}

/// Answers `/v1/props` (llama.cpp) and `/api/ps` (Ollama, with
/// `zz-local-reasoner:latest` loaded) with a 32768 window, and every POST
/// with a `length` stop.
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
            } else if line.starts_with("GET /api/ps ") {
                (
                    "200 OK",
                    "application/json",
                    ollama_ps_body(&[("zz-local-reasoner:latest", 32768)]),
                )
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

/// The shape of Ollama's `GET /api/ps` (trimmed from a real reply): one
/// entry per model currently loaded, `context_length` being the window it
/// was loaded with (not the trained maximum `/api/show` reports).
fn ollama_ps_body(entries: &[(&str, u64)]) -> String {
    let models: Vec<String> = entries
        .iter()
        .map(|(name, n)| {
            format!(
                "{{\"name\":\"{name}\",\"model\":\"{name}\",\"size\":6654289920,\
\"digest\":\"500a1f0\",\"details\":{{\"format\":\"gguf\",\"family\":\"qwen3\"}},\
\"expires_at\":\"2026-12-15T21:30:00Z\",\"size_vram\":6654289920,\"context_length\":{n}}}"
            )
        })
        .collect();
    format!("{{\"models\":[{}]}}", models.join(","))
}

fn run_ollama(model: &str, ps: String, extra: &[&str]) -> Run {
    let tmp = tempfile::tempdir().expect("tempdir");
    let proj = tmp.path().join("proj");
    let home = tmp.path().join("home");
    std::fs::create_dir_all(&proj).unwrap();
    std::fs::create_dir_all(&home).unwrap();
    run_routes(
        &proj,
        &home,
        "ollama",
        model,
        vec![("/api/ps".to_string(), ps)],
        extra,
    )
}

fn ps_requests(run: &Run) -> Vec<&String> {
    run.seen
        .lines
        .iter()
        .filter(|l| l.contains("/api/"))
        .collect()
}

/// Ollama slice, loaded row: the configured model (no tag) is loaded as
/// `zz-local-reasoner:latest` with a 40960 window, so the cap is a quarter
/// of it, and only `/api/ps` was asked (never `/api/show` or a load).
#[test]
fn ollama_loaded_model_window_sizes_max_tokens() {
    let ps = ollama_ps_body(&[("other:7b", 8192), ("zz-local-reasoner:latest", 40960)]);
    let run = run_ollama("zz-local-reasoner", ps, &[]);
    let ctx = run.ctx();
    assert_eq!(run.max_tokens(), serde_json::json!(10240), "{ctx}");
    assert_eq!(
        ps_requests(&run),
        vec!["GET /api/ps HTTP/1.1"],
        "only /api/ps may be asked\n{ctx}"
    );
    assert!(run.props_requests().is_empty(), "{ctx}");
}

/// Ollama slice, cold row: nothing is loaded (`models: []`), and here it
/// stays unlisted even after the load call (Day 293: a `-p` run now sends
/// one), so nothing is recorded and the 4096 guess goes out as before;
/// silent. Superseded: until Day 293 this row asserted `/api/ps` was the
/// only `/api/` request; a cold `-p` run now also loads, then reads again.
#[test]
fn ollama_cold_server_keeps_the_blind_guess() {
    let run = run_ollama("zz-local-reasoner", ollama_ps_body(&[]), &[]);
    let ctx = run.ctx();
    assert_eq!(run.max_tokens(), serde_json::json!(4096), "{ctx}");
    assert_eq!(
        ps_requests(&run),
        vec![
            "GET /api/ps HTTP/1.1",
            "POST /api/generate HTTP/1.1",
            "GET /api/ps HTTP/1.1"
        ],
        "{ctx}"
    );
    assert!(!run.stderr.contains("context_length"), "{ctx}");
}

/// A cold Ollama on the run's arm: `/api/ps` lists nothing until the model
/// is loaded, then the model with a 40960 window.
fn run_cold_ollama(extra: &[&str], one_shot: bool) -> Run {
    let tmp = tempfile::tempdir().expect("tempdir");
    let proj = tmp.path().join("proj");
    let home = tmp.path().join("home");
    std::fs::create_dir_all(&proj).unwrap();
    std::fs::create_dir_all(&home).unwrap();
    let cold = vec![("/api/ps".to_string(), ollama_ps_body(&[]))];
    let warm = ollama_ps_body(&[("zz-local-reasoner:latest", 40960)]);
    run_stub(
        &proj,
        &home,
        "ollama",
        "zz-local-reasoner",
        (cold, Some(warm)),
        extra,
        one_shot,
    )
}

/// #1287 cold Ollama, `-p`: the model is loaded before the first request
/// (Ollama's documented load call: the model id, no prompt), `/api/ps` is
/// read again, and the chat request goes out with the window-sized cap (a
/// quarter of 40960), not the 4096 guess.
#[test]
fn ollama_cold_one_shot_loads_the_model_then_sizes_max_tokens() {
    let run = run_cold_ollama(&[], true);
    let ctx = run.ctx();
    assert_eq!(run.max_tokens(), serde_json::json!(10240), "{ctx}");
    assert_eq!(
        ps_requests(&run),
        vec![
            "GET /api/ps HTTP/1.1",
            "POST /api/generate HTTP/1.1",
            "GET /api/ps HTTP/1.1"
        ],
        "{ctx}"
    );
    assert_eq!(run.seen.loads.len(), 1, "{ctx}");
    let load: serde_json::Value = serde_json::from_str(&run.seen.loads[0])
        .unwrap_or_else(|e| panic!("load body is not JSON ({e})\n{ctx}"));
    assert_eq!(load["model"], "zz-local-reasoner", "{ctx}");
    assert!(load.get("prompt").is_none(), "a load has no prompt\n{ctx}");
    // The chat request was sent after the load, never before it.
    let chat_at = run
        .seen
        .lines
        .iter()
        .position(|l| l.starts_with("POST /v1/"));
    let load_at = run
        .seen
        .lines
        .iter()
        .position(|l| l.starts_with("POST /api/generate"));
    assert!(load_at < chat_at, "{ctx}");
}

/// The same cold server, not `-p` (the prompt piped on stdin; the REPL takes
/// the same not-one-shot path): no load is ever sent, `/api/ps` once, the
/// guess stays.
#[test]
fn ollama_cold_without_dash_p_sends_no_load() {
    let run = run_cold_ollama(&[], false);
    let ctx = run.ctx();
    assert!(run.seen.loads.is_empty(), "a non -p run loaded\n{ctx}");
    assert_eq!(ps_requests(&run), vec!["GET /api/ps HTTP/1.1"], "{ctx}");
    assert_eq!(run.max_tokens(), serde_json::json!(4096), "{ctx}");
}

/// A user window skips the probe, so a cold `-p` run sends no load either.
#[test]
fn ollama_cold_user_context_window_sends_no_load() {
    let run = run_cold_ollama(&["--context-window", "65536"], true);
    let ctx = run.ctx();
    assert!(run.seen.loads.is_empty(), "{ctx}");
    assert!(ps_requests(&run).is_empty(), "probe ran\n{ctx}");
    assert_eq!(run.max_tokens(), serde_json::json!(16384), "{ctx}");
}

/// Ollama slice: a different model loaded is not this model's window.
#[test]
fn ollama_other_model_loaded_keeps_the_blind_guess() {
    let ps = ollama_ps_body(&[("zz-local-reasoner:14b", 40960)]);
    let run = run_ollama("zz-local-reasoner", ps, &[]);
    let ctx = run.ctx();
    assert_eq!(run.max_tokens(), serde_json::json!(4096), "{ctx}");
}

/// Ollama slice: a user window skips the probe on this arm too.
#[test]
fn ollama_user_context_window_skips_the_probe() {
    let ps = ollama_ps_body(&[("zz-local-reasoner:latest", 40960)]);
    let run = run_ollama("zz-local-reasoner", ps, &["--context-window", "65536"]);
    let ctx = run.ctx();
    assert!(ps_requests(&run).is_empty(), "probe ran\n{ctx}");
    // The user's window, not the server's 40960: a quarter of 65536.
    assert_eq!(run.max_tokens(), serde_json::json!(16384), "{ctx}");
}

/// LM Studio v1 `GET /api/v1/models` (shape from lmstudio.ai's docs, trimmed):
/// one model with each `(key, loaded window)`; `None` lists it unloaded.
/// `max_context_length` is set far above every loaded window, so reading it
/// by mistake shows up as a 32000 cap on the wire.
fn lmstudio_v1_body(entries: &[(&str, Option<u64>)]) -> String {
    let models: Vec<String> = entries
        .iter()
        .map(|(key, n)| {
            let loaded = n.map_or(String::new(), |n| {
                format!(
                    "{{\"id\":\"{key}\",\"config\":{{\"context_length\":{n},\
\"eval_batch_size\":512,\"parallel\":4,\"flash_attention\":true}}}}"
                )
            });
            format!(
                "{{\"type\":\"llm\",\"publisher\":\"qwen\",\"key\":\"{key}\",\
\"display_name\":\"ZZ\",\"architecture\":\"qwen3\",\"size_bytes\":1,\
\"loaded_instances\":[{loaded}],\"max_context_length\":262144,\"format\":\"gguf\"}}"
            )
        })
        .collect();
    format!("{{\"models\":[{}]}}", models.join(","))
}

/// LM Studio v0 `GET /api/v0/models`, the loaded-entry shape from
/// lmstudio-bug-tracker#726.
fn lmstudio_v0_body(id: &str, loaded: u64) -> String {
    format!(
        "{{\"data\":[{{\"id\":\"{id}\",\"object\":\"model\",\"type\":\"llm\",\
\"publisher\":\"qwen\",\"arch\":\"qwen3\",\"compatibility_type\":\"gguf\",\
\"quantization\":\"Q4_K_M\",\"state\":\"loaded\",\"max_context_length\":262144,\
\"loaded_context_length\":{loaded}}}],\"object\":\"list\"}}"
    )
}

fn run_custom(routes: Vec<(String, String)>) -> Run {
    let tmp = tempfile::tempdir().expect("tempdir");
    let proj = tmp.path().join("proj");
    let home = tmp.path().join("home");
    std::fs::create_dir_all(&proj).unwrap();
    std::fs::create_dir_all(&home).unwrap();
    run_routes(&proj, &home, "custom", "zz-local-reasoner", routes, &[])
}

fn lmstudio_requests(run: &Run) -> Vec<&String> {
    run.seen
        .lines
        .iter()
        .filter(|l| l.contains("/api/"))
        .collect()
}

/// LM Studio slice, v1 row: no `/props` (404), `/api/v1/models` lists the
/// model loaded at 40960, so the cap is a quarter of it; v0 is not asked.
#[test]
fn lmstudio_v1_loaded_window_sizes_max_tokens() {
    let v1 = lmstudio_v1_body(&[("other-7b", Some(8192)), ("zz-local-reasoner", Some(40960))]);
    let run = run_custom(vec![("/api/v1/models".to_string(), v1)]);
    let ctx = run.ctx();
    assert_eq!(run.max_tokens(), serde_json::json!(10240), "{ctx}");
    assert_eq!(
        lmstudio_requests(&run),
        vec!["GET /api/v1/models HTTP/1.1"],
        "{ctx}"
    );
    // Asked only after llama.cpp's two props paths came back 404.
    assert_eq!(run.props_requests().len(), 2, "{ctx}");
}

/// LM Studio slice, v0 row: an older LM Studio has no v1 list (404), so v0
/// is asked; loaded at 16384, a quarter is 4096 (also the floor).
#[test]
fn lmstudio_v0_is_asked_after_a_v1_404() {
    let v0 = lmstudio_v0_body("zz-local-reasoner", 16384);
    let run = run_custom(vec![("/api/v0/models".to_string(), v0)]);
    let ctx = run.ctx();
    assert_eq!(run.max_tokens(), serde_json::json!(4096), "{ctx}");
    assert_eq!(
        lmstudio_requests(&run),
        vec!["GET /api/v1/models HTTP/1.1", "GET /api/v0/models HTTP/1.1"],
        "{ctx}"
    );
}

/// LM Studio slice, v0 row with a window whose quarter is above the floor,
/// so the 4096 above cannot be the guess passing for a reading.
#[test]
fn lmstudio_v0_window_is_used_not_guessed() {
    let v0 = lmstudio_v0_body("zz-local-reasoner", 65536);
    let run = run_custom(vec![("/api/v0/models".to_string(), v0)]);
    let ctx = run.ctx();
    assert_eq!(run.max_tokens(), serde_json::json!(16384), "{ctx}");
}

/// LM Studio slice, not-loaded row: listed with no loaded instance, so
/// nothing is recorded (never its 262144 maximum) and the guess goes out.
#[test]
fn lmstudio_model_not_loaded_keeps_the_blind_guess() {
    let v1 = lmstudio_v1_body(&[("zz-local-reasoner", None)]);
    let run = run_custom(vec![("/api/v1/models".to_string(), v1)]);
    let ctx = run.ctx();
    assert_eq!(run.max_tokens(), serde_json::json!(4096), "{ctx}");
    assert!(!run.stderr.contains("context_length"), "{ctx}");
}

/// LM Studio slice: a llama.cpp `/props` answer wins and LM Studio's lists
/// are never asked.
#[test]
fn lmstudio_is_not_asked_when_props_answers() {
    let v1 = lmstudio_v1_body(&[("zz-local-reasoner", Some(40960))]);
    let run = run_custom(vec![
        ("/v1/props".to_string(), props_body(32768)),
        ("/api/v1/models".to_string(), v1),
    ]);
    let ctx = run.ctx();
    assert_eq!(run.max_tokens(), serde_json::json!(8192), "{ctx}");
    assert!(lmstudio_requests(&run).is_empty(), "{ctx}");
}

/// LM Studio slice: on the openai arm (whose startup note quotes the field)
/// the note names LM Studio's own field, `context_length` from v1 and
/// `loaded_context_length` from v0, never llama.cpp's `n_ctx`.
#[test]
fn lmstudio_note_quotes_the_field_the_server_sent() {
    for (path, body, field) in [
        (
            "/api/v1/models",
            lmstudio_v1_body(&[("zz-local-reasoner", Some(40960))]),
            "context_length",
        ),
        (
            "/api/v0/models",
            lmstudio_v0_body("zz-local-reasoner", 40960),
            "loaded_context_length",
        ),
    ] {
        let tmp = tempfile::tempdir().expect("tempdir");
        let proj = tmp.path().join("proj");
        let home = tmp.path().join("home");
        std::fs::create_dir_all(&proj).unwrap();
        std::fs::create_dir_all(&home).unwrap();
        let routes = vec![(path.to_string(), body)];
        let run = run_routes(&proj, &home, "openai", "zz-local-reasoner", routes, &[]);
        let ctx = run.ctx();
        assert_eq!(run.max_tokens(), serde_json::json!(10240), "{ctx}");
        let want = format!(
            "max_tokens = 10240, sized from the server's reported context ({field} = 40960;"
        );
        assert!(run.stderr.contains(&want), "want {want:?}\n{ctx}");
        assert!(!run.stderr.contains("n_ctx"), "{ctx}");
    }
}

/// vLLM slice (#1287), end to end: a vLLM server has no `/props` and no LM
/// Studio lists (all 404), so `/v1/models` is asked last; the model's card
/// says `max_model_len` 32768, so the request's cap is a quarter of it.
#[test]
fn vllm_max_model_len_sizes_max_tokens() {
    let body = "{\"object\":\"list\",\"data\":[{\"id\":\"zz-local-reasoner\",\
\"object\":\"model\",\"owned_by\":\"vllm\",\"root\":\"zz-local-reasoner\",\
\"parent\":null,\"max_model_len\":32768,\"permission\":[]}]}"
        .to_string();
    let run = run_custom(vec![("/v1/models".to_string(), body)]);
    let ctx = run.ctx();
    assert_eq!(run.max_tokens(), serde_json::json!(8192), "{ctx}");
    assert_eq!(run.props_requests().len(), 2, "{ctx}");
    assert_eq!(
        lmstudio_requests(&run),
        vec!["GET /api/v1/models HTTP/1.1", "GET /api/v0/models HTTP/1.1"],
        "{ctx}"
    );
}
