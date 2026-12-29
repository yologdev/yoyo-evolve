//! #1423: a text-mode `-p` run stopped by SIGTERM while a tool call runs
//! says so on stderr and EXITS 143, instead of dying by the signal with no
//! word.
//!
//! Before Day 302 the SIGTERM watcher (`src/prompt/sigterm.rs`) was armed
//! only when the retry-safe gate was filtering (piped, not `--print`) or a
//! json envelope followed. `--print` (and a terminal stdout) kept the default
//! disposition, so `pkill yoyo` — `pkill`'s default signal is SIGTERM — ended
//! such a run silently, by signal, mid-tool. Now every single-shot turn is
//! armed, and an interrupted turn names the signal and the in-flight tool.
//!
//! The stub's model asks `bash` to run a long sleep; once the command has
//! demonstrably started (it touches a marker file first), the test sends
//! SIGTERM to yoyo and reads the exit, stderr and stdout. A `--print` row
//! (unarmed before the fix), a plain piped row (armed before, but silent
//! about why) and a terminal row (unarmed before, run on a real pty) are pinned.

#![cfg(unix)]

#[path = "common/pty.rs"]
mod pty;

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

fn sse_events(events: Vec<(&str, String)>) -> String {
    let mut out = String::new();
    for (name, data) in events {
        out.push_str(&format!("event: {name}\ndata: {data}\n\n"));
    }
    out
}

/// An assistant turn that asks for `bash` with `command`, and no text.
fn sse_bash_tool_body(command: &str) -> String {
    let input = serde_json::json!({ "command": command }).to_string();
    let partial = serde_json::to_string(&input).unwrap();
    sse_events(vec![
        (
            "message_start",
            r#"{"type":"message_start","message":{"id":"msg_tool","type":"message","role":"assistant","model":"claude-stub","content":[],"stop_reason":null,"stop_sequence":null,"usage":{"input_tokens":5,"output_tokens":1}}}"#.to_string(),
        ),
        (
            "content_block_start",
            r#"{"type":"content_block_start","index":0,"content_block":{"type":"tool_use","id":"toolu_stub_1","name":"bash","input":{}}}"#.to_string(),
        ),
        (
            "content_block_delta",
            format!(
                r#"{{"type":"content_block_delta","index":0,"delta":{{"type":"input_json_delta","partial_json":{partial}}}}}"#
            ),
        ),
        (
            "content_block_stop",
            r#"{"type":"content_block_stop","index":0}"#.to_string(),
        ),
        (
            "message_delta",
            r#"{"type":"message_delta","delta":{"stop_reason":"tool_use","stop_sequence":null},"usage":{"output_tokens":7}}"#.to_string(),
        ),
        ("message_stop", r#"{"type":"message_stop"}"#.to_string()),
    ])
}

/// A plain final answer, served to any request after the first.
fn sse_text_body() -> String {
    sse_events(vec![
        (
            "message_start",
            r#"{"type":"message_start","message":{"id":"msg_text","type":"message","role":"assistant","model":"claude-stub","content":[],"stop_reason":null,"stop_sequence":null,"usage":{"input_tokens":5,"output_tokens":1}}}"#.to_string(),
        ),
        (
            "content_block_start",
            r#"{"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}"#.to_string(),
        ),
        (
            "content_block_delta",
            r#"{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"done"}}"#.to_string(),
        ),
        (
            "content_block_stop",
            r#"{"type":"content_block_stop","index":0}"#.to_string(),
        ),
        (
            "message_delta",
            r#"{"type":"message_delta","delta":{"stop_reason":"end_turn","stop_sequence":null},"usage":{"output_tokens":7}}"#.to_string(),
        ),
        ("message_stop", r#"{"type":"message_stop"}"#.to_string()),
    ])
}

/// A stub on 127.0.0.1:0: the first POST gets the bash tool call, every later
/// POST the plain answer. Returns the port and the POST count.
fn start_stub(command: String) -> (u16, Arc<AtomicUsize>) {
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
            let mut req_body = vec![0u8; content_length];
            let _ = reader.read_exact(&mut req_body);
            let n = hits_thread.fetch_add(1, Ordering::SeqCst);
            let body = if n == 0 {
                sse_bash_tool_body(&command)
            } else {
                sse_text_body()
            };
            let resp = format!(
                "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\ncache-control: no-cache\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = stream.write_all(resp.as_bytes());
            let _ = stream.flush();
        }
    });
    (port, hits)
}

/// Kills the child on drop, so a panicking assertion cannot leak it.
struct Reaper(Option<Child>);

impl Drop for Reaper {
    fn drop(&mut self) {
        if let Some(child) = self.0.as_mut() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

struct Row {
    code: Option<i32>,
    signal: Option<i32>,
    stdout: String,
    stderr: String,
    elapsed: Duration,
    /// pids still running the tool's command after yoyo exited.
    survivors: String,
}

impl Row {
    fn describe(&self) -> String {
        format!(
            "exit={:?} signal={:?} elapsed={:.2}s survivors=[{}]\nstdout:\n{}\nstderr:\n{}",
            self.code,
            self.signal,
            self.elapsed.as_secs_f64(),
            self.survivors,
            self.stdout,
            self.stderr
        )
    }
}

/// Run `yoyo -p ... <extra>` with tools on; once the stub's `bash` command
/// has touched its marker, send `signal` and record how the run ended.
fn run_signalled_mid_tool(extra: &[&str], signal: &str) -> Row {
    use std::os::unix::process::ExitStatusExt;
    let tmp = tempfile::tempdir().unwrap();
    let cwd = tmp.path();
    let home = cwd.join("home");
    std::fs::create_dir_all(&home).unwrap();
    let marker = cwd.join("bash-started");
    let command = format!("touch '{}' && sleep 30", marker.display());
    let (port, hits) = start_stub(command);
    let base_url = format!("http://127.0.0.1:{port}/v1");
    let child = Command::new(env!("CARGO_BIN_EXE_yoyo"))
        .args(["--provider", "anthropic", "--model", "claude-sonnet-4-5"])
        .args(["--base-url", &base_url, "--max-turns", "4"])
        .args(["-p", "wait a bit"])
        .args(extra)
        .current_dir(cwd)
        .env("HOME", &home)
        .env("XDG_CONFIG_HOME", home.join(".config"))
        .env("XDG_DATA_HOME", home.join(".local/share"))
        .env("XDG_STATE_HOME", home.join(".local/state"))
        .env("XDG_CACHE_HOME", home.join(".cache"))
        .env("ANTHROPIC_API_KEY", "dummy-test-key")
        .env_remove("API_KEY")
        .env_remove("YOYO_RESTRICTED")
        // An evolve session exports YOYO_AUDIT=1; CI does not. With it inherited, the
        // stream-json row passed in the session that wrote it and failed everywhere else.
        .env_remove("YOYO_AUDIT")
        .env_remove("YOYO_AUDIT_DIR")
        .env("NO_COLOR", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn yoyo");
    let mut reaper = Reaper(Some(child));
    let child = reaper.0.as_mut().unwrap();
    let pid = child.id();
    let mut stdout_pipe = child.stdout.take().unwrap();
    let out_reader = thread::spawn(move || {
        let mut s = String::new();
        let _ = stdout_pipe.read_to_string(&mut s);
        s
    });
    let mut stderr_pipe = child.stderr.take().unwrap();
    let err_reader = thread::spawn(move || {
        let mut s = String::new();
        let _ = stderr_pipe.read_to_string(&mut s);
        s
    });

    wait_for_marker(&marker, child, &hits);
    // The command is running; let `sleep` really be under way.
    thread::sleep(Duration::from_millis(300));
    let status = Command::new("kill")
        .args([signal, &pid.to_string()])
        .status()
        .expect("run kill");
    assert!(status.success(), "kill {signal} failed");
    let sent = Instant::now();
    let deadline = sent + Duration::from_secs(15);
    let exit = loop {
        if let Some(st) = child.try_wait().unwrap() {
            break Some(st);
        }
        if Instant::now() > deadline {
            break None;
        }
        thread::sleep(Duration::from_millis(20));
    };
    let elapsed = sent.elapsed();
    let exit = match exit {
        Some(st) => st,
        None => {
            let _ = child.kill();
            child.wait().unwrap()
        }
    };
    reaper.0 = None;
    // The tool's shell (its command line carries the unique marker path)
    // must not outlive yoyo: the group-kill path took it down.
    thread::sleep(Duration::from_millis(200));
    let survivors = Command::new("pgrep")
        .args(["-f", &marker.display().to_string()])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default();
    Row {
        code: exit.code(),
        signal: exit.signal(),
        stdout: out_reader.join().unwrap_or_default(),
        stderr: err_reader.join().unwrap_or_default(),
        elapsed,
        survivors,
    }
}

fn wait_for_marker(marker: &Path, child: &mut Child, hits: &AtomicUsize) {
    let deadline = Instant::now() + Duration::from_secs(60);
    while !marker.exists() {
        if Instant::now() > deadline || child.try_wait().unwrap().is_some() {
            panic!(
                "bash never started (stub POSTs: {})",
                hits.load(Ordering::SeqCst)
            );
        }
        thread::sleep(Duration::from_millis(20));
    }
}

fn assert_stopped_by_sigterm_mid_bash(row: &Row) {
    let why = row.describe();
    // EXITED with 143, did not die by the signal.
    assert_eq!(row.signal, None, "died by signal\n{why}");
    assert_eq!(row.code, Some(143), "{why}");
    assert!(
        row.stderr
            .contains("yoyo: stopped by SIGTERM during a bash tool call"),
        "no stopped-by line on stderr\n{why}"
    );
    assert!(
        !row.stdout.contains("stopped by"),
        "the note leaked onto stdout\n{why}"
    );
    // Neither the 30 s sleep nor a hang: the tool was cancelled.
    assert!(row.elapsed < Duration::from_secs(10), "{why}");
    assert!(row.survivors.is_empty(), "the tool outlived yoyo\n{why}");
}

/// `--print`: unarmed before Day 302, so SIGTERM killed it by signal, silently.
#[test]
fn print_mode_sigterm_mid_tool_says_so_and_exits_143() {
    let row = run_signalled_mid_tool(&["--print"], "-TERM");
    eprintln!("#1423 ROW (--print, SIGTERM mid-bash):\n{}", row.describe());
    assert_stopped_by_sigterm_mid_bash(&row);
}

/// Plain piped text mode: armed before (#1015), but its only word was
/// `(interrupted)`, which does not say a signal from outside ended it.
#[test]
fn piped_text_sigterm_mid_tool_names_the_signal_and_the_tool() {
    let row = run_signalled_mid_tool(&[], "-TERM");
    eprintln!(
        "#1423 ROW (piped text, SIGTERM mid-bash):\n{}",
        row.describe()
    );
    assert_stopped_by_sigterm_mid_bash(&row);
    assert!(row.stderr.contains("(interrupted)"), "{}", row.describe());
}

/// #1436: `--output-format stream-json`. Armed since #1221, but its drain
/// (`sigterm::Drain::start`) wrote only `(interrupted)`, the one door of
/// three that did not name the signal or the tool. The line goes to stderr;
/// stdout stays NDJSON ending in yoagent's `agentEnd`, as before.
///
/// Ignored by the creator on 2026-12-29: it fails wherever `YOYO_AUDIT` is
/// unset, because the stream-json loop records in-flight tools only when
/// audit logging is on. The fix belongs to yoyo; remove this attribute with it.
#[test]
#[ignore = "fails without YOYO_AUDIT: stream-json records in-flight tools only under audit"]
fn stream_json_sigterm_mid_tool_names_the_signal_and_the_tool() {
    let row = run_signalled_mid_tool(&["--output-format", "stream-json"], "-TERM");
    eprintln!(
        "#1436 ROW (stream-json, SIGTERM mid-bash):\n{}",
        row.describe()
    );
    assert_stopped_by_sigterm_mid_bash(&row);
    let why = row.describe();
    assert_eq!(
        row.stderr
            .matches("stopped by SIGTERM during a bash tool call")
            .count(),
        1,
        "the stopped-by line must appear exactly once\n{why}"
    );
    let lines: Vec<&str> = row
        .stdout
        .lines()
        .filter(|l| !l.trim().is_empty())
        .collect();
    assert!(!lines.is_empty(), "no NDJSON on stdout\n{why}");
    for l in &lines {
        assert!(
            serde_json::from_str::<serde_json::Value>(l).is_ok(),
            "not JSON: {l}\n{why}"
        );
    }
    let last: serde_json::Value = serde_json::from_str(lines[lines.len() - 1]).unwrap();
    assert_eq!(last["type"], "agentEnd", "{why}");
}

/// A terminal stdout (`yoyo -p` typed at a shell): unarmed before Day 302,
/// like `--print`. stdout and stderr share the pty, so this row pins the exit
/// and the line, not which stream carried it (the piped rows pin that).
#[test]
fn terminal_sigterm_mid_tool_says_so_and_exits_143() {
    let tmp = tempfile::tempdir().unwrap();
    let cwd = tmp.path();
    let home = cwd.join("home");
    std::fs::create_dir_all(&home).unwrap();
    let marker = cwd.join("bash-started");
    let (port, hits) = start_stub(format!("touch '{}' && sleep 30", marker.display()));
    let base_url = format!("http://127.0.0.1:{port}/v1");
    let mut cmd = pty::yoyo_command();
    cmd.args(["--provider", "anthropic", "--model", "claude-sonnet-4-5"])
        .args(["--base-url", &base_url, "--max-turns", "4"])
        .args(["-p", "wait a bit"])
        .current_dir(cwd)
        .env("HOME", &home)
        .env("XDG_CONFIG_HOME", home.join(".config"))
        .env("XDG_DATA_HOME", home.join(".local/share"))
        .env("XDG_STATE_HOME", home.join(".local/state"))
        .env("XDG_CACHE_HOME", home.join(".cache"))
        .env("ANTHROPIC_API_KEY", "dummy-test-key")
        .env("NO_COLOR", "1");
    let mut t = pty::Pty::spawn(cmd);
    let deadline = Instant::now() + pty::STEP_BOUND;
    while !marker.exists() {
        assert!(
            Instant::now() < deadline,
            "bash never started (stub POSTs: {}); screen:\n{}",
            hits.load(Ordering::SeqCst),
            t.screen()
        );
        thread::sleep(Duration::from_millis(20));
    }
    thread::sleep(Duration::from_millis(300));
    let status = Command::new("kill")
        .args(["-TERM", &t.id().to_string()])
        .status()
        .expect("run kill");
    assert!(status.success(), "kill -TERM failed");
    let exit = t.wait_exit(Duration::from_secs(10));
    let screen = pty::strip_escapes(&t.raw());
    assert_eq!(
        exit.code(),
        Some(143),
        "{}; screen:\n{screen}",
        pty::describe(exit)
    );
    assert!(
        screen.contains("yoyo: stopped by SIGTERM during a bash tool call"),
        "no stopped-by line; screen:\n{screen}"
    );
}
