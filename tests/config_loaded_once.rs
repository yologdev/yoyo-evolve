//! #1318: a session loads its config file once. The piped/`-p` auto-continue
//! path (prompt on stdin) and the REPL used to call `load_config_file()` again after
//! `parse_args` had loaded (and trust-filtered) it, so a default interactive
//! start printed `config: .yoyo.toml` twice and read a raw map that skipped
//! #1296's filter. They now read the map `apply_project_trust_view` recorded.
//!
//! A fully piped run is quiet, so it prints no `config:` line to count; what
//! the binary test measures instead is that the recorded map really reaches
//! the piped auto-continue cap: a stub whose every turn says "let me continue"
//! must be called exactly 1 + `max_auto_continues` times. If the recorder were
//! not wired, the map would be empty and the default cap (5) would apply.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

fn sse_body() -> String {
    let events = [
        (
            "message_start",
            r#"{"type":"message_start","message":{"id":"msg_stub","type":"message","role":"assistant","model":"claude-stub","content":[],"stop_reason":null,"stop_sequence":null,"usage":{"input_tokens":5,"output_tokens":1}}}"#,
        ),
        (
            "content_block_start",
            r#"{"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}"#,
        ),
        (
            "content_block_delta",
            r#"{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Finished step one of the work. Let me continue with the next part"}}"#,
        ),
        (
            "content_block_stop",
            r#"{"type":"content_block_stop","index":0}"#,
        ),
        (
            "message_delta",
            r#"{"type":"message_delta","delta":{"stop_reason":"end_turn","stop_sequence":null},"usage":{"output_tokens":7}}"#,
        ),
        ("message_stop", r#"{"type":"message_stop"}"#),
    ];
    events
        .iter()
        .map(|(name, data)| format!("event: {name}\ndata: {data}\n\n"))
        .collect()
}

/// A stub on 127.0.0.1:0 answering every request with one SSE turn; the
/// counter is the number of requests it has answered.
fn start_stub(hits: Arc<AtomicUsize>) -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind stub");
    let port = listener.local_addr().unwrap().port();
    let body = sse_body();
    thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let mut reader = BufReader::new(stream.try_clone().unwrap());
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
            let mut req_body = vec![0u8; content_length];
            let _ = reader.read_exact(&mut req_body);
            hits.fetch_add(1, Ordering::SeqCst);
            let resp = format!(
                "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\ncache-control: no-cache\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = stream.write_all(resp.as_bytes());
            let _ = stream.flush();
        }
    });
    port
}

#[test]
fn piped_auto_continue_reads_the_recorded_config_map() {
    let tmp = tempfile::tempdir().unwrap();
    let cwd = tmp.path();
    std::fs::write(cwd.join(".yoyo.toml"), "max_auto_continues = 2\n").unwrap();
    let home = cwd.join("home");
    std::fs::create_dir_all(&home).unwrap();
    let hits = Arc::new(AtomicUsize::new(0));
    let base_url = format!("http://127.0.0.1:{}/v1", start_stub(hits.clone()));
    let mut child = Command::new(env!("CARGO_BIN_EXE_yoyo"))
        .args(["--provider", "anthropic", "--model", "claude-sonnet-4-5"])
        .args(["--base-url", &base_url, "--no-tools", "--max-turns", "1"])
        .arg("--continue-on-silence") // the prompt arrives on stdin: piped mode
        .current_dir(cwd)
        .env("HOME", &home)
        .env("XDG_CONFIG_HOME", home.join(".config"))
        .env("XDG_DATA_HOME", home.join(".local/share"))
        .env("XDG_STATE_HOME", home.join(".local/state"))
        .env("XDG_CACHE_HOME", home.join(".cache"))
        .env("ANTHROPIC_API_KEY", "dummy-test-key")
        .env_remove("API_KEY")
        .env_remove("MODEL")
        .env_remove("YOYO_MODEL")
        .env_remove("YOYO_PROVIDER")
        .env_remove("YOYO_RESTRICTED")
        .env("NO_COLOR", "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn yoyo");
    child.stdin.take().unwrap().write_all(b"say ok").unwrap();
    let deadline = Instant::now() + Duration::from_secs(120);
    while child.try_wait().unwrap().is_none() {
        if Instant::now() > deadline {
            let _ = child.kill();
            break;
        }
        thread::sleep(Duration::from_millis(50));
    }
    let out = child.wait_with_output().unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(
        out.status.code(),
        Some(0),
        "stdout:\n{stdout}\nstderr:\n{stderr}"
    );
    // One first turn plus `max_auto_continues = 2` from the project's file.
    assert_eq!(
        hits.load(Ordering::SeqCst),
        3,
        "the piped auto-continue cap did not come from .yoyo.toml\nstderr:\n{stderr}"
    );
}

/// The REPL door needs a TTY, so it is guarded at the source: neither file
/// loads the config file itself; both read `repl::effective_file_config`.
#[test]
fn repl_and_main_do_not_reload_the_config_file() {
    for file in ["src/repl.rs", "src/main.rs"] {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(file);
        let src = std::fs::read_to_string(&path).unwrap();
        assert!(
            !src.contains("load_config_file("),
            "{file} calls load_config_file again (#1318)"
        );
    }
}
