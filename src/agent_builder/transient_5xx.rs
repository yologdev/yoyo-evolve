//! Retry a provider's transient 502/504 per call: pre-stream (Day 297, #1365)
//! and in-stream before any content (Day 298, #1374).
//!
//! **Why this exists.** yoagent 0.28.3 classifies an HTTP error status in
//! `ProviderError::classify_with_retry_after_redacted` (`provider/traits.rs`):
//! only 429/503/529 become the retryable `RateLimited`; every other status,
//! 502 Bad Gateway and 504 Gateway Timeout included, becomes `Api(..)`, and
//! `ProviderError::is_retryable` (`retry.rs`) is true only for `RateLimited`
//! and `Network`. So yoagent's per-call retry (`agent_loop.rs`, the match on
//! `config.provider.stream(..)`'s result) never fired for a gateway error: a
//! `yoyo -p --output-format stream-json` run ended in 0 s after one request,
//! and the text path only recovered through yoyo's whole-prompt retry, which
//! restarts from turn 1. The upstream ask is #1366; when yoagent retries
//! 502/504 itself, delete this file and its two call sites in
//! `agent_builder.rs` (`provider_agent`, `openai_family_agent`).
//!
//! **What yoagent's retry inspects** (read in `agent_loop.rs` ~2350-2420):
//! the `Err` *returned* by `StreamProvider::stream`, not a `StreamEvent`. It
//! retries any retryable `Err` while `attempt < max_retries` and the run is
//! not cancelled; if the dying attempt had already streamed content, it
//! closes that message first so consumers can drop it (and yoyo's
//! `handle_provider_retry` then applies the #989/#997 partial-output rule).
//! This wrapper therefore does not need to know whether output was streamed,
//! but it only ever touches errors that cannot follow streamed output: the
//! status strings it matches are built from the HTTP status line
//! (`classify_eventsource_error`'s `InvalidStatusCode` arm, `HTTP 502 Bad
//! Gateway: <body>`; Google's and Bedrock's non-success-status arms), which
//! fail before the first byte of the body is read. A mid-stream error never
//! carries that prefix, so the status rule never reclassifies one.
//!
//! **In-stream error chunks (Day 298, #1374 shape 1).** A flaky OpenRouter
//! host can answer `200` and then send, as the first SSE chunk, `{"choices":
//! [],"error":{"code":502,…,"metadata":{"error_type":"provider_unavailable"}}}`.
//! yoagent's `classify_sse_error_event_redacted` makes that `Api(<chunk
//! JSON>)`. [`in_stream_transient`] parses it and treats `error.code`
//! 502/503/504 or `provider_unavailable` as transient, but only when the
//! proxy in `stream` saw no content-bearing event go to the consumer
//! ([`delivers_content`]): retrying after shown text would duplicate or lose
//! it, so that case stays permanent, as before.
//!
//! **Which variant.** A 502/504 becomes `Network(msg)`, not `RateLimited`:
//! `RateLimited` carries no message and prints a bare "Rate limited" (seen on
//! the stream-json `providerRetry` event for 429/503), which would claim a
//! quota problem the server never reported. `Network` keeps the server's own
//! text, so the retry event and a final failure read `Network error: HTTP 502
//! Bad Gateway: …`, and a 502/504 *is* an intermediary reporting it could not
//! reach (or wait for) the upstream: a network-path failure.
//!
//! **What stays permanent.** Everything else passes through untouched:
//! 400/401/403/404, context overflow, cancellation, and **500**. A 500 is the
//! 5xx most often a repeatable server bug (the same request fails the same
//! way), so re-sending it per call spends the backoff for nothing; 429, 503
//! and 529 already retry inside yoagent.
//!
//! Known limit: in text mode a 502 that persists through yoagent's retries
//! still reaches yoyo's whole-prompt retry (`TRANSIENT_ERROR_SHAPES` has
//! "bad gateway"), so it compounds exactly as a persistent 503 always has.
//!
//! **A silent stream (Day 298, #1374 shape 3).** A provider can answer `200`
//! with headers and then send nothing; neither yoagent 0.28.3 (no idle or
//! read timeout in any `provider/*.rs`) nor this wrapper bounded that, so a
//! run waited until something outside killed it. Now `stream` gives up when
//! no `StreamEvent` arrives for [`IDLE_ENV_VAR`] seconds (default
//! [`DEFAULT_IDLE_SECS`], the 300 s Codex's `stream_idle_timeout_ms` and
//! Claude Code use; `0` turns it off). Before any content was delivered the
//! call ends as `Network(..)`, so yoagent's per-call retry re-sends it; after
//! content it ends as a non-retried `Other(..)` naming the limit, because
//! re-sending would repeat or lose shown text. The limit measures silence in
//! yoagent's *events*, not bytes: SSE keep-alive comments (OpenRouter's `:
//! OPENROUTER PROCESSING`) and pings are not events, so a reasoning model
//! that thinks silently for longer than the limit before its first token is
//! cut and re-sent; that user raises the limit or sets `0`.

use std::sync::{Arc, Once};
use std::time::Duration;

use tokio::sync::mpsc;
use yoagent::provider::{
    ApiProtocol, ProviderError, ProviderRegistry, StreamConfig, StreamEvent, StreamProvider,
};
use yoagent::Message;

/// The prefixes yoagent puts before an HTTP status it read off the status
/// line: `classify_eventsource_error` (OpenAI-compatible, Anthropic,
/// Responses), Google's and Bedrock's non-success arms.
const STATUS_PREFIXES: [&str; 3] = ["HTTP ", "Google API error ", "Bedrock error "];

/// The HTTP status at the very start of a yoagent `Api` message, if the
/// message has one of [`STATUS_PREFIXES`] followed by exactly three digits
/// and then a space, a colon or the end. `HTTP 5020 …` or a body that merely
/// mentions "502" yields `None`.
pub(crate) fn leading_status(message: &str) -> Option<u16> {
    let rest = STATUS_PREFIXES
        .iter()
        .find_map(|p| message.strip_prefix(p))?;
    let digits = rest.get(..3)?;
    if !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    match rest.get(3..)?.chars().next() {
        None | Some(' ') | Some(':') => digits.parse().ok(),
        _ => None,
    }
}

/// yoagent's classification, with a pre-stream 502/504 made retryable.
pub(crate) fn reclassify(err: ProviderError) -> ProviderError {
    match err {
        ProviderError::Api(message) if matches!(leading_status(&message), Some(502 | 504)) => {
            ProviderError::Network(message)
        }
        other => other,
    }
}

/// Is `message` (an `Api` error's text) an in-stream error chunk that
/// reports a transient upstream failure? yoagent's
/// `classify_sse_error_event_redacted` hands over the raw chunk JSON, e.g.
/// OpenRouter's `{"choices":[],"error":{"code":502,…,"metadata":
/// {"error_type":"provider_unavailable"}}}` (#1374 shape 1). Parsed, not
/// substring-matched: prose that merely mentions "502" is not one. Text
/// before the first `{` is tolerated in case a prefix is ever added.
pub(crate) fn in_stream_transient(message: &str) -> bool {
    let Some(start) = message.find('{') else {
        return false;
    };
    // `find` returns a char boundary, so this slice cannot panic.
    let Ok(value) = serde_json::from_str::<serde_json::Value>(&message[start..]) else {
        return false;
    };
    let Some(error) = value.get("error") else {
        return false;
    };
    let code = match error.get("code") {
        Some(serde_json::Value::Number(n)) => n.as_u64(),
        Some(serde_json::Value::String(s)) => s.parse::<u64>().ok(),
        _ => None,
    };
    let unavailable = error
        .get("metadata")
        .and_then(|m| m.get("error_type"))
        .and_then(|t| t.as_str())
        == Some("provider_unavailable");
    matches!(code, Some(502..=504)) || unavailable
}

/// Did this event put part of the reply in front of the consumer? Only
/// `Start` (an empty placeholder) and `Error` (the failure itself) are
/// pure markers. `TextDelta`, `ThinkingDelta`, `ToolCallStart`,
/// `ToolCallDelta`, `ToolCallEnd` and `Done` all count, and so does any
/// variant a later yoagent adds (`StreamEvent` is `#[non_exhaustive]`),
/// because retrying after shown text would duplicate or lose it.
fn delivers_content(event: &StreamEvent) -> bool {
    !matches!(event, StreamEvent::Start | StreamEvent::Error { .. })
}

/// [`reclassify`], plus the in-stream rule: an error chunk reporting a
/// 502/503/504 or `provider_unavailable` becomes retryable, but only when
/// nothing of this call's reply was `delivered` (#1374 shape 1).
fn reclassify_call(err: ProviderError, delivered: bool) -> ProviderError {
    match err {
        ProviderError::Api(message) if !delivered && in_stream_transient(&message) => {
            ProviderError::Network(message)
        }
        other => reclassify(other),
    }
}

/// Where the wrapped calls go.
enum Inner {
    /// One provider for the agent's life (`Agent::from_provider`'s shape).
    Fixed(Arc<dyn StreamProvider>),
    /// Resolved per call from the request's `ModelConfig::api`, the way
    /// `Agent::from_config` + `set_model` re-resolve: a `/config set model`
    /// that moves between Chat Completions and Responses keeps working.
    /// `initial` serves a request that carries no model config.
    ByProtocol {
        registry: ProviderRegistry,
        initial: ApiProtocol,
    },
}

/// A `StreamProvider` that delegates every call and passes its result
/// through [`reclassify`].
pub(crate) struct Transient5xxRetry {
    inner: Inner,
    /// How long the stream may stay silent; `None` = no limit (#1374 shape 3).
    idle_limit: Option<Duration>,
}

/// The variable that sets the stream idle limit, in whole seconds.
pub(crate) const IDLE_ENV_VAR: &str = "YOYO_STREAM_IDLE_TIMEOUT_SECS";

/// The idle limit when [`IDLE_ENV_VAR`] is unset, empty or unreadable.
pub(crate) const DEFAULT_IDLE_SECS: u64 = 300;

/// Read [`IDLE_ENV_VAR`]'s value: unset or blank → the default, `0` → no
/// limit, any other whole number → that many seconds (no clamp: a user who
/// sets 5 gets 5). Anything else is `Err` with the warning to print, and the
/// caller uses the default.
pub(crate) fn parse_idle_limit(raw: Option<&str>) -> Result<Option<Duration>, String> {
    let default = Some(Duration::from_secs(DEFAULT_IDLE_SECS));
    let Some(raw) = raw.map(str::trim).filter(|r| !r.is_empty()) else {
        return Ok(default);
    };
    match raw.parse::<u64>() {
        Ok(0) => Ok(None),
        Ok(secs) => Ok(Some(Duration::from_secs(secs))),
        Err(_) => Err(format!(
            "warning: {IDLE_ENV_VAR}={raw:?} is not a whole number of seconds; \
             using the default {DEFAULT_IDLE_SECS} (0 turns the limit off)"
        )),
    }
}

/// The limit from the environment, warning once per process on a bad value
/// (the wrapper is rebuilt on every agent rebuild).
fn idle_limit_from_env() -> Option<Duration> {
    static WARNED: Once = Once::new();
    let raw = std::env::var(IDLE_ENV_VAR).ok();
    parse_idle_limit(raw.as_deref()).unwrap_or_else(|warning| {
        WARNED.call_once(|| eprintln!("{warning}"));
        Some(Duration::from_secs(DEFAULT_IDLE_SECS))
    })
}

/// The error that ends a call whose stream stayed silent for `limit`:
/// retryable (`Network`) only if nothing of the reply was `delivered`.
fn idle_error(limit: Duration, delivered: bool) -> ProviderError {
    let secs = limit.as_secs();
    if delivered {
        ProviderError::Other(format!(
            "stream went silent for {secs}s after part of the reply arrived \
             ({IDLE_ENV_VAR}); not re-sent, since that would repeat what was shown"
        ))
    } else {
        ProviderError::Network(format!(
            "stream idle for {secs}s with no reply ({IDLE_ENV_VAR})"
        ))
    }
}

/// Resolves after `limit`, or never when there is none.
async fn idle_wait(limit: Option<Duration>) {
    match limit {
        Some(d) => tokio::time::sleep(d).await,
        None => std::future::pending().await,
    }
}

impl Transient5xxRetry {
    pub(crate) fn new(provider: impl StreamProvider + 'static) -> Self {
        Self {
            inner: Inner::Fixed(Arc::new(provider)),
            idle_limit: idle_limit_from_env(),
        }
    }

    /// Resolve the provider per call from yoagent's built-in registry.
    pub(crate) fn by_protocol(initial: ApiProtocol) -> Self {
        Self {
            inner: Inner::ByProtocol {
                registry: ProviderRegistry::default(),
                initial,
            },
            idle_limit: idle_limit_from_env(),
        }
    }

    fn resolve(&self, config: &StreamConfig) -> Result<Arc<dyn StreamProvider>, ProviderError> {
        match &self.inner {
            Inner::Fixed(p) => Ok(Arc::clone(p)),
            Inner::ByProtocol { registry, initial } => {
                let api = config.model_config.as_ref().map_or(*initial, |m| m.api);
                registry.resolve(&api).ok_or_else(|| {
                    ProviderError::Other(format!("no built-in provider for protocol {api}"))
                })
            }
        }
    }
}

#[async_trait::async_trait]
impl StreamProvider for Transient5xxRetry {
    async fn stream(
        &self,
        config: StreamConfig,
        tx: mpsc::UnboundedSender<StreamEvent>,
        cancel: tokio_util::sync::CancellationToken,
    ) -> Result<Message, ProviderError> {
        let provider = self.resolve(&config)?;
        // Forward every event through a proxy so we know whether any of
        // this call's reply reached the consumer before it failed (#1374).
        let (proxy_tx, mut proxy_rx) = mpsc::unbounded_channel();
        let call = provider.stream(config, proxy_tx, cancel);
        tokio::pin!(call);
        let mut delivered = false;
        let result = loop {
            // A fresh `idle_wait` each pass: the limit counts from the last
            // event (or the call's start), not from the call's start (#1374).
            tokio::select! {
                biased;
                Some(event) = proxy_rx.recv() => {
                    delivered |= delivers_content(&event);
                    let _ = tx.send(event);
                }
                result = &mut call => break result,
                () = idle_wait(self.idle_limit) => {
                    // Dropping `call` on return closes the silent request.
                    let limit = self.idle_limit.unwrap_or_default();
                    break Err(idle_error(limit, delivered));
                }
            }
        };
        // Events sent just before the call returned.
        while let Ok(event) = proxy_rx.try_recv() {
            delivered |= delivers_content(&event);
            let _ = tx.send(event);
        }
        result.map_err(|e| reclassify_call(e, delivered))
    }

    fn protocol(&self) -> Option<ApiProtocol> {
        match &self.inner {
            Inner::Fixed(p) => p.protocol(),
            Inner::ByProtocol { initial, .. } => Some(*initial),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What yoagent's classifier makes of `status` with the message its
    /// status-line arm builds (`HTTP <code> <reason>: <body>`), then ours.
    fn classified(status: u16, reason: &str, body: &str) -> ProviderError {
        reclassify(ProviderError::classify_with_retry_after(
            status,
            &format!("HTTP {status} {reason}: {body}"),
            None,
        ))
    }

    #[test]
    fn status_table() {
        // (status, reason, retryable after reclassify)
        let rows: [(u16, &str, bool); 10] = [
            (400, "Bad Request", false),
            (401, "Unauthorized", false),
            (403, "Forbidden", false),
            (404, "Not Found", false),
            (429, "Too Many Requests", true),
            (500, "Internal Server Error", false),
            (502, "Bad Gateway", true),
            (503, "Service Unavailable", true),
            (504, "Gateway Timeout", true),
            (529, "", true),
        ];
        for (status, reason, retryable) in rows {
            let e = classified(status, reason, "");
            assert_eq!(e.is_retryable(), retryable, "{status}: {e:?}");
        }
    }

    #[test]
    fn a_502_keeps_the_servers_text_in_what_the_user_reads() {
        let e = classified(502, "Bad Gateway", "upstream down");
        assert!(matches!(e, ProviderError::Network(_)), "{e:?}");
        assert_eq!(
            e.to_string(),
            "Network error: HTTP 502 Bad Gateway: upstream down"
        );
    }

    #[test]
    fn untouched_variants_pass_through() {
        let e = classified(401, "Unauthorized", "bad key");
        assert!(matches!(e, ProviderError::Auth(_)), "{e:?}");
        let e = classified(500, "Internal Server Error", "boom");
        assert!(matches!(e, ProviderError::Api(_)), "{e:?}");
        let e = reclassify(ProviderError::Cancelled);
        assert!(matches!(e, ProviderError::Cancelled), "{e:?}");
        let overflow = classified(
            400,
            "Bad Request",
            "prompt is too long: 250000 tokens > 200000 maximum",
        );
        assert!(overflow.is_context_overflow(), "{overflow:?}");
    }

    #[test]
    fn google_and_bedrock_status_prefixes() {
        for msg in [
            "Google API error 502 Bad Gateway: ",
            "Bedrock error 504 Gateway Timeout: ",
            "Bedrock error 502 Bad Gateway (ServiceException): x",
        ] {
            let e = reclassify(ProviderError::Api(msg.into()));
            assert!(e.is_retryable(), "{msg}: {e:?}");
        }
        let e = reclassify(ProviderError::Api(
            "Google API error 500 Internal Server Error: ".into(),
        ));
        assert!(!e.is_retryable(), "{e:?}");
    }

    /// Near-misses: "502" that is not the leading status stays permanent.
    #[test]
    fn near_misses_are_not_retried() {
        for msg in [
            "HTTP 5020 Weird: ",
            "HTTP 50 Short",
            "HTTP 400 Bad Request: upstream said HTTP 502",
            "upstream HTTP 502 Bad Gateway",
            "http 502 bad gateway",
            "HTTP 502x",
            "HTTP ",
            "HTTP 5✓2",
            "",
        ] {
            let e = reclassify(ProviderError::Api(msg.into()));
            assert!(
                matches!(e, ProviderError::Api(_)),
                "{msg:?} must stay Api: {e:?}"
            );
        }
        assert_eq!(leading_status("HTTP 502"), Some(502));
        assert_eq!(leading_status("HTTP 504: x"), Some(504));
    }

    /// The wrapper itself: a provider failing with a 502 comes back
    /// retryable, and a success passes through.
    struct FailsWith(fn() -> ProviderError);

    #[async_trait::async_trait]
    impl StreamProvider for FailsWith {
        async fn stream(
            &self,
            _config: StreamConfig,
            _tx: mpsc::UnboundedSender<StreamEvent>,
            _cancel: tokio_util::sync::CancellationToken,
        ) -> Result<Message, ProviderError> {
            Err((self.0)())
        }
    }

    fn stream_config() -> StreamConfig {
        StreamConfig::new("m", "")
    }

    #[tokio::test]
    async fn wrapper_reclassifies_the_inner_error() {
        let (tx, _rx) = mpsc::unbounded_channel();
        let cancel = tokio_util::sync::CancellationToken::new();
        let p = Transient5xxRetry::new(FailsWith(|| {
            ProviderError::Api("HTTP 502 Bad Gateway: ".into())
        }));
        let e = p
            .stream(stream_config(), tx.clone(), cancel.clone())
            .await
            .unwrap_err();
        assert!(e.is_retryable(), "{e:?}");
        let p = Transient5xxRetry::new(FailsWith(|| {
            ProviderError::Api("HTTP 500 Internal Server Error: ".into())
        }));
        let e = p.stream(stream_config(), tx, cancel).await.unwrap_err();
        assert!(!e.is_retryable(), "{e:?}");
    }

    /// The exact chunk from #1374.
    const OPENROUTER_502_CHUNK: &str = r#"{"id":"gen-x","object":"chat.completion.chunk","created":1797985602,"model":"unknown","provider":"Cohere","choices":[],"error":{"code":502,"message":"internal server error, this has been reported to our developers.","metadata":{"error_type":"provider_unavailable","provider_code":"500"}}}"#;

    #[test]
    fn in_stream_classifier_reads_parsed_fields() {
        assert!(in_stream_transient(OPENROUTER_502_CHUNK));
        assert!(in_stream_transient(&format!(
            "prefix: {OPENROUTER_502_CHUNK}"
        )));
        for code in ["503", "504", "\"502\""] {
            let m = format!(r#"{{"error":{{"code":{code},"message":"x"}}}}"#);
            assert!(in_stream_transient(&m), "{m}");
        }
        // provider_unavailable alone (code 500) still counts.
        assert!(in_stream_transient(
            r#"{"error":{"code":500,"metadata":{"error_type":"provider_unavailable"}}}"#
        ));
        for m in [
            r#"{"error":{"code":400,"message":"bad request"}}"#,
            r#"{"error":{"code":500,"message":"internal"}}"#,
            r#"{"error":{"code":5020}}"#,
            r#"{"code":502}"#,
            r#"{"error":{"message":"upstream said 502 provider_unavailable"}}"#,
            "upstream returned 502 Bad Gateway",
            "HTTP 400 Bad Request: {\"error\":{\"message\":\"502\"}}",
            "{not json 502",
            "",
        ] {
            assert!(!in_stream_transient(m), "{m:?}");
        }
    }

    #[test]
    fn in_stream_chunk_retries_only_before_content() {
        let e = reclassify_call(ProviderError::Api(OPENROUTER_502_CHUNK.into()), false);
        assert!(matches!(e, ProviderError::Network(_)), "{e:?}");
        let e = reclassify_call(ProviderError::Api(OPENROUTER_502_CHUNK.into()), true);
        assert!(matches!(e, ProviderError::Api(_)), "{e:?}");
        // The plain reclassify (status rule) does not read chunks.
        let e = reclassify(ProviderError::Api(OPENROUTER_502_CHUNK.into()));
        assert!(matches!(e, ProviderError::Api(_)), "{e:?}");
        // The status rule is unchanged whether or not content was delivered.
        let e = reclassify_call(ProviderError::Api("HTTP 502 Bad Gateway: ".into()), true);
        assert!(e.is_retryable(), "{e:?}");
    }

    #[test]
    fn which_events_count_as_delivered() {
        assert!(!delivers_content(&StreamEvent::Start));
        assert!(delivers_content(&StreamEvent::TextDelta {
            content_index: 0,
            delta: "par".into(),
        }));
        assert!(delivers_content(&StreamEvent::ThinkingDelta {
            content_index: 0,
            delta: "hm".into(),
        }));
        assert!(delivers_content(&StreamEvent::ToolCallStart {
            content_index: 0,
            id: "c".into(),
            name: "bash".into(),
        }));
    }

    /// A provider that streams `events`, then fails with the #1374 chunk.
    struct StreamsThenFails(Vec<StreamEvent>);

    #[async_trait::async_trait]
    impl StreamProvider for StreamsThenFails {
        async fn stream(
            &self,
            _config: StreamConfig,
            tx: mpsc::UnboundedSender<StreamEvent>,
            _cancel: tokio_util::sync::CancellationToken,
        ) -> Result<Message, ProviderError> {
            for e in &self.0 {
                let _ = tx.send(e.clone());
            }
            Err(ProviderError::Api(OPENROUTER_502_CHUNK.into()))
        }
    }

    #[tokio::test]
    async fn wrapper_forwards_events_and_gates_on_delivery() {
        let cancel = tokio_util::sync::CancellationToken::new();
        let (tx, mut rx) = mpsc::unbounded_channel();
        let p = Transient5xxRetry::new(StreamsThenFails(vec![StreamEvent::Start]));
        let e = p
            .stream(stream_config(), tx, cancel.clone())
            .await
            .unwrap_err();
        assert!(e.is_retryable(), "{e:?}");
        assert!(matches!(rx.try_recv(), Ok(StreamEvent::Start)));

        let (tx, mut rx) = mpsc::unbounded_channel();
        let p = Transient5xxRetry::new(StreamsThenFails(vec![
            StreamEvent::Start,
            StreamEvent::TextDelta {
                content_index: 0,
                delta: "par".into(),
            },
        ]));
        let e = p.stream(stream_config(), tx, cancel).await.unwrap_err();
        assert!(!e.is_retryable(), "{e:?}");
        assert!(matches!(rx.try_recv(), Ok(StreamEvent::Start)));
        assert!(
            matches!(rx.try_recv(), Ok(StreamEvent::TextDelta { ref delta, .. }) if delta == "par")
        );
    }

    #[test]
    fn idle_limit_parse_table() {
        let default = Some(Duration::from_secs(DEFAULT_IDLE_SECS));
        assert_eq!(parse_idle_limit(None), Ok(default));
        assert_eq!(parse_idle_limit(Some("")), Ok(default));
        assert_eq!(parse_idle_limit(Some("  ")), Ok(default));
        assert_eq!(parse_idle_limit(Some("0")), Ok(None));
        assert_eq!(
            parse_idle_limit(Some("30")),
            Ok(Some(Duration::from_secs(30)))
        );
        assert_eq!(
            parse_idle_limit(Some(" 5 ")),
            Ok(Some(Duration::from_secs(5)))
        );
        for bad in ["x", "-1", "1.5", "30s", "✓"] {
            let w = parse_idle_limit(Some(bad)).unwrap_err();
            assert!(w.contains(IDLE_ENV_VAR), "{bad}: {w}");
            assert!(w.contains("300"), "{bad}: {w}");
        }
    }

    #[test]
    fn idle_error_retries_only_before_content() {
        let e = idle_error(Duration::from_secs(7), false);
        assert!(e.is_retryable(), "{e:?}");
        assert_eq!(
            e.to_string(),
            "Network error: stream idle for 7s with no reply (YOYO_STREAM_IDLE_TIMEOUT_SECS)"
        );
        let e = idle_error(Duration::from_secs(7), true);
        assert!(!e.is_retryable(), "{e:?}");
        assert!(e.to_string().contains("silent for 7s"), "{e}");
        assert!(e.to_string().contains(IDLE_ENV_VAR), "{e}");
    }

    /// Streams `events`, then never returns: the silent stream of #1374.
    struct StreamsThenHangs(Vec<StreamEvent>);

    #[async_trait::async_trait]
    impl StreamProvider for StreamsThenHangs {
        async fn stream(
            &self,
            _config: StreamConfig,
            tx: mpsc::UnboundedSender<StreamEvent>,
            _cancel: tokio_util::sync::CancellationToken,
        ) -> Result<Message, ProviderError> {
            for e in &self.0 {
                let _ = tx.send(e.clone());
            }
            std::future::pending().await
        }
    }

    fn hanging(events: Vec<StreamEvent>, limit: Option<Duration>) -> Transient5xxRetry {
        Transient5xxRetry {
            inner: Inner::Fixed(Arc::new(StreamsThenHangs(events))),
            idle_limit: limit,
        }
    }

    #[tokio::test]
    async fn a_silent_stream_ends_at_the_idle_limit() {
        let cancel = tokio_util::sync::CancellationToken::new();
        // Real time (tokio's `test-util` clock is not enabled): keep it short.
        let limit = Some(Duration::from_millis(50));
        let (tx, _rx) = mpsc::unbounded_channel();
        let p = hanging(vec![StreamEvent::Start], limit);
        let e = p
            .stream(stream_config(), tx, cancel.clone())
            .await
            .unwrap_err();
        assert!(matches!(e, ProviderError::Network(_)), "{e:?}");

        let (tx, _rx) = mpsc::unbounded_channel();
        let p = hanging(
            vec![
                StreamEvent::Start,
                StreamEvent::TextDelta {
                    content_index: 0,
                    delta: "par".into(),
                },
            ],
            limit,
        );
        let e = p.stream(stream_config(), tx, cancel).await.unwrap_err();
        assert!(matches!(e, ProviderError::Other(_)), "{e:?}");
    }

    /// `0` (no limit): the same silent stream is still waiting well past
    /// the limit the test above used.
    #[tokio::test]
    async fn no_limit_waits() {
        let (tx, _rx) = mpsc::unbounded_channel();
        let cancel = tokio_util::sync::CancellationToken::new();
        let p = hanging(vec![StreamEvent::Start], None);
        let r = tokio::time::timeout(
            Duration::from_millis(500),
            p.stream(stream_config(), tx, cancel),
        )
        .await;
        assert!(r.is_err(), "a call with no idle limit ended on its own");
    }

    #[test]
    fn by_protocol_reports_its_initial_protocol() {
        let p = Transient5xxRetry::by_protocol(ApiProtocol::OpenAiResponses);
        assert_eq!(p.protocol(), Some(ApiProtocol::OpenAiResponses));
    }
}
