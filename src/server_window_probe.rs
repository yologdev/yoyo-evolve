//! #1287, llama.cpp slice: ask the server for its context window when the
//! user gave none.
//!
//! An OpenAI-compatible model yoyo has no preset for runs on a blind guess
//! (yoagent's 4,096-token output cap, 128K window) unless the user passes
//! `--context-window` / `--max-tokens`. Day 282 made a user-given window size
//! the output (`model_limits_note::window_sized_max_tokens`). A llama.cpp
//! server already knows its window: `GET /props` (newer builds also serve
//! `/v1/props`) returns `default_generation_settings.n_ctx`, the context the
//! server actually LOADED, not a trained maximum, so there is no "which
//! window is real" question (Ollama has one; that is the next slice).
//!
//! The probe runs once at startup, only when [`should_probe`] holds: no user
//! window, no user cap, a base URL, an arm whose output a window sizes, and
//! an id with no preset. It is plain HTTP/1.1 over `std::net` (yoyo has no
//! HTTP client of its own; adding one was out of scope), bounded by
//! [`PROBE_BUDGET`] in total, with no retry. Every failure (https, refused,
//! timeout, non-200, non-JSON, missing or non-positive `n_ctx`) is `None`
//! and silent, so every server that is not llama.cpp behaves exactly as
//! before, at the price of at most one budget at startup.
//!
//! The result is kept keyed by base URL ([`server_window_for`]), not written
//! into `AgentConfig::context_window`, so a later switch to another provider
//! or endpoint cannot inherit a window that described a different server.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

/// The whole probe, both paths together, connect and read: at most this long.
pub(crate) const PROBE_BUDGET: Duration = Duration::from_millis(1000);

/// A llama.cpp `/props` body carries the chat template (tens of KB); refuse
/// anything far larger rather than buffer it.
const MAX_RESPONSE_BYTES: usize = 4 * 1024 * 1024;

/// `default_generation_settings.n_ctx` of a llama.cpp `/props` body, if it is
/// a positive integer. Anything else (0, negative, float, string, missing,
/// not JSON) is `None`.
pub(crate) fn parse_llamacpp_props(body: &str) -> Option<u64> {
    let v: serde_json::Value = serde_json::from_str(body).ok()?;
    v.get("default_generation_settings")?
        .get("n_ctx")?
        .as_u64()
        .filter(|n| *n > 0)
}

/// The two props URLs for `base_url`, in the order they are tried:
/// `<root>/v1/props`, then `<root>/props`, where `<root>` is the base URL's
/// path with a trailing `/v1` removed. Query, fragment and credentials are
/// dropped. Only `http` is probed: there is no TLS client here, so an
/// `https` base URL yields no URLs (and today's behaviour).
pub(crate) fn props_urls(base_url: &str) -> Vec<url::Url> {
    let Ok(mut u) = url::Url::parse(base_url.trim()) else {
        return Vec::new();
    };
    if u.scheme() != "http" || u.host_str().is_none() {
        return Vec::new();
    }
    u.set_query(None);
    u.set_fragment(None);
    let _ = u.set_username("");
    let _ = u.set_password(None);
    let path = u.path().trim_end_matches('/').to_string();
    let root = path.strip_suffix("/v1").unwrap_or(&path).to_string();
    ["/v1/props", "/props"]
        .iter()
        .map(|suffix| {
            let mut x = u.clone();
            x.set_path(&format!("{root}{suffix}"));
            x
        })
        .collect()
}

/// Time left before `deadline`, or `None` once it has passed.
fn remaining(deadline: Instant) -> Option<Duration> {
    deadline
        .checked_duration_since(Instant::now())
        .filter(|d| !d.is_zero())
}

/// Decode a `Transfer-Encoding: chunked` body. `None` on a malformed one.
fn dechunk(mut body: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    loop {
        let line_end = body.windows(2).position(|w| w == b"\r\n")?;
        let size_text = std::str::from_utf8(&body[..line_end]).ok()?;
        let size_text = size_text.split(';').next()?.trim();
        let size = usize::from_str_radix(size_text, 16).ok()?;
        body = body.get(line_end + 2..)?;
        if size == 0 {
            return Some(out);
        }
        out.extend_from_slice(body.get(..size)?);
        body = body.get(size + 2..)?;
    }
}

/// One `GET` with the run's bearer key, before `deadline`. The body of a 200
/// response, else `None`.
fn http_get(url: &url::Url, api_key: &str, deadline: Instant) -> Option<String> {
    let host = url.host_str()?;
    let host_header = match url.port() {
        Some(p) => format!("{host}:{p}"),
        None => host.to_string(),
    };
    let addrs = url.socket_addrs(|| None).ok()?;
    let mut stream = addrs
        .iter()
        .find_map(|a| TcpStream::connect_timeout(a, remaining(deadline)?).ok())?;
    stream.set_write_timeout(remaining(deadline)).ok()?;
    // The same auth header the chat requests to this host carry, and nothing
    // else of the run's. A key with a control character is not sent at all
    // (it could not be a valid header and must not split the request).
    let auth = if !api_key.is_empty() && !api_key.chars().any(|c| c.is_control()) {
        format!("Authorization: Bearer {api_key}\r\n")
    } else {
        String::new()
    };
    let request = format!(
        "GET {} HTTP/1.1\r\nHost: {host_header}\r\n{auth}Accept: application/json\r\nConnection: close\r\n\r\n",
        url.path()
    );
    stream.write_all(request.as_bytes()).ok()?;
    let mut raw = Vec::new();
    let mut buf = [0u8; 8192];
    loop {
        stream.set_read_timeout(Some(remaining(deadline)?)).ok()?;
        let n = stream.read(&mut buf).ok()?;
        if n == 0 {
            break;
        }
        raw.extend_from_slice(&buf[..n]);
        if raw.len() > MAX_RESPONSE_BYTES {
            return None;
        }
        // Stop as soon as a Content-Length body is complete, rather than
        // waiting for a server that ignores `Connection: close`.
        if let Some(head_end) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
            let head = String::from_utf8_lossy(&raw[..head_end]).to_ascii_lowercase();
            let len = head.lines().find_map(|l| {
                l.strip_prefix("content-length:")
                    .and_then(|v| v.trim().parse::<usize>().ok())
            });
            if len.is_some_and(|len| raw.len() >= head_end + 4 + len) {
                break;
            }
        }
    }
    let head_end = raw.windows(4).position(|w| w == b"\r\n\r\n")?;
    let head = String::from_utf8_lossy(&raw[..head_end]).to_ascii_lowercase();
    let status = head.lines().next()?.split_whitespace().nth(1)?;
    if status != "200" {
        return None;
    }
    let mut body = raw[head_end + 4..].to_vec();
    if head
        .lines()
        .any(|l| l.starts_with("transfer-encoding:") && l.contains("chunked"))
    {
        body = dechunk(&body)?;
    } else if let Some(len) = head.lines().find_map(|l| {
        l.strip_prefix("content-length:")
            .and_then(|v| v.trim().parse::<usize>().ok())
    }) {
        body.truncate(len.min(body.len()));
    }
    String::from_utf8(body).ok()
}

/// Ask the server at `base_url` for its loaded context: `/v1/props`, then
/// `/props`. Blocking, bounded by [`PROBE_BUDGET`] in total, no retry.
pub(crate) fn probe_llamacpp_window(base_url: &str, api_key: &str) -> Option<u64> {
    let deadline = Instant::now() + PROBE_BUDGET;
    props_urls(base_url)
        .iter()
        .find_map(|u| http_get(u, api_key, deadline).and_then(|b| parse_llamacpp_props(&b)))
}

/// The arms a user points at their own server. A hosted vendor's arm
/// (openrouter, groq, ...) with a base URL is a proxy for that vendor, never
/// llama.cpp, so it is not asked: its key goes only where chat requests go.
/// Ollama has its own window API (the next slice of #1287), so it is not here.
const SELF_HOSTED_ARMS: &[&str] = &["custom", "openai"];

/// `true` exactly when today's build would fall back to the blind output
/// guess and there is a server to ask: no user window, no user cap, a base
/// URL, a self-hosted arm whose cap a window sizes, and an id with no preset.
pub(crate) fn should_probe(
    provider: &str,
    model: &str,
    base_url: Option<&str>,
    user_max_tokens: Option<u32>,
    user_context_window: Option<u32>,
) -> bool {
    SELF_HOSTED_ARMS.contains(&provider)
        && user_max_tokens.is_none()
        && user_context_window.is_none()
        && base_url.is_some_and(|b| !b.trim().is_empty())
        && crate::model_limits_note::window_sizes_output(provider)
        && crate::model_limits_note::limits_are_guessed(provider, model)
}

/// The window the server at a base URL reported this process, once.
static SERVER_WINDOW: OnceLock<(String, u32)> = OnceLock::new();

/// The window reported by the server at `base_url`, if this process asked it
/// and it answered. Any other base URL (or none) gets `None`.
pub(crate) fn server_window_for(base_url: Option<&str>) -> Option<u32> {
    let (url, n) = SERVER_WINDOW.get()?;
    (base_url? == url).then_some(*n)
}

/// The reported window regardless of base URL, for wording a note that only
/// sees the window value.
pub(crate) fn reported_window() -> Option<u32> {
    SERVER_WINDOW.get().map(|(_, n)| *n)
}

/// Run the probe for `config` if [`should_probe`] holds and record what the
/// server reported. Startup only; silent on every failure.
pub(crate) async fn probe_and_record(config: &crate::agent_builder::AgentConfig) {
    let Some(base_url) = config.base_url.clone() else {
        return;
    };
    if !should_probe(
        &config.provider,
        &config.model,
        Some(&base_url),
        config.max_tokens,
        config.context_window,
    ) {
        return;
    }
    let key = config.api_key.clone();
    let url = base_url.clone();
    let task = tokio::task::spawn_blocking(move || probe_llamacpp_window(&url, &key));
    // The blocking half enforces the budget on connect and read; this outer
    // bound also covers name resolution, which std cannot time out.
    let margin = Duration::from_millis(100);
    if let Ok(Ok(Some(n))) = tokio::time::timeout(PROBE_BUDGET + margin, task).await {
        let n = u32::try_from(n).unwrap_or(u32::MAX);
        let _ = SERVER_WINDOW.set((base_url, n));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parser_reads_the_real_llamacpp_shape() {
        let body = r#"{"default_generation_settings":{"n_ctx":8192,"params":{"n_predict":-1}},"total_slots":1,"model_path":"m.gguf"}"#;
        assert_eq!(parse_llamacpp_props(body), Some(8192));
    }

    #[test]
    fn parser_rejects_everything_but_a_positive_integer() {
        for body in [
            r#"{"default_generation_settings":{"n_ctx":0}}"#,
            r#"{"default_generation_settings":{"n_ctx":-4096}}"#,
            r#"{"default_generation_settings":{"n_ctx":"8192"}}"#,
            r#"{"default_generation_settings":{"n_ctx":8192.5}}"#,
            r#"{"default_generation_settings":{}}"#,
            r#"{"n_ctx":8192}"#,
            "not json",
            "",
        ] {
            assert_eq!(parse_llamacpp_props(body), None, "{body}");
        }
    }

    #[test]
    fn props_urls_strip_a_trailing_v1_and_try_both_paths() {
        let shown = |b: &str| {
            props_urls(b)
                .iter()
                .map(|u| u.to_string())
                .collect::<Vec<_>>()
        };
        let both = vec![
            "http://127.0.0.1:8080/v1/props".to_string(),
            "http://127.0.0.1:8080/props".to_string(),
        ];
        assert_eq!(shown("http://127.0.0.1:8080/v1"), both);
        assert_eq!(shown("http://127.0.0.1:8080/v1/"), both);
        assert_eq!(shown("http://127.0.0.1:8080"), both);
        assert_eq!(
            shown("http://user:pw@host:9/llm/v1?x=1"),
            vec![
                "http://host:9/llm/v1/props".to_string(),
                "http://host:9/llm/props".to_string()
            ]
        );
        assert!(shown("https://api.example.com/v1").is_empty());
        assert!(shown("not a url").is_empty());
    }

    #[test]
    fn chunked_bodies_decode() {
        assert_eq!(
            dechunk(b"4\r\nWiki\r\n5;x=y\r\npedia\r\n0\r\n\r\n").as_deref(),
            Some(&b"Wikipedia"[..])
        );
        assert_eq!(dechunk(b"zz\r\n"), None);
    }

    #[test]
    fn should_probe_only_where_the_blind_guess_would_apply() {
        let url = Some("http://127.0.0.1:8080/v1");
        assert!(should_probe("custom", "zz-local", url, None, None));
        assert!(!should_probe("custom", "zz-local", None, None, None));
        assert!(!should_probe("custom", "zz-local", url, Some(1234), None));
        assert!(!should_probe("custom", "zz-local", url, None, Some(8192)));
        // Arms whose output a window never sizes.
        assert!(!should_probe("anthropic", "zz-local", url, None, None));
        assert!(!should_probe("google", "zz-local", url, None, None));
        // Hosted vendors behind a base URL are proxies, not llama.cpp.
        assert!(!should_probe("openrouter", "x", url, None, None));
        assert!(!should_probe("groq", "zz-local", url, None, None));
        assert!(!should_probe("ollama", "zz-local", url, None, None));
        // An id with a preset has real limits; an unknown one on the same
        // arm (an OpenAI-compatible server behind --base-url) does not.
        assert!(!should_probe("openai", "gpt-6-sol", url, None, None));
        assert!(should_probe("openai", "zz-local", url, None, None));
    }

    #[test]
    fn a_closed_port_is_none_and_quick() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        drop(listener);
        let start = Instant::now();
        assert_eq!(
            probe_llamacpp_window(&format!("http://127.0.0.1:{port}/v1"), "k"),
            None
        );
        assert!(start.elapsed() <= PROBE_BUDGET + Duration::from_millis(200));
    }

    #[test]
    fn a_silent_server_costs_at_most_the_budget() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        // Accepts (the kernel backlog does) but never answers.
        let start = Instant::now();
        assert_eq!(
            probe_llamacpp_window(&format!("http://127.0.0.1:{port}/v1"), "k"),
            None
        );
        let took = start.elapsed();
        drop(listener);
        assert!(
            took <= PROBE_BUDGET + Duration::from_millis(300),
            "{took:?}"
        );
    }
}
