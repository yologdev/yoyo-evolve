//! #1369 at the wire: `--thinking` through `--provider openrouter`.
//!
//! yoagent 0.28.3's `OpenAiCompat::openrouter()` leaves
//! `supports_reasoning_effort` false, so before this fix `--thinking high` on
//! OpenRouter sent no reasoning field at all, silently. OpenRouter's chat
//! completions API takes a top-level `reasoning_effort` (shorthand for
//! `reasoning.effort`). yoyo set the flag itself until yoagent 0.28.4's
//! `openrouter()` did (Day 302, #1372); these rows now guard upstream's default.
//!
//! Rows, each for a Claude id and a non-Claude id:
//! (a) `--thinking high` -> `"reasoning_effort": "high"` goes out.
//! (b) `--thinking medium` / `low` -> the same level goes out (not a constant).
//! (c) `--thinking off` -> NO reasoning field at all: some routed models make
//!     reasoning mandatory and reject `none`, so off means "say nothing".
//! (d) `--thinking max` -> `max` (#1382). Superseded: until Day 298 this row
//!     was `max -> high`, when yoyo folded max to High.
//!
//! Row (c) is the control for (a): the stub parses the same body, so a field
//! that is never sent shows up as a missing key, not as a parse miss.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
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
    start_stub_with_reply(sse_reply(finish_reason))
}

/// The same stub, answering every POST with the SSE body `reply`.
fn start_stub_with_reply(reply: String) -> (u16, Arc<Mutex<Vec<String>>>) {
    start_stub_with_replies(vec![reply])
}

/// The same stub, answering the n-th POST with `replies[n]` (the last one
/// repeats), so a run can take a tool turn and then an answer turn.
fn start_stub_with_replies(replies: Vec<String>) -> (u16, Arc<Mutex<Vec<String>>>) {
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
            let mut nth = 0;
            if request_line.starts_with("POST") {
                let mut posts = store.lock().unwrap();
                posts.push(String::from_utf8_lossy(&body).into_owned());
                nth = posts.len() - 1;
            }
            let reply = &replies[nth.min(replies.len() - 1)];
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

/// A request body with `messages` and `tools` dropped, so a failure shows the
/// fields under test and not the whole system prompt.
fn without_prompt(body: &str) -> String {
    match serde_json::from_str::<serde_json::Value>(body) {
        Ok(serde_json::Value::Object(mut map)) => {
            map.remove("messages");
            map.remove("tools");
            serde_json::Value::Object(map).to_string()
        }
        _ => body.to_string(),
    }
}

struct Run {
    posts: Vec<String>,
    stdout: String,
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
            self.posts
                .iter()
                .map(|b| without_prompt(b))
                .collect::<Vec<_>>()
                .join("\n---\n")
        )
    }

    /// The first request body, parsed, checked to be Chat Completions.
    fn body(&self) -> serde_json::Value {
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
        req
    }
}

/// A Claude id (takes the anthropic preset) and a non-Claude id (takes the
/// routed DeepSeek preset): two different branches of the openrouter arm.
const MODELS: [&str; 2] = [
    "anthropic/claude-sonnet-4.6",
    "deepseek/deepseek-v4.1-flash",
];

fn run_openrouter(model: &str, thinking: &str) -> Run {
    run_openrouter_with(model, thinking, start_capturing_stub("stop"), &[])
}

/// [`run_openrouter`] against a given stub, with `extra` flags appended.
fn run_openrouter_with(
    model: &str,
    thinking: &str,
    stub: (u16, Arc<Mutex<Vec<String>>>),
    extra: &[&str],
) -> Run {
    let tmp = tempfile::tempdir().expect("tempdir");
    run_openrouter_in(tmp.path(), model, thinking, stub, "1", extra)
}

/// [`run_openrouter_with`] under `root` (its `proj` and `home` are reused by
/// a second run, e.g. `--continue`), with `--max-turns max_turns`.
fn run_openrouter_in(
    root: &std::path::Path,
    model: &str,
    thinking: &str,
    stub: (u16, Arc<Mutex<Vec<String>>>),
    max_turns: &str,
    extra: &[&str],
) -> Run {
    let proj = root.join("proj");
    let home = root.join("home");
    std::fs::create_dir_all(&proj).unwrap();
    std::fs::create_dir_all(&home).unwrap();
    let (port, posts) = stub;
    let base_url = format!("http://127.0.0.1:{port}/v1");
    let mut args = vec![
        "--provider",
        "openrouter",
        "--model",
        model,
        "--base-url",
        &base_url,
        "--thinking",
        thinking,
        "--max-turns",
        max_turns,
        "-p",
        "hi",
    ];
    args.extend_from_slice(extra);
    let mut child = Command::new(env!("CARGO_BIN_EXE_yoyo"))
        .args(args)
        .current_dir(&proj)
        .env("HOME", &home)
        .env("XDG_CONFIG_HOME", home.join(".config"))
        .env("XDG_DATA_HOME", home.join(".local/share"))
        .env("XDG_STATE_HOME", home.join(".local/state"))
        .env("XDG_CACHE_HOME", home.join(".cache"))
        .env("OPENROUTER_API_KEY", "dummy-test-key")
        .env_remove("API_KEY")
        .env_remove("ANTHROPIC_API_KEY")
        .env_remove("OPENAI_API_KEY")
        .env_remove("DEEPSEEK_API_KEY")
        .env_remove("MODEL")
        .env_remove("PROVIDER")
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
        stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
        exit: out.status.code(),
    }
}

fn assert_effort(model: &str, thinking: &str, expected: &str) {
    let run = run_openrouter(model, thinking);
    let body = run.body();
    assert_eq!(
        body.get("reasoning_effort"),
        Some(&serde_json::json!(expected)),
        "{model} --thinking {thinking} did not send reasoning_effort={expected}\n{}",
        run.ctx()
    );
    assert!(
        body.get("reasoning").is_none(),
        "{model}: both `reasoning` and `reasoning_effort` went out\n{}",
        run.ctx()
    );
}

/// Row (a).
#[test]
fn thinking_high_reaches_openrouter_as_reasoning_effort() {
    for model in MODELS {
        assert_effort(model, "high", "high");
    }
}

/// Row (b): the level is carried, not a constant.
#[test]
fn thinking_medium_and_low_reach_openrouter_as_themselves() {
    for model in MODELS {
        assert_effort(model, "medium", "medium");
        assert_effort(model, "low", "low");
    }
}

/// Row (c): off sends no reasoning field of either spelling.
#[test]
fn thinking_off_sends_no_reasoning_field_to_openrouter() {
    for model in MODELS {
        let run = run_openrouter(model, "off");
        let body = run.body();
        for key in ["reasoning_effort", "reasoning", "thinking"] {
            assert!(
                body.get(key).is_none(),
                "{model} --thinking off sent `{key}`\n{}",
                run.ctx()
            );
        }
        // #1373: the silence is said, once, on stderr and never on stdout.
        let note = "thinking: off asked; OpenRouter gets no reasoning field";
        assert_eq!(
            run.stderr.matches(note).count(),
            1,
            "{model} --thinking off: expected one stderr line containing `{note}`\n{}",
            run.ctx()
        );
        assert!(
            !run.stdout.contains("thinking:"),
            "{model}: the thinking note leaked to stdout: {:?}",
            run.stdout
        );
    }
}

/// #1373 near-miss: a level that is sent as asked prints neither note.
#[test]
fn thinking_high_prints_no_not_sent_note() {
    for model in MODELS {
        let run = run_openrouter(model, "high");
        assert!(
            !run.stderr.contains("thinking: "),
            "{model} --thinking high printed a not-sent-as-asked note\n{}",
            run.ctx()
        );
    }
}

/// Row (d): max is sent as max. OpenRouter translates `xhigh`/`max` to each
/// model's own supported efforts (its reasoning-tokens guide), so the
/// openrouter arm's ceiling is Max (#1382, reopened 2026-12-24): yoyo set it
/// until yoagent 0.28.4's `openrouter()` did (Day 302, #1394). Until
/// then this row was `max -> high` with a note that blamed the model for
/// yoagent's default ceiling.
#[test]
fn thinking_max_reaches_openrouter_as_max() {
    for model in MODELS {
        assert_effort(model, "max", "max");
        // Sent as asked: no clamp note on either stream.
        let run = run_openrouter(model, "max");
        assert_eq!(
            run.stderr.matches("thinking: max asked").count(),
            0,
            "{model} --thinking max: no clamp note expected\n{}",
            run.ctx()
        );
        assert!(
            !run.stdout.contains("thinking:"),
            "{model}: a thinking note leaked to stdout: {:?}",
            run.stdout
        );
    }
}

/// A reply streamed the way OpenRouter streams reasoning (its
/// reasoning-tokens guide): every reasoning chunk carries the text twice, as
/// `delta.reasoning` (a string) and as a `reasoning.text` entry of
/// `delta.reasoning_details`. Then an ordinary content chunk.
fn sse_reply_with_openrouter_reasoning(parts: &[&str]) -> String {
    let mut out = String::new();
    for part in parts {
        let chunk = serde_json::json!({
            "id": "c",
            "object": "chat.completion.chunk",
            "choices": [{
                "index": 0,
                "delta": {
                    "role": "assistant",
                    "content": null,
                    "reasoning": part,
                    "reasoning_details": [{"type": "reasoning.text", "text": part, "index": 0}]
                },
                "finish_reason": null
            }]
        });
        out.push_str(&format!("data: {chunk}\n\n"));
    }
    out.push_str(&sse_reply("stop"));
    out
}

/// Row (e), the read half of #1369: reasoning streamed back in OpenRouter's
/// shape comes out as one thinking block, its text present exactly once
/// (a duplicate from reading both `reasoning` and `reasoning_details` would
/// fail the count; `contains` could not see it).
#[test]
fn openrouter_streamed_reasoning_becomes_one_thinking_block() {
    let marker = "ZQX-openrouter-reasoning-1369";
    let first = format!("{marker} first");
    let parts = [first.as_str(), " and second."];
    for model in MODELS {
        let stub = start_stub_with_reply(sse_reply_with_openrouter_reasoning(&parts));
        let run = run_openrouter_with(model, "high", stub, &["--output-format", "stream-json"]);
        let blocks: Vec<String> = run
            .stdout
            .lines()
            .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
            // One event per assistant message: turnEnd and agentEnd repeat it.
            .filter(|v| v["type"] == "messageEnd" && v["message"]["role"] == "assistant")
            .flat_map(|v| collect_thinking(&v["message"]["content"]))
            .collect();
        let joined = blocks.join("\n");
        assert_eq!(
            joined.matches(marker).count(),
            1,
            "{model}: expected the reasoning marker exactly once across thinking blocks, got {blocks:?}\nstdout:\n{}\n{}",
            run.stdout,
            run.ctx()
        );
        assert!(
            joined.contains(&format!("{marker} first and second.")),
            "{model}: the reasoning chunks were not joined in order: {blocks:?}"
        );
    }
}

/// Every `{"type":"thinking","thinking":<text>}` object anywhere in `v`
/// (yoagent's serialised `Content::Thinking`).
fn collect_thinking(v: &serde_json::Value) -> Vec<String> {
    let mut out = Vec::new();
    match v {
        serde_json::Value::Object(map) => {
            if map.get("type").and_then(|t| t.as_str()) == Some("thinking") {
                if let Some(t) = map.get("thinking").and_then(|t| t.as_str()) {
                    out.push(t.to_string());
                }
            }
            for child in map.values() {
                out.extend(collect_thinking(child));
            }
        }
        serde_json::Value::Array(items) => {
            for child in items {
                out.extend(collect_thinking(child));
            }
        }
        _ => {}
    }
    out
}

// ── #1415: reasoning goes back to OpenRouter on tool turns ─────────────────

/// A reply that calls `list_files` once, streaming `reasoning` (OpenRouter's
/// `delta.reasoning` field) first when given, and ending in `tool_calls`.
fn sse_tool_call_reply(reasoning: Option<&str>) -> String {
    let mut out = String::new();
    if let Some(text) = reasoning {
        let chunk = serde_json::json!({
            "id": "c", "object": "chat.completion.chunk",
            "choices": [{"index": 0, "delta": {"role": "assistant", "reasoning": text}, "finish_reason": null}]
        });
        out.push_str(&format!("data: {chunk}\n\n"));
    }
    let call = serde_json::json!({
        "id": "c", "object": "chat.completion.chunk",
        "choices": [{"index": 0, "delta": {"role": "assistant", "tool_calls": [{
            "index": 0, "id": "call_1415", "type": "function",
            "function": {"name": "list_files", "arguments": "{\"path\":\".\"}"}
        }]}, "finish_reason": null}]
    });
    out.push_str(&format!("data: {call}\n\n"));
    let end = serde_json::json!({
        "id": "c", "object": "chat.completion.chunk",
        "choices": [{"index": 0, "delta": {}, "finish_reason": "tool_calls"}],
        "usage": {"prompt_tokens": 1, "completion_tokens": 1, "total_tokens": 2}
    });
    out.push_str(&format!("data: {end}\n\ndata: [DONE]\n\n"));
    out
}

/// The `n`-th request body, parsed.
fn nth_body(run: &Run, n: usize) -> serde_json::Value {
    let body = run
        .posts
        .get(n)
        .unwrap_or_else(|| panic!("no request #{}\n{}", n + 1, run.ctx()));
    serde_json::from_str(body)
        .unwrap_or_else(|e| panic!("request is not JSON ({e})\n{}", run.ctx()))
}

/// Every assistant message in a request body.
fn assistant_messages(body: &serde_json::Value) -> Vec<serde_json::Value> {
    body["messages"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|m| m["role"] == "assistant")
        .cloned()
        .collect()
}

const REASONING_KEYS: [&str; 3] = ["reasoning_content", "reasoning", "reasoning_details"];

/// Runs a two-turn tool conversation: a `list_files` call (with `reasoning`
/// streamed first when given), then a plain answer.
fn run_tool_turn(
    model: &str,
    root: &std::path::Path,
    reasoning: Option<&str>,
    extra: &[&str],
) -> Run {
    let stub = start_stub_with_replies(vec![sse_tool_call_reply(reasoning), sse_reply("stop")]);
    run_openrouter_in(root, model, "high", stub, "4", extra)
}

/// #1415 row 1: a tool turn's streamed reasoning is in the next request's
/// assistant message as `reasoning_content`, exactly once (and under no
/// second key, which would double the resent tokens).
#[test]
fn openrouter_tool_turn_replays_streamed_reasoning() {
    let marker = "ZQX-openrouter-replay-1415";
    for model in MODELS {
        let tmp = tempfile::tempdir().unwrap();
        let run = run_tool_turn(model, tmp.path(), Some(marker), &[]);
        let second = nth_body(&run, 1);
        assert!(
            second["tools"].as_array().is_some_and(|t| !t.is_empty()),
            "{model}: request 2 has no tools, so this row tests nothing\n{}",
            run.ctx()
        );
        let assistants = assistant_messages(&second);
        let with_call: Vec<_> = assistants
            .iter()
            .filter(|m| m["tool_calls"].is_array())
            .collect();
        assert_eq!(
            with_call.len(),
            1,
            "{model}: expected one tool-call turn\n{}",
            run.ctx()
        );
        let msg = with_call[0];
        assert_eq!(
            msg.get("reasoning_content").and_then(|v| v.as_str()),
            Some(marker),
            "{model}: request 2's assistant message lost turn 1's reasoning: {msg}\n{}",
            run.ctx()
        );
        assert_eq!(
            msg.to_string().matches(marker).count(),
            1,
            "{model}: the reasoning went back more than once: {msg}"
        );
    }
}

/// #1415 row 2: a tool turn with no reasoning sends no reasoning key at all
/// (not an empty string).
#[test]
fn openrouter_tool_turn_without_reasoning_sends_no_reasoning_field() {
    for model in MODELS {
        let tmp = tempfile::tempdir().unwrap();
        let run = run_tool_turn(model, tmp.path(), None, &[]);
        let second = nth_body(&run, 1);
        let assistants = assistant_messages(&second);
        assert!(
            assistants.iter().any(|m| m["tool_calls"].is_array()),
            "{model}: request 2 carries no tool-call turn, so this row tests nothing\n{}",
            run.ctx()
        );
        for msg in &assistants {
            for key in REASONING_KEYS {
                assert!(
                    msg.get(key).is_none(),
                    "{model}: a turn without reasoning sent `{key}`: {msg}"
                );
            }
        }
    }
}

/// #1415 row 3: a request without tools adds no reasoning, even when the
/// history it carries has some. The history is made by the real producer:
/// a tool run saved with `--save-session`, then `--continue --no-tools`.
#[test]
fn openrouter_request_without_tools_replays_no_reasoning() {
    let marker = "ZQX-openrouter-notools-1415";
    for model in MODELS {
        let tmp = tempfile::tempdir().unwrap();
        // `--save-session` does not create the parent directory.
        std::fs::create_dir_all(tmp.path().join("proj/.yoyo")).unwrap();
        let first = run_tool_turn(
            model,
            tmp.path(),
            Some(marker),
            &["--save-session", ".yoyo/last-session.json"],
        );
        let saved = std::fs::read_to_string(tmp.path().join("proj/.yoyo/last-session.json"))
            .unwrap_or_else(|e| panic!("{model}: no saved session ({e})\n{}", first.ctx()));
        assert!(
            saved.contains(marker),
            "{model}: the saved history has no reasoning, so this row tests nothing\n{}",
            first.ctx()
        );
        let run = run_openrouter_in(
            tmp.path(),
            model,
            "high",
            start_capturing_stub("stop"),
            "1",
            &["--continue", "--no-tools"],
        );
        let body = nth_body(&run, 0);
        assert!(
            body["tools"].as_array().is_none_or(|t| t.is_empty()),
            "{model}: --no-tools still sent tools\n{}",
            run.ctx()
        );
        let assistants = assistant_messages(&body);
        assert!(
            assistants.iter().any(|m| m["tool_calls"].is_array()),
            "{model}: --continue did not restore the tool turn\n{}",
            run.ctx()
        );
        for msg in &assistants {
            for key in REASONING_KEYS {
                assert!(
                    msg.get(key).is_none(),
                    "{model}: no-tools request sent `{key}`: {msg}"
                );
            }
        }
        assert!(
            !run.posts[0].contains(marker),
            "{model}: the reasoning reached a request without tools\n{}",
            run.ctx()
        );
    }
}
