//! #1383: `--append-system-prompt <text>` and `--append-system-prompt-file
//! <path>` add to the system prompt for one run without replacing it.
//!
//! Each row runs the real binary. The `--print-system-prompt` rows read what
//! parse_args composed; the request row runs `-p` against a stub on 127.0.0.1
//! that records the body, so the claim "the model is told" is checked at the
//! wire, not in yoyo's own idea of its prompt. Fixtures live under a tempdir
//! with their own HOME/XDG; provider keys are scrubbed except a dummy one.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

fn anthropic_reply() -> String {
    [
        ("message_start", r#"{"type":"message_start","message":{"id":"msg_t","type":"message","role":"assistant","content":[],"model":"m","stop_reason":null,"stop_sequence":null,"usage":{"input_tokens":1,"output_tokens":1}}}"#),
        ("content_block_start", r#"{"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}"#),
        ("content_block_delta", r#"{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"ok"}}"#),
        ("content_block_stop", r#"{"type":"content_block_stop","index":0}"#),
        ("message_delta", r#"{"type":"message_delta","delta":{"stop_reason":"end_turn","stop_sequence":null},"usage":{"output_tokens":1}}"#),
        ("message_stop", r#"{"type":"message_stop"}"#),
    ]
    .iter()
    .map(|(e, d)| format!("event: {e}\ndata: {d}\n\n"))
    .collect()
}

fn chat_reply() -> String {
    "data: {\"id\":\"c\",\"object\":\"chat.completion.chunk\",\"choices\":[{\"index\":0,\"delta\":{\"role\":\"assistant\",\"content\":\"ok\"},\"finish_reason\":null}]}\n\n\
data: {\"id\":\"c\",\"object\":\"chat.completion.chunk\",\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"stop\"}],\"usage\":{\"prompt_tokens\":1,\"completion_tokens\":1,\"total_tokens\":2}}\n\n\
data: [DONE]\n\n"
        .to_string()
}

/// A stub that records every POST body and answers `/messages` in Anthropic
/// SSE and anything else in Chat Completions SSE.
fn start_stub() -> (u16, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind stub");
    let port = listener.local_addr().unwrap().port();
    let posts = Arc::new(Mutex::new(Vec::new()));
    let store = Arc::clone(&posts);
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
            let reply = if request_line.contains("/messages") {
                anthropic_reply()
            } else {
                chat_reply()
            };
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

const HEADING: &str = "# Additional instructions for this run";
/// A line of the default SYSTEM_PROMPT that the lite and custom bases lack.
const DEFAULT_LINE: &str = "When the user asks you to do something, do it";

struct Out {
    code: Option<i32>,
    stdout: String,
    stderr: String,
    posts: Vec<String>,
}

/// Run yoyo in a fresh project dir holding `YOYO.md` (so the prompt has a
/// `# Project Instructions` section) and `files` (name, contents).
/// `stub`: point an anthropic `-p` run at a recording stub.
fn run(args: &[&str], files: &[(&str, &str)], stub: bool) -> Out {
    let tmp = tempfile::tempdir().expect("tempdir");
    let proj = tmp.path().join("proj");
    let home = tmp.path().join("home");
    std::fs::create_dir_all(&proj).unwrap();
    std::fs::create_dir_all(&home).unwrap();
    std::fs::write(proj.join("YOYO.md"), "PROJECT-MARKER-1383\n").unwrap();
    for (name, body) in files {
        std::fs::write(proj.join(name), body).unwrap();
    }
    let mut argv: Vec<String> = args.iter().map(|s| s.to_string()).collect();
    let mut recorded = None;
    if stub {
        let (port, posts) = start_stub();
        recorded = Some(posts);
        argv.extend([
            "--provider".to_string(),
            "anthropic".to_string(),
            "--model".to_string(),
            "claude-sonnet-4-5".to_string(),
            "--base-url".to_string(),
            format!("http://127.0.0.1:{port}/v1"),
            "--max-turns".to_string(),
            "1".to_string(),
            "-p".to_string(),
            "hi".to_string(),
        ]);
    }
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_yoyo"));
    cmd.args(&argv)
        .current_dir(&proj)
        .env("HOME", &home)
        .env("XDG_CONFIG_HOME", home.join(".config"))
        .env("XDG_DATA_HOME", home.join(".local/share"))
        .env("XDG_STATE_HOME", home.join(".local/state"))
        .env("XDG_CACHE_HOME", home.join(".cache"));
    for var in [
        "ANTHROPIC_API_KEY",
        "DEEPSEEK_API_KEY",
        "OPENROUTER_API_KEY",
        "OPENAI_API_KEY",
        "ZAI_API_KEY",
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
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn yoyo");
    let deadline = Instant::now() + Duration::from_secs(60);
    while child.try_wait().unwrap().is_none() {
        if Instant::now() > deadline {
            let _ = child.kill();
            panic!("yoyo did not exit within 60s");
        }
        thread::sleep(Duration::from_millis(50));
    }
    let out = child.wait_with_output().unwrap();
    Out {
        code: out.status.code(),
        stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
        posts: recorded
            .map(|p| p.lock().unwrap().clone())
            .unwrap_or_default(),
    }
}

fn prompt(args: &[&str], files: &[(&str, &str)]) -> String {
    let mut a = vec!["--print-system-prompt"];
    a.extend_from_slice(args);
    let out = run(&a, files, false);
    assert_eq!(out.code, Some(0), "{args:?}\nstderr:\n{}", out.stderr);
    out.stdout
}

fn at(hay: &str, needle: &str) -> usize {
    hay.find(needle)
        .unwrap_or_else(|| panic!("{needle:?} missing from:\n{hay}"))
}

#[test]
fn appended_text_follows_the_default_prompt_and_project_context() {
    let p = prompt(&["--append-system-prompt", "APPEND-X-1383"], &[]);
    let base = at(&p, DEFAULT_LINE);
    let project = at(&p, "PROJECT-MARKER-1383");
    let heading = at(&p, HEADING);
    let x = at(&p, "APPEND-X-1383");
    assert!(base < project && project < heading && heading < x, "{p}");
    // Operator text sits outside the repo-authored provenance markers.
    if let Some(end) = p.rfind("-END ") {
        assert!(
            end < heading,
            "appended text inside the provenance block:\n{p}"
        );
    }
}

#[test]
fn appended_text_combines_with_a_custom_base() {
    let p = prompt(
        &[
            "--system",
            "BASE-1383",
            "--append-system-prompt",
            "APPEND-X-1383",
        ],
        &[],
    );
    assert!(
        !p.contains(DEFAULT_LINE),
        "--system replaces the default:\n{p}"
    );
    assert!(at(&p, "BASE-1383") < at(&p, "APPEND-X-1383"), "{p}");
}

#[test]
fn file_contents_come_before_inline_text_whatever_the_argv_order() {
    let p = prompt(
        &[
            "--append-system-prompt",
            "INLINE-1383",
            "--append-system-prompt-file",
            "extra.md",
        ],
        &[("extra.md", "FROM-FILE-1383\n")],
    );
    assert!(at(&p, HEADING) < at(&p, "FROM-FILE-1383"), "{p}");
    assert!(at(&p, "FROM-FILE-1383") < at(&p, "INLINE-1383"), "{p}");
    assert_eq!(p.matches(HEADING).count(), 1, "one heading:\n{p}");
}

#[test]
fn appended_text_survives_both_lite_base_swaps() {
    // --lite swaps the base in parse_args; a ≤16K window swaps it later
    // (auto-lite). The append must be present after either.
    for extra in [&["--lite"][..], &["--context-window", "8000"][..]] {
        let mut args = extra.to_vec();
        args.extend_from_slice(&["--append-system-prompt", "APPEND-X-1383"]);
        let p = prompt(&args, &[]);
        assert!(
            !p.contains(DEFAULT_LINE),
            "{extra:?}: lite base expected:\n{p}"
        );
        assert!(p.contains("You are a coding assistant."), "{extra:?}:\n{p}");
        assert!(at(&p, HEADING) < at(&p, "APPEND-X-1383"), "{extra:?}:\n{p}");
    }
}

/// The provenance markers carry a per-run nonce; everything else must match.
fn without_nonce(p: &str) -> String {
    p.lines()
        .map(|l| match l.find("[PROJECT-INSTRUCTIONS-") {
            Some(i) => {
                let tail = &l[i..];
                let end = tail.rfind('-').unwrap_or(tail.len());
                format!("{}[PROJECT-INSTRUCTIONS-NONCE{}", &l[..i], &tail[end..])
            }
            None => l.to_string(),
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn unused_or_empty_append_changes_nothing() {
    let plain = without_nonce(&prompt(&[], &[]));
    assert!(
        plain.contains("[PROJECT-INSTRUCTIONS-NONCE-END YOYO.md]"),
        "{plain}"
    );
    assert!(!plain.contains(HEADING));
    // An empty or blank inline value is refused before this point, like every
    // value-taking flag's (`--system ""` too); a blank file adds nothing.
    for v in ["", "  \n\t"] {
        let o = run(
            &["--print-system-prompt", "--append-system-prompt", v],
            &[],
            false,
        );
        assert_ne!(o.code, Some(0), "{v:?}\nstderr:\n{}", o.stderr);
        assert!(o.stderr.contains("--append-system-prompt"), "{}", o.stderr);
    }
    let blank = prompt(
        &["--append-system-prompt-file", "blank.md"],
        &[("blank.md", "\n \n")],
    );
    assert_eq!(without_nonce(&blank), plain);
}

#[test]
fn a_missing_append_file_is_a_named_error_and_nothing_is_sent() {
    let out = run(
        &["--append-system-prompt-file", "no-such-1383.md"],
        &[],
        true,
    );
    assert_eq!(out.code, Some(1), "stderr:\n{}", out.stderr);
    assert!(
        out.stderr.contains("--append-system-prompt-file")
            && out.stderr.contains("no-such-1383.md"),
        "stderr names the flag and the path:\n{}",
        out.stderr
    );
    assert!(out.posts.is_empty(), "a request was sent: {:?}", out.posts);
}

#[test]
fn appended_text_reaches_the_request_system_field() {
    let out = run(&["--append-system-prompt", "APPEND-X-1383"], &[], true);
    let first = out
        .posts
        .first()
        .unwrap_or_else(|| panic!("yoyo never reached the stub\nstderr:\n{}", out.stderr));
    let body: serde_json::Value = serde_json::from_str(first).expect("JSON body");
    let system = body["system"].to_string();
    assert!(system.contains("APPEND-X-1383"), "system field:\n{system}");
    assert!(system.contains(HEADING), "system field:\n{system}");
    // Positive control on the stub: without the flag, the marker is absent.
    let plain = run(&[], &[], true);
    let body: serde_json::Value =
        serde_json::from_str(plain.posts.first().expect("plain run posted")).unwrap();
    assert!(!body["system"].to_string().contains("APPEND-X-1383"));
}
