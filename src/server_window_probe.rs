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
//! an id with no preset. It is a reqwest GET (the client and TLS stack
//! yoagent's provider requests already use, so `http` and `https` alike),
//! bounded by [`PROBE_BUDGET`] in total, with no retry. Every failure
//! (refused, TLS error, timeout, non-200, redirect, non-JSON, missing or
//! non-positive `n_ctx`) is `None`
//! and silent, so every server that is not llama.cpp behaves exactly as
//! before, at the price of at most one budget at startup.
//!
//! The result is kept keyed by base URL ([`server_window_for`]), not written
//! into `AgentConfig::context_window`, so a later switch to another provider
//! or endpoint cannot inherit a window that described a different server.

use std::sync::OnceLock;
use std::time::Duration;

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
/// dropped. `http` and `https` are probed (the transport is reqwest, with
/// the provider requests' TLS); any other scheme yields no URLs.
pub(crate) fn props_urls(base_url: &str) -> Vec<url::Url> {
    let Ok(mut u) = url::Url::parse(base_url.trim()) else {
        return Vec::new();
    };
    if !matches!(u.scheme(), "http" | "https") || u.host_str().is_none() {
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

/// The probe's own HTTP client: the same reqwest (and TLS stack) yoagent's
/// provider requests use, so an `https` base URL is asked exactly like an
/// `http` one. Built with `Client::builder()`, never `Client::new()`, which
/// panics when the TLS roots cannot load (`src/tls_preflight.rs`, Day 249);
/// a build error is "no window".
///
/// Proxy: honoured. reqwest reads `HTTP(S)_PROXY`/`NO_PROXY` (and the system
/// proxy) by default, as yoagent's provider client does, so the probe takes
/// the route the chat request will take; a probe that bypassed the proxy
/// would ask a different path to the server than the one the model uses, or
/// fail where chat succeeds.
///
/// Redirects: refused. Only a 200 from the base URL's own origin counts (as
/// before the swap), and the bearer key never follows a `Location`.
fn probe_client() -> Option<reqwest::Client> {
    reqwest::Client::builder()
        .timeout(PROBE_BUDGET)
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .ok()
}

/// One `GET` with the run's bearer key. The body of a 200 response under
/// [`MAX_RESPONSE_BYTES`], else `None`.
async fn http_get(client: &reqwest::Client, url: &url::Url, api_key: &str) -> Option<String> {
    let mut req = client
        .get(url.as_str())
        .header(reqwest::header::ACCEPT, "application/json");
    // The same auth header the chat requests to this origin carry, and
    // nothing else of the run's: llama.cpp started with `--api-key` answers
    // `/props` with 401 without it (PR #9776: only `/health` and `/models`
    // are public). A key with a control character is not sent at all (it
    // could not be a valid header).
    if !api_key.is_empty() && !api_key.chars().any(|c| c.is_control()) {
        req = req.bearer_auth(api_key);
    }
    let mut resp = req.send().await.ok()?;
    if resp.status() != reqwest::StatusCode::OK {
        return None;
    }
    if resp
        .content_length()
        .is_some_and(|n| n > MAX_RESPONSE_BYTES as u64)
    {
        return None;
    }
    let mut body = Vec::new();
    while let Some(chunk) = resp.chunk().await.ok()? {
        body.extend_from_slice(&chunk);
        if body.len() > MAX_RESPONSE_BYTES {
            return None;
        }
    }
    String::from_utf8(body).ok()
}

/// Ask the server at `base_url` for its loaded context: `/v1/props`, then
/// `/props`. Bounded by [`PROBE_BUDGET`] in total (both paths, name
/// resolution, connect, TLS and read), no retry.
pub(crate) async fn probe_llamacpp_window(base_url: &str, api_key: &str) -> Option<u64> {
    let client = probe_client()?;
    let both = async {
        for u in props_urls(base_url) {
            if let Some(n) = http_get(&client, &u, api_key)
                .await
                .and_then(|b| parse_llamacpp_props(&b))
            {
                return Some(n);
            }
        }
        None
    };
    tokio::time::timeout(PROBE_BUDGET, both)
        .await
        .ok()
        .flatten()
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
    if let Some(n) = probe_llamacpp_window(&base_url, &config.api_key).await {
        let n = u32::try_from(n).unwrap_or(u32::MAX);
        let _ = SERVER_WINDOW.set((base_url, n));
    }
}

/// A loopback port where a connect is refused, held for as long as the guard
/// lives. The unit-test twin of `tests/support/held_port.rs` (src/ tests
/// cannot reach tests/support), same technique and the same reasons (#1317):
/// binding `127.0.0.1:0`, reading the port and dropping the listener frees the
/// port, and a stub bound in parallel in this test binary can be given it, so
/// the "refused" request gets an answer. Instead, connect a client to a
/// listener and hand out the **client's** local port: while that socket lives
/// the kernel won't give the port to another `bind(0)`, and nothing listens on
/// it, so a connect is refused at once. Not bind-without-listen, which makes a
/// connect time out on macOS instead of being refused (that would also break
/// the elapsed-time bound in `a_closed_port_is_none_and_quick`).
#[cfg(test)]
pub(crate) struct HeldRefusedPort {
    pub(crate) port: u16,
    _listener: std::net::TcpListener,
    _client: std::net::TcpStream,
}

/// Keep the result bound to a named variable (not `_`) until the code under
/// test has finished connecting; dropping it frees the port.
#[cfg(test)]
pub(crate) fn held_refused_port() -> HeldRefusedPort {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind held-port listener");
    let client = std::net::TcpStream::connect(listener.local_addr().expect("listener addr"))
        .expect("connect");
    let port = client.local_addr().expect("client addr").port();
    HeldRefusedPort {
        port,
        _listener: listener,
        _client: client,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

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
        // https is probed since the transport moved to reqwest (Day 289):
        // a llama.cpp behind a TLS proxy or on a remote box has the same
        // `/props`, and the provider requests' TLS stack reaches it.
        assert_eq!(
            shown("https://llm.example.com/v1"),
            vec![
                "https://llm.example.com/v1/props".to_string(),
                "https://llm.example.com/props".to_string()
            ]
        );
        assert!(shown("ftp://host/v1").is_empty());
        assert!(shown("not a url").is_empty());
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
        // An https base URL is asked too (it was not before Day 289, when the
        // probe was hand-written HTTP/1.1 with no TLS).
        let tls = Some("https://llm.example.com/v1");
        assert!(should_probe("custom", "zz-local", tls, None, None));
        assert!(should_probe("openai", "zz-local", tls, None, None));
    }

    #[tokio::test]
    async fn a_closed_port_is_none_and_quick() {
        // Held, not bind-then-drop (#1317): a parallel stub could be given
        // a freed port and answer.
        let held = held_refused_port();
        let port = held.port;
        let start = Instant::now();
        assert_eq!(
            probe_llamacpp_window(&format!("http://127.0.0.1:{port}/v1"), "k").await,
            None
        );
        assert!(start.elapsed() <= PROBE_BUDGET + Duration::from_millis(200));
        drop(held);
    }

    #[tokio::test]
    async fn a_silent_server_costs_at_most_the_budget() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        // Accepts (the kernel backlog does) but never answers.
        let start = Instant::now();
        assert_eq!(
            probe_llamacpp_window(&format!("http://127.0.0.1:{port}/v1"), "k").await,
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
