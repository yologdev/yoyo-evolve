//! Retry a provider's pre-stream HTTP 502/504 per call (Day 297, #1365).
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
//! carries that prefix, so it is never reclassified here.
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

use std::sync::Arc;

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
}

impl Transient5xxRetry {
    pub(crate) fn new(provider: impl StreamProvider + 'static) -> Self {
        Self {
            inner: Inner::Fixed(Arc::new(provider)),
        }
    }

    /// Resolve the provider per call from yoagent's built-in registry.
    pub(crate) fn by_protocol(initial: ApiProtocol) -> Self {
        Self {
            inner: Inner::ByProtocol {
                registry: ProviderRegistry::default(),
                initial,
            },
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
        provider
            .stream(config, tx, cancel)
            .await
            .map_err(reclassify)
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

    #[test]
    fn by_protocol_reports_its_initial_protocol() {
        let p = Transient5xxRetry::by_protocol(ApiProtocol::OpenAiResponses);
        assert_eq!(p.protocol(), Some(ApiProtocol::OpenAiResponses));
    }
}
