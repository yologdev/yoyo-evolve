//! #1420 at the real binary: while `yoyo -p "<prompt>"` waits on its
//! provider, `/proc/<pid>/cmdline` (what `pkill -f`, `pgrep -f` and `ps`
//! read) no longer holds the prompt, and the provider still received it.
//! The second assertion is the one that catches the scrub running before
//! the prompt was parsed (glibc's `std::env::args()` re-reads argv).
#![cfg(target_os = "linux")]

use std::io::{BufRead, BufReader, Read};
use std::net::{TcpListener, TcpStream};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

/// A provider that records the first POST body and then holds the
/// connection open without answering, so yoyo stays alive to be inspected.
fn start_holding_stub() -> (u16, mpsc::Receiver<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind stub");
    let port = listener.local_addr().unwrap().port();
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let mut held: Vec<TcpStream> = Vec::new();
        for stream in listener.incoming() {
            let Ok(stream) = stream else { continue };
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
                let _ = tx.send(String::from_utf8_lossy(&body).into_owned());
            }
            held.push(stream); // never answered
        }
    });
    (port, rx)
}

/// Spawn yoyo with `prompt_args` after the provider flags, wait until the
/// stub has the request, and return (cmdline, request body, pgrep output).
fn inspect(prompt_args: &[&str]) -> (String, String, Option<String>) {
    let tmp = tempfile::tempdir().expect("tempdir");
    let proj = tmp.path().join("proj");
    let home = tmp.path().join("home");
    std::fs::create_dir_all(&proj).unwrap();
    std::fs::create_dir_all(&home).unwrap();
    let (port, bodies) = start_holding_stub();
    let base_url = format!("http://127.0.0.1:{port}");
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_yoyo"));
    cmd.args([
        "--provider",
        "anthropic",
        "--model",
        "claude-sonnet-4-5",
        "--base-url",
        &base_url,
        "--max-turns",
        "1",
    ])
    .args(prompt_args)
    .current_dir(&proj)
    .env("HOME", &home)
    .env("XDG_CONFIG_HOME", home.join(".config"))
    .env("XDG_DATA_HOME", home.join(".local/share"))
    .env("XDG_STATE_HOME", home.join(".local/state"))
    .env("XDG_CACHE_HOME", home.join(".cache"));
    for var in [
        "API_KEY",
        "MODEL",
        "PROVIDER",
        "YOYO_AUDIT",
        "YOYO_RESTRICTED",
    ] {
        cmd.env_remove(var);
    }
    let mut child = cmd
        .env("ANTHROPIC_API_KEY", "dummy-test-key")
        .env("NO_COLOR", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn yoyo");
    let pid = child.id();
    let body = match bodies.recv_timeout(Duration::from_secs(60)) {
        Ok(b) => b,
        Err(e) => {
            let _ = child.kill();
            let out = child.wait_with_output().unwrap();
            panic!(
                "the stub never got a request ({e}); stderr:\n{}",
                String::from_utf8_lossy(&out.stderr)
            );
        }
    };
    let raw = std::fs::read(format!("/proc/{pid}/cmdline")).expect("read child cmdline");
    let cmdline = String::from_utf8_lossy(&raw).replace('\0', " ");
    let marker = prompt_args.last().unwrap();
    let pgrep = Command::new("pgrep")
        .args(["-f", marker])
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned());
    let _ = child.kill();
    let _ = child.wait();
    (cmdline, body, pgrep.map(|p| format!("{pid}|{p}")))
}

fn check(prompt_args: &[&str], marker: &str) {
    let (cmdline, body, pgrep) = inspect(prompt_args);
    assert!(
        !cmdline.contains(marker),
        "the prompt is still on yoyo's command line: {cmdline:?}"
    );
    assert!(
        cmdline.contains("[hidden]"),
        "the hidden argument should read [hidden]: {cmdline:?}"
    );
    assert!(
        cmdline.contains("--max-turns 1"),
        "flags stay readable: {cmdline:?}"
    );
    assert!(
        body.contains(marker),
        "the prompt must still reach the provider; body: {body}"
    );
    match pgrep {
        Some(line) => {
            let (pid, out) = line.split_once('|').unwrap();
            assert!(
                !out.lines().any(|l| l.trim() == pid),
                "pgrep -f {marker} still lists yoyo ({pid}): {out}"
            );
        }
        None => eprintln!("note: pgrep not found; skipped the pgrep -f sub-check"),
    }
}

#[test]
fn dash_p_prompt_is_hidden_from_the_process_list_but_sent() {
    let marker = format!("argvmark-{}-server.py", std::process::id());
    check(&["-p", &format!("fix {marker}")], &marker);
}

#[test]
fn bare_positional_prompt_is_hidden_too() {
    let marker = format!("argvbare-{}-server.py", std::process::id());
    check(&["restart", &marker], &marker);
}
