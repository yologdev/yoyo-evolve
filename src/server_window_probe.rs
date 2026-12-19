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
//! exactly as before. Day 292: after the first completed reply in the REPL
//! the model IS loaded, with the window `/v1` used, so `/api/ps` is read once
//! more ([`reprobe_ollama_after_first_reply`]) and the agent is rebuilt for
//! the next turn ([`apply_window_read_after_first_reply`]). A `-p` run has no
//! next turn, so a cold `-p` run still ran on the guess (superseded Day 293,
//! below; the sentence is kept as the record).
//!
//! Cold `-p` slice (Day 293): "a startup probe must not cost a model load"
//! does not hold for a one-shot `-p` run on the `ollama` arm, whose first
//! request loads the model anyway. There only, when `/api/ps` answered
//! without the model, [`load_then_read_ollama`] sends Ollama's documented
//! load call (`POST <root>/api/generate`, `{"model": <id>}`, no prompt)
//! and reads `/api/ps` once more, bounded by [`OLLAMA_LOAD_BUDGET`]: the
//! load moves earlier rather than being added (reasoning; no real Ollama's
//! latency was measured). The REPL and piped mode never load; the REPL
//! keeps its after-first-reply re-read.
//!
//! LM Studio slice (Day 291): LM Studio has no `/props`, and its
//! OpenAI-compatible `/v1/models` carries no context field
//! (lmstudio-bug-tracker#2139). So on the `custom`/`openai` arms, only after
//! both props paths gave nothing, the probe asks LM Studio's native lists:
//! `GET <root>/api/v1/models` (v1, which LM Studio recommends), reading
//! `loaded_instances[].config.context_length`, then `<root>/api/v0/models`
//! (older builds) only if v1 gave nothing, reading `loaded_context_length`
//! of an entry whose `state` is `"loaded"`. Both lists also carry
//! `max_context_length`, the model's trained ceiling (the docs' example:
//! 4096 loaded against 262144); it is never read (Kilo Code #11159 read it
//! and compaction never fired). The configured id must match a v1 `key` or
//! loaded-instance `id`, or a v0 `id`, exactly (ASCII case-insensitive); the
//! only loaded model is never taken for an id that does not match, and a
//! model not loaded keeps the guess, as on Ollama. llama.cpp and LM Studio
//! share ONE [`PROBE_BUDGET`] ([`probe_self_hosted_window`]). The fixtures
//! are LM Studio's documented v1 shape and a user's pasted v0 reply
//! (lmstudio-bug-tracker#726), not a live LM Studio.
//!
//! vLLM slice (Day 293): vLLM has neither `/props` nor LM Studio's lists,
//! but its `GET <root>/v1/models` cards carry `max_model_len` (vllm's
//! `ModelCard`, `vllm/entrypoints/serve/engine/protocol.py`). A LoRA
//! adapter's card leaves it null and names its base in `parent`
//! (`vllm/entrypoints/openai/models/serving.py`), so the adapter takes the
//! parent card's window. Asked LAST, after llama.cpp and LM Studio, inside
//! the same budget, with the same exact id match; no matching card keeps
//! the guess. The fixtures are hand-written from those two files, not a
//! live vLLM.
//!
//! The probe runs once at startup, only when [`should_probe`] holds: no user
//! window, no user cap, a base URL, an arm whose output a window sizes, and
//! an id with no preset. It is a reqwest GET (the client and TLS stack
//! yoagent's provider requests already use, so `http` and `https` alike),
//! bounded by [`PROBE_BUDGET`] in total, with no retry. Every failure
//! (refused, TLS error, timeout, non-200, redirect, non-JSON, missing or
//! non-positive `n_ctx`) is `None`
//! and silent, so every server that is none of llama.cpp, LM Studio or vLLM
//! (nor, on its own arm, Ollama) behaves exactly as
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

/// LM Studio's native model lists for `base_url`, in the order they are
/// tried: `<root>/api/v1/models` (the v1 REST API LM Studio recommends),
/// then `<root>/api/v0/models` (older builds). `<root>` is built exactly as
/// for [`props_urls`]. Never the OpenAI-compatible `/v1/models`, which
/// carries no context field (lmstudio-bug-tracker#2139).
pub(crate) fn lmstudio_models_urls(base_url: &str) -> Vec<url::Url> {
    ["/api/v1/models", "/api/v0/models"]
        .iter()
        .filter_map(|suffix| server_url(base_url, suffix))
        .collect()
}

/// `true` when `got` names `model`: exact, ASCII case-insensitive, outer
/// whitespace ignored. No prefix, tag or "only loaded model" rule.
fn lmstudio_same_model(got: Option<&serde_json::Value>, model: &str) -> bool {
    got.and_then(|s| s.as_str())
        .is_some_and(|s| s.trim().eq_ignore_ascii_case(model.trim()))
}

/// The window `model` is LOADED with, from an LM Studio v1 `GET
/// /api/v1/models` body: `loaded_instances[].config.context_length`.
/// An instance whose `id` is `model` wins; otherwise a model whose `key` is
/// `model` gives the smallest positive window among its loaded instances
/// (several instances may differ, and the smaller one is the safe side).
/// `max_context_length` is the trained ceiling and is never read. Not
/// listed, listed with no loaded instance, or no positive integer: `None`.
pub(crate) fn parse_lmstudio_v1_models(body: &str, model: &str) -> Option<u64> {
    let v: serde_json::Value = serde_json::from_str(body).ok()?;
    let models = v.get("models")?.as_array()?;
    let window = |inst: &serde_json::Value| {
        inst.get("config")?
            .get("context_length")?
            .as_u64()
            .filter(|n| *n > 0)
    };
    let instances = |m: &serde_json::Value| {
        m.get("loaded_instances")
            .and_then(|i| i.as_array())
            .cloned()
            .unwrap_or_default()
    };
    if let Some(n) = models
        .iter()
        .flat_map(instances)
        .find(|i| lmstudio_same_model(i.get("id"), model))
        .and_then(|i| window(&i))
    {
        return Some(n);
    }
    models
        .iter()
        .filter(|m| lmstudio_same_model(m.get("key"), model))
        .flat_map(instances)
        .filter_map(|i| window(&i))
        .min()
}

/// The window `model` is LOADED with, from an older LM Studio's `GET
/// /api/v0/models` body: `loaded_context_length` of the `data[]` entry whose
/// `id` is `model`, only when its `state` is `"loaded"`. `max_context_length`
/// is never read.
pub(crate) fn parse_lmstudio_v0_models(body: &str, model: &str) -> Option<u64> {
    let v: serde_json::Value = serde_json::from_str(body).ok()?;
    v.get("data")?
        .as_array()?
        .iter()
        .find(|e| lmstudio_same_model(e.get("id"), model))
        .filter(|e| e.get("state").and_then(|s| s.as_str()) == Some("loaded"))?
        .get("loaded_context_length")?
        .as_u64()
        .filter(|n| *n > 0)
}

/// vLLM's OpenAI-compatible model list for `base_url`: `<root>/v1/models`
/// (a trailing `/v1` on the base URL is not doubled).
pub(crate) fn vllm_models_url(base_url: &str) -> Option<url::Url> {
    server_url(base_url, "/v1/models")
}

/// The window vLLM serves `model` with, from its `GET /v1/models` body:
/// `max_model_len` of the card whose `id` names `model` (the same exact,
/// case-insensitive match as LM Studio's lists). A LoRA adapter's card
/// carries `max_model_len: null` and `parent: "<base id>"`; it takes the
/// parent card's value. No matching card, a parent that is not listed, or
/// no positive integer: `None`. An OpenAI or LM Studio `/v1/models` body has
/// no `max_model_len`, so it is `None` too.
pub(crate) fn parse_vllm_models(body: &str, model: &str) -> Option<u64> {
    let v: serde_json::Value = serde_json::from_str(body).ok()?;
    let cards = v.get("data")?.as_array()?;
    let card = |name: &str| {
        cards
            .iter()
            .find(|c| lmstudio_same_model(c.get("id"), name))
    };
    let window = |c: &serde_json::Value| {
        c.get("max_model_len")
            .and_then(|n| n.as_u64())
            .filter(|n| *n > 0)
    };
    let own = card(model)?;
    if let Some(n) = window(own) {
        return Some(n);
    }
    // Only a null/missing window defers to the parent: a card that states
    // a bad value (0, negative, a string) is not overridden.
    if own.get("max_model_len").is_some_and(|n| !n.is_null()) {
        return None;
    }
    let parent = own.get("parent")?.as_str()?;
    window(card(parent)?)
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
    // #1323: yoagent's added roots reach only clients yoagent builds.
    crate::tls_preflight::add_fallback_roots(reqwest::Client::builder())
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
/// `/props`. Unbounded; [`probe_self_hosted_window`] bounds it.
async fn ask_llamacpp(client: &reqwest::Client, base_url: &str, api_key: &str) -> Option<u64> {
    for u in props_urls(base_url) {
        if let Some(n) = http_get(client, &u, api_key)
            .await
            .and_then(|b| parse_llamacpp_props(&b))
        {
            return Some(n);
        }
    }
    None
}

/// Ask an LM Studio server at `base_url` which window `model` is loaded
/// with: `GET <root>/api/v1/models`, then `<root>/api/v0/models` only if v1
/// gave nothing. Returns the window and the server's name for it
/// (`context_length` from v1, `loaded_context_length` from v0). Never loads
/// a model. Unbounded; [`probe_self_hosted_window`] bounds it.
async fn ask_lmstudio(
    client: &reqwest::Client,
    base_url: &str,
    model: &str,
    api_key: &str,
) -> Option<(u64, &'static str)> {
    type Parser = fn(&str, &str) -> Option<u64>;
    let readers: [(Parser, &'static str); 2] = [
        (parse_lmstudio_v1_models, "context_length"),
        (parse_lmstudio_v0_models, "loaded_context_length"),
    ];
    for (u, (parse, field)) in lmstudio_models_urls(base_url).iter().zip(readers) {
        if let Some(n) = http_get(client, u, api_key)
            .await
            .and_then(|b| parse(&b, model))
        {
            return Some((n, field));
        }
    }
    None
}

/// Ask a vLLM server at `base_url` which window it serves `model` with
/// (`<root>/v1/models`, `max_model_len`). Unbounded;
/// [`probe_self_hosted_window`] bounds it.
async fn ask_vllm(
    client: &reqwest::Client,
    base_url: &str,
    model: &str,
    api_key: &str,
) -> Option<u64> {
    let u = vllm_models_url(base_url)?;
    http_get(client, &u, api_key)
        .await
        .and_then(|b| parse_vllm_models(&b, model))
}

/// The non-ollama self-hosted arms: llama.cpp's `/props` first, then LM
/// Studio's model lists only if that gave nothing, then vLLM's
/// `/v1/models` last, all inside ONE [`PROBE_BUDGET`] (the budget is not
/// renewed between servers).
pub(crate) async fn probe_self_hosted_window(
    base_url: &str,
    model: &str,
    api_key: &str,
) -> Option<(u64, &'static str)> {
    let client = probe_client()?;
    let sequence = async {
        if let Some(n) = ask_llamacpp(&client, base_url, api_key).await {
            return Some((n, "n_ctx"));
        }
        if let Some(found) = ask_lmstudio(&client, base_url, model, api_key).await {
            return Some(found);
        }
        ask_vllm(&client, base_url, model, api_key)
            .await
            .map(|n| (n, "max_model_len"))
    };
    tokio::time::timeout(PROBE_BUDGET, sequence)
        .await
        .ok()
        .flatten()
}

/// Ask the Ollama server at `base_url` which window `model` is loaded with
/// (`GET <root>/api/ps`). Bounded by [`PROBE_BUDGET`], no retry. Never loads
/// a model: a model that is not loaded is `None`, and the guess stays.
pub(crate) async fn probe_ollama_window(base_url: &str, model: &str, api_key: &str) -> Option<u64> {
    read_ollama_ps(base_url, model, api_key).await.flatten()
}

/// [`probe_ollama_window`], telling "no answer" (outer `None`: refused,
/// timeout, non-200, not a `/api/ps` body) apart from "answered, and this
/// model is not loaded" (`Some(None)`). Only the second is a cold server
/// worth a load ([`load_then_read_ollama`]); a server that did not answer
/// `/api/ps` in [`PROBE_BUDGET`] is not sent a load that could wait
/// [`OLLAMA_LOAD_BUDGET`].
async fn read_ollama_ps(base_url: &str, model: &str, api_key: &str) -> Option<Option<u64>> {
    let client = probe_client()?;
    let url = ollama_ps_url(base_url)?;
    let ask = async {
        let body = http_get(&client, &url, api_key).await?;
        let listed = serde_json::from_str::<serde_json::Value>(&body)
            .ok()?
            .get("models")?
            .is_array();
        listed.then(|| parse_ollama_ps(&body, model))
    };
    tokio::time::timeout(PROBE_BUDGET, ask).await.ok().flatten()
}

/// How long a one-shot `-p` run waits for a cold Ollama server to load the
/// model before giving up and keeping the guess. A load reads the weights
/// from disk into (V)RAM: seconds for a small model on an SSD, tens of
/// seconds for a large one. The run's first `/v1` request would wait for
/// that same load, so the wait is moved earlier, not added; the bound only
/// stops a server that never answers from hanging the run. 60 s covers a
/// typical load; a slower one times out here and the run continues on the
/// guess exactly as before (the server may still be loading, and the first
/// request then waits for it as it always did).
pub(crate) const OLLAMA_LOAD_BUDGET: Duration = Duration::from_secs(60);

/// One `POST` of a JSON body with the run's bearer key (same rule as
/// [`http_get`]); `true` on a 200. The response body is not read beyond
/// what reqwest needs to finish the exchange.
async fn http_post_json(
    client: &reqwest::Client,
    url: &url::Url,
    api_key: &str,
    body: &serde_json::Value,
) -> bool {
    // The body by hand, not `.json()`: yoyo's own reqwest features do not
    // include `json` (it is only unified in through yoagent today).
    let mut req = client
        .post(url.as_str())
        .header(reqwest::header::CONTENT_TYPE, "application/json")
        .body(body.to_string());
    if !api_key.is_empty() && !api_key.chars().any(|c| c.is_control()) {
        req = req.bearer_auth(api_key);
    }
    match req.send().await {
        Ok(resp) => resp.status() == reqwest::StatusCode::OK,
        Err(_) => false,
    }
}

/// `<root>/api/generate`, Ollama's native generate endpoint, at the same
/// root as [`ollama_ps_url`].
fn ollama_generate_url(base_url: &str) -> Option<url::Url> {
    server_url(base_url, "/api/generate")
}

/// #1287, cold Ollama in one-shot `-p`: load `model`, then read its window.
///
/// Ollama documents a generate request with no prompt as "Load a model"
/// (<https://github.com/ollama/ollama/blob/main/docs/api.md#load-a-model>:
/// "If an empty prompt is provided, the model will be loaded into memory",
/// body `{"model": "llama3.2"}`). So this sends exactly `{"model": <id>}`,
/// no prompt and no `options`, so the load takes the server's own window
/// (default, `OLLAMA_CONTEXT_LENGTH`, Modelfile `num_ctx`), then asks
/// `/api/ps` once. That this matches the window the run's `/v1` requests
/// get rests on Ollama's documented precedence (ollama#18229), not on a
/// measurement; if it does not, Ollama reloads at the first `/v1` request
/// (one extra load) and the window read here may describe the first load.
///
/// The whole exchange, load and read, is bounded by `budget`; any failure
/// or timeout is `None` and silent.
pub(crate) async fn load_then_read_ollama(
    base_url: &str,
    model: &str,
    api_key: &str,
    budget: Duration,
) -> Option<u64> {
    let generate = ollama_generate_url(base_url)?;
    let client = crate::tls_preflight::add_fallback_roots(reqwest::Client::builder())
        .timeout(budget)
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .ok()?;
    let load_and_read = async {
        let body = serde_json::json!({ "model": model });
        if !http_post_json(&client, &generate, api_key, &body).await {
            return None;
        }
        probe_ollama_window(base_url, model, api_key).await
    };
    tokio::time::timeout(budget, load_and_read)
        .await
        .ok()
        .flatten()
}

/// The arms a user points at their own server. A hosted vendor's arm
/// (openrouter, groq, ...) with a base URL is a proxy for that vendor, never
/// llama.cpp, so it is not asked: its key goes only where chat requests go.
/// `ollama` is asked through its own window API (`/api/ps`), not `/props`;
/// `custom`/`openai` ask `/props`, then LM Studio's `/api/v1|v0/models`.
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
/// the name of the field it came from (`n_ctx`, `context_length`,
/// `loaded_context_length` or `max_model_len`).
static SERVER_WINDOW: OnceLock<(String, u32, &'static str, ServerKind)> = OnceLock::new();

/// Which server answered the probe, so a note can name that server's own
/// setting for its window (#1287): every one of them is set on the server,
/// never in yoyo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ServerKind {
    /// `llama-server`, via `/props` `n_ctx`.
    LlamaCpp,
    /// Ollama, via `/api/ps` `context_length`.
    Ollama,
    /// LM Studio, via its native model lists.
    LmStudio,
    /// vLLM, via `/v1/models` `max_model_len`.
    Vllm,
}

/// The kind of server behind a field name [`probe_and_record`] stores, on
/// `provider`'s arm: the ollama arm asks only `/api/ps`; elsewhere `n_ctx`
/// is llama.cpp's and both `context_length` fields are LM Studio's.
pub(crate) fn server_kind(provider: &str, field: &str) -> ServerKind {
    match (provider, field) {
        ("ollama", _) => ServerKind::Ollama,
        (_, "n_ctx") => ServerKind::LlamaCpp,
        (_, "max_model_len") => ServerKind::Vllm,
        _ => ServerKind::LmStudio,
    }
}

/// The kind of server that reported this arm's window, keyed exactly like
/// [`server_window_for_arm`]: `None` when that function is `None`.
pub(crate) fn server_kind_for_arm(provider: &str, base_url: Option<&str>) -> Option<ServerKind> {
    let (url, _, _, kind) = SERVER_WINDOW.get()?;
    (probe_base_url(provider, base_url)?.as_str() == url).then_some(*kind)
}

/// The window reported by the server at `base_url`, if this process asked it
/// and it answered. Any other base URL (or none) gets `None`.
pub(crate) fn server_window_for(base_url: Option<&str>) -> Option<u32> {
    let (url, n, _, _) = SERVER_WINDOW.get()?;
    (base_url? == url).then_some(*n)
}

/// [`server_kind_for_arm`], but `None` whenever the user gave a window: a
/// user window wins over the probe, so it is never the server's (#1287).
pub(crate) fn server_kind_unless_user_window(
    user_context_window: Option<u32>,
    provider: &str,
    base_url: Option<&str>,
) -> Option<ServerKind> {
    user_context_window
        .is_none()
        .then(|| server_kind_for_arm(provider, base_url))
        .flatten()
}

/// [`server_window_for`] keyed by the arm's resolved URL ([`probe_base_url`]),
/// the one key the writer ([`probe_and_record`]) also uses.
pub(crate) fn server_window_for_arm(provider: &str, base_url: Option<&str>) -> Option<u32> {
    server_window_for(probe_base_url(provider, base_url).as_deref())
}

/// The reported window regardless of base URL, for wording a note that only
/// sees the window value.
pub(crate) fn reported_window() -> Option<u32> {
    SERVER_WINDOW.get().map(|(_, n, _, _)| *n)
}

/// The server's own name for the reported window, for the notes that quote
/// it: `n_ctx` (llama.cpp), `context_length` (Ollama, LM Studio v1) or
/// `loaded_context_length` (LM Studio v0).
pub(crate) fn reported_window_field() -> &'static str {
    SERVER_WINDOW.get().map_or("n_ctx", |(_, _, f, _)| *f)
}

/// The `ollama` arm's startup read: `/api/ps`, and, only when `one_shot`
/// and the server answered without this model, [`load_then_read_ollama`]
/// within `load_budget` (a parameter so tests can shorten it). A server
/// that did not answer `/api/ps` is never sent a load.
async fn ollama_startup_window(
    base_url: &str,
    model: &str,
    api_key: &str,
    one_shot: bool,
    load_budget: Duration,
) -> Option<u64> {
    match read_ollama_ps(base_url, model, api_key).await {
        Some(Some(n)) => Some(n),
        Some(None) if one_shot => {
            load_then_read_ollama(base_url, model, api_key, load_budget).await
        }
        _ => None,
    }
}

/// Run the probe for `config` if [`should_probe`] holds and record what the
/// server reported. Startup only; silent on every failure.
///
/// `one_shot` is `true` only for a `-p` run. There, on the `ollama` arm, a
/// server that answers `/api/ps` without this model (cold) is sent Ollama's
/// load call first ([`load_then_read_ollama`]): a `-p` run has no second
/// turn for [`reprobe_ollama_after_first_reply`], and its first request
/// would load the model anyway. Every other run never loads a model.
pub(crate) async fn probe_and_record(config: &crate::agent_builder::AgentConfig, one_shot: bool) {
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
        ollama_startup_window(
            &base_url,
            &config.model,
            &config.api_key,
            one_shot,
            OLLAMA_LOAD_BUDGET,
        )
        .await
        .map(|n| (n, "context_length"))
    } else {
        probe_self_hosted_window(&base_url, &config.model, &config.api_key).await
    };
    if let Some((n, field)) = reported {
        let n = u32::try_from(n).unwrap_or(u32::MAX);
        let kind = server_kind(&config.provider, field);
        let _ = SERVER_WINDOW.set((base_url, n, field, kind));
    }
}

/// #1287 cold Ollama: the second `/api/ps` read, without the global. Asks
/// only on the `ollama` arm and only where [`should_probe`] holds (no user
/// window or cap, an id with no preset); every other case sends nothing.
/// Returns the base URL the window is keyed by, and the window.
async fn reread_cold_ollama(
    provider: &str,
    model: &str,
    base_url: Option<&str>,
    api_key: &str,
    user_max_tokens: Option<u32>,
    user_context_window: Option<u32>,
) -> Option<(String, u32)> {
    if provider != "ollama" {
        return None;
    }
    let url = probe_base_url(provider, base_url)?;
    if !should_probe(
        provider,
        model,
        Some(&url),
        user_max_tokens,
        user_context_window,
    ) {
        return None;
    }
    let n = probe_ollama_window(&url, model, api_key).await?;
    Some((url, u32::try_from(n).unwrap_or(u32::MAX)))
}

/// After the first completed reply, read a cold Ollama server's window once
/// more: the reply loaded the model, so `/api/ps` now lists it with the
/// window it really runs (no load, no VRAM). Records it where
/// [`probe_and_record`] does, so every reader ([`server_window_for_arm`],
/// the window-sized cap) sees it. `None`, with no request, when startup
/// already recorded a window or the re-read does not apply.
pub(crate) async fn reprobe_ollama_after_first_reply(
    config: &crate::agent_builder::AgentConfig,
) -> Option<u32> {
    if SERVER_WINDOW.get().is_some() {
        return None;
    }
    let (url, n) = reread_cold_ollama(
        &config.provider,
        &config.model,
        config.base_url.as_deref(),
        &config.api_key,
        config.max_tokens,
        config.context_window,
    )
    .await?;
    SERVER_WINDOW
        .set((url, n, "context_length", ServerKind::Ollama))
        .ok()?;
    Some(n)
}

/// The one stderr line for a window read after the first reply. `cap` is the
/// output cap the rebuilt agent sends (`None` if it was not window-sized);
/// with `external_servers` connected the agent is NOT rebuilt (a rebuild
/// drops MCP/OpenAPI connections), so the line says when it applies instead.
pub(crate) fn window_after_first_reply_note(
    model: &str,
    window: u32,
    cap: Option<u32>,
    external_servers: u32,
    plain: bool,
) -> String {
    let mark = if plain { "note:" } else { "ℹ" };
    let shown = crate::cli::sanitize_for_display(model);
    let head = format!("{mark} Ollama loaded {shown}: its window is {window} tokens");
    if external_servers > 0 {
        let servers = crate::format::pluralize(external_servers as usize, "server", "servers");
        return format!(
            "{head}; restart yoyo to use it (rebuilding now would disconnect \
             {external_servers} MCP/OpenAPI {servers})"
        );
    }
    match cap {
        Some(cap) => format!("{head}; output cap is now {cap}"),
        None => format!("{head}; it applies from the next turn"),
    }
}

/// REPL wiring for the cold-Ollama re-read: run [`reprobe_ollama_after_first_reply`]
/// and, when it finds a window, rebuild `agent` (history kept) so the next
/// turn uses the window-sized cap, the window for compaction and the
/// small-window notes, exactly as a warm start would have. Call once.
pub(crate) async fn apply_window_read_after_first_reply(
    config: &crate::agent_builder::AgentConfig,
    agent: &mut yoagent::agent::Agent,
    external_servers: u32,
) {
    let Some(window) = reprobe_ollama_after_first_reply(config).await else {
        return;
    };
    if external_servers == 0 {
        config.rebuild_preserving_messages(agent);
    }
    let cap = match crate::model_limits_note::output_cap_source_for(&config.model) {
        Some(crate::model_limits_note::OutputCapSource::FromServerWindow { cap, .. }) => Some(cap),
        _ => None,
    };
    let plain = crate::format::is_plain_output();
    eprintln!(
        "{}",
        window_after_first_reply_note(&config.model, window, cap, external_servers, plain)
    );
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
    fn server_kind_follows_the_arm_and_the_field() {
        assert_eq!(server_kind("ollama", "context_length"), ServerKind::Ollama);
        assert_eq!(server_kind("custom", "n_ctx"), ServerKind::LlamaCpp);
        assert_eq!(server_kind("openai", "n_ctx"), ServerKind::LlamaCpp);
        // LM Studio v1 shares Ollama's field name; the arm tells them apart.
        assert_eq!(
            server_kind("custom", "context_length"),
            ServerKind::LmStudio
        );
        assert_eq!(
            server_kind("custom", "loaded_context_length"),
            ServerKind::LmStudio
        );
        assert_eq!(server_kind("custom", "max_model_len"), ServerKind::Vllm);
        assert_eq!(server_kind("openai", "max_model_len"), ServerKind::Vllm);
    }

    /// A vLLM `/v1/models` body: one card per `(id, max_model_len JSON,
    /// parent JSON)`, the shape of vllm's `ModelCard`.
    fn vllm(cards: &[(&str, &str, &str)]) -> String {
        let data: Vec<String> = cards
            .iter()
            .map(|(id, len, parent)| {
                format!(
                    r#"{{"id":"{id}","object":"model","created":1,"owned_by":"vllm","root":"{id}","parent":{parent},"max_model_len":{len},"permission":[]}}"#
                )
            })
            .collect();
        format!(r#"{{"object":"list","data":[{}]}}"#, data.join(","))
    }

    #[test]
    fn vllm_reads_the_matching_cards_max_model_len() {
        let body = vllm(&[
            ("Qwen/Qwen3-8B", "32768", "null"),
            ("other/model", "4096", "null"),
        ]);
        assert_eq!(parse_vllm_models(&body, "Qwen/Qwen3-8B"), Some(32768));
        // Same match as LM Studio's lists: case and outer space only.
        assert_eq!(parse_vllm_models(&body, " qwen/qwen3-8b "), Some(32768));
        assert_eq!(parse_vllm_models(&body, "other/model"), Some(4096));
        // No prefix and no "only model listed" guess.
        assert_eq!(parse_vllm_models(&body, "Qwen/Qwen3"), None);
        assert_eq!(parse_vllm_models(&body, "zz-local"), None);
    }

    #[test]
    fn vllm_lora_card_takes_its_parents_window() {
        let body = vllm(&[
            ("base/model", "16384", "null"),
            ("my-lora", "null", r#""base/model""#),
        ]);
        assert_eq!(parse_vllm_models(&body, "my-lora"), Some(16384));
        // Missing (not null) on the adapter defers to the parent too.
        let missing = r#"{"data":[{"id":"base/model","max_model_len":16384},{"id":"my-lora","parent":"base/model"}]}"#;
        assert_eq!(parse_vllm_models(missing, "my-lora"), Some(16384));
        // Parent not listed, or no parent at all: nothing.
        let orphan = vllm(&[("my-lora", "null", r#""gone/model""#)]);
        assert_eq!(parse_vllm_models(&orphan, "my-lora"), None);
        let bare = vllm(&[("solo", "null", "null")]);
        assert_eq!(parse_vllm_models(&bare, "solo"), None);
    }

    #[test]
    fn vllm_rejects_everything_but_a_positive_integer() {
        for bad in ["0", "-1", "\"32768\"", "32768.5", "true", "{}"] {
            let body = vllm(&[("m", bad, "null")]);
            assert_eq!(parse_vllm_models(&body, "m"), None, "{bad}");
            // A stated bad value is not papered over by the parent's.
            let body = vllm(&[("base", "8192", "null"), ("m", bad, r#""base""#)]);
            assert_eq!(parse_vllm_models(&body, "m"), None, "{bad} with parent");
        }
        // An OpenAI or LM Studio `/v1/models` body names the model but has
        // no window: nothing, not a guess.
        let openai = r#"{"object":"list","data":[{"id":"m","object":"model","owned_by":"organization_owner"}]}"#;
        assert_eq!(parse_vllm_models(openai, "m"), None);
        for junk in ["", "not json", "[]", r#"{"data":{}}"#] {
            assert_eq!(parse_vllm_models(junk, "m"), None, "{junk}");
        }
    }

    #[test]
    fn vllm_url_is_root_v1_models_without_doubling() {
        for (base, want) in [
            ("http://h:8000/v1", "http://h:8000/v1/models"),
            ("http://h:8000/v1/", "http://h:8000/v1/models"),
            ("http://h:8000", "http://h:8000/v1/models"),
            ("https://u:p@h/proxy/v1?x=1#f", "https://h/proxy/v1/models"),
        ] {
            assert_eq!(
                vllm_models_url(base).map(|u| u.to_string()),
                Some(want.to_string()),
                "{base}"
            );
        }
        assert_eq!(vllm_models_url("ftp://h/v1"), None);
        assert_eq!(vllm_models_url("not a url"), None);
    }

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

    /// LM Studio v1 `GET /api/v1/models`, copied from the docs' example
    /// (lmstudio.ai/docs/developer/rest/list, read Day 291), trimmed of
    /// capability fields: the first model loaded at 4096 against a trained
    /// maximum of 262144, the second listed with no loaded instance.
    const LMS_V1: &str = r#"{"models":[
      {"type":"llm","publisher":"google","key":"google/gemma-4-26b-a4b",
       "display_name":"Gemma 4 26B A4B","architecture":"gemma4",
       "quantization":{"name":"Q4_K_M","bits_per_weight":4},
       "size_bytes":17990911801,"params_string":"26B-A4B",
       "loaded_instances":[{"id":"google/gemma-4-26b-a4b","config":{
         "context_length":4096,"eval_batch_size":512,"parallel":4,
         "flash_attention":true,"num_experts":8,"offload_kv_cache_to_gpu":true}}],
       "max_context_length":262144,"format":"gguf",
       "selected_variant":"google/gemma-4-26b-a4b@q4_k_m"},
      {"type":"llm","publisher":"deepseek","key":"deepseek-r1",
       "display_name":"DeepSeek R1","architecture":"deepseek",
       "size_bytes":40492610355,"params_string":"671B",
       "loaded_instances":[],"max_context_length":131072,"format":"gguf"}
    ]}"#;

    /// LM Studio v0 `GET /api/v0/models`. The loaded entry is the shape a
    /// user pasted in lmstudio-bug-tracker#726 (the v0 docs' own example
    /// lists only `not-loaded` entries, which carry no loaded field).
    const LMS_V0: &str = r#"{"data":[
      {"id":"google/gemma-3-4b","object":"model","type":"vlm","publisher":"google",
       "arch":"gemma3","compatibility_type":"gguf","quantization":"Q4_K_M",
       "state":"loaded","max_context_length":131072,"loaded_context_length":12918},
      {"id":"meta-llama-3.1-8b-instruct","object":"model","type":"llm",
       "publisher":"lmstudio-community","arch":"llama","compatibility_type":"gguf",
       "quantization":"Q4_K_M","state":"not-loaded","max_context_length":131072}
    ],"object":"list"}"#;

    #[test]
    fn lmstudio_v1_reads_the_loaded_window_not_the_trained_max() {
        assert_eq!(
            parse_lmstudio_v1_models(LMS_V1, "google/gemma-4-26b-a4b"),
            Some(4096)
        );
        // Exact id, ASCII case-insensitive.
        assert_eq!(
            parse_lmstudio_v1_models(LMS_V1, "Google/Gemma-4-26B-A4B"),
            Some(4096)
        );
        // Listed, but nothing loaded: not its trained 131072.
        assert_eq!(parse_lmstudio_v1_models(LMS_V1, "deepseek-r1"), None);
        // Another model loaded is not this model's window, even when it is
        // the only one loaded; a prefix is not a match either.
        assert_eq!(parse_lmstudio_v1_models(LMS_V1, "qwen3-8b"), None);
        assert_eq!(parse_lmstudio_v1_models(LMS_V1, "google/gemma-4"), None);
        for body in ["not json", "", "{}", r#"{"data":[]}"#] {
            assert_eq!(parse_lmstudio_v1_models(body, "deepseek-r1"), None);
        }
    }

    #[test]
    fn lmstudio_v1_matches_an_instance_id_and_takes_the_smaller_of_two() {
        let body = r#"{"models":[{"key":"qwen3-8b","max_context_length":40960,
          "loaded_instances":[
            {"id":"qwen3-8b","config":{"context_length":32768}},
            {"id":"qwen3-8b:2","config":{"context_length":8192}}]}]}"#;
        // The instance named exactly wins.
        assert_eq!(parse_lmstudio_v1_models(body, "qwen3-8b:2"), Some(8192));
        assert_eq!(parse_lmstudio_v1_models(body, "qwen3-8b"), Some(32768));
        // By key alone (no instance carries that id): the smaller window.
        let body = body.replace("\"id\":\"qwen3-8b\"", "\"id\":\"qwen3-8b:1\"");
        assert_eq!(parse_lmstudio_v1_models(&body, "qwen3-8b"), Some(8192));
        // A non-positive or non-integer window is no window.
        let bad = r#"{"models":[{"key":"m","loaded_instances":[{"id":"m","config":{"context_length":0}}]}]}"#;
        assert_eq!(parse_lmstudio_v1_models(bad, "m"), None);
        let bad = bad.replace(":0}", ":\"4096\"}");
        assert_eq!(parse_lmstudio_v1_models(&bad, "m"), None);
    }

    #[test]
    fn lmstudio_v0_reads_loaded_context_length_only_when_loaded() {
        assert_eq!(
            parse_lmstudio_v0_models(LMS_V0, "google/gemma-3-4b"),
            Some(12918)
        );
        // `not-loaded` and no loaded field: never its max_context_length.
        assert_eq!(
            parse_lmstudio_v0_models(LMS_V0, "meta-llama-3.1-8b-instruct"),
            None
        );
        // A stale loaded field on a not-loaded entry is not trusted.
        let stale = LMS_V0.replace("\"state\":\"loaded\"", "\"state\":\"not-loaded\"");
        assert_eq!(parse_lmstudio_v0_models(&stale, "google/gemma-3-4b"), None);
        assert_eq!(parse_lmstudio_v0_models(LMS_V0, "qwen3-8b"), None);
        assert_eq!(
            parse_lmstudio_v0_models("not json", "google/gemma-3-4b"),
            None
        );
    }

    #[test]
    fn lmstudio_urls_are_the_native_lists_at_the_server_root() {
        let shown = |b: &str| -> Vec<String> {
            lmstudio_models_urls(b)
                .iter()
                .map(|u| u.to_string())
                .collect()
        };
        let both = vec![
            "http://localhost:1234/api/v1/models".to_string(),
            "http://localhost:1234/api/v0/models".to_string(),
        ];
        assert_eq!(shown("http://localhost:1234/v1"), both);
        assert_eq!(shown("http://localhost:1234/v1/"), both);
        assert_eq!(shown("http://localhost:1234"), both);
        assert!(shown("ftp://host/v1").is_empty());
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

    /// A stub `/api/ps` that answers the `i`-th request with `bodies[i]`
    /// (the last body repeats) and records every request line.
    fn start_ps_stub(bodies: Vec<String>) -> (u16, std::sync::Arc<std::sync::Mutex<Vec<String>>>) {
        use std::io::{BufRead, BufReader, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind stub");
        let port = listener.local_addr().unwrap().port();
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let store = seen.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { continue };
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut request_line = String::new();
                if reader.read_line(&mut request_line).is_err() {
                    continue;
                }
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).unwrap_or(0) == 0 || line.trim().is_empty() {
                        break;
                    }
                }
                let n = {
                    let mut s = store.lock().unwrap();
                    s.push(request_line.trim_end().to_string());
                    s.len()
                };
                let body = &bodies[(n - 1).min(bodies.len() - 1)];
                let resp = format!(
                    "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = stream.write_all(resp.as_bytes());
            }
        });
        (port, seen)
    }

    /// #1287 cold Ollama: at startup `/api/ps` lists nothing (the model is
    /// not loaded); after the first reply it lists the model with the
    /// window it was loaded with, and the re-read returns exactly that.
    #[tokio::test]
    async fn cold_ollama_window_is_read_after_the_first_reply() {
        let loaded = ps(&[("qwen3:8b", "qwen3:8b", "8192")]);
        let (port, seen) = start_ps_stub(vec!["{\"models\":[]}".to_string(), loaded]);
        let base = format!("http://127.0.0.1:{port}/v1");
        // Startup: cold, nothing to record.
        assert_eq!(probe_ollama_window(&base, "qwen3:8b", "").await, None);
        // After the first reply: loaded, the window is read.
        let got = reread_cold_ollama("ollama", "qwen3:8b", Some(&base), "", None, None).await;
        assert_eq!(got, Some((base.clone(), 8192)));
        assert_eq!(
            *seen.lock().unwrap(),
            vec!["GET /api/ps HTTP/1.1", "GET /api/ps HTTP/1.1"],
            "only /api/ps may be asked, once per read"
        );
    }

    /// The near-misses that must send nothing: a user window, a user cap,
    /// and an arm that is not Ollama (a llama.cpp/LM Studio window is read
    /// at startup or not at all).
    #[tokio::test]
    async fn the_re_read_sends_nothing_where_it_does_not_apply() {
        let loaded = ps(&[("qwen3:8b", "qwen3:8b", "8192")]);
        let (port, seen) = start_ps_stub(vec![loaded]);
        let base = format!("http://127.0.0.1:{port}/v1");
        let url = Some(base.as_str());
        let m = "qwen3:8b";
        assert_eq!(
            reread_cold_ollama("ollama", m, url, "", None, Some(4096)).await,
            None
        );
        assert_eq!(
            reread_cold_ollama("ollama", m, url, "", Some(2048), None).await,
            None
        );
        assert_eq!(
            reread_cold_ollama("custom", m, url, "", None, None).await,
            None
        );
        assert_eq!(
            reread_cold_ollama("openai", m, url, "", None, None).await,
            None
        );
        assert!(
            seen.lock().unwrap().is_empty(),
            "{:?}",
            seen.lock().unwrap()
        );
        // Positive control on the same stub: the applicable case does ask.
        let got = reread_cold_ollama("ollama", m, url, "", None, None).await;
        assert_eq!(got, Some((base.clone(), 8192)));
        assert_eq!(seen.lock().unwrap().len(), 1);
    }

    /// A cold Ollama stub: `GET /api/ps` lists nothing until a
    /// `POST /api/generate` has been received, then lists `loaded`. With
    /// `load_hangs` the load is read but never answered. Records every
    /// request line and every POST body.
    #[allow(clippy::type_complexity)]
    fn start_cold_ollama_stub(
        loaded: String,
        load_hangs: bool,
    ) -> (
        u16,
        std::sync::Arc<std::sync::Mutex<Vec<String>>>,
        std::sync::Arc<std::sync::Mutex<Vec<String>>>,
    ) {
        use std::io::{BufRead, BufReader, Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind stub");
        let port = listener.local_addr().unwrap().port();
        let lines = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let posts = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let (l2, p2) = (lines.clone(), posts.clone());
        std::thread::spawn(move || {
            let mut held = Vec::new();
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { continue };
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut request_line = String::new();
                if reader.read_line(&mut request_line).is_err() {
                    continue;
                }
                let mut len = 0usize;
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).unwrap_or(0) == 0 || line.trim().is_empty() {
                        break;
                    }
                    if let Some((k, v)) = line.trim_end().split_once(':') {
                        if k.eq_ignore_ascii_case("content-length") {
                            len = v.trim().parse().unwrap_or(0);
                        }
                    }
                }
                let mut body = vec![0u8; len];
                let _ = reader.read_exact(&mut body);
                let line = request_line.trim_end().to_string();
                l2.lock().unwrap().push(line.clone());
                let reply = if line.starts_with("POST /api/generate ") {
                    p2.lock()
                        .unwrap()
                        .push(String::from_utf8_lossy(&body).into_owned());
                    if load_hangs {
                        held.push(stream); // never answered, never closed
                        continue;
                    }
                    "{\"model\":\"m\",\"created_at\":\"2026-12-18T00:00:00Z\",\"response\":\"\",\"done\":true}".to_string()
                } else if p2.lock().unwrap().is_empty() {
                    "{\"models\":[]}".to_string()
                } else {
                    loaded.clone()
                };
                let resp = format!(
                    "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{}",
                    reply.len(),
                    reply
                );
                let _ = stream.write_all(resp.as_bytes());
            }
        });
        (port, lines, posts)
    }

    /// #1287 cold Ollama, one-shot: the model is not loaded, so the load
    /// call goes out (the model id, no prompt), then `/api/ps` is read once
    /// more and its window is the answer.
    #[tokio::test]
    async fn one_shot_loads_a_cold_ollama_model_then_reads_its_window() {
        let loaded = ps(&[("qwen3:8b", "qwen3:8b", "32768")]);
        let (port, lines, posts) = start_cold_ollama_stub(loaded, false);
        let base = format!("http://127.0.0.1:{port}/v1");
        let got = ollama_startup_window(&base, "qwen3:8b", "", true, Duration::from_secs(5)).await;
        assert_eq!(got, Some(32768));
        assert_eq!(
            *lines.lock().unwrap(),
            vec![
                "GET /api/ps HTTP/1.1",
                "POST /api/generate HTTP/1.1",
                "GET /api/ps HTTP/1.1"
            ]
        );
        let body: serde_json::Value =
            serde_json::from_str(&posts.lock().unwrap()[0]).expect("load body is JSON");
        assert_eq!(body, serde_json::json!({ "model": "qwen3:8b" }));
    }

    /// Not one-shot (the REPL, piped mode): the same cold server is asked
    /// `/api/ps` once and is never sent a load.
    #[tokio::test]
    async fn not_one_shot_never_loads_a_cold_ollama_model() {
        let loaded = ps(&[("qwen3:8b", "qwen3:8b", "32768")]);
        let (port, lines, posts) = start_cold_ollama_stub(loaded, false);
        let base = format!("http://127.0.0.1:{port}/v1");
        let got = ollama_startup_window(&base, "qwen3:8b", "", false, Duration::from_secs(5)).await;
        assert_eq!(got, None);
        assert_eq!(*lines.lock().unwrap(), vec!["GET /api/ps HTTP/1.1"]);
        assert!(posts.lock().unwrap().is_empty());
    }

    /// A load that never answers: the probe gives up at the budget and
    /// records nothing.
    #[tokio::test]
    async fn a_load_that_never_answers_gives_up_at_the_budget() {
        let loaded = ps(&[("qwen3:8b", "qwen3:8b", "32768")]);
        let (port, lines, _posts) = start_cold_ollama_stub(loaded, true);
        let base = format!("http://127.0.0.1:{port}/v1");
        let budget = Duration::from_millis(400);
        let start = std::time::Instant::now();
        let got = ollama_startup_window(&base, "qwen3:8b", "", true, budget).await;
        let took = start.elapsed();
        assert_eq!(got, None);
        assert!(took >= budget, "gave up before the budget: {took:?}");
        assert!(
            took <= budget + PROBE_BUDGET + Duration::from_millis(300),
            "took {took:?}"
        );
        assert_eq!(
            *lines.lock().unwrap(),
            vec!["GET /api/ps HTTP/1.1", "POST /api/generate HTTP/1.1"]
        );
    }

    /// A server whose `/api/ps` is not Ollama's list (here a 200 with a
    /// non-JSON body, e.g. some other server on 11434) is not sent a load,
    /// even one-shot: only an answered "not loaded" is a cold server.
    #[tokio::test]
    async fn no_ps_list_means_no_load() {
        let (port, seen) = start_ps_stub(vec!["<html>not ollama</html>".to_string()]);
        let base = format!("http://127.0.0.1:{port}/v1");
        let got = ollama_startup_window(&base, "qwen3:8b", "", true, Duration::from_secs(5)).await;
        assert_eq!(got, None);
        assert_eq!(*seen.lock().unwrap(), vec!["GET /api/ps HTTP/1.1"]);
    }

    #[test]
    fn the_note_names_the_window_and_the_cap_or_why_it_waits() {
        let applied = window_after_first_reply_note("qwen3:8b", 8192, Some(4096), 0, false);
        assert_eq!(
            applied,
            "ℹ Ollama loaded qwen3:8b: its window is 8192 tokens; output cap is now 4096"
        );
        let plain = window_after_first_reply_note("qwen3:8b", 8192, Some(4096), 0, true);
        assert!(plain.starts_with("note: Ollama loaded"), "{plain}");
        assert!(plain.is_ascii(), "{plain}");
        let waits = window_after_first_reply_note("qwen3:8b", 8192, None, 2, false);
        assert_eq!(
            waits,
            "ℹ Ollama loaded qwen3:8b: its window is 8192 tokens; restart yoyo to use it \
             (rebuilding now would disconnect 2 MCP/OpenAPI servers)"
        );
    }

    /// A stub that answers GET `path` with `body` and every other path with
    /// a 404, recording each request line.
    fn start_route_stub(
        path: &'static str,
        body: String,
    ) -> (u16, std::sync::Arc<std::sync::Mutex<Vec<String>>>) {
        use std::io::{BufRead, BufReader, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind stub");
        let port = listener.local_addr().unwrap().port();
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let store = seen.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { continue };
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut request_line = String::new();
                if reader.read_line(&mut request_line).is_err() {
                    continue;
                }
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).unwrap_or(0) == 0 || line.trim().is_empty() {
                        break;
                    }
                }
                let got = request_line
                    .split_whitespace()
                    .nth(1)
                    .unwrap_or("")
                    .to_string();
                store.lock().unwrap().push(got.clone());
                let (status, b) = if got == path {
                    ("200 OK", body.as_str())
                } else {
                    ("404 Not Found", "{}")
                };
                let resp = format!(
                    "HTTP/1.1 {status}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{b}",
                    b.len()
                );
                let _ = stream.write_all(resp.as_bytes());
            }
        });
        (port, seen)
    }

    /// vLLM slice: no `/props`, no LM Studio lists (404 on all four), so
    /// `/v1/models` is asked last and its `max_model_len` is the window.
    #[tokio::test]
    async fn a_vllm_server_reports_max_model_len_last() {
        let body = vllm(&[
            ("zz-local", "32768", "null"),
            ("zz-lora", "null", r#""zz-local""#),
        ]);
        let (port, seen) = start_route_stub("/v1/models", body);
        let base = format!("http://127.0.0.1:{port}/v1");
        assert_eq!(
            probe_self_hosted_window(&base, "zz-local", "k").await,
            Some((32768, "max_model_len"))
        );
        assert_eq!(
            *seen.lock().unwrap(),
            vec![
                "/v1/props",
                "/props",
                "/api/v1/models",
                "/api/v0/models",
                "/v1/models"
            ]
        );
        assert_eq!(
            probe_self_hosted_window(&base, "zz-lora", "k").await,
            Some((32768, "max_model_len"))
        );
        // A model the server does not serve: nothing, never another card's.
        assert_eq!(probe_self_hosted_window(&base, "zz-other", "k").await, None);
    }

    #[tokio::test]
    async fn a_closed_port_is_none_and_quick() {
        // Held, not bind-then-drop (#1317): a parallel stub could be given
        // a freed port and answer.
        let held = held_refused_port();
        let port = held.port;
        let start = Instant::now();
        assert_eq!(
            probe_self_hosted_window(&format!("http://127.0.0.1:{port}/v1"), "zz", "k").await,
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
            probe_self_hosted_window(&format!("http://127.0.0.1:{port}/v1"), "zz", "k").await,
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
