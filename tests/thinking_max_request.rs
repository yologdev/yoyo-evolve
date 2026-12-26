//! #1382 at the wire: `--thinking xhigh` / `--thinking max` are sent when the
//! model accepts them, and clamped with one stderr note when it does not.
//!
//! Before #1382 yoyo folded `max` to `high` on every provider and did not know
//! `xhigh` at all (it warned and ran at *medium*). yoagent 0.28.3 sent both
//! and passed Anthropic's adaptive `effort` through unclamped, so yoyo clamped
//! per model id. Since yoagent 0.28.4 (#1387) and #1410, `src/thinking_clamp.rs`
//! reads the clamp from yoagent's `AnthropicCompat::effort`; these rows are
//! unchanged by that swap.
//!
//! Each row runs the real binary against a stub on 127.0.0.1 that records the
//! request body: the claim is about what reaches the wire, so the assertion
//! reads the body, not yoyo's own idea of the level. Fixtures live under a
//! tempdir with their own HOME/XDG; provider keys are scrubbed except the
//! dummy one for the arm under test.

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

struct Run {
    posts: Vec<String>,
    stderr: String,
    stdout: String,
}

impl Run {
    fn body(&self) -> serde_json::Value {
        let first = self
            .posts
            .first()
            .unwrap_or_else(|| panic!("yoyo never reached the stub\nstderr:\n{}", self.stderr));
        serde_json::from_str(first).expect("request body is JSON")
    }

    /// Anthropic adaptive `effort`, or `None` when no effort was sent.
    fn effort(&self) -> Option<String> {
        self.body()["output_config"]["effort"]
            .as_str()
            .map(str::to_string)
    }

    fn reasoning_effort(&self) -> Option<String> {
        self.body()["reasoning_effort"].as_str().map(str::to_string)
    }

    fn notes(&self) -> usize {
        self.stderr.matches("note: thinking:").count()
    }
}

/// `thinking`: `None` runs without the flag.
fn run(provider: &str, model: &str, thinking: Option<&str>) -> Run {
    run_with_config(provider, model, thinking, None)
}

/// `project_toml`: written as the project's `.yoyo.toml` (untrusted dir;
/// `thinking` is a harmless key, so the run reads it).
fn run_with_config(
    provider: &str,
    model: &str,
    thinking: Option<&str>,
    project_toml: Option<&str>,
) -> Run {
    let tmp = tempfile::tempdir().expect("tempdir");
    let proj = tmp.path().join("proj");
    let home = tmp.path().join("home");
    std::fs::create_dir_all(&proj).unwrap();
    std::fs::create_dir_all(&home).unwrap();
    if let Some(toml) = project_toml {
        std::fs::write(proj.join(".yoyo.toml"), toml).unwrap();
    }
    let (port, posts) = start_stub();
    let base_url = format!("http://127.0.0.1:{port}/v1");
    let mut args = vec![
        "--provider",
        provider,
        "--model",
        model,
        "--base-url",
        &base_url,
        "--max-turns",
        "1",
        "-p",
        "hi",
    ];
    if let Some(level) = thinking {
        args.extend_from_slice(&["--thinking", level]);
    }
    let key_var = match provider {
        "anthropic" => "ANTHROPIC_API_KEY",
        "deepseek" => "DEEPSEEK_API_KEY",
        "openai" => "OPENAI_API_KEY",
        _ => "OPENROUTER_API_KEY",
    };
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_yoyo"));
    cmd.args(&args)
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
        .env(key_var, "dummy-test-key")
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
    let posts = posts.lock().unwrap().clone();
    Run {
        posts,
        stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
        stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
    }
}

#[test]
fn claude_4_7_gets_max_and_xhigh_as_asked() {
    for (level, want) in [("max", "max"), ("xhigh", "xhigh")] {
        let r = run("anthropic", "claude-opus-4-7", Some(level));
        assert_eq!(r.effort().as_deref(), Some(want), "{level}\n{}", r.stderr);
        assert_eq!(r.body()["thinking"]["type"], "adaptive");
        assert_eq!(
            r.notes(),
            0,
            "{level}: no note when sent as asked\n{}",
            r.stderr
        );
    }
}

#[test]
fn claude_4_6_takes_max_but_xhigh_is_clamped_with_one_note() {
    let r = run("anthropic", "claude-opus-4-6", Some("xhigh"));
    assert_eq!(r.effort().as_deref(), Some("high"), "{}", r.stderr);
    let note =
        "note: thinking: xhigh asked; sent as high (claude-opus-4-6 accepts max but not xhigh)";
    assert_eq!(r.stderr.matches(note).count(), 1, "{}", r.stderr);
    assert!(!r.stdout.contains("thinking:"), "note leaked to stdout");

    let r = run("anthropic", "claude-opus-4-6", Some("max"));
    assert_eq!(r.effort().as_deref(), Some("max"), "{}", r.stderr);
    assert_eq!(r.notes(), 0, "{}", r.stderr);
}

/// Below 4.6 yoagent sends budget thinking, not an effort, so `max` is the
/// 30,720-token budget it names, with `max_tokens` raised past it by yoagent:
/// sent as asked, no note. (The task plan expected `high` + a note here,
/// assuming an effort field; the wire says otherwise.)
#[test]
fn claude_4_5_max_is_the_largest_budget() {
    let r = run("anthropic", "claude-opus-4-5", Some("max"));
    let body = r.body();
    assert_eq!(body["thinking"]["type"], "enabled", "{}", r.stderr);
    assert_eq!(body["thinking"]["budget_tokens"], 30_720);
    assert!(body["max_tokens"].as_u64().unwrap() > 30_720);
    assert_eq!(r.effort(), None);
    assert_eq!(r.notes(), 0, "{}", r.stderr);
}

#[test]
fn high_and_no_flag_are_unchanged() {
    // `high` is never touched: adaptive + effort high, no note. A clamped
    // xhigh on 4.6 must build the very same request as `high`.
    let high = run("anthropic", "claude-opus-4-6", Some("high"));
    assert_eq!(high.effort().as_deref(), Some("high"));
    assert_eq!(
        high.body()["thinking"],
        serde_json::json!({"type": "adaptive"})
    );
    assert_eq!(high.notes(), 0, "{}", high.stderr);
    let clamped = run("anthropic", "claude-opus-4-6", Some("xhigh"));
    // The prompt carries the tempdir path, so compare everything else.
    let strip = |mut v: serde_json::Value| {
        for k in ["system", "messages", "tools"] {
            v.as_object_mut().unwrap().remove(k);
        }
        v
    };
    assert_eq!(
        strip(high.body()),
        strip(clamped.body()),
        "a clamped xhigh must build the same body as high"
    );

    let none = run("anthropic", "claude-opus-4-6", None);
    let body = none.body();
    assert!(
        body.get("thinking").is_none(),
        "no flag sent thinking: {body}"
    );
    assert_eq!(none.effort(), None);
    assert_eq!(none.notes(), 0, "{}", none.stderr);

    let or_high = run("openrouter", "openai/gpt-5.5", Some("high"));
    assert_eq!(or_high.reasoning_effort().as_deref(), Some("high"));
    assert_eq!(or_high.notes(), 0, "{}", or_high.stderr);
}

/// #1382 (reopened 2026-12-24): OpenRouter translates `xhigh`/`max` to the
/// model's own supported efforts, so both are sent as asked, with no note.
/// The creator's reproduction: this exact pair sent `high` and a note saying
/// the model "accepts up to high" while OpenRouter lists `max` for it.
#[test]
fn openrouter_sends_max_and_xhigh_as_asked() {
    let model = "deepseek/deepseek-v4.1-flash-1017";
    for (level, want) in [("max", "max"), ("xhigh", "xhigh")] {
        let r = run("openrouter", model, Some(level));
        assert_eq!(
            r.reasoning_effort().as_deref(),
            Some(want),
            "{level}\n{}",
            r.stderr
        );
        assert_eq!(r.notes(), 0, "{level}\n{}", r.stderr);
    }
    let r = run("openrouter", "openai/gpt-5.5", Some("max"));
    assert_eq!(r.reasoning_effort().as_deref(), Some("max"), "{}", r.stderr);
    assert_eq!(r.notes(), 0, "{}", r.stderr);
}

/// Near-miss: `high` and no flag on the same OpenRouter pair are what they
/// were before the ceiling moved.
#[test]
fn openrouter_high_and_no_flag_are_unchanged() {
    let model = "deepseek/deepseek-v4.1-flash-1017";
    let r = run("openrouter", model, Some("high"));
    assert_eq!(
        r.reasoning_effort().as_deref(),
        Some("high"),
        "{}",
        r.stderr
    );
    assert_eq!(r.notes(), 0, "{}", r.stderr);
    let r = run("openrouter", model, None);
    assert_eq!(r.reasoning_effort(), None, "{}", r.stderr);
    assert_eq!(r.notes(), 0, "{}", r.stderr);
}

/// An OpenAI-compatible model with no entry of its own still gets yoagent's
/// default `high` ceiling, and the note says what yoyo knows (it has no
/// entry) rather than claiming the model accepts only high.
#[test]
fn openai_compat_default_ceiling_clamps_max_with_an_honest_note() {
    let r = run("openai", "house-reasoner", Some("max"));
    assert_eq!(
        r.reasoning_effort().as_deref(),
        Some("high"),
        "{}",
        r.stderr
    );
    let note =
        "note: thinking: max asked; sent as high (yoyo has no entry for house-reasoner and sends at most high)";
    assert_eq!(r.stderr.matches(note).count(), 1, "{}", r.stderr);
    assert!(!r.stderr.contains("accepts up to"), "{}", r.stderr);
}

#[test]
fn deepseek_max_is_sent_as_max() {
    let r = run("deepseek", "deepseek-v4-flash", Some("max"));
    assert_eq!(r.reasoning_effort().as_deref(), Some("max"), "{}", r.stderr);
    assert_eq!(r.notes(), 0, "{}", r.stderr);
}

/// #1382 config half: `thinking = "max"`/`"xhigh"` in a config file (the
/// words `/config set thinking` now stores) reach the same clamp as the flag.
#[test]
fn config_file_max_and_xhigh_reach_the_same_clamp_as_the_flag() {
    let r = run_with_config(
        "anthropic",
        "claude-opus-4-7",
        None,
        Some("thinking = \"max\"\n"),
    );
    assert_eq!(r.effort().as_deref(), Some("max"), "{}", r.stderr);
    assert_eq!(r.notes(), 0, "{}", r.stderr);

    let r = run_with_config(
        "anthropic",
        "claude-opus-4-6",
        None,
        Some("thinking = \"xhigh\"\n"),
    );
    assert_eq!(r.effort().as_deref(), Some("high"), "{}", r.stderr);
    let note =
        "note: thinking: xhigh asked; sent as high (claude-opus-4-6 accepts max but not xhigh)";
    assert_eq!(r.stderr.matches(note).count(), 1, "{}", r.stderr);

    let r = run_with_config(
        "openrouter",
        "deepseek/deepseek-v4.1-flash-1017",
        None,
        Some("thinking = \"max\"\n"),
    );
    assert_eq!(r.reasoning_effort().as_deref(), Some("max"), "{}", r.stderr);
    assert_eq!(r.notes(), 0, "{}", r.stderr);
}

/// #1398: the exact note for an arm whose request carries no thinking field.
fn no_field_note(level: &str, provider: &str) -> String {
    format!(
        "note: thinking: {level} asked; this provider arm ({provider}) sends no reasoning \
         field, so the model's default applies"
    )
}

#[test]
fn custom_arm_sends_no_reasoning_field_and_says_so_once() {
    for level in ["high", "low", "max", "xhigh"] {
        let r = run("custom", "qwen/qwen4-coder", Some(level));
        let body = r.body();
        assert!(body.get("reasoning_effort").is_none(), "{level}: {body}");
        assert!(body.get("thinking").is_none(), "{level}: {body}");
        assert_eq!(
            r.stderr.matches(&no_field_note(level, "custom")).count(),
            1,
            "{level}\n{}",
            r.stderr
        );
        assert_eq!(
            r.notes(),
            1,
            "{level}: no other thinking note\n{}",
            r.stderr
        );
    }
}

#[test]
fn custom_arm_off_and_no_flag_print_nothing() {
    // Near-misses: `off` asks for nothing; no flag and no key asks nothing.
    for thinking in [Some("off"), None] {
        let r = run("custom", "qwen/qwen4-coder", thinking);
        assert!(r.body().get("reasoning_effort").is_none(), "{thinking:?}");
        assert_eq!(r.notes(), 0, "{thinking:?}\n{}", r.stderr);
    }
}

#[test]
fn config_file_thinking_on_custom_prints_the_same_note() {
    let r = run_with_config(
        "custom",
        "qwen/qwen4-coder",
        None,
        Some("thinking = \"high\"\n"),
    );
    assert!(r.body().get("reasoning_effort").is_none());
    assert_eq!(
        r.stderr.matches(&no_field_note("high", "custom")).count(),
        1,
        "{}",
        r.stderr
    );
}
