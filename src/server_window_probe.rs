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
//! window is real" question.
//!
//! Ollama slice (Day 290): the `ollama` arm asks `GET <root>/api/ps`
//! instead, which lists the models currently LOADED with the
//! `context_length` each was loaded with (the VRAM-based default or
//! `OLLAMA_CONTEXT_LENGTH`). `/api/show`'s `<arch>.context_length` is only
//! the trained ceiling and is never read. A cold server (the model not
//! loaded yet) lists nothing for it; Ollama's own launcher would load the
//! model with an empty generate to measure, but a startup probe must not
//! cost a model load, so cold means "record nothing" and the guess stays,
//! exactly as before. A lazy re-probe after the first reply is the
//! follow-up for the cold case (#1287).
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
    ["/v1/props", "/props"]
        .iter()
        .filter_map(|suffix| server_url(base_url, suffix))
        .collect()
}

/// `suffix` appended to the server root of `base_url`: the path with a
/// trailing `/v1` removed, query, fragment and credentials dropped. `None`
/// for anything but an `http`/`https` URL with a host.
fn server_url(base_url: &str, suffix: &str) -> Option<url::Url> {
    let mut u = url::Url::parse(base_url.trim()).ok()?;
    if !matches!(u.scheme(), "http" | "https") || u.host_str().is_none() {
        return None;
    }
    u.set_query(None);
    u.set_fragment(None);
    let _ = u.set_username("");
    let _ = u.set_password(None);
    let path = u.path().trim_end_matches('/').to_string();
    let root = path.strip_suffix("/v1").unwrap_or(&path).to_string();
    u.set_path(&format!("{root}{suffix}"));
    Some(u)
}

/// Ollama's list of loaded models for `base_url`: `<root>/api/ps`.
pub(crate) fn ollama_ps_url(base_url: &str) -> Option<url::Url> {
    server_url(base_url, "/api/ps")
}

/// A model reference the way Ollama compares them: case-insensitive, and a
/// name without a tag means `:latest` (`qwen3` is `qwen3:latest`). The tag is
/// looked for after the last `/`, so a registry host's `:port` is not a tag.
fn ollama_model_ref(name: &str) -> String {
    let name = name.trim().to_ascii_lowercase();
    let last = name.rsplit('/').next().unwrap_or(&name);
    if last.contains(':') {
        name
    } else {
        format!("{name}:latest")
    }
}

/// The loaded window of `model` in an Ollama `/api/ps` body: the
/// `context_length` of the entry whose `name` or `model` is the same
/// reference (see [`ollama_model_ref`]), if it is a positive integer. An
/// empty list (cold server), another model, or a missing / zero / non-integer
/// `context_length` is `None`.
pub(crate) fn parse_ollama_ps(body: &str, model: &str) -> Option<u64> {
    let v: serde_json::Value = serde_json::from_str(body).ok()?;
    let want = ollama_model_ref(model);
    let same = |e: &serde_json::Value, key: &str| {
        e.get(key)
            .and_then(|s| s.as_str())
            .is_some_and(|s| ollama_model_ref(s) == want)
    };
    v.get("models")?
        .as_array()?
        .iter()
        .find(|e| same(e, "name") || same(e, "model"))?
        .get("context_length")?
        .as_u64()
        .filter(|n| *n > 0)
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

/// Ask the Ollama server at `base_url` which window `model` is loaded with
/// (`GET <root>/api/ps`). Bounded by [`PROBE_BUDGET`], no retry. Never loads
/// a model: a model that is not loaded is `None`, and the guess stays.
pub(crate) async fn probe_ollama_window(base_url: &str, model: &str, api_key: &str) -> Option<u64> {
    let client = probe_client()?;
    let url = ollama_ps_url(base_url)?;
    let ask = async {
        http_get(&client, &url, api_key)
            .await
            .and_then(|b| parse_ollama_ps(&b, model))
    };
    tokio::time::timeout(PROBE_BUDGET, ask).await.ok().flatten()
}

/// The arms a user points at their own server. A hosted vendor's arm
/// (openrouter, groq, ...) with a base URL is a proxy for that vendor, never
/// llama.cpp, so it is not asked: its key goes only where chat requests go.
/// `ollama` is asked through its own window API (`/api/ps`), not `/props`.
const SELF_HOSTED_ARMS: &[&str] = &["custom", "openai", "ollama"];

/// The base URL the probe asks and every reader keys on: the user's, else
/// (on the ollama arm only) [`crate::agent_builder::OLLAMA_DEFAULT_BASE_URL`],
/// the same default the chat requests use. `custom`/`openai` with no base URL
/// stay `None`, as before.
pub(crate) fn probe_base_url(provider: &str, base_url: Option<&str>) -> Option<String> {
    match (provider, base_url) {
        (_, Some(b)) => Some(b.to_string()),
        ("ollama", None) => Some(crate::agent_builder::OLLAMA_DEFAULT_BASE_URL.to_string()),
        _ => None,
    }
}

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

/// The window the server at a base URL reported this process, once, with
/// the name of the field it came from (`n_ctx` or `context_length`).
static SERVER_WINDOW: OnceLock<(String, u32, &'static str)> = OnceLock::new();

/// The window reported by the server at `base_url`, if this process asked it
/// and it answered. Any other base URL (or none) gets `None`.
pub(crate) fn server_window_for(base_url: Option<&str>) -> Option<u32> {
    let (url, n, _) = SERVER_WINDOW.get()?;
    (base_url? == url).then_some(*n)
}

/// [`server_window_for`] keyed by the arm's resolved URL ([`probe_base_url`]),
/// the one key the writer ([`probe_and_record`]) also uses.
pub(crate) fn server_window_for_arm(provider: &str, base_url: Option<&str>) -> Option<u32> {
    server_window_for(probe_base_url(provider, base_url).as_deref())
}

/// The reported window regardless of base URL, for wording a note that only
/// sees the window value.
pub(crate) fn reported_window() -> Option<u32> {
    SERVER_WINDOW.get().map(|(_, n, _)| *n)
}

/// The server's own name for the reported window, for the notes that quote
/// it: `n_ctx` (llama.cpp) or `context_length` (Ollama).
pub(crate) fn reported_window_field() -> &'static str {
    SERVER_WINDOW.get().map_or("n_ctx", |(_, _, f)| *f)
}

/// Run the probe for `config` if [`should_probe`] holds and record what the
/// server reported. Startup only; silent on every failure.
pub(crate) async fn probe_and_record(config: &crate::agent_builder::AgentConfig) {
    let Some(base_url) = probe_base_url(&config.provider, config.base_url.as_deref()) else {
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
    let reported = if config.provider == "ollama" {
        probe_ollama_window(&base_url, &config.model, &config.api_key)
            .await
            .map(|n| (n, "context_length"))
    } else {
        probe_llamacpp_window(&base_url, &config.api_key)
            .await
            .map(|n| (n, "n_ctx"))
    };
    if let Some((n, field)) = reported {
        let n = u32::try_from(n).unwrap_or(u32::MAX);
        let _ = SERVER_WINDOW.set((base_url, n, field));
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

    /// `/api/ps` as Ollama sends it (trimmed): one entry per loaded model.
    fn ps(entries: &[(&str, &str, &str)]) -> String {
        let models: Vec<String> = entries
            .iter()
            .map(|(name, model, ctx)| {
                let ctx = if ctx.is_empty() {
                    String::new()
                } else {
                    format!(",\"context_length\":{ctx}")
                };
                format!(
                    "{{\"name\":\"{name}\",\"model\":\"{model}\",\"size\":1,\"size_vram\":1{ctx}}}"
                )
            })
            .collect();
        format!("{{\"models\":[{}]}}", models.join(","))
    }

    #[test]
    fn ollama_ps_matches_the_loaded_model_by_name_or_model() {
        let body = ps(&[("qwen3:8b", "qwen3:8b", "40960")]);
        assert_eq!(parse_ollama_ps(&body, "qwen3:8b"), Some(40960));
        // By `model` when `name` differs (an alias).
        let body = ps(&[("my-alias:latest", "qwen3:8b", "16384")]);
        assert_eq!(parse_ollama_ps(&body, "qwen3:8b"), Some(16384));
        assert_eq!(parse_ollama_ps(&body, "my-alias"), Some(16384));
        // The right entry among several.
        let body = ps(&[
            ("llama3.2:latest", "llama3.2:latest", "8192"),
            ("qwen3:8b", "qwen3:8b", "32768"),
        ]);
        assert_eq!(parse_ollama_ps(&body, "qwen3:8b"), Some(32768));
        assert_eq!(parse_ollama_ps(&body, "llama3.2"), Some(8192));
    }

    #[test]
    fn ollama_ps_treats_a_missing_tag_as_latest() {
        let body = ps(&[("qwen3:latest", "qwen3:latest", "40960")]);
        assert_eq!(parse_ollama_ps(&body, "qwen3"), Some(40960));
        assert_eq!(parse_ollama_ps(&body, "Qwen3:Latest"), Some(40960));
        let body = ps(&[("qwen3", "qwen3", "40960")]);
        assert_eq!(parse_ollama_ps(&body, "qwen3:latest"), Some(40960));
        // A registry host's port is not a tag.
        let body = ps(&[("host:5000/ns/m:latest", "host:5000/ns/m:latest", "4096")]);
        assert_eq!(parse_ollama_ps(&body, "host:5000/ns/m"), Some(4096));
        // A different tag is a different model.
        let body = ps(&[("qwen3:14b", "qwen3:14b", "40960")]);
        assert_eq!(parse_ollama_ps(&body, "qwen3"), None);
        assert_eq!(parse_ollama_ps(&body, "qwen3:8b"), None);
    }

    #[test]
    fn ollama_ps_cold_other_or_bad_context_is_none() {
        assert_eq!(parse_ollama_ps(r#"{"models":[]}"#, "qwen3"), None);
        assert_eq!(parse_ollama_ps(r#"{"models":null}"#, "qwen3"), None);
        assert_eq!(parse_ollama_ps(r#"{}"#, "qwen3"), None);
        assert_eq!(parse_ollama_ps("not json", "qwen3"), None);
        let other = ps(&[("llama3.2:latest", "llama3.2:latest", "8192")]);
        assert_eq!(parse_ollama_ps(&other, "qwen3"), None);
        for ctx in ["", "0", "-1", "8192.5", "\"8192\""] {
            let body = ps(&[("qwen3:latest", "qwen3:latest", ctx)]);
            assert_eq!(parse_ollama_ps(&body, "qwen3"), None, "{ctx}");
        }
    }

    #[test]
    fn ollama_ps_url_is_the_root_api_ps() {
        let shown = |b: &str| ollama_ps_url(b).map(|u| u.to_string());
        let want = Some("http://localhost:11434/api/ps".to_string());
        assert_eq!(shown("http://localhost:11434/v1"), want);
        assert_eq!(shown("http://localhost:11434/v1/"), want);
        assert_eq!(shown("http://localhost:11434"), want);
        assert_eq!(
            shown("https://u:p@gpu.example/ollama/v1?x=1"),
            Some("https://gpu.example/ollama/api/ps".to_string())
        );
        assert_eq!(shown("ftp://host/v1"), None);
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
        // Ollama is asked (through `/api/ps`, Day 290), at the user's URL
        // or its default one.
        assert!(should_probe("ollama", "zz-local", url, None, None));
        let ollama_default = probe_base_url("ollama", None);
        assert_eq!(
            ollama_default.as_deref(),
            Some(crate::agent_builder::OLLAMA_DEFAULT_BASE_URL)
        );
        assert!(should_probe(
            "ollama",
            "zz-local",
            ollama_default.as_deref(),
            None,
            None
        ));
        assert!(!should_probe("ollama", "zz-local", url, Some(1234), None));
        // The other arms gain no default URL.
        assert_eq!(probe_base_url("custom", None), None);
        assert_eq!(probe_base_url("openai", None), None);
        assert_eq!(probe_base_url("custom", url), url.map(String::from));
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
