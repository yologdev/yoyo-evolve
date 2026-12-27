//! Error diagnosis and retry logic for prompt execution.
//!
//! Extracted from `prompt.rs` (Day 64) — these functions handle retry prompt
//! construction, error classification, exponential backoff, and API error
//! diagnosis. They have no dependency on the prompt execution machinery itself.

use crate::format::safe_truncate;
use crate::prompt::network_error_summary as surface;
use std::time::Duration;
use yoagent::StopReason;

/// How the prompt event loop should handle a terminal `stop_reason` at
/// AgentEnd (Day 127, #568).
///
/// Extracted as a pure classifier so the retry policy per stop reason is
/// unit-testable: `Error` may be transient (rate limit, outage) and enters
/// the error-inspection path (overflow / retriable / fatal), while `Refusal`
/// is deterministic — the provider's safety system declined the request, and
/// re-sending the same prompt burns tokens for the same answer — so it gets
/// an honest user-facing notice and must never enter the retry machinery.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StopHandling {
    /// `StopReason::Error` — inspect `error_message`; may be a context
    /// overflow, a retriable API error, or a fatal error.
    InspectError,
    /// `StopReason::Refusal` — print a notice telling the user to rephrase;
    /// deliberately non-retryable.
    RefusalNotice,
    /// Normal completions (`Stop`, `ToolUse`, `Aborted`) — nothing to do.
    Ignore,
    /// `StopReason::Length` — the reply was cut off; warn (`prompt/output_limit.rs`).
    OutputLimit,
}

/// Classify a terminal `stop_reason` for AgentEnd handling.
///
/// **Superseded guarantee, recorded rather than erased (Day 181, yoagent 0.18.1).**
/// This doc used to read: *"The match is deliberately exhaustive (no wildcard): if
/// yoagent adds a new `StopReason` variant, this fails to compile and forces an
/// explicit retry decision instead of silently ignoring it."* That guarantee is
/// **gone** and was not given up by choice — yoagent 0.17 marked `StopReason`
/// `#[non_exhaustive]`, so a wildcard arm is now required to compile at all and a
/// new upstream variant lands here **silently**. Nothing detects it; the arm below
/// is a fallback, not a guard, and this paragraph exists so the next reader does
/// not inherit a compile-time promise that no longer holds.
///
/// The wildcard routes to [`StopHandling::InspectError`], deliberately, and the
/// other two were rejected for stated reasons rather than by elimination:
/// - **Not `Ignore`** — that is "the turn finished cleanly". An unknown stop
///   reason is precisely the case where that claim is unfounded, and reporting a
///   dead turn as a clean one is the silent-wrong-op this repo keeps paying for.
/// - **Not `RefusalNotice`** — it prints "refused this request … rephrase", a
///   *confident wrong diagnosis* for a reason nobody has read (#710), and that
///   substring is a grep CONTRACT the evolve harness reads (#686), so unknown
///   reasons would pollute a signal that is supposed to mean one thing.
/// - **`InspectError`** inspects `error_message`: a real message is diagnosed
///   honestly, and an absent one surfaces as "ended with an error but no message
///   — treating the response as incomplete" and sets `fatal_error`, which is
///   surface-and-stop and is never auto-retried (#646). It invents no cause and
///   burns no retry budget.
pub fn classify_stop_reason(stop_reason: &StopReason) -> StopHandling {
    match stop_reason {
        StopReason::Error => StopHandling::InspectError,
        StopReason::Refusal => StopHandling::RefusalNotice,
        StopReason::Length => StopHandling::OutputLimit,
        StopReason::Stop | StopReason::ToolUse | StopReason::Aborted => StopHandling::Ignore,
        // Forced by `#[non_exhaustive]` upstream — see the doc comment above for
        // why an unknown reason is surfaced rather than ignored or named.
        _ => StopHandling::InspectError,
    }
}

/// Build a retry prompt that includes error context from a previous failed attempt.
///
/// If `last_error` is `Some`, prepends an error context note to help the model
/// avoid repeating the same mistake. When `tool_name` is provided, a
/// tool-specific recovery hint (from [`tool_recovery_hint`]) is appended so the
/// agent can make a more informed retry decision instead of repeating the same
/// failing approach. If `None`, returns the input unchanged.
pub fn build_retry_prompt(
    input: &str,
    last_error: &Option<String>,
    tool_name: Option<&str>,
) -> String {
    match last_error {
        Some(err) => {
            // Truncate very long errors to keep the prompt focused
            let summary = if err.len() > 200 {
                format!("{}…", safe_truncate(err, 200))
            } else {
                err.clone()
            };
            match tool_name {
                Some(name) => {
                    let hint = crate::bash_timeout_hint::recovery_hint_for(
                        name,
                        1,
                        err,
                        crate::bash_timeout_hint::main_agent_background(),
                    );
                    format!(
                        "[Previous attempt failed — {name} error: {summary}. {hint}]\n\n{input}"
                    )
                }
                None => {
                    format!(
                        "[Previous attempt failed: {summary}. Try a different approach.]\n\n{input}"
                    )
                }
            }
        }
        None => input.to_string(),
    }
}

/// Maximum retries for transient API errors (rate limits, 5xx, overload).
/// Total wall-clock budget with the capped-exponential-backoff-plus-jitter
/// policy in `retry_delay`: roughly 5 × ~avg(cap/2) = up to ~150s, which
/// comfortably covers normal Anthropic overload windows (30s–2min).
pub(crate) const MAX_RETRIES: u32 = 5;

/// Maximum number of automatic retries when a tool execution fails during a
/// natural-language prompt. The agent re-runs with error context appended so
/// it can self-correct without the user having to `/retry` manually.
pub const MAX_AUTO_RETRIES: u32 = 2;

/// Build a prompt for automatic retry after a tool error.
/// Includes the original input plus context about what went wrong,
/// encouraging the agent to try a different approach. When `tool_name` is
/// provided, the retry prompt names the specific tool and includes a
/// tool-specific recovery hint so the agent can make informed retry decisions.
pub fn build_auto_retry_prompt(
    original_input: &str,
    tool_error: &str,
    tool_name: Option<&str>,
    attempt: u32,
) -> String {
    let summary = if tool_error.len() > 300 {
        format!("{}…", safe_truncate(tool_error, 300))
    } else {
        tool_error.to_string()
    };
    match tool_name {
        Some(name) => {
            let hint = crate::bash_timeout_hint::recovery_hint_for(
                name,
                attempt,
                tool_error,
                crate::bash_timeout_hint::main_agent_background(),
            );
            format!(
                "[Auto-retry {attempt}/{MAX_AUTO_RETRIES}: {name} failed with: {summary}. \
                 {hint}]\n\n{original_input}"
            )
        }
        None => {
            format!(
                "[Auto-retry {attempt}/{MAX_AUTO_RETRIES}: a tool failed with: {summary}. \
                 Try a different approach or fix the error.]\n\n{original_input}"
            )
        }
    }
}

/// Return a tool-specific recovery hint for the given tool name.
///
/// Hints escalate based on the retry attempt number:
/// - **Attempt 1**: diagnostic advice (fix the immediate error, same tool)
/// - **Attempt 2+**: concrete alternative tool suggestions (switch tools entirely)
///
/// This prevents premature tool-switching on transient failures while ensuring
/// the agent doesn't get stuck retrying the same failing approach.
pub fn tool_recovery_hint(tool_name: &str, attempt: u32) -> &'static str {
    if attempt >= 2 {
        // Escalate: suggest a concrete alternative tool
        match tool_name {
            "edit_file" => {
                "Try write_file instead: use read_file to get the full current contents, \
                 apply your edit to the full text, then use write_file to replace the entire file."
            }
            "read_file" => {
                "Try bash instead: use `cat <path>` or `head -n 100 <path>` to read \
                 the file contents directly."
            }
            "search" => {
                "Try bash instead: use `grep -rn '<pattern>' <path>` for regex search, \
                 or `find . -name '<pattern>'` for file name search."
            }
            "write_file" => {
                "Try bash instead: use `cat > <path> << 'HEREDOC'` with a heredoc to \
                 write the file contents, or check directory permissions with `ls -la`."
            }
            "rename_symbol" => {
                "Try search + edit_file instead: use search to find all occurrences of \
                 the symbol, then use edit_file on each file to replace them."
            }
            "bash" => {
                "Try a simpler command: break the command into smaller steps, \
                 check if the binary exists with `which <cmd>`, or try an alternative \
                 tool (e.g., read_file instead of cat, search instead of grep)."
            }
            "list_files" => {
                "Try bash instead: use `ls -la <path>` for detailed listing, \
                 `find . -name '<pattern>'` for name search, or `find . -type f -maxdepth 2` \
                 for directory exploration."
            }
            "web_search" => {
                "Try rephrasing the query with different keywords, or use bash with \
                 `curl` to fetch a specific URL directly."
            }
            "sub_agent" => {
                "The sub-agent failed. Try doing the task directly instead of delegating, \
                 or break it into smaller, more focused sub-tasks."
            }
            _ => "The tool call failed again. Try a completely different tool or approach.",
        }
    } else {
        // Attempt 1: diagnostic hint (fix the immediate error)
        match tool_name {
            "bash" => {
                "The shell command failed. Check if the command exists, \
                 try a simpler version, or use a different approach."
            }
            "edit_file" => {
                "The edit failed (likely old_text mismatch). Use read_file to see \
                 current contents, then retry with the exact text."
            }
            "write_file" => {
                "The file write failed. Check that the path exists and you have \
                 the right permissions."
            }
            "read_file" => {
                "The file read failed. Use list_files to verify the path, or \
                 search for the file."
            }
            "search" => "The search failed. Try a simpler pattern or check the path.",
            "rename_symbol" => "The rename failed. Verify the symbol exists with search first.",
            "list_files" => {
                "The file listing failed. Check that the directory path exists, or try \
                 a parent directory."
            }
            "web_search" => {
                "The web search failed. Try a shorter or simpler query with \
                 different keywords."
            }
            "sub_agent" => {
                "The sub-agent failed. Check the task description for clarity and \
                 ensure the task is self-contained."
            }
            _ => "The tool call failed. Try a different approach.",
        }
    }
}

/// Check if an error message indicates a context overflow / prompt-too-long error.
///
/// Delegates to yoagent's own reader of an assistant error message
/// (`Message::is_context_overflow`): its overflow phrase list plus the
/// `ProviderError::ContextOverflow` display prefix (which is how an empty-body
/// 400/413 overflow arrives, with no phrase in it). Until #1167 this was a hand
/// copy of yoagent's private phrase list, and it drifted twice: it kept the
/// broad "exceeds the maximum", which matches Azure's peak-load rate limit, and
/// never gained "model_context_window_exceeded". `prompt_retry_overflow_tests.rs`
/// pins the verdicts against yoagent. Empty or whitespace-only text is never an
/// overflow here: yoagent's empty-body rule keys on an HTTP status this string
/// does not carry.
pub fn is_overflow_error(msg: &str) -> bool {
    if msg.trim().is_empty() {
        return false;
    }
    yoagent::Message::assistant(
        Vec::new(),
        StopReason::Error,
        "",
        "",
        yoagent::Usage::default(),
    )
    .with_error_message(msg)
    .is_context_overflow()
}

/// Build a retry prompt after auto-compacting due to context overflow.
/// Tells the model the context was compacted so it can re-orient.
pub fn build_overflow_retry_prompt(original_input: &str) -> String {
    format!(
        "[Context was auto-compacted because the conversation exceeded the model's token limit. \
         Earlier messages have been summarized. Please continue with the task.]\n\n{original_input}"
    )
}

/// Calculate exponential backoff delay with a 60s cap and ±50% jitter.
///
/// The function clamps the exponent so that even pathological `attempt`
/// values (e.g., `u32::MAX`) stay bounded: `2^min(attempt-1, 6)` gives a
/// maximum base of 64 s, capped to `CAP_SECS` = 60 s.
///
/// Jitter is ±50 % of the capped base, derived from nanosecond-precision
/// wall-clock entropy — cheap, deterministic-enough for our use case, and
/// avoids adding `rand` as a direct dependency.
///
/// Why 60 s cap?  Day 33 taught us that uncapped exponential backoff on an
/// Anthropic `overloaded_error` cost an entire session — see journal.
pub fn retry_delay(attempt: u32) -> Duration {
    const CAP_SECS: u64 = 60;
    // Clamp the shift so 2^n can't overflow u64 for pathological inputs.
    let shift = attempt.saturating_sub(1).min(6); // 2^6 = 64 ≥ CAP
    let base = 1u64 << shift;
    let capped = base.min(CAP_SECS);
    // Cheap entropy for ±50% jitter without pulling in `rand` as a direct dep.
    // Nanoseconds-since-epoch provide enough spread for thundering-herd avoidance.
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.subsec_nanos())
        .unwrap_or(0);
    let jitter_bp = (nanos % 1000) as u64; // 0..=999 basis points
    let factor_bp = 500 + jitter_bp; // 500..=1499 → 0.5x..~1.5x
    let jittered_ms = capped * factor_bp; // capped(sec) * factor_bp == capped*1000*factor_bp/1000 (ms)
    Duration::from_millis(jittered_ms.max(MIN_RETRY_DELAY_MS))
}

/// Longest stretch of a provider error quoted in [`provider_retry_notice`].
const RETRY_NOTICE_ERROR_MAX_CHARS: usize = 80;

/// The one stderr line text mode prints when yoagent retries a provider call
/// itself (`AgentEvent::ProviderRetry`, #1365), so the wait before the next
/// attempt does not look like a hang. Names the HTTP status when the error
/// carries one (`Network error: HTTP 502 …`), else the error's first line cut
/// at a char boundary. stream-json does not use this: it has its own event.
/// `plain` (`--plain`, screen readers) drops the leading glyph.
pub fn provider_retry_notice(
    error: &str,
    attempt: usize,
    max_attempts: usize,
    delay_ms: u64,
    plain: bool,
) -> String {
    let status = error.split("HTTP ").skip(1).find_map(|rest| {
        let code: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
        (code.len() == 3).then_some(code)
    });
    let what = match status {
        Some(code) => format!("HTTP {code}"),
        None => {
            let first = error.lines().next().unwrap_or("").trim();
            match first.char_indices().nth(RETRY_NOTICE_ERROR_MAX_CHARS) {
                Some((cut, _)) => format!("{}…", &first[..cut]),
                None => first.to_string(),
            }
        }
    };
    format!(
        "{}provider error ({what}), retrying in {:.1}s (attempt {attempt} of {max_attempts})",
        if plain { "" } else { "⟳ " },
        delay_ms as f64 / 1000.0
    )
}

/// Floor for any retry sleep, in milliseconds. Shared by `retry_delay`'s
/// jitter and by `prompt_retry_limits::retry_wait_decision`, so a provider that answers
/// `retry after 1ms` cannot turn the retry loop into a hot loop.
pub(crate) const MIN_RETRY_DELAY_MS: u64 = 500;

/// HTTP status codes that mean "this will not get better by retrying".
///
/// Split out of the phrase list (#852) so every code is matched by
/// [`contains_status_code`] — a digit boundary on both sides — rather than as a
/// bare substring. Membership is unchanged; only *how a code is recognised*
/// moved.
const NON_RETRIABLE_STATUS_CODES: [&str; 5] = ["400", "401", "402", "403", "404"];

/// HTTP status codes that mean "transient, worth retrying". Same digit-boundary
/// rule and the same reason as [`NON_RETRIABLE_STATUS_CODES`]: a code buried in
/// a longer digit run is a false match in this direction too.
const RETRIABLE_STATUS_CODES: [&str; 5] = ["429", "500", "502", "503", "504"];

/// Non-numeric wording that means "transient, worth retrying".
///
/// Lifted out of the `let` inside [`is_retriable_error`] on Day 189 (#855) so
/// the list has **one** statement and a test can ask *which* entry matched a
/// given message — the question the word-by-word measurement needed and could
/// not answer while the array was a local. Membership and order are
/// byte-identical to the inline array it replaces; nothing about matching
/// moved.
///
/// Note the deliberate overlaps: `"gateway timeout"` and `"timeout"` both
/// match `gateway timeout`, and `"reset by peer"` and `"connection"` both match
/// `connection reset by peer`. That redundancy is what the #855 measurement is
/// about — a word is only load-bearing where it is the *sole* matching entry.
pub(crate) const TRANSIENT_ERROR_SHAPES: [&str; 20] = [
    "rate limit",
    "rate_limit",
    "too many requests",
    "internal server error",
    "bad gateway",
    "service unavailable",
    "gateway timeout",
    "overloaded",
    // DNS errors retry (outages pass); RFC 6761 names fail fast: prompt/reserved_dns.rs
    "connection",
    "timeout",
    "timed out",
    "network",
    "temporarily",
    "capacity",
    "server error",
    "stream closed",
    "unexpected eof",
    "broken pipe",
    "reset by peer",
    "incomplete",
];

/// Classify whether an API error message looks transient (worth retrying).
/// Retries: rate limits (429), server errors (5xx), network/connection issues, overloaded.
/// Does NOT retry: auth errors (401/403), invalid requests (400), permission denied,
/// billing/quota exhaustion.
///
/// Status codes are matched with [`contains_status_code`], never `contains`
/// (#852). The precedence is unchanged and load-bearing: the terminal family is
/// scanned in full first, so a message carrying both wins as terminal.
pub fn is_retriable_error(error_msg: &str) -> bool {
    let lower = error_msg.to_lowercase();

    // #852: a status code is only a status code when it is not part of a larger
    // number. `error: Rate limited, retry after Some(14454000)ms` contains the
    // digits `400`, and a bare `contains` read that real rate limit as a
    // terminal 400 — which killed `--wait-for-reset` for the one error shape it
    // was built for, since `retry_wait_decision` is only ever reached through a
    // retriable classification. Requiring a digit boundary can only make
    // matching *stricter*, so the sole classifications that move are ones where
    // a code matched inside a longer number. Do not "simplify" this back to
    // `contains`.
    if NON_RETRIABLE_STATUS_CODES
        .iter()
        .any(|code| contains_status_code(&lower, code))
    {
        return false;
    }

    // Don't retry auth, client, or billing/quota errors
    let non_retriable = [
        "authentication",
        "unauthorized",
        "forbidden",
        "invalid api key",
        "invalid request",
        "permission denied",
        "invalid_api_key",
        "not_found",
        // Billing / quota exhaustion — retrying won't help
        "insufficient_quota",
        "insufficient quota",
        "billing_hard_limit_reached",
        "billing hard limit",
        "credit balance",
        "out of credits",
        "plan limit",
        "spending limit",
        "budget exceeded",
        "quota exceeded",
        "payment required",
        // The idle cut's own "do not re-send" (its text names a *_TIMEOUT_* var)
        crate::agent_builder::transient_5xx::NOT_RESENT,
    ];
    for keyword in &non_retriable {
        if lower.contains(keyword) {
            return false;
        }
    }

    if RETRIABLE_STATUS_CODES
        .iter()
        .any(|code| contains_status_code(&lower, code))
    {
        return true;
    }

    // Retry on transient errors
    for keyword in &TRANSIENT_ERROR_SHAPES {
        if lower.contains(keyword) {
            return true;
        }
    }

    // #855: this stood in the list above as the bare word `"retry"`, matched
    // with a plain `contains`, so prose asserting the *opposite* —
    // `"This is not a transient error, retrying won't help"` — classified as
    // retriable (measured at this emission point, Day 189). A directive is now
    // required. Only this one entry was narrowed: `"connection"`, `"timeout"`
    // and `"capacity"` above are still broad words, and Day 189 (19:08)
    // searched the real corpus for them rather than narrowing from
    // imagination: 5315 `audit-log` transcripts yielded **zero** real provider
    // errors carrying those words — every error-shaped hit is self-authored
    // prose about this detector. They stay because the corpus is absent, not
    // because they were shown load-bearing; see `broad_word_tests`.
    mentions_retry_directive(&lower)
}

/// True when a tool error is a *deterministic refusal* — a guard that will
/// refuse identically on every retry: the read/plan-mode guard
/// (`ReadModeGuardTool`), the session call cap (`SessionCapTool`), or a
/// directory-restriction denial (`ConfirmTool`). These are working as
/// designed, so re-running the whole prompt burns `MAX_AUTO_RETRIES` × the
/// full prompt cost for the same answer (#662).
///
/// Matches on the shared stems in `tool_wrappers` — the same `pub const`
/// strings the refusal messages are built FROM, so a reword cannot desync
/// the message and this predicate. Pure; case-sensitive on purpose (the
/// stems are ours, not a provider's).
pub fn is_deterministic_tool_error(err: &str) -> bool {
    use crate::tool_wrappers::{
        REFUSAL_STEM_MODE_ACTIVE, REFUSAL_STEM_PATH_DENIED, REFUSAL_STEM_SESSION_CAP,
    };
    err.contains(REFUSAL_STEM_MODE_ACTIVE)
        || err.contains(REFUSAL_STEM_SESSION_CAP)
        || err.contains(REFUSAL_STEM_PATH_DENIED)
        || err.contains(crate::partial_read_guard::REFUSAL_STEM_PARTIAL_READ)
        || err.contains(crate::tools::READ_LOG_REFUSAL_STEM)
        || crate::tool_wrappers::BASH_REFUSAL_STEMS
            .iter()
            .any(|s| err.contains(s))
}

/// The substring that identifies the known-benign "stream ended" outcome
/// (Issue #222/#612): some providers (e.g. MiniMax) close the SSE stream
/// without the expected termination signal even though the response was
/// delivered in full. Single source of truth — the retry classification,
/// the diagnostic, and the display framing all derive from this.
const BENIGN_STREAM_END_SUBSTR: &str = "stream ended";

/// True when the error is the known-benign "stream ended" outcome — the
/// response was (very likely) delivered in full and yoyo deliberately does
/// not retry (#222). The display layer uses this to print a calm dim notice
/// instead of a red `error:` line (#612). Pure; case-insensitive.
///
/// Note (#622): the MiniMax root cause was fixed upstream in yoagent 0.13.1
/// (#612 / yoagent#76) — a DONE-less SSE close after finish_reason is now a
/// clean EOF — so this softening is inert for MiniMax, but KEPT as
/// defense-in-depth for other OpenAI-compat providers that may close DONE-less.
pub fn is_benign_stream_end(error: &str) -> bool {
    error.to_lowercase().contains(BENIGN_STREAM_END_SUBSTR)
}

/// Where this session's API key came from, recorded by `cli::parse_model_config`
/// as it resolves the key (#1062). Before this the 401 hint guessed from
/// `std::env::var(<provider var>)`, which cannot see `--api-key`, a config-file
/// key or an alias name, and told a user who had passed `--api-key` that
/// `OPENAI_API_KEY is not set`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeySource {
    Argv,
    ConfigFile,
    /// The environment variable actually read (a provider alias such as
    /// `GEMINI_API_KEY`, or the generic `API_KEY` fallback; #1170).
    Env(String),
    Missing,
}

static KEY_SOURCE: std::sync::OnceLock<KeySource> = std::sync::OnceLock::new();

/// Record the key's source. First write wins, like `cli::set_configured_provider`.
pub fn set_key_source(source: KeySource) {
    let _ = KEY_SOURCE.set(source);
}

/// The auth-failure hint for `provider`, given where its key came from. Pure:
/// the source is a parameter so tests never touch `KEY_SOURCE`. `Missing` and
/// `Env(env_var)` are byte-identical to the hint before #1062.
pub fn auth_failure_message(provider: &str, env_var: &str, source: &KeySource) -> String {
    let head = format!("Authentication failed for provider '{provider}'.");
    let config_hint = "Or add api_key to .yoyo.toml, or use --api-key <key>.";
    match source {
        KeySource::Argv => format!(
            "{head}\n  The key passed with --api-key was rejected by the API — check the key value.\n\
             --api-key takes precedence over {env_var} and api_key in a config file, so the value you pass is the one to fix."
        ),
        KeySource::ConfigFile => format!(
            "{head}\n  The api_key from your yoyo config file was rejected by the API — check the key value.\n\
             It was used because neither --api-key nor {env_var} is set; either one would take precedence."
        ),
        KeySource::Env(var) if var != env_var => {
            let own = crate::providers::provider_api_key_vars(provider);
            if !own.is_empty() && !own.contains(&var.as_str()) {
                // The provider's own variables were all unset, so the generic
                // fallback sent another key (CLAUDE.md's wrong-token 401). Name
                // every own variable: google reads GEMINI_API_KEY first (#1163).
                let unset = match own {
                    [one] => format!("{one} is not set"),
                    [init @ .., last] => format!("Neither {} nor {last} is set", init.join(", ")),
                    [] => format!("{env_var} is not set"),
                };
                format!(
                    "{head}\n  {unset}, so the key from {var} was sent instead, and the API rejected it.\n\
                     Set the right one with: export {env_var}=<your-key>\n{config_hint}"
                )
            } else {
                format!(
                    "{head}\n  {var} is set but the API rejected it — check the key value.\n\
                     {var} is where this session's key came from; fix its value there, or pass --api-key <key>."
                )
            }
        }
        KeySource::Env(_) | KeySource::Missing => {
            let status = if matches!(source, KeySource::Env(_)) {
                format!("  {env_var} is set but the API rejected it — check the key value.")
            } else {
                format!("  {env_var} is not set.")
            };
            format!("{head}\n{status}\nSet it with: export {env_var}=<your-key>\n{config_hint}")
        }
    }
}

#[cfg(test)]
#[path = "prompt_retry_auth_tests.rs"]
pub(crate) mod prompt_retry_auth_tests;
#[cfg(test)]
#[path = "prompt_retry_dns_tests.rs"]
mod prompt_retry_dns_tests;
#[cfg(test)]
#[path = "prompt_retry_overflow_tests.rs"]
mod prompt_retry_overflow_tests;

/// Diagnose a non-retriable API error and return a user-friendly message
/// with actionable suggestions. Returns `None` for errors that don't match
/// known patterns. `oneshot` (`-p`, piped): flags, never slash commands (#1128).
///
/// Recognises five broad classes:
/// 1. **Auth failures** (401/403/unauthorized) — checks the relevant env var
/// 2. **Billing/quota exhaustion** (402/insufficient_quota/credit balance) — actionable billing advice
/// 3. **Rate limits** (429/too many requests) — explains auto-retry behaviour
/// 4. **Network errors** (connection refused/reset/timeout) — provider-specific hints
/// 5. **Model not found** (404/invalid model) — suggests known models for the provider
pub(crate) fn diagnose_api_error_for(error: &str, model: &str, oneshot: bool) -> Option<String> {
    let lower = error.to_lowercase();
    // Prefer the provider the user *configured* this session (recorded by main.rs
    // after setup/flags resolve) over one guessed from the model name. Without this,
    // an OpenRouter user on `claude-sonnet-4-6` was wrongly told to set
    // `ANTHROPIC_API_KEY` instead of `OPENROUTER_API_KEY` (#590).
    let provider = resolve_diagnostic_provider(crate::cli::configured_provider().as_deref(), model);

    if contains_status_code(&lower, "401")
        || lower.contains("unauthorized")
        || lower.contains("invalid api key")
        || lower.contains("invalid_api_key")
        || lower.contains("authentication")
        // Google (#1163) and xAI (#1165) bad-key 400s; shared with /doctor (#1243).
        || crate::doctor_api::body_says_key_rejected(&lower)
    {
        let env_var = crate::cli::provider_api_key_env(&provider).unwrap_or("API_KEY");
        // The source cli.rs recorded when it resolved the key (#1062); with none
        // recorded, the old env-presence reading, so that path is unchanged.
        let source = KEY_SOURCE.get().cloned().unwrap_or_else(|| {
            if std::env::var(env_var).is_ok() {
                KeySource::Env(env_var.to_string())
            } else {
                KeySource::Missing
            }
        });
        return Some(auth_failure_message(&provider, env_var, &source));
    }

    // Billing / quota exhaustion — not retriable, needs user action
    if lower.contains("insufficient_quota")
        || lower.contains("insufficient quota")
        || lower.contains("billing_hard_limit_reached")
        || lower.contains("billing hard limit")
        || lower.contains("credit balance")
        || lower.contains("out of credits")
        || lower.contains("plan limit")
        || lower.contains("spending limit")
        || lower.contains("budget exceeded")
        || lower.contains("quota exceeded")
        || lower.contains("payment required")
        || contains_status_code(&lower, "402")
    {
        let dashboard = match provider.as_str() {
            "anthropic" => "https://console.anthropic.com/settings/billing",
            "openai" => "https://platform.openai.com/account/billing",
            "google" => "https://console.cloud.google.com/billing",
            "deepseek" => "https://platform.deepseek.com/top_up",
            _ => "",
        };
        let mut msg = format!(
            "Billing/quota limit reached for provider '{provider}'.\n\
             Your API key has exhausted its available credits or hit a spending cap.\n\
             This is not a transient error — retrying won't help."
        );
        if !dashboard.is_empty() {
            msg.push_str(&format!("\n  Check your balance: {dashboard}"));
        }
        msg.push_str(&surface::billing_options(&provider, oneshot));
        return Some(msg);
    }

    // Rate limits — retriable (handled by auto-retry) but give the user context
    if contains_status_code(&lower, "429")
        || lower.contains("rate limit")
        || lower.contains("rate_limit")
        || lower.contains("too many requests")
    {
        return Some(format!(
            "Rate limited by provider '{provider}'.\n\
             yoyo will auto-retry with exponential backoff (up to {MAX_RETRIES} attempts).\n\
             If this persists, you may be on a low-tier plan with strict rate limits.\n\
             Consider upgrading your API plan or switching to a different model."
        ));
    }

    if lower.contains("not_found")
        || lower.contains("model not found")
        || lower.contains("does not exist")
        || lower.contains("model_not_found")
        || lower.contains("invalid model")
        || lower.contains("no such model")
    {
        let known = crate::cli::known_models_for_provider(&provider);
        let mut msg = format!("Model '{model}' was not found by provider '{provider}'.");
        if !known.is_empty() {
            msg.push_str("\nAvailable models for this provider:");
            for m in known {
                msg.push_str(&format!("\n  • {m}"));
            }
            msg.push_str(&surface::switch_model_line(known[0], oneshot));
        }
        return Some(msg);
    }

    if lower.contains("connection refused")
        || lower.contains("connection reset")
        || lower.contains("connection closed")
        || lower.contains("dns resolution failed")
        // reqwest's real text (#1126): "dns error" / getaddrinfo's own wording.
        || lower.contains("dns error")
        || lower.contains("failed to lookup address information")
        || lower.contains("name resolution")
        || lower.contains("no route to host")
    {
        let mut msg = String::from("Network error — could not reach the API.\n");
        if provider == "ollama" {
            msg.push_str("  Is Ollama running? Try: ollama serve\n");
        } else if provider == "custom" {
            msg.push_str("  Check your --base-url value.\n");
        } else {
            msg.push_str(&format!(
                "  Check your internet connection and that {provider}'s API is reachable.\n"
            ));
        }
        msg.push_str(surface::REPL_RETRY_LINE);
        return Some(msg);
    }

    if contains_status_code(&lower, "403")
        || lower.contains("forbidden")
        || lower.contains("permission denied")
    {
        return Some(format!(
            "Access forbidden (403) from provider '{provider}'.\n\
             This usually means your API key doesn't have access to model '{model}'.\n\
             Check your plan/tier with {provider}, or try a different model."
        ));
    }

    if is_benign_stream_end(error) {
        return Some(
            "The API stream ended without the expected termination signal.\n\
             This is common with some providers (e.g. MiniMax) whose SSE format \n\
             differs slightly from the OpenAI standard. The response was likely \n\
             delivered in full — check the output above. Not retrying."
                .to_string(),
        );
    }

    if lower.contains("stream closed")
        || lower.contains("unexpected eof")
        || lower.contains("broken pipe")
        || lower.contains("incomplete")
    {
        return Some(
            "The API stream was interrupted before the response completed.\n\
             This is usually a transient network issue — yoyo will auto-retry.\n\
             If it persists, check your internet connection or try a different model."
                .to_string(),
        );
    }

    None
}

/// The REPL wording, as tests' shorthand; every production door picks a surface.
#[cfg(test)]
pub fn diagnose_api_error(error: &str, model: &str) -> Option<String> {
    diagnose_api_error_for(error, model, false)
}

/// Resolve which provider the diagnostic message should name.
///
/// Prefers the *configured* provider (recorded at startup once setup/flags
/// resolve) so an auth-failure message names the env var the user actually
/// needs. Falls back to inferring from the model name only when no configured
/// provider was recorded. Pure — takes the configured provider as an argument
/// so it's testable without touching the process-global `OnceLock` (#590).
fn resolve_diagnostic_provider(configured: Option<&str>, model: &str) -> String {
    match configured {
        Some(p) if !p.is_empty() => p.to_string(),
        _ => infer_provider_from_model(model),
    }
}

/// True when `code` (an HTTP status such as `"401"`) appears in `haystack` as a
/// number in its own right, rather than as a run of digits inside a bigger one.
///
/// `diagnose_api_error` used to ask `lower.contains("401")` — a bare substring
/// match on three digits, which is the most collidable shape there is inside an
/// error string. Provider errors routinely carry *other* numbers: token counts
/// (`"prompt is too long: 402134 tokens"`), request ids, retry-after
/// milliseconds. Any of those flipped the diagnosis to a confident and wrong
/// remediation, which in error-recovery code is worse than no diagnosis at all
/// because the user acts on it — the overflow example above was told its
/// credits were exhausted and that "retrying won't help", when the real fix is
/// `/compact`.
///
/// The rule is a **digit** boundary, not a word boundary: `"401"` still matches
/// in `"HTTP 401"`, `"status=401"`, `"(401)"` and `"401:"`, because only an
/// adjacent ASCII digit means the code is part of a larger number.
pub(crate) fn contains_status_code(haystack: &str, code: &str) -> bool {
    let bytes = haystack.as_bytes();
    let mut from = 0;
    // `code` is ASCII digits, so every match starts on a 1-byte char — `start`
    // and `start + 1` are always char boundaries and the slice below is safe.
    while let Some(rel) = haystack[from..].find(code) {
        let start = from + rel;
        let end = start + code.len();
        let before_ok = start == 0 || !bytes[start - 1].is_ascii_digit();
        let after_ok = end >= bytes.len() || !bytes[end].is_ascii_digit();
        if before_ok && after_ok {
            return true;
        }
        from = start + 1;
    }
    false
}

/// Phrasings in which "retry" is a **directive** — the provider telling the
/// caller to try again — rather than any occurrence of the word.
///
/// #855: `is_retriable_error`'s transient list carried the bare word `"retry"`,
/// matched with a plain `contains`. Measured Day 189 at the emission point, that
/// classified `"This is not a transient error, retrying won't help"` — prose
/// asserting the exact opposite — as **retriable**, and likewise
/// `"the model refused; do not retry this prompt"`. The cost is the expensive
/// direction: a terminal error read as transient spends up to `MAX_RETRIES`
/// attempts, and with `--wait-for-reset` opted in `retry_wait_decision` can
/// sleep up to `MAX_RESET_WAIT` (6h) on a door that never opens.
///
/// Narrowing was cheap here because the same measurement showed the entry was
/// **redundant** for the string it was suspected of carrying:
/// `error: Rate limited, retry after Some(14454000)ms` stays retriable with the
/// word `retry` deleted from it, because `"rate limit"` matches. So `"retry"`
/// was doing no work there — it was luck, not design (#855's own reading).
const RETRY_DIRECTIVES: [&str; 6] = [
    "retry after",
    "retry-after",
    "retry later",
    "retry in ",
    "please retry",
    "retryable",
];

/// The word immediately before byte offset `start`, or `""` when there is none.
///
/// Splits on anything that is not alphanumeric or an apostrophe, so `"non-"`
/// yields `non` and `"isn't "` yields `isn't`. `haystack[..start]` is safe:
/// every caller passes a `start` produced by `str::find`, which is a char
/// boundary by construction.
fn preceding_word(haystack: &str, start: usize) -> &str {
    haystack[..start]
        .rsplit(|c: char| !(c.is_alphanumeric() || c == '\''))
        .find(|w| !w.is_empty())
        .unwrap_or("")
}

/// True when `word` inverts a directive that follows it (`not retryable`,
/// `non-retryable`, `isn't retryable`, `never retry after`).
fn inverts_retry_directive(word: &str) -> bool {
    matches!(word, "not" | "never" | "non" | "no") || word.ends_with("n't")
}

/// True when `lower` (already lowercased) carries a retry **directive** that is
/// not negated.
///
/// Deliberately an allow-list of phrasings plus a negation guard, never a bare
/// substring: `retrying` in `"retrying won't help"` satisfies no directive, and
/// `retryable` preceded by a negator is rejected rather than matched by prefix
/// luck. This narrows one broad word and is **not** a claim that the rest of the
/// phrase list is sound — `"connection"`, `"timeout"` and `"capacity"` are still
/// plain `contains` and still broad (#855 stays open on them).
pub(crate) fn mentions_retry_directive(lower: &str) -> bool {
    for directive in RETRY_DIRECTIVES {
        let mut from = 0;
        while let Some(rel) = lower[from..].find(directive) {
            let start = from + rel;
            if !inverts_retry_directive(preceding_word(lower, start)) {
                return true;
            }
            // Every directive starts with the ASCII byte `r`, so `start + 1` is
            // a char boundary and the next slice is safe.
            from = start + 1;
        }
    }
    false
}

/// Infer the provider name from a model identifier.
/// Used by `diagnose_api_error` so it doesn't need `provider` threaded through every caller.
///
/// #942 widened this from private to `pub(crate)` so `cli.rs` can ask the same
/// table at resolution time rather than restating the family keywords a second
/// time in the parser — a restatement performs no read and would drift silently.
/// The body and its tests are unchanged.
pub(crate) fn infer_provider_from_model(model: &str) -> String {
    let m = model.to_lowercase();
    if m.contains("claude") || m.contains("opus") || m.contains("sonnet") || m.contains("haiku") {
        "anthropic".into()
    } else if m.starts_with("gpt-") || m.starts_with("o3") || m.starts_with("o4") {
        "openai".into()
    } else if m.contains("gemini") {
        "google".into()
    } else if m.contains("grok") {
        "xai".into()
    } else if m.contains("deepseek") {
        "deepseek".into()
    } else if m.contains("mistral") || m.contains("codestral") {
        "mistral".into()
    } else if m.contains("llama") || m.contains("mixtral") || m.contains("gemma") {
        // Could be groq, ollama, or cerebras — default to groq for hosted
        "groq".into()
    } else if m.contains("glm") {
        "zai".into()
    } else {
        "anthropic".into() // safe default
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn provider_retry_notice_names_status_wait_and_attempt() {
        assert_eq!(
            provider_retry_notice("Network error: HTTP 502 Bad Gateway", 1, 4, 1100, false),
            "⟳ provider error (HTTP 502), retrying in 1.1s (attempt 1 of 4)"
        );
        // No status in the text: the error itself, first line only.
        assert_eq!(
            provider_retry_notice("Rate limited\nmore", 2, 4, 2000, false),
            "⟳ provider error (Rate limited), retrying in 2.0s (attempt 2 of 4)"
        );
        // "HTTP" followed by something that is not a 3-digit status.
        assert!(provider_retry_notice("HTTP 50x oops", 1, 2, 0, false).contains("(HTTP 50x oops)"));
        // A long multi-byte error is cut on a char boundary, not a byte.
        let long = "✓".repeat(200);
        let line = provider_retry_notice(&long, 1, 2, 500, false);
        assert!(line.contains(&format!("({}…)", "✓".repeat(80))), "{line}");
        // Plain output: the same sentence without the glyph.
        assert_eq!(
            provider_retry_notice("HTTP 504", 1, 4, 1000, true),
            "provider error (HTTP 504), retrying in 1.0s (attempt 1 of 4)"
        );
    }

    #[test]
    fn test_classify_stop_reason_refusal_is_not_retryable() {
        // #568: a refusal is deterministic — it must route to the notice path,
        // never the error-inspection path that can mark a turn retriable.
        assert_eq!(
            classify_stop_reason(&StopReason::Refusal),
            StopHandling::RefusalNotice
        );
    }

    #[test]
    fn test_classify_stop_reason_error_enters_inspection() {
        // Negative pair (Day-122 lesson): Error IS eligible for retry
        // classification — the minimum change from Refusal that flips the verdict.
        assert_eq!(
            classify_stop_reason(&StopReason::Error),
            StopHandling::InspectError
        );
    }

    #[test]
    fn test_classify_stop_reason_normal_stops_untouched() {
        // Stop/ToolUse/Aborted get no handling at all; Length is OutputLimit.
        assert_eq!(
            classify_stop_reason(&StopReason::Length),
            StopHandling::OutputLimit
        );
        for sr in [StopReason::Stop, StopReason::ToolUse, StopReason::Aborted] {
            assert_eq!(
                classify_stop_reason(&sr),
                StopHandling::Ignore,
                "{sr:?} should be ignored"
            );
        }
    }

    #[test]
    fn test_retry_delay_exponential_backoff_ranges() {
        // Post-Day-47 policy: cap + ±50% jitter. Assertions are ranges, not
        // exact values, so the test doesn't flake on the jitter RNG.
        // Attempt 1 ideal=1s → [0.5s, 1.5s]
        let d1 = retry_delay(1);
        assert!(
            d1 >= Duration::from_millis(500) && d1 <= Duration::from_millis(1500),
            "attempt 1 out of range: {d1:?}"
        );
        // Attempt 2 ideal=2s → [1s, 3s]
        let d2 = retry_delay(2);
        assert!(
            d2 >= Duration::from_secs(1) && d2 <= Duration::from_secs(3),
            "attempt 2 out of range: {d2:?}"
        );
        // Attempt 3 ideal=4s → [2s, 6s]
        let d3 = retry_delay(3);
        assert!(
            d3 >= Duration::from_secs(2) && d3 <= Duration::from_secs(6),
            "attempt 3 out of range: {d3:?}"
        );
    }

    #[test]
    fn test_retry_delay_capped_at_60s() {
        // Very high attempt numbers must be capped (jitter can push up to ~90s,
        // but never the pathological 2^20 seconds the old pure-exponential would).
        let d = retry_delay(20);
        assert!(d <= Duration::from_secs(90), "not capped: {d:?}");
        assert!(d >= Duration::from_secs(30), "cap too aggressive: {d:?}");
    }

    #[test]
    fn test_retry_delay_zero_attempt_floor() {
        // Edge case: attempt 0 with saturating_sub should still yield the floor
        // and land in the attempt-1 jitter window.
        let d = retry_delay(0);
        assert!(d >= Duration::from_millis(500), "below floor: {d:?}");
        assert!(
            d <= Duration::from_millis(1500),
            "above attempt-1 range: {d:?}"
        );
    }

    #[test]
    fn test_is_retriable_rate_limit() {
        assert!(is_retriable_error("429 Too Many Requests"));
        assert!(is_retriable_error("rate limit exceeded"));
        assert!(is_retriable_error("Rate_limit_error: too many requests"));
        assert!(is_retriable_error("too many requests, please slow down"));
    }

    #[test]
    fn test_is_retriable_server_errors() {
        assert!(is_retriable_error("500 Internal Server Error"));
        assert!(is_retriable_error("502 Bad Gateway"));
        assert!(is_retriable_error("503 Service Unavailable"));
        assert!(is_retriable_error("504 Gateway Timeout"));
        assert!(is_retriable_error("the server is overloaded"));
        assert!(is_retriable_error("Server error occurred"));
    }

    #[test]
    fn test_is_retriable_network_errors() {
        assert!(is_retriable_error("connection reset by peer"));
        assert!(is_retriable_error("network error: connection refused"));
        assert!(is_retriable_error("request timed out"));
        assert!(is_retriable_error("timeout waiting for response"));
    }

    #[test]
    fn test_is_not_retriable_auth_errors() {
        assert!(!is_retriable_error("401 Unauthorized"));
        assert!(!is_retriable_error("403 Forbidden"));
        assert!(!is_retriable_error("authentication failed"));
        assert!(!is_retriable_error("invalid api key"));
        assert!(!is_retriable_error("Invalid_api_key: check your key"));
        assert!(!is_retriable_error("permission denied"));
    }

    #[test]
    fn test_is_not_retriable_client_errors() {
        assert!(!is_retriable_error("400 Bad Request"));
        assert!(!is_retriable_error("invalid request body"));
        assert!(!is_retriable_error("404 not_found"));
    }

    #[test]
    fn test_is_not_retriable_billing_quota_errors() {
        // Billing/quota exhaustion — retrying won't help, needs user action
        assert!(!is_retriable_error("insufficient_quota"));
        assert!(!is_retriable_error("Insufficient quota remaining"));
        assert!(!is_retriable_error("billing_hard_limit_reached"));
        assert!(!is_retriable_error("You exceeded your billing hard limit"));
        assert!(!is_retriable_error("Your credit balance is too low"));
        assert!(!is_retriable_error("out of credits"));
        assert!(!is_retriable_error("Plan limit exceeded"));
        assert!(!is_retriable_error("spending limit reached"));
        assert!(!is_retriable_error("Budget exceeded for this month"));
        assert!(!is_retriable_error("quota exceeded"));
        assert!(!is_retriable_error("402 Payment Required"));
        assert!(!is_retriable_error("payment required"));
    }

    #[test]
    fn test_is_not_retriable_unknown_error() {
        // Unknown errors without retriable keywords should NOT be retried
        assert!(!is_retriable_error("something went wrong"));
        assert!(!is_retriable_error("unexpected error"));
    }

    #[test]
    fn test_is_retriable_stream_errors() {
        // "stream ended" is NOT retriable — the response was likely complete
        // (see Issue #222: MiniMax SSE format causes false retries)
        assert!(!is_retriable_error("Stream ended"));

        // Other stream interruptions ARE retriable
        assert!(is_retriable_error("stream closed unexpectedly"));
        assert!(is_retriable_error("unexpected eof while reading"));
        assert!(is_retriable_error("broken pipe"));
        assert!(is_retriable_error("connection reset by peer"));
        assert!(is_retriable_error("incomplete response from server"));
    }

    #[test]
    fn test_stream_ended_not_retriable() {
        // Issue #222: MiniMax's SSE stream doesn't send `data: [DONE]` in the
        // expected format. yoagent reports "stream ended" but the response was
        // already complete. Retrying causes 4x duplicated output.
        assert!(!is_retriable_error("stream ended"));
        assert!(!is_retriable_error("Stream ended"));
        assert!(!is_retriable_error("stream ended unexpectedly"));
        assert!(!is_retriable_error("Stream ended: no more data"));
    }

    /// Day 181: the terminal billing/quota family must never be retriable.
    ///
    /// This is the property `--wait-for-reset` rests on. Opted in,
    /// `retry_wait_decision_with` will sleep up to `MAX_RESET_WAIT` (6h) inside
    /// one retry — and an out-of-credits error **never clears**, so sleeping
    /// against it is a silent hang rather than a delay. There is deliberately
    /// no terminal check at the wait layer (one policy, one statement); the
    /// whole safety of that choice is that this classifier refuses first.
    ///
    /// Asserts the **strings**, not a count: a count passes while the list is
    /// silently rewritten.
    ///
    /// **What this table alone does *not* prove, measured by positive control
    /// rather than assumed:** `is_retriable_error` falls through to `false`, so
    /// deleting a terminal string leaves most of these rows still green — the
    /// message simply stops matching anything and lands on the default. Breaking
    /// `"spending limit"` killed only *one* test, and it was
    /// [`terminal_family_wins_when_a_message_carries_both`], not this one. That
    /// test is the load-bearing half of the pair; this one guards the vocabulary.
    #[test]
    fn terminal_billing_and_quota_errors_are_never_retriable() {
        // Bare keywords, exactly as the non-retriable list spells them.
        for msg in [
            "insufficient_quota",
            "insufficient quota",
            "billing_hard_limit_reached",
            "billing hard limit",
            "credit balance",
            "out of credits",
            "plan limit",
            "spending limit",
            "budget exceeded",
            "quota exceeded",
            "payment required",
            "402",
        ] {
            assert!(
                !is_retriable_error(msg),
                "terminal error must not be retriable: {msg:?}"
            );
        }

        // The shapes providers actually emit — full sentences, mixed case, and
        // wrapped in the surrounding text of a real error body.
        for msg in [
            "Your credit balance is too low to access the Anthropic API.",
            "Organization has reached its monthly spending limit",
            "You exceeded your current quota, please check your plan and billing details",
            "error: insufficient_quota - You exceeded your current quota",
            "HTTP 402: Payment Required",
            "Billing hard limit reached for this organization",
            "You are out of credits. Purchase more to continue.",
            "Your organization's budget exceeded for this billing period",
        ] {
            assert!(
                !is_retriable_error(msg),
                "terminal error must not be retriable: {msg:?}"
            );
        }
    }

    /// The near-miss guard, and the half that matters more than the one above.
    ///
    /// A discriminator tested only on the side that *blocks* is vacuous green:
    /// a classifier that refused everything would pass the terminal test and
    /// silently disable all retry. A genuine rate limit is transient and must
    /// still come back `true`.
    #[test]
    fn genuine_rate_limit_and_transient_errors_are_still_retriable() {
        for msg in [
            "429 Too Many Requests",
            "rate_limit_error",
            "Rate limited, please slow down",
            "Overloaded",
            "503 Service Unavailable",
            "502 Bad Gateway",
            "Internal server error",
            "connection reset by peer",
            "request timed out",
        ] {
            assert!(
                is_retriable_error(msg),
                "transient error must stay retriable: {msg:?}"
            );
        }
    }

    /// **#852 — the fix, and the ratchet that replaced the recorded defect.**
    ///
    /// This test used to assert *wrong* behaviour on purpose (a ratchet, not a
    /// fixture): status codes were matched by bare substring, so `14454000`
    /// contained `400`, `"400"` was scanned first, and the real rate-limit
    /// message below classified as **terminal** — which left
    /// `retry_wait_decision` unreachable and `--wait-for-reset` unable to fire
    /// for the one error shape it was built for. Full history in CLAUDE.md's
    /// `prompt_retry.rs` bullet; the assertion is now inverted and the
    /// `recorded_defect_` prefix is gone.
    ///
    /// The mechanism assertions are kept: they state *why* it classifies
    /// correctly, so a regression cannot be mistaken for something about the
    /// words "rate limited".
    #[test]
    fn status_code_in_a_longer_number_no_longer_hides_a_real_rate_limit() {
        let observed = "error: Rate limited, retry after Some(14454000)ms";

        // The mechanism, asserted directly: the digits are still there, and the
        // digit-boundary matcher is what refuses to read them as a status code.
        assert!(observed.contains("400"), "premise of #852 no longer holds");
        assert!(
            !contains_status_code(observed, "400"),
            "the digit-boundary matcher must still reject a code inside a \
             longer number — this is the whole mechanism of the #852 fix"
        );

        // Emission point: the `bool` a caller actually receives.
        assert!(
            is_retriable_error(observed),
            "#852: a real rate limit must be retriable — otherwise \
             retry_wait_decision is never reached and --wait-for-reset cannot fire"
        );
    }

    /// The near-miss guard for #852, and the half that matters more than the
    /// fix itself: the change is a *narrowing*, so every genuine standalone
    /// status code must classify exactly as it did before. A discriminator
    /// tested only on the side that fires is vacuous green — and this one moves
    /// a retry default for every user, in both directions.
    #[test]
    fn genuine_standalone_terminal_status_codes_are_still_not_retriable() {
        for msg in [
            "HTTP 400 Bad Request",
            "401 Unauthorized",
            "402 Payment Required: your credit balance is too low",
            "status=403 forbidden",
            "(404) model not found",
            "error 400: malformed body",
            "402:",
        ] {
            assert!(
                !is_retriable_error(msg),
                "genuine terminal status code must stay non-retriable: {msg:?}"
            );
        }
    }

    /// The retriable side of the same narrowing, in both directions: a real
    /// transient code still fires, and a code buried in a longer digit run no
    /// longer fires spuriously. The last row used to classify as retriable
    /// purely because `14290173` contains the digits `429`.
    #[test]
    fn retriable_status_codes_need_a_digit_boundary_too() {
        assert!(
            is_retriable_error("HTTP 429 Too Many Requests"),
            "a genuine 429 must stay retriable"
        );
        assert!(
            is_retriable_error("504"),
            "a bare transient code must stay retriable"
        );
        assert!(
            !is_retriable_error("request id 14290173"),
            "#852 mirror: a transient code inside a longer number must not \
             make an unrelated message retriable"
        );
    }

    /// Precedence, pinned because it is load-bearing rather than incidental: a
    /// real spend-limit error routinely arrives carrying an HTTP status, and
    /// `429` is in the *retriable* list. The non-retriable list is scanned
    /// first and returns early, so terminal wins — which is the safe direction,
    /// and the direction the wait layer depends on.
    #[test]
    fn terminal_family_wins_when_a_message_carries_both() {
        assert!(!is_retriable_error(
            "429 Too Many Requests: your organization has reached its spending limit"
        ));
        assert!(!is_retriable_error(
            "rate_limit_error: credit balance is too low"
        ));
        assert!(!is_retriable_error(
            "Service temporarily unavailable — insufficient_quota"
        ));
    }

    #[test]
    fn test_is_benign_stream_end() {
        // Issue #612: "stream ended" is a known-benign, deliberately-not-retried
        // outcome (the response was delivered in full) — the display layer uses
        // this to avoid framing it as a red error.
        assert!(is_benign_stream_end("Stream ended"));
        assert!(is_benign_stream_end("error: Stream ended"));
        assert!(is_benign_stream_end("stream ended: no more data"));

        // Genuinely interrupted streams and other errors are NOT benign
        assert!(!is_benign_stream_end("stream closed unexpectedly"));
        assert!(!is_benign_stream_end("broken pipe"));
        assert!(!is_benign_stream_end("rate limit"));
    }

    #[test]
    fn test_diagnose_stream_ended() {
        // "stream ended" now gets a distinct message (not retriable, Issue #222)
        let diag = diagnose_api_error("error: Stream ended", "claude-sonnet-4-20250514");
        assert!(diag.is_some());
        let msg = diag.unwrap();
        assert!(msg.contains("stream ended"));
        assert!(msg.contains("delivered in full"));
        assert!(msg.contains("Not retrying"));
    }

    #[test]
    fn test_diagnose_stream_closed() {
        let diag = diagnose_api_error("stream closed unexpectedly", "gpt-4o");
        assert!(diag.is_some());
        assert!(diag.unwrap().contains("interrupted"));
    }

    #[test]
    fn test_diagnose_unexpected_eof() {
        let diag = diagnose_api_error("unexpected eof", "claude-sonnet-4-20250514");
        assert!(diag.is_some());
        assert!(diag.unwrap().contains("interrupted"));
    }

    #[test]
    fn test_diagnose_broken_pipe() {
        let diag = diagnose_api_error("broken pipe while writing", "claude-sonnet-4-20250514");
        assert!(diag.is_some());
        assert!(diag.unwrap().contains("interrupted"));
    }

    #[test]
    fn test_diagnose_incomplete() {
        let diag = diagnose_api_error("incomplete response", "claude-sonnet-4-20250514");
        assert!(diag.is_some());
        assert!(diag.unwrap().contains("interrupted"));
    }

    #[test]
    fn test_max_auto_retries_constant() {
        assert_eq!(MAX_AUTO_RETRIES, 2);
    }

    #[test]
    fn test_is_overflow_error_anthropic() {
        assert!(is_overflow_error(
            "prompt is too long: 213462 tokens > 200000 maximum"
        ));
    }

    #[test]
    fn test_is_overflow_error_openai() {
        assert!(is_overflow_error(
            "Your input exceeds the context window of this model"
        ));
    }

    #[test]
    fn test_is_overflow_error_google() {
        assert!(is_overflow_error(
            "The input token count (1196265) exceeds the maximum number of tokens allowed"
        ));
    }

    #[test]
    fn test_is_overflow_error_generic_too_many_tokens() {
        assert!(is_overflow_error("too many tokens in request"));
    }

    #[test]
    fn test_is_overflow_error_context_length_exceeded() {
        assert!(is_overflow_error("context length exceeded"));
        assert!(is_overflow_error("context_length_exceeded"));
    }

    #[test]
    fn test_is_overflow_error_max_token_exceeded() {
        assert!(is_overflow_error(
            "exceeded model token limit for this request"
        ));
        assert!(is_overflow_error("token limit exceeded"));
    }

    #[test]
    fn test_is_overflow_error_case_insensitive() {
        assert!(is_overflow_error("PROMPT IS TOO LONG"));
        assert!(is_overflow_error("Too Many Tokens"));
        assert!(is_overflow_error("CONTEXT LENGTH EXCEEDED"));
    }

    #[test]
    fn test_is_overflow_error_bedrock() {
        assert!(is_overflow_error("input is too long for requested model"));
    }

    #[test]
    fn test_is_overflow_error_groq() {
        assert!(is_overflow_error(
            "Please reduce the length of the messages or completion"
        ));
    }

    #[test]
    fn test_is_overflow_error_xai() {
        assert!(is_overflow_error(
            "This model's maximum prompt length is 131072 but request contains 537812 tokens"
        ));
    }

    #[test]
    fn test_is_not_overflow_error() {
        assert!(!is_overflow_error("invalid api key"));
        assert!(!is_overflow_error("rate limit exceeded"));
        assert!(!is_overflow_error("500 Internal Server Error"));
        assert!(!is_overflow_error("connection reset"));
        assert!(!is_overflow_error("bad request"));
        assert!(!is_overflow_error(""));
    }

    #[test]
    fn test_build_overflow_retry_prompt() {
        let prompt = build_overflow_retry_prompt("explain the code");
        assert!(prompt.contains("explain the code"));
        assert!(prompt.contains("auto-compacted"));
    }

    #[test]
    fn test_tool_recovery_hint_bash_attempt1() {
        let hint = tool_recovery_hint("bash", 1);
        assert!(
            hint.contains("command") || hint.contains("shell"),
            "bash hint should mention command or shell: {hint}"
        );
        assert!(
            hint.contains("failed") || hint.contains("check") || hint.contains("different"),
            "bash hint should suggest diagnosis or alternative: {hint}"
        );
    }

    #[test]
    fn test_tool_recovery_hint_bash_attempt2() {
        let hint = tool_recovery_hint("bash", 2);
        assert!(
            hint.contains("simpler") || hint.contains("break") || hint.contains("alternative"),
            "bash escalated hint should suggest simplification or alternative: {hint}"
        );
        assert!(
            hint.contains("which") || hint.contains("exists") || hint.contains("check"),
            "bash escalated hint should suggest verifying the command: {hint}"
        );
    }

    #[test]
    fn test_tool_recovery_hint_edit_file_attempt1() {
        let hint = tool_recovery_hint("edit_file", 1);
        assert!(
            hint.contains("edit") || hint.contains("mismatch") || hint.contains("old_text"),
            "edit_file hint should mention the edit failure mode: {hint}"
        );
        assert!(
            hint.contains("read_file") || hint.contains("current contents"),
            "edit_file hint should suggest reading current contents: {hint}"
        );
    }

    #[test]
    fn test_tool_recovery_hint_edit_file_attempt2() {
        let hint = tool_recovery_hint("edit_file", 2);
        assert!(
            hint.contains("write_file") || hint.contains("replace"),
            "edit_file escalated hint should suggest write_file or full replacement: {hint}"
        );
        assert!(
            hint.contains("read_file")
                || hint.contains("current contents")
                || hint.contains("full"),
            "edit_file escalated hint should mention getting file contents: {hint}"
        );
    }

    #[test]
    fn test_tool_recovery_hint_read_file_attempt2() {
        let hint = tool_recovery_hint("read_file", 2);
        assert!(
            hint.contains("bash") || hint.contains("cat") || hint.contains("head"),
            "read_file escalated hint should suggest a shell alternative: {hint}"
        );
    }

    #[test]
    fn test_tool_recovery_hint_search_attempt2() {
        let hint = tool_recovery_hint("search", 2);
        assert!(
            hint.contains("bash") || hint.contains("grep") || hint.contains("find"),
            "search escalated hint should suggest a shell search alternative: {hint}"
        );
    }

    #[test]
    fn test_tool_recovery_hint_write_file_attempt2() {
        let hint = tool_recovery_hint("write_file", 2);
        assert!(
            hint.contains("bash")
                || hint.contains("cat")
                || hint.contains("heredoc")
                || hint.contains("HEREDOC"),
            "write_file escalated hint should suggest a shell write alternative: {hint}"
        );
    }

    #[test]
    fn test_tool_recovery_hint_rename_symbol_attempt2() {
        let hint = tool_recovery_hint("rename_symbol", 2);
        assert!(
            hint.contains("search") || hint.contains("find") || hint.contains("occurrences"),
            "rename_symbol escalated hint should suggest finding occurrences: {hint}"
        );
        assert!(
            hint.contains("edit_file") || hint.contains("replace"),
            "rename_symbol escalated hint should suggest manual replacement: {hint}"
        );
    }

    #[test]
    fn test_tool_recovery_hint_unknown() {
        let hint = tool_recovery_hint("some_unknown_tool", 1);
        assert!(
            hint.contains("different") || hint.contains("approach") || hint.contains("try"),
            "unknown tool hint should suggest a different approach: {hint}"
        );
    }

    #[test]
    fn test_tool_recovery_hint_unknown_attempt2() {
        let hint = tool_recovery_hint("some_unknown_tool", 2);
        assert!(
            hint.contains("different") || hint.contains("alternative") || hint.contains("approach"),
            "unknown tool escalated hint should suggest trying something different: {hint}"
        );
    }

    #[test]
    fn test_tool_recovery_hint_known_tools_both_attempts() {
        // All known tools should return specific (non-default) hints at both attempt levels
        for tool in &[
            "bash",
            "edit_file",
            "write_file",
            "read_file",
            "search",
            "rename_symbol",
        ] {
            let hint1 = tool_recovery_hint(tool, 1);
            assert!(
                !hint1.contains("The tool call failed"),
                "{tool} attempt 1 should have a specific hint, got default: {hint1}"
            );
            let hint2 = tool_recovery_hint(tool, 2);
            assert!(
                !hint2.contains("The tool call failed"),
                "{tool} attempt 2 should have a specific hint, got default: {hint2}"
            );
            // Escalated hint should differ from diagnostic hint
            assert_ne!(
                hint1, hint2,
                "{tool} should have different hints for attempt 1 vs 2"
            );
        }
    }

    #[test]
    fn test_all_recovery_hints_are_actionable() {
        let tools = [
            "bash",
            "edit_file",
            "write_file",
            "read_file",
            "search",
            "rename_symbol",
            "unknown_tool",
        ];
        let action_words = [
            "try",
            "use",
            "check",
            "verify",
            "retry",
            "break",
            "approach",
            "alternative",
            "different",
        ];
        for tool in &tools {
            for attempt in [1, 2] {
                let hint = tool_recovery_hint(tool, attempt);
                assert!(
                    !hint.is_empty(),
                    "{tool} attempt {attempt} should have a hint"
                );
                let has_action = action_words.iter().any(|w| hint.to_lowercase().contains(w));
                assert!(
                    has_action,
                    "{tool} attempt {attempt} hint should contain an actionable word: {hint}"
                );
            }
        }
    }

    #[test]
    fn test_build_auto_retry_prompt_with_tool_name() {
        let prompt = build_auto_retry_prompt("fix the bug", "file not found", Some("read_file"), 1);
        assert!(
            prompt.contains("read_file"),
            "retry prompt should include tool name: {prompt}"
        );
        assert!(
            prompt.contains("fix the bug"),
            "retry prompt should include original input: {prompt}"
        );
        assert!(
            prompt.contains("file not found"),
            "retry prompt should include error summary: {prompt}"
        );
        // Attempt 1: should contain the diagnostic hint for read_file
        assert!(
            prompt.contains("list_files"),
            "retry prompt should include read_file diagnostic hint: {prompt}"
        );
    }

    #[test]
    fn test_build_auto_retry_prompt_escalates_on_attempt2() {
        let prompt = build_auto_retry_prompt("fix the bug", "file not found", Some("read_file"), 2);
        assert!(
            prompt.contains("read_file"),
            "retry prompt should include tool name: {prompt}"
        );
        // Attempt 2: should contain the escalated alternative tool hint
        assert!(
            prompt.contains("bash"),
            "retry prompt attempt 2 should suggest bash alternative: {prompt}"
        );
        assert!(
            prompt.contains("cat"),
            "retry prompt attempt 2 should suggest cat command: {prompt}"
        );
    }

    #[test]
    fn test_build_auto_retry_prompt_edit_escalation() {
        let prompt =
            build_auto_retry_prompt("refactor code", "old_text not found", Some("edit_file"), 2);
        assert!(
            prompt.contains("write_file"),
            "edit_file attempt 2 should suggest write_file: {prompt}"
        );
    }

    #[test]
    fn test_build_auto_retry_prompt_without_tool_name() {
        let prompt = build_auto_retry_prompt("fix the bug", "something broke", None, 1);
        assert!(
            prompt.contains("a tool failed"),
            "retry prompt without tool name should say 'a tool failed': {prompt}"
        );
        assert!(
            prompt.contains("fix the bug"),
            "retry prompt should include original input: {prompt}"
        );
        assert!(
            prompt.contains("something broke"),
            "retry prompt should include error summary: {prompt}"
        );
    }

    // ---------------------------------------------------------------
    // build_retry_prompt tests
    // ---------------------------------------------------------------

    #[test]
    fn test_build_retry_prompt_no_error() {
        let result = build_retry_prompt("hello world", &None, None);
        assert_eq!(result, "hello world");
    }

    #[test]
    fn test_build_retry_prompt_short_error() {
        let err = Some("file not found".to_string());
        let result = build_retry_prompt("fix the bug", &err, None);
        assert!(
            result.contains("[Previous attempt failed: file not found. Try a different approach.]"),
            "should wrap error: {result}"
        );
        assert!(
            result.contains("fix the bug"),
            "should include original input: {result}"
        );
    }

    #[test]
    fn test_build_retry_prompt_long_error_truncated() {
        // Create an error longer than 200 chars
        let long_err = "a".repeat(300);
        let err = Some(long_err.clone());
        let result = build_retry_prompt("try again", &err, None);
        // Should contain the truncation marker
        assert!(
            result.contains('…'),
            "long error should be truncated with ellipsis: {result}"
        );
        // Should NOT contain the full 300-char error
        assert!(
            !result.contains(&long_err),
            "should not contain full long error"
        );
        // Should contain the original input
        assert!(result.contains("try again"));
        // Should contain the prefix
        assert!(result.contains("[Previous attempt failed:"));
    }

    #[test]
    fn test_build_retry_prompt_exactly_200_chars_not_truncated() {
        let err_200 = "b".repeat(200);
        let err = Some(err_200.clone());
        let result = build_retry_prompt("input", &err, None);
        // 200 chars is not > 200, so no truncation
        assert!(
            result.contains(&err_200),
            "200-char error should appear in full: {result}"
        );
        assert!(
            !result.contains('…'),
            "200-char error should not have ellipsis"
        );
    }

    #[test]
    fn test_build_retry_prompt_201_chars_truncated() {
        let err_201 = "c".repeat(201);
        let err = Some(err_201);
        let result = build_retry_prompt("input", &err, None);
        assert!(
            result.contains('…'),
            "201-char error should be truncated: {result}"
        );
    }

    #[test]
    fn test_build_retry_prompt_with_tool_name() {
        let err = Some("old_text not found in file".to_string());
        let result = build_retry_prompt("fix it", &err, Some("edit_file"));
        assert!(
            result.contains("edit_file error:"),
            "should mention tool: {result}"
        );
        assert!(
            result.contains("old_text not found"),
            "should include error: {result}"
        );
        // Should include some recovery guidance (semantic check, not exact wording)
        let has_recovery_hint = result.contains("read_file")
            || result.contains("current contents")
            || result.contains("verify")
            || result.contains("mismatch")
            || result.contains("retry");
        assert!(
            has_recovery_hint,
            "should include recovery guidance for edit_file: {result}"
        );
        assert!(
            result.contains("fix it"),
            "should include original input: {result}"
        );
    }

    #[test]
    fn test_build_retry_prompt_with_bash_tool() {
        let err = Some("command not found".to_string());
        let result = build_retry_prompt("run tests", &err, Some("bash"));
        assert!(
            result.contains("bash error:"),
            "should mention bash: {result}"
        );
        // bash hint should include some recovery guidance (resilient to hint text changes)
        let has_recovery_hint = result.contains("command")
            || result.contains("approach")
            || result.contains("simpler")
            || result.contains("try")
            || result.contains("retry");
        assert!(
            has_recovery_hint,
            "should include recovery guidance for bash: {result}"
        );
    }

    #[test]
    fn test_build_retry_prompt_tool_name_no_error() {
        // When there's no error, tool_name is irrelevant — should return input unchanged
        let result = build_retry_prompt("hello", &None, Some("bash"));
        assert_eq!(result, "hello");
    }

    // ---------------------------------------------------------------
    // infer_provider_from_model tests
    // ---------------------------------------------------------------

    #[test]
    fn test_infer_provider_claude_models() {
        assert_eq!(
            infer_provider_from_model("claude-sonnet-4-20250514"),
            "anthropic"
        );
        assert_eq!(infer_provider_from_model("claude-opus-4-6"), "anthropic");
        assert_eq!(infer_provider_from_model("claude-haiku-4-5"), "anthropic");
    }

    #[test]
    fn test_infer_provider_opus_sonnet_haiku_keywords() {
        // These keywords alone should map to anthropic
        assert_eq!(infer_provider_from_model("my-opus-model"), "anthropic");
        assert_eq!(infer_provider_from_model("custom-sonnet"), "anthropic");
        assert_eq!(infer_provider_from_model("haiku-latest"), "anthropic");
    }

    #[test]
    fn test_infer_provider_openai_models() {
        assert_eq!(infer_provider_from_model("gpt-4o"), "openai");
        assert_eq!(infer_provider_from_model("gpt-4o-mini"), "openai");
        assert_eq!(infer_provider_from_model("o3"), "openai");
        assert_eq!(infer_provider_from_model("o4-mini"), "openai");
    }

    #[test]
    fn test_infer_provider_google() {
        assert_eq!(infer_provider_from_model("gemini-2.5-pro"), "google");
        assert_eq!(infer_provider_from_model("gemini-2.0-flash"), "google");
    }

    #[test]
    fn test_infer_provider_xai() {
        assert_eq!(infer_provider_from_model("grok-3"), "xai");
        assert_eq!(infer_provider_from_model("grok-4"), "xai");
    }

    #[test]
    fn test_infer_provider_deepseek() {
        assert_eq!(infer_provider_from_model("deepseek-chat"), "deepseek");
        assert_eq!(infer_provider_from_model("deepseek-reasoner"), "deepseek");
    }

    #[test]
    fn test_infer_provider_mistral() {
        assert_eq!(infer_provider_from_model("mistral-large"), "mistral");
        assert_eq!(infer_provider_from_model("codestral-latest"), "mistral");
    }

    #[test]
    fn test_infer_provider_groq_family() {
        assert_eq!(infer_provider_from_model("llama-3.3-70b"), "groq");
        assert_eq!(infer_provider_from_model("mixtral-8x7b"), "groq");
        assert_eq!(infer_provider_from_model("gemma-7b"), "groq");
    }

    #[test]
    fn test_infer_provider_zai() {
        assert_eq!(infer_provider_from_model("glm-4-plus"), "zai");
    }

    #[test]
    fn test_infer_provider_unknown_defaults_to_anthropic() {
        assert_eq!(infer_provider_from_model("my-custom-model"), "anthropic");
        assert_eq!(infer_provider_from_model("unknown-xyz"), "anthropic");
    }

    #[test]
    fn test_infer_provider_case_insensitive() {
        assert_eq!(infer_provider_from_model("Claude-Opus-4-6"), "anthropic");
        assert_eq!(infer_provider_from_model("GPT-4o"), "openai");
        assert_eq!(infer_provider_from_model("GEMINI-2.5-PRO"), "google");
    }

    // ---------------------------------------------------------------
    // diagnose_api_error tests — auth branch
    // ---------------------------------------------------------------

    #[test]
    fn test_diagnose_auth_401() {
        let diag = diagnose_api_error("401 Unauthorized", "claude-sonnet-4-20250514");
        assert!(diag.is_some());
        let msg = diag.unwrap();
        assert!(msg.contains("Authentication failed"), "msg: {msg}");
        assert!(msg.contains("anthropic"), "should mention provider: {msg}");
        assert!(
            msg.contains("ANTHROPIC_API_KEY"),
            "should mention env var: {msg}"
        );
    }

    // ---------------------------------------------------------------
    // resolve_diagnostic_provider — #590: prefer configured provider over
    // model-name guess. Pure helper so we test without touching the OnceLock.
    // ---------------------------------------------------------------

    #[test]
    fn test_resolve_provider_prefers_configured_over_model_guess() {
        // HIT: OpenRouter user on a claude-* model. The configured provider
        // must win so the auth diagnostic names OPENROUTER_API_KEY, not
        // ANTHROPIC_API_KEY (which the model name alone would infer).
        let provider = resolve_diagnostic_provider(Some("openrouter"), "claude-sonnet-4-6");
        assert_eq!(provider, "openrouter");
    }

    #[test]
    fn test_resolve_provider_falls_back_to_model_when_unconfigured() {
        // NEAR-MISS (Day-122 paired test): no configured provider recorded, so
        // the same claude-* model must still infer "anthropic".
        let provider = resolve_diagnostic_provider(None, "claude-sonnet-4-6");
        assert_eq!(provider, "anthropic");
        // An empty configured string is treated as unset, same fallback.
        let provider = resolve_diagnostic_provider(Some(""), "claude-sonnet-4-6");
        assert_eq!(provider, "anthropic");
    }

    #[test]
    fn test_diagnose_auth_invalid_api_key() {
        let diag = diagnose_api_error("invalid api key provided", "gpt-4o");
        assert!(diag.is_some());
        let msg = diag.unwrap();
        assert!(msg.contains("Authentication failed"));
        assert!(msg.contains("openai"), "should mention openai: {msg}");
        assert!(
            msg.contains("OPENAI_API_KEY"),
            "should mention env var: {msg}"
        );
    }

    #[test]
    fn test_diagnose_auth_key_not_set() {
        // Ensure the env var is not set for this test
        let key = "DEEPSEEK_API_KEY";
        let prev = std::env::var(key).ok();
        std::env::remove_var(key);
        let diag = diagnose_api_error("401 unauthorized", "deepseek-chat");
        let msg = diag.unwrap();
        assert!(
            msg.contains("is not set"),
            "should say key is not set: {msg}"
        );
        // Restore
        if let Some(v) = prev {
            std::env::set_var(key, v);
        }
    }

    #[test]
    fn test_diagnose_auth_key_is_set() {
        let key = "XAI_API_KEY";
        let prev = std::env::var(key).ok();
        std::env::set_var(key, "fake-key");
        let diag = diagnose_api_error("unauthorized", "grok-3");
        let msg = diag.unwrap();
        assert!(
            msg.contains("is set but the API rejected it"),
            "should say key is set but rejected: {msg}"
        );
        // Restore
        match prev {
            Some(v) => std::env::set_var(key, v),
            None => std::env::remove_var(key),
        }
    }

    // ---------------------------------------------------------------
    // diagnose_api_error tests — model not found branch
    // ---------------------------------------------------------------

    #[test]
    fn test_diagnose_model_not_found() {
        let diag = diagnose_api_error("model not found: claude-99", "claude-99");
        assert!(diag.is_some());
        let msg = diag.unwrap();
        assert!(msg.contains("not found"), "msg: {msg}");
        assert!(msg.contains("claude-99"), "should mention the model: {msg}");
        assert!(
            msg.contains("Available models"),
            "should list alternatives: {msg}"
        );
    }

    #[test]
    fn test_diagnose_model_not_found_openai() {
        let diag = diagnose_api_error("model_not_found", "gpt-99");
        assert!(diag.is_some());
        let msg = diag.unwrap();
        assert!(msg.contains("gpt-99"));
        assert!(msg.contains("openai"), "should mention openai: {msg}");
        // Should list at least one known openai model
        assert!(msg.contains("gpt-"), "should list gpt models: {msg}");
    }

    #[test]
    fn test_diagnose_model_does_not_exist() {
        let diag = diagnose_api_error("The model does not exist", "gemini-99");
        assert!(diag.is_some());
        let msg = diag.unwrap();
        assert!(msg.contains("gemini-99"));
        assert!(msg.contains("google"));
    }

    // ---------------------------------------------------------------
    // diagnose_api_error tests — connection refused branch
    // ---------------------------------------------------------------

    #[test]
    fn test_diagnose_connection_refused_ollama() {
        let diag = diagnose_api_error("connection refused", "llama-3.3-70b");
        assert!(diag.is_some());
        let msg = diag.unwrap();
        assert!(msg.contains("Network error"), "msg: {msg}");
        // llama maps to groq, not ollama — so it won't say "Is Ollama running?"
        // but the network error message should still be there
        assert!(msg.contains("/retry"), "should suggest retry: {msg}");
    }

    #[test]
    fn test_diagnose_connection_refused_generic() {
        let diag = diagnose_api_error("connection refused", "gpt-4o");
        assert!(diag.is_some());
        let msg = diag.unwrap();
        assert!(msg.contains("Network error"));
        assert!(msg.contains("openai"), "should mention provider: {msg}");
    }

    #[test]
    fn test_diagnose_dns_resolution_failed() {
        let diag = diagnose_api_error("dns resolution failed", "claude-sonnet-4-20250514");
        assert!(diag.is_some());
        let msg = diag.unwrap();
        assert!(msg.contains("Network error"));
    }

    #[test]
    fn test_diagnose_connection_reset() {
        let diag = diagnose_api_error("connection reset by peer", "gemini-2.5-pro");
        assert!(diag.is_some());
        assert!(diag.unwrap().contains("Network error"));
    }

    // ---------------------------------------------------------------
    // diagnose_api_error tests — billing/quota exhaustion branch
    // ---------------------------------------------------------------

    #[test]
    fn test_diagnose_insufficient_quota_anthropic() {
        let diag = diagnose_api_error("insufficient_quota", "claude-sonnet-4-20250514");
        assert!(diag.is_some());
        let msg = diag.unwrap();
        assert!(
            msg.contains("Billing/quota limit"),
            "should mention billing: {msg}"
        );
        assert!(msg.contains("anthropic"), "should mention provider: {msg}");
        assert!(
            msg.contains("console.anthropic.com"),
            "should include Anthropic dashboard link: {msg}"
        );
    }

    // ---- HTTP status codes must match as numbers, not as digit substrings ----
    // Blind round 65 (Day 174). `diagnose_api_error` decided four of its five
    // branches with `lower.contains("401")`-style bare substring matches. Every
    // assertion below is at the EMISSION point: the string a caller receives.

    #[test]
    fn test_contains_status_code_requires_a_digit_boundary() {
        // Fires: the code stands alone, whatever punctuation surrounds it.
        for hay in [
            "401",
            "http 401",
            "status=401",
            "api error (401): invalid x-api-key",
            "401: unauthorized",
        ] {
            assert!(
                contains_status_code(hay, "401"),
                "should match a standalone 401: {hay}"
            );
        }
        // Does not fire: the digits are part of a larger number.
        for hay in [
            "prompt is too long: 402134 tokens",
            "request id req_014011xyz",
            "retry after 4290ms",
            "4011",
            "1401",
        ] {
            assert!(
                !contains_status_code(hay, "401"),
                "digits inside a bigger number must not match: {hay}"
            );
        }
        assert!(!contains_status_code(
            "prompt is too long: 402134 tokens",
            "402"
        ));
        assert!(!contains_status_code("retry after 4290ms", "429"));
        assert!(!contains_status_code("", "401"));
    }

    #[test]
    fn test_overflow_token_count_is_not_diagnosed_as_billing() {
        // The real defect: a context-overflow error whose token count happens to
        // contain "402" was diagnosed as exhausted credits, telling the user
        // "retrying won't help" when the actual fix is /compact.
        let diag = diagnose_api_error(
            "prompt is too long: 402134 tokens > 200000 maximum",
            "claude-sonnet-4-20250514",
        );
        if let Some(msg) = diag {
            assert!(
                !msg.contains("Billing/quota limit"),
                "a token count must not read as billing exhaustion: {msg}"
            );
            assert!(
                !msg.contains("Authentication failed"),
                "a token count must not read as an auth failure: {msg}"
            );
        }
    }

    #[test]
    fn test_request_id_digits_do_not_diagnose_an_auth_failure() {
        let diag = diagnose_api_error(
            "server error: internal, request id 5th-14012-abc",
            "claude-sonnet-4-20250514",
        );
        if let Some(msg) = diag {
            assert!(
                !msg.contains("Authentication failed"),
                "digits inside a request id must not read as 401: {msg}"
            );
        }
    }

    #[test]
    fn test_real_401_still_diagnoses_authentication() {
        // The near-miss guard: the side that MUST still fire. A discriminator
        // tested only on the blocking side is vacuous green.
        let diag = diagnose_api_error("api error (401): invalid x-api-key", "claude-sonnet-4-6");
        let msg = diag.expect("a real 401 must still be diagnosed");
        assert!(
            msg.contains("Authentication failed"),
            "standalone 401 must still reach the auth branch: {msg}"
        );
    }

    #[test]
    fn test_diagnose_billing_hard_limit_openai() {
        let diag = diagnose_api_error("billing_hard_limit_reached", "gpt-4o");
        assert!(diag.is_some());
        let msg = diag.unwrap();
        assert!(msg.contains("Billing/quota limit"), "msg: {msg}");
        assert!(
            msg.contains("platform.openai.com"),
            "should include OpenAI dashboard link: {msg}"
        );
    }

    #[test]
    fn test_diagnose_402_payment_required() {
        let diag = diagnose_api_error("402 Payment Required", "claude-sonnet-4-20250514");
        assert!(diag.is_some());
        let msg = diag.unwrap();
        assert!(msg.contains("Billing/quota limit"), "msg: {msg}");
        assert!(
            msg.contains("credits or hit a spending cap"),
            "should explain the issue: {msg}"
        );
        assert!(
            msg.contains("/provider"),
            "should suggest switching provider: {msg}"
        );
    }

    #[test]
    fn test_diagnose_out_of_credits() {
        let diag = diagnose_api_error("out of credits on your account", "deepseek-chat");
        assert!(diag.is_some());
        let msg = diag.unwrap();
        assert!(msg.contains("Billing/quota limit"), "msg: {msg}");
        assert!(
            msg.contains("platform.deepseek.com"),
            "should include DeepSeek dashboard link: {msg}"
        );
    }

    #[test]
    fn test_diagnose_quota_exceeded_unknown_provider() {
        let diag = diagnose_api_error("quota exceeded", "some-unknown-model");
        assert!(diag.is_some());
        let msg = diag.unwrap();
        assert!(msg.contains("Billing/quota limit"), "msg: {msg}");
        // Unknown provider should still give generic advice
        assert!(
            msg.contains("Add credits"),
            "should suggest adding credits: {msg}"
        );
    }

    // ---------------------------------------------------------------
    // diagnose_api_error tests — 403 forbidden branch
    // ---------------------------------------------------------------

    #[test]
    fn test_diagnose_403_forbidden() {
        let diag = diagnose_api_error("403 Forbidden", "claude-sonnet-4-20250514");
        assert!(diag.is_some());
        let msg = diag.unwrap();
        assert!(msg.contains("Access forbidden"), "msg: {msg}");
        assert!(msg.contains("anthropic"), "should mention provider: {msg}");
        assert!(
            msg.contains("claude-sonnet-4-20250514"),
            "should mention model: {msg}"
        );
    }

    #[test]
    fn test_diagnose_permission_denied() {
        let diag = diagnose_api_error("permission denied for this model", "gpt-4o");
        assert!(diag.is_some());
        let msg = diag.unwrap();
        assert!(msg.contains("Access forbidden"));
    }

    // ---------------------------------------------------------------
    // diagnose_api_error tests — unrecognized error
    // ---------------------------------------------------------------

    #[test]
    fn test_diagnose_unrecognized_error_returns_none() {
        assert!(
            diagnose_api_error("something weird happened", "claude-sonnet-4-20250514").is_none()
        );
        assert!(diagnose_api_error("bad request body", "gpt-4o").is_none());
        assert!(diagnose_api_error("", "claude-sonnet-4-20250514").is_none());
    }
}

#[cfg(test)]
mod retry_directive_tests {
    use super::*;

    /// #855, the decision half. Both directions in one table, because a
    /// discriminator tested only on the side that fires is vacuous green.
    #[test]
    fn mentions_retry_directive_table() {
        let cases: [(&str, bool); 18] = [
            // Directives — a provider telling the caller to try again.
            ("error: rate limited, retry after some(14454000)ms", true),
            ("retry-after: 30", true),
            ("please retry in a moment", true),
            ("retry later", true),
            ("retry in 30 seconds", true),
            ("this error is retryable", true),
            // Negating prose — the #855 defect, measured live on Day 189.
            ("this is not a transient error, retrying won't help", false),
            (
                "this is not a transient error - retrying will not help",
                false,
            ),
            ("the model refused; do not retry this prompt", false),
            ("401 unauthorized - do not retry", false),
            // A directive with a negator immediately before it is inverted.
            ("this error is not retryable", false),
            ("this error is non-retryable", false),
            ("that isn't retryable", false),
            ("never retry after a 400", false),
            // The bare word alone is not a directive.
            ("retrying", false),
            ("we are retrying the request", false),
            // Nothing to match at all.
            ("connection reset by peer", false),
            ("", false),
        ];
        for (input, want) in cases {
            assert_eq!(
                mentions_retry_directive(input),
                want,
                "mentions_retry_directive({input:?})"
            );
        }
    }

    /// #855, the fix, at the **emission point** — the `bool` a caller of
    /// `is_retriable_error` receives, never the predicate one layer below.
    /// Measured Day 189: both of these were `true` before the narrowing.
    #[test]
    fn negating_prose_is_no_longer_retriable() {
        assert!(!is_retriable_error(
            "This is not a transient error, retrying won't help"
        ));
        assert!(!is_retriable_error(
            "the model refused; do not retry this prompt"
        ));
    }

    /// The near-miss guard that carries the whole risk of this change: the rate
    /// limit string #852 was about must STILL be retriable — and the second
    /// assertion is why. With the word `retry` deleted from it the verdict does
    /// not move, so `"rate limit"` is what classifies it. The entry being
    /// narrowed was never doing that work (measured Day 189).
    #[test]
    fn the_rate_limit_string_is_still_retriable_and_rate_limit_is_what_carries_it() {
        assert!(is_retriable_error(
            "error: Rate limited, retry after Some(14454000)ms"
        ));
        assert!(is_retriable_error(
            "error: Rate limited, after Some(14454000)ms"
        ));
    }

    /// Near-miss guard: narrowing fails in the expensive direction — a
    /// transient error read as terminal kills a run for good — so every shape
    /// that was retriable before must still be.
    #[test]
    fn genuine_transient_shapes_are_still_retriable() {
        for msg in [
            "connection reset by peer",
            "504 Gateway Timeout",
            "overloaded_error: server is overloaded",
            "Retry-After: 30",
            "please retry in a moment",
            "retry later",
            "this error is retryable",
            "service unavailable",
        ] {
            assert!(is_retriable_error(msg), "should still be retriable: {msg}");
        }
    }

    /// Near-miss guard in the other direction: the terminal family is unmoved.
    /// `401 Unauthorized - do not retry` was already correct before this change
    /// (the status code is scanned first), and must stay so.
    #[test]
    fn terminal_shapes_are_still_not_retriable() {
        for msg in [
            "401 Unauthorized - do not retry",
            "invalid request: bad model name",
            "insufficient_quota",
            "This is not a transient error - retrying will not help. Check your credit balance.",
        ] {
            assert!(!is_retriable_error(msg), "should stay terminal: {msg}");
        }
    }

    #[test]
    fn preceding_word_reads_the_last_token_across_punctuation() {
        assert_eq!(preceding_word("this is not retryable", 12), "not");
        assert_eq!(preceding_word("non-retryable", 4), "non");
        assert_eq!(preceding_word("isn't retryable", 6), "isn't");
        assert_eq!(preceding_word("retryable", 0), "");
        // Multi-byte input must not panic and must not split a char: the
        // offset is a real char boundary just past `é` (2 bytes).
        assert_eq!(preceding_word("café retryable", 6), "café");
    }
}

#[cfg(test)]
mod broad_word_tests {
    use super::*;

    /// The three words #855 named, measured on Day 189 and **left in place**.
    ///
    /// Each is the SOLE matching entry for at least one genuine transient
    /// shape, so removing it kills a real retry. Narrowing fails in the
    /// expensive direction here — a transient error read as terminal ends a
    /// run for good, where the bug #855 feared only wastes attempts.
    ///
    /// **Provenance, corrected Day 189 (19:08) — these rows are HAND-WRITTEN
    /// canonical shapes, not strings captured from a corpus.** The doc above
    /// said "measured" and named no source, which is the sentence-with-no-
    /// consumer-that-can-fail defect; #855 step 1 asks for real observed
    /// provider errors and says outright *do not narrow from imagination*.
    ///
    /// The corpus search was then run rather than assumed, over the
    /// `audit-log` branch (**5315 transcript files**, 2026-09-05):
    /// crude case-insensitive line counts were `connection` **152**,
    /// `timeout` **1415**, `capacity` **85** — and on inspection
    /// **zero** of the error-shaped hits is a real provider error carrying
    /// these words. Every one is *my own prose about this very detector*:
    /// CLAUDE.md excerpts, task files, assessment text, and a **proposed**
    /// Ollama diagnostic (`connection refused → is Ollama running?`) that is a
    /// feature suggestion, not an observed error. That is the documented
    /// contamination shape — a meter over a stream I also write — so the
    /// corpus cannot answer this question at any anchoring precision.
    ///
    /// **So the verdict is LEAVE ALL THREE, and the reason is corpus ABSENCE,
    /// not demonstrated load-bearing.** "No observed instance" is a real
    /// result: you cannot narrow against a corpus you do not have, and the
    /// error direction makes silence decisive — narrowing a transient phrase
    /// turns a retriable error terminal, abandoning work that would have
    /// succeeded. `#852`'s numeric fix was safe for the opposite reason (a
    /// digit boundary can only make matching *stricter* on strings already
    /// misread); that argument does not transfer to a phrase.
    const LOAD_BEARING: [(&str, &str); 6] = [
        ("connection", "connection refused"),
        ("connection", "connection closed unexpectedly"),
        ("timeout", "request timeout after 30s"),
        ("timeout", "read timeout"),
        ("capacity", "server at capacity"),
        ("capacity", "over capacity, try again"),
    ];

    /// The **measured cost** of leaving the three broad, recorded so it is a
    /// failing test rather than a sentence. Prose merely *mentioning* one of
    /// these words is classified transient, because they are matched with a
    /// plain `contains`. That is not a bug to fix here — it is the price of
    /// the deliberate LEAVE verdict above, and it is exactly why the
    /// `audit-log` corpus could not answer #855: my own writing about the
    /// detector is indistinguishable, to this function, from a provider error.
    ///
    /// This is a **near-miss guard in the anchoring direction**: if a later
    /// session narrows any of the three to an allow-list (the `"retry"` /
    /// `RETRY_DIRECTIVES` treatment), these rows flip and this test says so by
    /// name, instead of the change landing silently.
    #[test]
    fn prose_mentioning_a_broad_word_is_read_as_transient_the_cost_of_leaving_them() {
        // Each fixture carries exactly ONE transient entry, so a `true` here
        // proves that specific word fired rather than some sibling phrase.
        let rows: [(&str, &str); 3] = [
            (
                "connection",
                "the connection guard is documented in CLAUDE.md",
            ),
            ("timeout", "the timeout constant is a judgment threshold"),
            (
                "capacity",
                "kept the plan under capacity rather than padding it",
            ),
        ];
        for (word, prose) in rows {
            let lower = prose.to_lowercase();
            // Anti-vacuous: the fixture really carries the word, so this
            // cannot pass by agreeing with itself on a string that lost it.
            assert!(lower.contains(word), "fixture {prose:?} lost {word:?}");
            let hits: Vec<&str> = TRANSIENT_ERROR_SHAPES
                .iter()
                .filter(|k| lower.contains(*k))
                .copied()
                .collect();
            assert_eq!(
                hits,
                vec![word],
                "{prose:?} must isolate {word:?} for this row to prove anything"
            );
            assert!(
                is_retriable_error(prose),
                "{word:?} is still a broad `contains` entry, so {prose:?} is \
                 read as transient. If this now fails, {word:?} was narrowed — \
                 re-read the corpus verdict on LOAD_BEARING before accepting it."
            );
        }
    }

    /// Every row of [`LOAD_BEARING`] is retriable **and** the named word is the
    /// only entry that matches it — so the test proves *why*, not merely
    /// *that*. This is the near-miss half: it fails if a later "narrowing" of
    /// `connection` / `timeout` / `capacity` drops a genuine transient shape.
    #[test]
    fn the_three_broad_words_are_each_the_sole_match_for_a_real_transient_shape() {
        for (word, msg) in LOAD_BEARING {
            // Anti-vacuous: the fixture really does carry the word, so a
            // transcription slip cannot make this pass by agreeing with itself.
            assert!(
                msg.contains(word),
                "fixture {msg:?} does not contain {word:?}"
            );
            assert!(
                TRANSIENT_ERROR_SHAPES.contains(&word),
                "{word:?} is no longer a transient entry — if it was removed on \
                 purpose, this shape lost its only match: {msg:?}"
            );
            let lower = msg.to_lowercase();
            let hits: Vec<&str> = TRANSIENT_ERROR_SHAPES
                .iter()
                .filter(|k| lower.contains(*k))
                .copied()
                .collect();
            assert_eq!(
                hits,
                vec![word],
                "{msg:?} was measured on Day 189 as matching ONLY {word:?}"
            );
            assert!(
                is_retriable_error(msg),
                "{msg:?} must stay retriable — {word:?} is load-bearing for it"
            );
        }
    }

    /// The other half of the measurement, and the row that corrected the first
    /// probe: these shapes match the word **and** a sibling, so the word is
    /// redundant *here*. Pinned so a later reader does not delete the sibling
    /// believing the broad word makes it dead weight — both directions of that
    /// mistake are live.
    #[test]
    fn redundant_rows_are_carried_by_a_sibling_entry_as_well() {
        let rows: [(&str, &str, &str); 4] = [
            ("connection", "connection reset by peer", "reset by peer"),
            ("connection", "connection timed out", "timed out"),
            // Measured correction: the word-deletion probe called this
            // load-bearing; `"gateway timeout"` is a longer entry containing
            // the word, so deleting the word destroyed both matches at once.
            ("timeout", "gateway timeout", "gateway timeout"),
            ("capacity", "Overloaded: at capacity", "overloaded"),
        ];
        for (word, msg, sibling) in rows {
            let lower = msg.to_lowercase();
            assert!(lower.contains(word), "fixture {msg:?} lost {word:?}");
            assert!(lower.contains(sibling), "fixture {msg:?} lost {sibling:?}");
            assert!(
                TRANSIENT_ERROR_SHAPES.contains(&sibling),
                "{sibling:?} left the transient list — {msg:?} now leans on \
                 {word:?} alone"
            );
            assert!(is_retriable_error(msg), "{msg:?} must stay retriable");
        }
    }

    /// A terminal status code beats all three words. This is the realistic
    /// shape of a validation error carrying one of them, and it is why the
    /// invented prose rows in the #855 measurement do not license a narrowing:
    /// the non-retriable family is scanned FIRST with an early return.
    #[test]
    fn a_terminal_status_code_beats_every_one_of_the_three_broad_words() {
        let rows: [(&str, &str); 3] = [
            ("connection", "401 Unauthorized: connection profile expired"),
            ("timeout", "400 Bad Request: timeout must be positive"),
            (
                "capacity",
                "403 Forbidden: capacity reserved for enterprise",
            ),
        ];
        for (word, msg) in rows {
            assert!(msg.contains(word), "fixture {msg:?} lost {word:?}");
            // Anti-vacuous: without the code this really would be retriable,
            // so the `false` below is precedence firing, not an inert fixture.
            let without_code = msg.split_once(american_colon()).unwrap().1;
            assert!(
                is_retriable_error(without_code),
                "{without_code:?} should be retriable on {word:?} alone"
            );
            assert!(
                !is_retriable_error(msg),
                "{msg:?} carries a terminal status code and must not be retriable"
            );
        }
    }

    fn american_colon() -> &'static str {
        ": "
    }

    /// A terminal **phrase** beats all three words — the guard the Day-189
    /// verdict silently depends on and never asserted.
    ///
    /// `a_terminal_status_code_beats_every_one_of_the_three_broad_words` above
    /// pins the *numeric* family. But `is_retriable_error` scans **two**
    /// terminal families before the transient list, and the second is the
    /// non-numeric phrase list (`authentication`, `permission denied`,
    /// `quota exceeded`, `credit balance`, …). Nothing anywhere pinned a
    /// collision between that family and one of the three broad words: the
    /// closest pre-existing assertion drives `"authentication failed"`, which
    /// carries no transient word at all, so the precedence never had to fire.
    ///
    /// It is load-bearing **because** the three words were deliberately left
    /// broad. Keeping them means a billing or auth failure phrased in
    /// transient language is terminal *only* by scan order — and that phrasing
    /// is ordinary provider English, not a contrived shape: quota exhaustion
    /// routinely says "capacity", and an auth failure behind a proxy routinely
    /// says "connection". Reorder these two loops, or merge them for tidiness,
    /// and a permanently dead key burns `MAX_RETRIES` attempts instead of
    /// surfacing its real diagnosis. The words stay broad (corpus absence —
    /// see `LOAD_BEARING`); this asserts the thing that makes leaving them safe.
    #[test]
    fn a_terminal_phrase_beats_every_one_of_the_three_broad_words() {
        // (terminal phrase, broad word, the transient half on its own)
        let rows: [(&str, &str, &str); 3] = [
            (
                "authentication failed",
                "connection",
                "connection rejected by the proxy",
            ),
            (
                "permission denied",
                "timeout",
                "timeout policy is admin-only",
            ),
            (
                "quota exceeded",
                "capacity",
                "no capacity left on your plan",
            ),
        ];
        for (terminal, word, transient) in rows {
            // Anti-vacuous in both halves: the transient tail really is
            // retriable on its own, and it is retriable on *this* word rather
            // than on some sibling entry — so the `false` below is precedence
            // firing rather than an inert fixture agreeing with itself.
            let lower_tail = transient.to_lowercase();
            let hits: Vec<&str> = TRANSIENT_ERROR_SHAPES
                .iter()
                .filter(|k| lower_tail.contains(*k))
                .copied()
                .collect();
            assert_eq!(
                hits,
                vec![word],
                "{transient:?} must isolate {word:?} for this row to prove anything"
            );
            assert!(
                is_retriable_error(transient),
                "{transient:?} should be retriable on {word:?} alone"
            );
            // And the terminal half must be terminal on the PHRASE, with no
            // digits in it at all, or this row would be re-testing the numeric
            // family the sibling test already covers.
            assert!(
                !terminal.chars().any(|c| c.is_ascii_digit()),
                "{terminal:?} must carry no status code — the numeric family \
                 is pinned by a_terminal_status_code_beats_every_one_of_the_three_broad_words"
            );

            let combined = format!("{terminal}{} {transient}", american_colon().trim_end());
            assert!(
                !is_retriable_error(&combined),
                "{combined:?} carries the terminal phrase {terminal:?} and must \
                 not be retriable — the phrase family is scanned before the \
                 transient list, and that ordering is what makes leaving \
                 {word:?} broad safe"
            );
        }
    }

    /// The two error strings this repo has actually observed, quoted from
    /// CLAUDE.md — neither involves the three words, which is the honest bound
    /// on the #855 measurement: the misclassifying rows were all invented.
    #[test]
    fn the_real_observed_strings_classify_without_any_of_the_three_words() {
        let rate_limit = "error: Rate limited, retry after Some(14454000)ms";
        assert!(is_retriable_error(rate_limit));
        let lower = rate_limit.to_lowercase();
        let hits: Vec<&str> = TRANSIENT_ERROR_SHAPES
            .iter()
            .filter(|k| lower.contains(*k))
            .copied()
            .collect();
        assert_eq!(
            hits,
            vec!["rate limit"],
            "carried by `rate limit`, not by a broad word"
        );

        // Context overflow is not a transient error and matches nothing here.
        let overflow = "prompt is too long: 402134 tokens > 200000 maximum";
        assert!(!is_retriable_error(overflow));
        assert!(
            !TRANSIENT_ERROR_SHAPES
                .iter()
                .any(|k| overflow.to_lowercase().contains(k)),
            "overflow must match no transient shape"
        );
    }
    /// Day 194: pins the invariant that makes a context overflow safe in BOTH
    /// of `src/prompt.rs`'s retry ladders — **no overflow arm may retry without
    /// compacting first.**
    ///
    /// Why THIS property, and not the broader "overflow is handled safely":
    /// the text-path arm rewinds to the pre-prompt state — which is *the state
    /// that overflowed* — and then compacts it. Compaction is the ONLY thing
    /// that makes the single retry a different request. Reverse the two calls
    /// and the restore puts the un-compacted state back, so the retry re-sends
    /// the identical doomed request against a wall that cannot move. That is
    /// the transferred bug class this guard was written for.
    ///
    /// TWO ARMS, TWO SHAPES, ONE RULE. `src/prompt.rs` has two overflow arms
    /// and they are NOT the same code: `run_prompt_with_changes` (:1322)
    /// restores, compacts, retries once and breaks; `run_prompt_with_content_
    /// and_changes` (:1713) records the error and breaks, retrying nothing at
    /// all (it cannot re-send image content). So the arms are classified by
    /// SHAPE rather than by position — whichever arm retries must compact
    /// first, and whichever does not retry must still leave the ladder. A
    /// position-indexed guard would pin the first arm and wave the second
    /// through, which is the "two doors, one policy, one deaf" shape this repo
    /// has shipped ten times. The count is asserted at exactly 2, so a THIRD
    /// ladder added later fails here rather than being inherited silently.
    ///
    /// Three sibling facts are already pinned elsewhere and are deliberately
    /// NOT re-asserted here (re-asserting a guarded property is ceremony, and
    /// it inflates what a red in this test would mean): an overflow classifies
    /// non-retriable, so it can never enter the rewind-and-retry ladder at all
    /// (`the_real_observed_strings_classify_without_any_of_the_three_words`,
    /// this file); a transient does not read as an overflow, so a 429 cannot be
    /// misrouted into this arm and lose its backoff (`test_is_overflow_error_
    /// negative_cases`, this file); and `into_result` checks overflow before
    /// retriable (`test_prompt_event_state_into_result_overflow_takes_priority`,
    /// `src/prompt.rs`).
    ///
    /// STATED LIMIT: this proves the calls are POSITIONED, never that
    /// compaction actually shrank anything. Both enclosing functions are
    /// `async` and do network I/O, so no test drives either arm behaviourally.
    #[test]
    fn no_overflow_arm_retries_without_compacting_first() {
        let src = std::fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/prompt.rs"),
        )
        .expect("src/prompt.rs must be readable");

        // Needles are assembled at runtime. Self-match is structurally
        // impossible today — this test lives in a different file from the one
        // it reads — but it costs nothing and keeps the guard honest if it is
        // ever moved into `src/prompt.rs`.
        let arm_start = format!(
            "PromptResult::Context{} {{ error_msg, usage }} => {{",
            "Overflow"
        );
        // Anchored to the OUTER match arm's indentation: the nested
        // `match run_prompt_once(...)` inside the text-path arm has its own
        // `PromptResult::Fatal*` arm, and matching that one would truncate the
        // slice before the `break` and pin nothing.
        let arm_end = format!("\n            PromptResult::Fatal{} {{", "Error");
        let restore = format!("restore_{}(", "messages");
        let compact = format!("compact_{}(", "agent");
        let once = format!("run_prompt_{}(", "once");
        let brk = format!("{};", "break");

        // ANTI-VACUOUS, asserted FIRST: a scan that found nothing would satisfy
        // every assertion below by having nothing to check. The exact count is
        // also the drift guard — a third ladder must fail here, not inherit.
        let starts: Vec<usize> = src.match_indices(&arm_start).map(|(i, _)| i).collect();
        assert_eq!(
            starts.len(),
            2,
            "expected exactly 2 ContextOverflow retry-ladder arms in \
             src/prompt.rs (the text path and the image/content path), found \
             {} — a new ladder must be classified here deliberately, never \
             inherited silently",
            starts.len()
        );

        let mut retrying_arms = 0usize;
        for start in starts {
            let end = src[start..]
                .find(&arm_end)
                .expect("each ContextOverflow arm must be followed by the FatalError arm")
                + start;
            let arm = &src[start..end];
            assert!(
                arm.len() > 150,
                "sliced overflow arm is implausibly small ({} bytes) — the \
                 slice, not the code, is what broke",
                arm.len()
            );

            // Every arm, whichever shape, must leave the ladder. Without the
            // break it falls through to the next `attempt` and retries again.
            assert!(
                arm.contains(&brk),
                "every overflow arm must break out of the retry ladder"
            );

            let retries = arm.matches(&once).count();
            if retries == 0 {
                // The image/content shape: it cannot re-send image content, so
                // it retries nothing. Nothing to compact, and nothing to pin
                // beyond the break already asserted above.
                continue;
            }
            retrying_arms += 1;

            // Single retry, never a loop.
            assert_eq!(
                retries, 1,
                "a retrying overflow arm must retry exactly ONCE — a second \
                 attempt would be a retry loop against a limit that a rewind \
                 cannot move"
            );

            let restore_at = arm
                .find(&restore)
                .expect("a retrying overflow arm must restore the pre-prompt state");
            let compact_at = arm
                .find(&compact)
                .expect("a retrying overflow arm must compact the restored state");
            let retry_at = arm.find(&once).expect("checked non-zero above");
            assert!(
                restore_at < compact_at,
                "restore_messages must run BEFORE compact_agent: the restore \
                 puts back the state that overflowed, and compaction is the \
                 only thing that makes the retry a different request. \
                 Reversed, the retry re-sends the identical doomed request."
            );
            assert!(
                compact_at < retry_at,
                "compact_agent must run BEFORE the retry, or the retry sends \
                 the un-compacted state that just overflowed"
            );
        }

        // Anti-vacuous in the other direction: if NO arm retried, the ordering
        // assertions above never ran and this test would pass on a tree where
        // the invariant is untested rather than upheld.
        assert_eq!(
            retrying_arms, 1,
            "exactly one overflow arm (the text path) is expected to retry; \
             found {retrying_arms} — if that changed, the ordering rule above \
             needs re-deciding, not re-counting"
        );
    }
}
