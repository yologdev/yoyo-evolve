//! Per-call retry rules yoagent does not have: the residue of #1365/#1374
//! after the yoagent 0.28.4 bump (Day 301, #1367).
//!
//! **What yoagent 0.28.4 does itself, so this file no longer does.**
//! `ProviderError::classify_with_retry_after_redacted` (`provider/traits.rs`)
//! makes an HTTP 502 or 504 `Network`, keeping the status and the proxy's
//! text, for every provider; `classify_sse_error_event_redacted` does the
//! same for an in-stream chunk whose numeric `error.code` is 502/504 (503 and
//! 529 were already `RateLimited`). Both are retried by yoagent's per-call
//! retry (`agent_loop.rs`, the match on `config.provider.stream(..)`'s
//! result), whether or not the dying attempt had streamed content; when it
//! had, yoagent closes that message first and yoyo's `handle_provider_retry`
//! / `RetrySafeGate` apply the #989/#997 partial-output rule, exactly as for
//! a 429/529 after content.
//!
//! Superseded claim, recorded rather than erased: from Day 297 to Day 300
//! this paragraph said yoagent 0.28.3 made every status but 429/503/529
//! `Api(..)`, that a `-p --output-format stream-json` run ended in 0 s on
//! one 502, and "when yoagent retries 502/504 itself, delete this file and
//! its two call sites". yoagent now retries them (#1366, yoagent #495), but
//! the file cannot go whole: the rules below have no yoagent counterpart.
//!
//! **What stays, and why (each is a gap yoagent 0.28.4 has).**
//! - [`reclassify`]: a leading-status 502/504 whose text names
//!   `DEADLINE_EXCEEDED` (Google's 504 for a prompt the model could not
//!   finish). yoagent deliberately leaves it `Api`; yoyo retried it before
//!   the bump and still does, so the bump changes nothing for Google users.
//! - [`in_stream_transient`]: an in-stream chunk with
//!   `metadata.error_type == "provider_unavailable"` and a code yoagent does
//!   not retry, a STRING code `"502"`..`"504"`, or a numeric 502/504 naming
//!   `DEADLINE_EXCEEDED`. Only before any content ([`delivers_content`]).
//! - [`reclassify_404`] and the `answered` set (#1374 shape 4).
//! - The idle limit for a silent stream and the rate-limit window, below.
//!
//! The status strings [`leading_status`] matches are built from the HTTP
//! status line (`classify_eventsource_error`'s `InvalidStatusCode` arm,
//! `HTTP 502 Bad Gateway: <body>`; Google's and Bedrock's non-success-status
//! arms), which fail before the first byte of the body is read, so the
//! status rules never reclassify a mid-stream error.
//!
//! **Which variant.** A reclassified error becomes `Network(msg)`, not
//! `RateLimited`: `RateLimited` carries no message and prints a bare "Rate
//! limited", which would claim a quota problem the server never reported.
//! `Network` keeps the server's own text (yoagent 0.28.4 chose the same for
//! its 502/504).
//!
//! **What stays permanent.** Everything else passes through untouched:
//! 400/401/403, a 404 before the model answered, context overflow,
//! cancellation, and **500**.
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
//!
//! **Re-sent at most once (Day 298, #1374).** Silence that repeats is not
//! transient: hidden reasoning on a hard prompt is silent for the same reason
//! on every attempt, so yoagent's 3 re-sends cost 4 idle windows (~20 min at
//! 300 s) and then failed with no remedy. The wrapper counts idle cuts before
//! content in a row (`idle_cuts_in_a_row`, one count per wrapper, so per
//! agent); the second ends the call as a non-retried `Other(..)` saying it
//! was cut twice and naming [`IDLE_ENV_VAR`]. A call that delivers any of a
//! reply, or succeeds, resets the count; 5xx, in-stream errors and 429 waits
//! leave it alone. yoagent has one retry budget for every retryable kind
//! (`RetryConfig::max_retries`), so the per-kind cap lives here. Both
//! unretried idle errors carry [`NOT_RESENT`], which yoyo's whole-prompt
//! retry reads as terminal: before that, `timeout` inside the variable's
//! own name made text `-p` re-run the prompt up to 5 more times.
//!
//! **Not by default on a local server (Day 298, #1374 step 4).** A local
//! server (Ollama, llama.cpp, LM Studio, vLLM on the user's own machine or
//! LAN) sends no bytes while it evaluates the prompt, which on a CPU with a
//! long context can take minutes; the 300 s default cut exactly that healthy
//! reply and then re-sent the same long prompt. So when [`IDLE_ENV_VAR`] is
//! unset or blank, a call whose provider is `ollama` or whose `base_url`
//! host is local ([`is_local_endpoint`]: `localhost`, `*.local`, a loopback,
//! private, link-local or unspecified address) has no idle limit, and every
//! other call keeps the 300 s. A value the user sets wins everywhere, local
//! included. The trade: a hung local server waits as it did before #1374,
//! until the user stops it or sets the variable.

use std::sync::atomic::Ordering;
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

/// Does an error's text name the model's own deadline? Google's 504 for a
/// prompt the model could not finish says `DEADLINE_EXCEEDED`, and a router
/// may quote it. yoagent 0.28.4 (`is_model_deadline`, `provider/traits.rs`)
/// keys on the same substring to leave such a 502/504 `Api`, i.e. not
/// retried; this wrapper retries it, as yoyo did before the bump (Day 301).
fn names_model_deadline(message: &str) -> bool {
    message.contains("DEADLINE_EXCEEDED")
}

/// The one pre-stream 502/504 yoagent 0.28.4 still leaves `Api`: a message
/// naming `DEADLINE_EXCEEDED` ([`names_model_deadline`]). Every other
/// leading-status 502/504 is already `Network` when it gets here
/// (`ProviderError::classify`, yoagent #495), so this rule fires on nothing
/// else. Kept so Google users' retries do not change with the bump; the
/// gap is named on #1367.
pub(crate) fn reclassify(err: ProviderError) -> ProviderError {
    match err {
        ProviderError::Api(message)
            if matches!(leading_status(&message), Some(502 | 504))
                && names_model_deadline(&message) =>
        {
            ProviderError::Network(message)
        }
        other => other,
    }
}

/// Is `message` (an `Api` error's text) an in-stream error chunk that
/// reports a transient upstream failure yoagent 0.28.4 does not retry?
/// yoagent's `classify_sse_error_event_redacted` already makes a chunk with
/// a NUMERIC `error.code` 502/504 `Network` and 503/529 `RateLimited`, so
/// those never arrive here as `Api`. What is left, and what this reads:
/// - `metadata.error_type == "provider_unavailable"` with any other code
///   (yoagent does not read `metadata`);
/// - a STRING code `"502"`/`"503"`/`"504"` (yoagent reads only numbers);
/// - a numeric 502/504 that names `DEADLINE_EXCEEDED` (yoagent leaves it
///   `Api`; same rule as [`reclassify`]).
///
/// Parsed, not substring-matched: prose that merely mentions "502" is not
/// one. Text before the first `{` is tolerated in case a prefix is ever
/// added.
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
    let gap_code = match error.get("code") {
        Some(serde_json::Value::String(s)) => matches!(s.parse::<u64>(), Ok(502..=504)),
        Some(serde_json::Value::Number(n)) => {
            matches!(n.as_u64(), Some(502 | 504)) && names_model_deadline(message)
        }
        _ => false,
    };
    let unavailable = error
        .get("metadata")
        .and_then(|m| m.get("error_type"))
        .and_then(|t| t.as_str())
        == Some("provider_unavailable");
    gap_code || unavailable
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

/// [`reclassify`], plus the in-stream rule: a chunk [`in_stream_transient`]
/// accepts becomes retryable, but only when nothing of this call's reply was
/// `delivered` (#1374 shape 1). yoagent's own in-stream 502/504 retry has
/// no such gate (it fires after shown text too, and yoyo's partial-output
/// rule handles that); this residue keeps the gate it had.
fn reclassify_call(err: ProviderError, delivered: bool) -> ProviderError {
    match err {
        ProviderError::Api(message) if !delivered && in_stream_transient(&message) => {
            ProviderError::Network(message)
        }
        other => reclassify(other),
    }
}

/// #1374 shape 4: a leading-status 404 becomes retryable (`Network`, the
/// same per-call retry as 502/504) only when `answered`: this wrapper has
/// already had a successful call for the same model id. OpenRouter's "No
/// allowed providers are available" 404 after successes is the one allowed
/// host blinking; on the FIRST call it is a wrong id or a wrong allow-list,
/// which must fail fast with one request on the wire, so a 404 before any
/// answer stays final. Keyed on the answer, not on OpenRouter's wording.
fn reclassify_404(err: ProviderError, answered: bool) -> ProviderError {
    match err {
        ProviderError::Api(message) if answered && leading_status(&message) == Some(404) => {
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

/// A `StreamProvider` that delegates every call and passes its error
/// through [`reclassify_call`] and [`reclassify_404`].
pub(crate) struct Transient5xxRetry {
    inner: Inner,
    /// How long the stream may stay silent (#1374 shape 3), as the user set
    /// it or left it; resolved per call by where the call goes.
    idle_limit: IdleLimit,
    /// How long one rate-limit episode may be waited out; `None` = off,
    /// every `RateLimited` goes straight to yoagent (#1374 shape 2).
    rate_limit_window: Option<Duration>,
    /// The current rate-limit episode, shared by yoagent's re-calls.
    episode: std::sync::Mutex<Option<RateLimitEpisode>>,
    /// Idle cuts before any content in a row, across calls (#1374): the
    /// second ends the call unretried ([`IDLE_CUTS_BEFORE_GIVING_UP`]).
    /// Reset by any call that delivers part of a reply or succeeds; 5xx,
    /// in-stream errors and 429 waits leave it alone.
    idle_cuts_in_a_row: std::sync::atomic::AtomicU32,
    /// Model ids that have completed a call through this wrapper (#1374
    /// shape 4): a later 404 for one of them is retried, see
    /// [`reclassify_404`]. Per wrapper, so a rebuilt agent starts empty.
    answered: std::sync::Mutex<std::collections::HashSet<String>>,
}

/// The variable that sets the stream idle limit, in whole seconds.
pub(crate) const IDLE_ENV_VAR: &str = "YOYO_STREAM_IDLE_TIMEOUT_SECS";

/// The idle limit when [`IDLE_ENV_VAR`] is unreadable, or unset/empty for a
/// hosted endpoint (a local one gets none: [`default_idle_limit`]).
pub(crate) const DEFAULT_IDLE_SECS: u64 = 300;

/// Read [`IDLE_ENV_VAR`]'s value: unset or blank → the default, `0` → no
/// limit, any other whole number → that many seconds (no clamp: a user who
/// sets 5 gets 5). Anything else is `Err` with the warning to print, and the
/// caller uses the default.
pub(crate) fn parse_idle_limit(raw: Option<&str>) -> Result<Option<Duration>, String> {
    parse_secs_setting(IDLE_ENV_VAR, DEFAULT_IDLE_SECS, raw)
}

/// The rule [`parse_idle_limit`] and [`parse_rate_limit_window`] share, for
/// a seconds setting read from `var`: unset or blank → `default_secs`, `0`
/// → off (`None`), a whole number → that many seconds, else `Err(warning)`.
fn parse_secs_setting(
    var: &str,
    default_secs: u64,
    raw: Option<&str>,
) -> Result<Option<Duration>, String> {
    let default = Some(Duration::from_secs(default_secs));
    let Some(raw) = raw.map(str::trim).filter(|r| !r.is_empty()) else {
        return Ok(default);
    };
    match raw.parse::<u64>() {
        Ok(0) => Ok(None),
        Ok(secs) => Ok(Some(Duration::from_secs(secs))),
        Err(_) => Err(format!(
            "warning: {var}={raw:?} is not a whole number of seconds; \
             using the default {default_secs} (0 turns the limit off)"
        )),
    }
}

/// A parsed seconds setting, or `default_secs` after warning once per
/// process (per `warned`) on a bad value: the wrapper is rebuilt on every
/// agent rebuild.
fn setting_or_default(
    parsed: Result<Option<Duration>, String>,
    default_secs: u64,
    warned: &Once,
) -> Option<Duration> {
    parsed.unwrap_or_else(|warning| {
        warned.call_once(|| eprintln!("{warning}"));
        Some(Duration::from_secs(default_secs))
    })
}

/// The idle limit as the user left it: set (wins for every call) or not set
/// (the default depends on where the call goes, [`default_idle_limit`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum IdleLimit {
    /// [`IDLE_ENV_VAR`] held a value; `None` = `0`, no limit. An unreadable
    /// value lands here as the 300 s its warning names.
    Set(Option<Duration>),
    /// [`IDLE_ENV_VAR`] unset or blank.
    Default,
}

impl IdleLimit {
    /// The limit for one call to `model` (`None` model config → hosted).
    fn for_call(self, model: Option<&yoagent::provider::ModelConfig>) -> Option<Duration> {
        match self {
            IdleLimit::Set(limit) => limit,
            IdleLimit::Default => match model {
                Some(m) => default_idle_limit(&m.provider, &m.base_url),
                None => Some(Duration::from_secs(DEFAULT_IDLE_SECS)),
            },
        }
    }
}

/// The idle limit when the user set none: none for a local server (it is
/// silent while it evaluates the prompt, #1374 step 4), else
/// [`DEFAULT_IDLE_SECS`].
pub(crate) fn default_idle_limit(provider: &str, base_url: &str) -> Option<Duration> {
    if is_local_endpoint(provider, base_url) {
        None
    } else {
        Some(Duration::from_secs(DEFAULT_IDLE_SECS))
    }
}

/// Whether a call goes to a server on the user's own machine or network:
/// provider `ollama` (the only local provider id yoyo knows; `custom` is any
/// URL, so it is judged by host), or a `base_url` host that is `localhost`,
/// ends in `.local`, or is a loopback, private, link-local or unspecified
/// IP. A host that only *starts* like one (`localhost.example.com`,
/// `10.example.com`) is a domain and counts as hosted.
pub(crate) fn is_local_endpoint(provider: &str, base_url: &str) -> bool {
    use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
    if provider.eq_ignore_ascii_case("ollama") {
        return true;
    }
    let trimmed = base_url.trim();
    // A base URL written without a scheme (`localhost:11434`) parses with
    // the host as its scheme, so retry with one.
    let parsed = url::Url::parse(trimmed)
        .ok()
        .filter(|u| u.host().is_some())
        .or_else(|| url::Url::parse(&format!("http://{trimmed}")).ok());
    let Some(host) = parsed.as_ref().and_then(|u| u.host()) else {
        return false;
    };
    let v4_local = |ip: Ipv4Addr| {
        ip.is_loopback() || ip.is_private() || ip.is_link_local() || ip.is_unspecified()
    };
    let v6_local = |ip: Ipv6Addr| {
        let first = ip.segments()[0];
        ip.is_loopback()
            || ip.is_unspecified()
            || (first & 0xfe00) == 0xfc00 // unique local fc00::/7
            || (first & 0xffc0) == 0xfe80 // link-local fe80::/10
            || ip.to_ipv4_mapped().is_some_and(v4_local)
    };
    match host {
        url::Host::Domain(d) => {
            let d = d.trim_end_matches('.').to_ascii_lowercase();
            if d == "localhost" || d.ends_with(".localhost") || d.ends_with(".local") {
                return true;
            }
            // A non-special scheme leaves an IP as a domain string.
            match d.trim_start_matches('[').trim_end_matches(']').parse() {
                Ok(IpAddr::V4(ip)) => v4_local(ip),
                Ok(IpAddr::V6(ip)) => v6_local(ip),
                Err(_) => false,
            }
        }
        url::Host::Ipv4(ip) => v4_local(ip),
        url::Host::Ipv6(ip) => v6_local(ip),
    }
}

fn idle_limit_from_env() -> IdleLimit {
    static WARNED: Once = Once::new();
    let raw = std::env::var(IDLE_ENV_VAR).ok();
    if raw.as_deref().is_none_or(|r| r.trim().is_empty()) {
        return IdleLimit::Default;
    }
    IdleLimit::Set(setting_or_default(
        parse_idle_limit(raw.as_deref()),
        DEFAULT_IDLE_SECS,
        &WARNED,
    ))
}

// ---- #1374 shape 2: waiting out a rate limit (Day 298) ----
//
// **Why here and not in yoagent's `RetryConfig`.** yoagent 0.28.3 has ONE
// retry budget (`RetryConfig`: 3 retries, 1 s doubling, Retry-After clamped
// to `max_delay_ms` = 30 s) for both `RateLimited` and `Network`. A rate
// limit wants a long wall-clock budget sized by Retry-After; a transport
// error, including this file's idle cut (`Network`), wants a small count,
// since each re-send can cost a whole idle window. Raising `max_retries`
// would fix the first by multiplying the second (4 × 300 s, #1374), so the
// 429 window lives in this wrapper, which sees `RateLimited` before yoagent
// does. Upstream ask for per-kind budgets: #1376; when yoagent has them,
// delete this section and set the window through the builder.
//
// Not `prompt_retry_limits`' policy: that one decides the text-mode
// whole-prompt retry (`MAX_INLINE_RETRY_AFTER`, and a notice that speaks
// only above 120 s); this one runs per provider call, in every output
// mode, and says every wait.

/// The variable that sets the rate-limit window, in whole seconds.
pub(crate) const RATE_LIMIT_ENV_VAR: &str = "YOYO_RATE_LIMIT_WINDOW_SECS";

/// The window when [`RATE_LIMIT_ENV_VAR`] is unset, empty or unreadable.
pub(crate) const DEFAULT_RATE_LIMIT_WINDOW_SECS: u64 = 300;

/// The first wait when the provider sends no Retry-After; doubles per wait.
const RATE_LIMIT_FIRST_BACKOFF: Duration = Duration::from_secs(2);

/// The longest backoff wait without a Retry-After.
const RATE_LIMIT_MAX_BACKOFF: Duration = Duration::from_secs(60);

/// The shortest wait, even for `Retry-After: 0`, so a server answering 429
/// with "now" cannot turn the window into a hot loop of requests.
const RATE_LIMIT_MIN_WAIT: Duration = Duration::from_secs(1);

/// A 429 more than this long after the episode's last one starts a fresh
/// window. Longer than yoagent's largest re-call delay (Retry-After clamped
/// to 30 s), so yoagent's own retries of a spent window stay in it and go
/// straight through, instead of each getting a whole new window.
const RATE_LIMIT_EPISODE_GAP: Duration = Duration::from_secs(60);

/// Read [`RATE_LIMIT_ENV_VAR`]'s value by [`parse_secs_setting`]'s rule.
pub(crate) fn parse_rate_limit_window(raw: Option<&str>) -> Result<Option<Duration>, String> {
    parse_secs_setting(RATE_LIMIT_ENV_VAR, DEFAULT_RATE_LIMIT_WINDOW_SECS, raw)
}

fn rate_limit_window_from_env() -> Option<Duration> {
    static WARNED: Once = Once::new();
    let raw = std::env::var(RATE_LIMIT_ENV_VAR).ok();
    setting_or_default(
        parse_rate_limit_window(raw.as_deref()),
        DEFAULT_RATE_LIMIT_WINDOW_SECS,
        &WARNED,
    )
}

/// How long to wait before re-sending a rate-limited call, or `None` when
/// the window is spent. `used` is the episode's time so far; `retry_after`
/// is the server's Retry-After; `backoff` the wait to use without one.
fn rate_limit_wait(
    window: Duration,
    used: Duration,
    retry_after: Option<Duration>,
    backoff: Duration,
) -> Option<Duration> {
    let left = window.checked_sub(used).filter(|l| !l.is_zero())?;
    Some(
        retry_after
            .unwrap_or(backoff)
            .max(RATE_LIMIT_MIN_WAIT)
            .min(left),
    )
}

/// The one stderr line said for each wait.
fn rate_limit_wait_line(
    wait: Duration,
    from_header: bool,
    used: Duration,
    window: Duration,
) -> String {
    format!(
        "rate limited by the provider (HTTP 429/503/529): waiting {}s ({}); \
         {}s of {}s window used — {RATE_LIMIT_ENV_VAR} changes it",
        wait.as_secs_f64().ceil(),
        if from_header {
            "Retry-After"
        } else {
            "backoff"
        },
        used.as_secs(),
        window.as_secs(),
    )
}

/// The line said once when an episode's window runs out.
fn rate_limit_spent_line(window: Duration) -> String {
    format!(
        "rate limited by the provider: the {}s window is spent, so the error goes \
         to the normal retry/failure path ({RATE_LIMIT_ENV_VAR} changes the window)",
        window.as_secs()
    )
}

/// One stretch of back-to-back rate limits.
struct RateLimitEpisode {
    start: std::time::Instant,
    /// The last 429, or the end of the last wait, whichever is later.
    last: std::time::Instant,
    /// Whether [`rate_limit_spent_line`] was said for this episode.
    announced_spent: bool,
}

/// The words both unretried idle errors carry. yoyo's whole-prompt retry
/// (`prompt_retry::is_retriable_error`) reads them as terminal; without
/// them it matched `timeout` inside [`IDLE_ENV_VAR`] and re-ran the prompt
/// up to 5 more times, repeating shown text or another idle window.
pub(crate) const NOT_RESENT: &str = "not re-sent";

/// How many idle cuts before any content in a row end the call unretried
/// (#1374). Silence that repeats is not transient (hidden reasoning on a
/// hard prompt is silent for the same reason each time), so the first cut
/// is re-sent once and the second stops, instead of yoagent's 3 re-sends
/// costing a whole idle window each.
const IDLE_CUTS_BEFORE_GIVING_UP: u32 = 2;

/// The error that ends a call whose stream stayed silent for `limit`:
/// retryable (`Network`) only if nothing of the reply was `delivered` and
/// this is not the `cuts_in_a_row`-th silent call in a row that gives up.
fn idle_error(limit: Duration, delivered: bool, cuts_in_a_row: u32) -> ProviderError {
    let secs = limit.as_secs();
    if !delivered && cuts_in_a_row >= IDLE_CUTS_BEFORE_GIVING_UP {
        let times = match cuts_in_a_row {
            2 => "twice".to_string(),
            n => format!("{n} times"),
        };
        ProviderError::Other(format!(
            "stream idle for {secs}s with no reply, {times} in a row; {NOT_RESENT} again. \
             The model may be reasoning silently: raise {IDLE_ENV_VAR} or set it to 0 \
             (no limit)"
        ))
    } else if delivered {
        ProviderError::Other(format!(
            "stream went silent for {secs}s after part of the reply arrived \
             ({IDLE_ENV_VAR}); {NOT_RESENT}, since that would repeat what was shown"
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
            rate_limit_window: rate_limit_window_from_env(),
            episode: std::sync::Mutex::new(None),
            idle_cuts_in_a_row: std::sync::atomic::AtomicU32::new(0),
            answered: Default::default(),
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
            rate_limit_window: rate_limit_window_from_env(),
            episode: std::sync::Mutex::new(None),
            idle_cuts_in_a_row: std::sync::atomic::AtomicU32::new(0),
            answered: Default::default(),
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

    /// One call to `provider`, proxied so we know whether any of its reply
    /// reached the consumer before it failed (#1374), and cut at the idle
    /// limit. Returns the raw result and that `delivered` flag.
    async fn call_once(
        &self,
        provider: &Arc<dyn StreamProvider>,
        config: StreamConfig,
        tx: &mpsc::UnboundedSender<StreamEvent>,
        cancel: tokio_util::sync::CancellationToken,
    ) -> (Result<Message, ProviderError>, bool) {
        let idle_limit = self.idle_limit.for_call(config.model_config.as_ref());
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
                () = idle_wait(idle_limit) => {
                    // Dropping `call` on return closes the silent request.
                    let limit = idle_limit.unwrap_or_default();
                    let cuts = if delivered {
                        0
                    } else {
                        self.idle_cuts_in_a_row.fetch_add(1, Ordering::SeqCst) + 1
                    };
                    break Err(idle_error(limit, delivered, cuts));
                }
            }
        };
        // Events sent just before the call returned.
        while let Ok(event) = proxy_rx.try_recv() {
            delivered |= delivers_content(&event);
            let _ = tx.send(event);
        }
        // A call that delivered or succeeded breaks the run of silences, so
        // one silent call in a long session does not make a later one give
        // up at its first cut.
        if delivered || result.is_ok() {
            self.idle_cuts_in_a_row.store(0, Ordering::SeqCst);
        }
        (result, delivered)
    }

    /// Record a rate limit in the current episode (starting a fresh one
    /// after [`RATE_LIMIT_EPISODE_GAP`]) and decide the next wait: `Some`
    /// with the line to print, or `None` (with the spent line to print, the
    /// first time) when the window is spent.
    fn next_rate_limit_wait(
        &self,
        window: Duration,
        retry_after: Option<Duration>,
        backoff: Duration,
    ) -> Result<(Duration, String), Option<String>> {
        let now = std::time::Instant::now();
        let mut guard = crate::sync_util::lock_or_recover(&self.episode);
        let episode = guard.get_or_insert(RateLimitEpisode {
            start: now,
            last: now,
            announced_spent: false,
        });
        if now.duration_since(episode.last) > RATE_LIMIT_EPISODE_GAP {
            *episode = RateLimitEpisode {
                start: now,
                last: now,
                announced_spent: false,
            };
        }
        episode.last = now;
        let used = now.duration_since(episode.start);
        match rate_limit_wait(window, used, retry_after, backoff) {
            Some(wait) => {
                let from_header = retry_after.is_some_and(|r| r >= wait);
                Ok((wait, rate_limit_wait_line(wait, from_header, used, window)))
            }
            None => {
                let first = !std::mem::replace(&mut episode.announced_spent, true);
                Err(first.then(|| rate_limit_spent_line(window)))
            }
        }
    }

    /// The end of a wait counts as the episode's latest sighting, so a long
    /// Retry-After does not make the next 429 look like a new episode.
    fn touch_episode(&self) {
        let mut guard = crate::sync_util::lock_or_recover(&self.episode);
        if let Some(episode) = guard.as_mut() {
            episode.last = std::time::Instant::now();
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
        let mut backoff = RATE_LIMIT_FIRST_BACKOFF;
        let mut waits = 0usize;
        loop {
            let (result, delivered) = self
                .call_once(&provider, config.clone(), &tx, cancel.clone())
                .await;
            let err = match result {
                Ok(message) => {
                    // A success ends the rate-limit episode.
                    *crate::sync_util::lock_or_recover(&self.episode) = None;
                    crate::sync_util::lock_or_recover(&self.answered).insert(config.model.clone());
                    return Ok(message);
                }
                Err(e) => e,
            };
            // #1374 shape 2: a 429 (or 503/529, which yoagent also makes
            // `RateLimited`) that came before any of the reply is waited out
            // here, within the window; anything else goes on as before.
            let (ProviderError::RateLimited { retry_after_ms }, false, Some(window)) =
                (&err, delivered, self.rate_limit_window)
            else {
                let answered =
                    crate::sync_util::lock_or_recover(&self.answered).contains(&config.model);
                return Err(reclassify_404(reclassify_call(err, delivered), answered));
            };
            let retry_after = retry_after_ms.map(Duration::from_millis);
            match self.next_rate_limit_wait(window, retry_after, backoff) {
                Ok((wait, line)) => {
                    eprintln!("{line}");
                    // #1365: and, under stream-json, a `providerRetry` event.
                    waits += 1;
                    crate::prompt::stream_rate_limit_wait::emit_rate_limit_wait(waits, &line, wait);
                    tokio::select! {
                        () = tokio::time::sleep(wait) => {}
                        () = cancel.cancelled() => return Err(ProviderError::Cancelled),
                    }
                    self.touch_episode();
                    if retry_after.is_none() {
                        backoff = (backoff * 2).min(RATE_LIMIT_MAX_BACKOFF);
                    }
                }
                Err(spent) => {
                    if let Some(line) = spent {
                        eprintln!("{line}");
                    }
                    // Unchanged, so yoagent's own retry and end-of-run path
                    // run exactly as they did without the window.
                    return Err(err);
                }
            }
        }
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
            (404, "Not Found", false), // before an answer: reclassify_404 (#1374 shape 4)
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
    fn a_404_is_retried_only_after_the_model_answered() {
        let body = r#"{"error":{"message":"No allowed providers are available for the selected model.","code":404}}"#;
        let retryable = |status: u16, reason: &str, answered: bool| {
            reclassify_404(classified(status, reason, body), answered).is_retryable()
        };
        assert!(retryable(404, "Not Found", true), "404 after an answer");
        assert!(
            !retryable(404, "Not Found", false),
            "first-call 404 is final"
        );
        // Near-misses: other permanent statuses stay final after an answer.
        assert!(!retryable(400, "Bad Request", true));
        assert!(!retryable(403, "Forbidden", true));
        // A 404 only in the body is not a leading 404.
        let in_body = ProviderError::Api(format!("HTTP 400 Bad Request: 404 {body}"));
        assert!(!reclassify_404(in_body, true).is_retryable());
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

    /// Day 301: yoagent 0.28.4 retries a plain 502/504 itself, for every
    /// status prefix; what reaches [`reclassify`] as `Api` is only the
    /// `DEADLINE_EXCEEDED` residue, which it still retries.
    #[test]
    fn google_and_bedrock_status_prefixes() {
        for (status, msg) in [
            (502, "Google API error 502 Bad Gateway: "),
            (504, "Bedrock error 504 Gateway Timeout: "),
            (502, "Bedrock error 502 Bad Gateway (ServiceException): x"),
        ] {
            let e = ProviderError::classify(status, msg);
            assert!(matches!(e, ProviderError::Network(_)), "{msg}: {e:?}");
        }
        for (status, msg) in [
            (
                504,
                r#"Google API error 504 Gateway Timeout: {"error":{"status":"DEADLINE_EXCEEDED"}}"#,
            ),
            (504, "HTTP 504 Gateway Timeout: 504 DEADLINE_EXCEEDED"),
            (502, "Bedrock error 502 Bad Gateway: DEADLINE_EXCEEDED"),
        ] {
            let yoagent = ProviderError::classify(status, msg);
            assert!(
                matches!(yoagent, ProviderError::Api(_)),
                "{msg}: {yoagent:?}"
            );
            let e = reclassify(yoagent);
            assert!(matches!(e, ProviderError::Network(_)), "{msg}: {e:?}");
        }
        // A deadline on a status that is not a gateway's stays permanent.
        let e = reclassify(ProviderError::Api(
            "HTTP 500 Internal Server Error: DEADLINE_EXCEEDED".into(),
        ));
        assert!(!e.is_retryable(), "{e:?}");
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
            ProviderError::Api("HTTP 504 Gateway Timeout: DEADLINE_EXCEEDED".into())
        }));
        let e = p
            .stream(stream_config(), tx.clone(), cancel.clone())
            .await
            .unwrap_err();
        assert!(e.is_retryable(), "{e:?}");
        // Day 301: a bare `Api("HTTP 502 …")` is no longer touched; yoagent
        // 0.28.4 never produces one (its classifier makes it `Network`).
        let p = Transient5xxRetry::new(FailsWith(|| {
            ProviderError::Api("HTTP 502 Bad Gateway: ".into())
        }));
        let e = p
            .stream(stream_config(), tx.clone(), cancel.clone())
            .await
            .unwrap_err();
        assert!(matches!(e, ProviderError::Api(_)), "{e:?}");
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
        // The string codes yoagent 0.28.4 does not read.
        for code in ["\"502\"", "\"503\"", "\"504\""] {
            let m = format!(r#"{{"error":{{"code":{code},"message":"x"}}}}"#);
            assert!(in_stream_transient(&m), "{m}");
        }
        // provider_unavailable alone (code 500) still counts.
        assert!(in_stream_transient(
            r#"{"error":{"code":500,"metadata":{"error_type":"provider_unavailable"}}}"#
        ));
        // A numeric 502/504 naming the model's own deadline (yoagent: `Api`).
        assert!(in_stream_transient(
            r#"{"error":{"code":504,"message":"x","status":"DEADLINE_EXCEEDED"}}"#
        ));
        // Day 301: plain numeric 502/503/504 are yoagent's now, not ours.
        for code in [502, 503, 504] {
            let m = format!(r#"{{"error":{{"code":{code},"message":"x"}}}}"#);
            assert!(!in_stream_transient(&m), "{m}");
        }
        for m in [
            r#"{"error":{"code":"500","message":"x"}}"#,
            r#"{"error":{"code":"5020","message":"x"}}"#,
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
        let e = reclassify_call(
            ProviderError::Api("HTTP 504 Gateway Timeout: DEADLINE_EXCEEDED".into()),
            true,
        );
        assert!(e.is_retryable(), "{e:?}");
    }

    /// What yoagent 0.28.4's in-stream classifier hands the wrapper, then
    /// what the wrapper makes of it before any content: the numeric 502/504
    /// is already `Network`; each gap the owner named on #1367 is `Api`
    /// from yoagent and `Network` after the wrapper.
    #[test]
    fn yoagent_in_stream_classifier_then_ours() {
        use yoagent::provider::classify_sse_error_event;
        for covered in [
            OPENROUTER_502_CHUNK,
            r#"{"error":{"code":504,"message":"Upstream timed out"}}"#,
        ] {
            let e = classify_sse_error_event(covered);
            assert!(matches!(e, ProviderError::Network(_)), "{covered}: {e:?}");
        }
        for gap in [
            r#"{"error":{"code":"502","message":"x"}}"#,
            r#"{"choices":[],"error":{"code":500,"message":"x","metadata":{"error_type":"provider_unavailable"}}}"#,
            r#"{"error":{"code":504,"message":"x","status":"DEADLINE_EXCEEDED"}}"#,
        ] {
            let yoagent = classify_sse_error_event(gap);
            assert!(
                matches!(yoagent, ProviderError::Api(_)),
                "{gap}: {yoagent:?}"
            );
            let e = reclassify_call(yoagent, false);
            assert!(matches!(e, ProviderError::Network(_)), "{gap}: {e:?}");
        }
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
        let e = idle_error(Duration::from_secs(7), false, 1);
        assert!(e.is_retryable(), "{e:?}");
        assert_eq!(
            e.to_string(),
            "Network error: stream idle for 7s with no reply (YOYO_STREAM_IDLE_TIMEOUT_SECS)"
        );
        let e = idle_error(Duration::from_secs(7), true, 0);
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
            idle_limit: IdleLimit::Set(limit),
            rate_limit_window: None,
            episode: std::sync::Mutex::new(None),
            idle_cuts_in_a_row: std::sync::atomic::AtomicU32::new(0),
            answered: Default::default(),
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

    #[test]
    fn a_second_idle_cut_in_a_row_is_not_retried_and_names_the_variable() {
        let e = idle_error(Duration::from_secs(300), false, 2);
        assert!(!e.is_retryable(), "{e:?}");
        assert_eq!(
            e.to_string(),
            "stream idle for 300s with no reply, twice in a row; not re-sent again. \
             The model may be reasoning silently: raise YOYO_STREAM_IDLE_TIMEOUT_SECS \
             or set it to 0 (no limit)"
        );
        let e = idle_error(Duration::from_secs(300), false, 3);
        assert!(!e.is_retryable(), "{e:?}");
        assert!(e.to_string().contains("3 times in a row"), "{e}");
        // After content the count plays no part: the old message, unretried.
        let e = idle_error(Duration::from_secs(300), true, 0);
        assert!(e.to_string().contains("after part of the reply"), "{e}");
    }

    /// Both unretried idle errors stay unretried at yoyo's whole-prompt
    /// retry too; the retried one is still transient there.
    #[test]
    fn whole_prompt_retry_agrees_with_the_idle_errors() {
        use crate::prompt_retry::is_retriable_error;
        let s = Duration::from_secs(300);
        assert!(!is_retriable_error(&idle_error(s, false, 2).to_string()));
        assert!(!is_retriable_error(&idle_error(s, true, 0).to_string()));
        assert!(is_retriable_error(&idle_error(s, false, 1).to_string()));
    }

    /// What one scripted call does.
    enum Step {
        /// Sends nothing and never returns.
        Silent,
        /// Sends part of a reply, then never returns.
        PartThenSilent,
        /// Answers at once.
        Answers,
    }

    /// Plays `Step`s in order, one per call.
    struct Scripted(std::sync::Mutex<std::collections::VecDeque<Step>>);

    #[async_trait::async_trait]
    impl StreamProvider for Scripted {
        async fn stream(
            &self,
            _config: StreamConfig,
            tx: mpsc::UnboundedSender<StreamEvent>,
            _cancel: tokio_util::sync::CancellationToken,
        ) -> Result<Message, ProviderError> {
            let step = crate::sync_util::lock_or_recover(&self.0).pop_front();
            match step.expect("more calls than the script has steps") {
                Step::Answers => Ok(Message::user("ok")),
                Step::PartThenSilent => {
                    let _ = tx.send(StreamEvent::TextDelta {
                        content_index: 0,
                        delta: "par".into(),
                    });
                    std::future::pending().await
                }
                Step::Silent => std::future::pending().await,
            }
        }
    }

    /// One wrapper (one agent's), a 50 ms limit; each call's outcome as
    /// `Ok(())`, or `Err(retryable)`.
    async fn play(steps: Vec<Step>) -> Vec<Result<(), bool>> {
        let n = steps.len();
        let p = Transient5xxRetry {
            inner: Inner::Fixed(Arc::new(Scripted(std::sync::Mutex::new(steps.into())))),
            idle_limit: IdleLimit::Set(Some(Duration::from_millis(50))),
            rate_limit_window: None,
            episode: std::sync::Mutex::new(None),
            idle_cuts_in_a_row: std::sync::atomic::AtomicU32::new(0),
            answered: Default::default(),
        };
        let mut out = Vec::new();
        for _ in 0..n {
            let (tx, _rx) = mpsc::unbounded_channel();
            let cancel = tokio_util::sync::CancellationToken::new();
            let r = p.stream(stream_config(), tx, cancel).await;
            out.push(r.map(|_| ()).map_err(|e| e.is_retryable()));
        }
        out
    }

    /// #1374: silent twice in a row, the second is not retried; a call that
    /// answers or delivers in between resets the run.
    #[tokio::test]
    async fn idle_cuts_in_a_row_table() {
        use Step::*;
        assert_eq!(play(vec![Silent, Silent]).await, [Err(true), Err(false)]);
        assert_eq!(
            play(vec![Silent, Silent, Silent]).await,
            [Err(true), Err(false), Err(false)]
        );
        assert_eq!(
            play(vec![Silent, Answers, Silent]).await,
            [Err(true), Ok(()), Err(true)],
            "a call that answered resets the run"
        );
        assert_eq!(
            play(vec![Silent, PartThenSilent, Silent]).await,
            [Err(true), Err(false), Err(true)],
            "a call that delivered part of a reply resets the run"
        );
        assert_eq!(
            play(vec![PartThenSilent, PartThenSilent]).await,
            [Err(false), Err(false)],
            "after content: unretried as before, whatever the count"
        );
    }

    /// #1374 step 4: which endpoints get no idle limit by default.
    #[test]
    fn local_servers_get_no_default_idle_limit() {
        let hosted = Some(Duration::from_secs(DEFAULT_IDLE_SECS));
        let rows: &[(&str, &str, Option<Duration>)] = &[
            ("custom", "http://localhost:8080/v1", None),
            ("openai", "http://LOCALHOST:1234/v1", None),
            ("custom", "http://127.0.0.1:8000/v1", None),
            ("custom", "http://127.5.6.7/v1", None),
            ("custom", "http://[::1]:11434/v1", None),
            ("custom", "http://192.168.1.5:1234/v1", None),
            ("custom", "http://10.0.0.2/v1", None),
            ("custom", "http://172.20.0.1:8080/v1", None),
            ("custom", "http://169.254.3.4/v1", None),
            ("custom", "http://0.0.0.0:8000/v1", None),
            ("custom", "http://[fd00::5]:8000/v1", None),
            ("custom", "http://[fe80::1]/v1", None),
            ("custom", "http://gpu-box.local:8080/v1", None),
            ("custom", "localhost:11434", None),
            ("ollama", "https://ollama.example.com", None),
            ("openai", "https://api.openai.com/v1", hosted),
            ("openrouter", "https://openrouter.ai/api/v1", hosted),
            ("custom", "http://172.32.0.1/v1", hosted),
            ("custom", "http://172.15.0.1/v1", hosted),
            ("custom", "http://8.8.8.8/v1", hosted),
            ("custom", "https://localhost.example.com/v1", hosted),
            ("custom", "https://10.example.com/v1", hosted),
            ("custom", "https://local.example.com/v1", hosted),
            ("custom", "", hosted),
            ("custom", "not a url", hosted),
        ];
        for (provider, url, want) in rows {
            assert_eq!(
                default_idle_limit(provider, url),
                *want,
                "{provider} {url:?}"
            );
        }
    }

    /// A value the user set wins on a local server too; unset follows the
    /// endpoint; no model config is treated as hosted.
    #[test]
    fn a_set_idle_limit_overrides_the_local_default() {
        let local = yoagent::provider::ModelConfig::ollama("http://localhost:11434/v1", "m");
        let mut hosted = yoagent::provider::ModelConfig::openai("gpt", "gpt");
        hosted.base_url = "https://api.openai.com/v1".into();
        let five = Some(Duration::from_secs(5));
        let default = Some(Duration::from_secs(DEFAULT_IDLE_SECS));
        assert_eq!(IdleLimit::Set(five).for_call(Some(&local)), five);
        assert_eq!(IdleLimit::Set(None).for_call(Some(&hosted)), None);
        assert_eq!(IdleLimit::Default.for_call(Some(&local)), None);
        assert_eq!(IdleLimit::Default.for_call(Some(&hosted)), default);
        assert_eq!(IdleLimit::Default.for_call(None), default);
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
    fn rate_limit_window_parse_table() {
        let default = Some(Duration::from_secs(DEFAULT_RATE_LIMIT_WINDOW_SECS));
        assert_eq!(parse_rate_limit_window(None), Ok(default));
        assert_eq!(parse_rate_limit_window(Some(" ")), Ok(default));
        assert_eq!(parse_rate_limit_window(Some("0")), Ok(None));
        assert_eq!(
            parse_rate_limit_window(Some("45")),
            Ok(Some(Duration::from_secs(45)))
        );
        let w = parse_rate_limit_window(Some("5m")).unwrap_err();
        assert!(w.contains(RATE_LIMIT_ENV_VAR), "{w}");
        assert!(!w.contains(IDLE_ENV_VAR), "{w}");
    }

    #[test]
    fn rate_limit_wait_table() {
        let s = Duration::from_secs;
        let w = s(300);
        // Retry-After wins over backoff.
        assert_eq!(rate_limit_wait(w, s(0), Some(s(12)), s(2)), Some(s(12)));
        // No Retry-After: the backoff.
        assert_eq!(rate_limit_wait(w, s(0), None, s(8)), Some(s(8)));
        // Capped by what is left of the window.
        assert_eq!(rate_limit_wait(w, s(290), Some(s(30)), s(2)), Some(s(10)));
        // Retry-After: 0 is floored, so it cannot hot-loop.
        assert_eq!(
            rate_limit_wait(w, s(0), Some(s(0)), s(2)),
            Some(RATE_LIMIT_MIN_WAIT)
        );
        // Spent (exactly, and past).
        assert_eq!(rate_limit_wait(w, s(300), Some(s(1)), s(2)), None);
        assert_eq!(rate_limit_wait(w, s(301), None, s(2)), None);
    }

    #[test]
    fn rate_limit_lines_name_the_knob() {
        let l = rate_limit_wait_line(
            Duration::from_millis(11_200),
            true,
            Duration::from_secs(48),
            Duration::from_secs(300),
        );
        assert_eq!(
            l,
            "rate limited by the provider (HTTP 429/503/529): waiting 12s (Retry-After); \
             48s of 300s window used — YOYO_RATE_LIMIT_WINDOW_SECS changes it"
        );
        assert!(rate_limit_spent_line(Duration::from_secs(300)).contains(RATE_LIMIT_ENV_VAR));
    }

    /// Rate limited `n` times, then answers; counts its calls.
    struct LimitedThenAnswers {
        limited: usize,
        calls: Arc<std::sync::atomic::AtomicUsize>,
    }

    #[async_trait::async_trait]
    impl StreamProvider for LimitedThenAnswers {
        async fn stream(
            &self,
            _config: StreamConfig,
            _tx: mpsc::UnboundedSender<StreamEvent>,
            _cancel: tokio_util::sync::CancellationToken,
        ) -> Result<Message, ProviderError> {
            let call = self.calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            if call < self.limited {
                Err(ProviderError::RateLimited {
                    retry_after_ms: Some(1),
                })
            } else {
                Ok(Message::user("ok"))
            }
        }
    }

    fn limited(
        n: usize,
        window: Option<Duration>,
    ) -> (Transient5xxRetry, Arc<std::sync::atomic::AtomicUsize>) {
        let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let p = Transient5xxRetry {
            inner: Inner::Fixed(Arc::new(LimitedThenAnswers {
                limited: n,
                calls: Arc::clone(&calls),
            })),
            idle_limit: IdleLimit::Set(None),
            rate_limit_window: window,
            episode: std::sync::Mutex::new(None),
            idle_cuts_in_a_row: std::sync::atomic::AtomicU32::new(0),
            answered: Default::default(),
        };
        (p, calls)
    }

    /// Off (`None`): the first 429 goes straight back, retryable, as before.
    #[tokio::test]
    async fn window_off_hands_the_rate_limit_straight_back() {
        let (p, calls) = limited(1, None);
        let (tx, _rx) = mpsc::unbounded_channel();
        let cancel = tokio_util::sync::CancellationToken::new();
        let e = p.stream(stream_config(), tx, cancel).await.unwrap_err();
        assert!(matches!(e, ProviderError::RateLimited { .. }), "{e:?}");
        assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 1);
    }

    /// Cancelling during a wait ends the call at once, as `Cancelled`.
    #[tokio::test]
    async fn cancel_ends_a_rate_limit_wait_at_once() {
        let (p, calls) = limited(usize::MAX, Some(Duration::from_secs(300)));
        let (tx, _rx) = mpsc::unbounded_channel();
        let cancel = tokio_util::sync::CancellationToken::new();
        let c = cancel.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(100)).await;
            c.cancel();
        });
        let r = tokio::time::timeout(
            Duration::from_millis(900),
            p.stream(stream_config(), tx, cancel),
        )
        .await
        .expect("the 1 s floor wait was not cut by the cancel");
        assert!(matches!(r, Err(ProviderError::Cancelled)), "{r:?}");
        assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 1);
    }

    #[test]
    fn by_protocol_reports_its_initial_protocol() {
        let p = Transient5xxRetry::by_protocol(ApiProtocol::OpenAiResponses);
        assert_eq!(p.protocol(), Some(ApiProtocol::OpenAiResponses));
    }
}
