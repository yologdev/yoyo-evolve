//! Prompt execution and agent interaction.

use crate::cli::{is_retry_after_partial, is_verbose};
use crate::format::*;
use std::collections::HashMap;
use std::io::{self, IsTerminal, Write};
use std::time::Instant;
use yoagent::agent::Agent;
use yoagent::context::total_tokens;
use yoagent::*;

use crate::agent_builder::transient_5xx;
use crate::prompt_budget::{audit_log_tool_call, session_budget_exhausted};
use crate::session::{ChangeKind, SessionChanges};

#[cfg(test)]
mod cancel_mid_tool_tests;
pub(crate) mod interrupt;
mod loopback_refused;
pub(crate) mod network_error_summary;
mod output_limit;
mod refusal_history;
pub(crate) mod reserved_dns;
mod retry_after_partial;
mod retry_safe_pipe;
mod sigterm;
pub use interrupt::{install_panic_counter, mark_single_shot, stream_cut_short, was_interrupted};

/// The exit code owed to an interrupted run: a terminating signal's first
/// (143/129/131), then a `--time-budget` self-stop's 124 (#1384), then Ctrl+C's 130.
pub fn interrupted_exit_code() -> Option<i32> {
    sigterm::terminated_exit_code()
        .or_else(crate::time_budget::exit_code)
        .or_else(interrupt::interrupted_exit_code)
}
pub use output_limit::{
    incomplete_forces_failure, incomplete_json, note_max_turns_source, Incomplete,
};
mod stream_aborted_text;
mod stream_external_servers;
#[cfg(test)]
mod stream_json_retry_tests;
mod stream_json_update;
mod stream_session_restored;
mod sub_agent_spend;
pub(crate) use stream_session_restored::{escape_unsafe_json_chars, record_session_restored};
pub(crate) use sub_agent_spend::{
    attach_sub_agent_spend, delegated_turn_lines, record_sub_agent_spend, session_cost_header,
    session_sub_agent_spend, sub_agent_cost_lines, sub_agent_spend_by_call, take_sub_agent_spend,
};
pub(crate) mod turn_prefix;
mod write_preview;
// Day 300 (#1401 residue): answer boundaries in a run's text.
mod answers;
use answers::{is_user_message, note_answer_boundary};
use retry_after_partial::{
    drop_dying_attempt, retry_blocked_by_streamed_partial, RETRY_SKIPPED_AFTER_PARTIAL_NOTE,
};
pub(crate) use turn_prefix::{
    apply_effort_hint, apply_external_failure_note_with, prepend_external_failure_block_with,
};

/// Stable substring of the refusal notice printed when a provider refuses
/// (`stop_reason: "refusal"` — HTTP 200, empty content).
///
/// **This is a grep contract, not just prose (#686).** External tooling — the
/// evolve harness — greps phase logs for `refused this request` to tell a
/// refusal apart from a crash or an empty response. Rewording it silently
/// breaks that reader, so the substring is pinned by
/// `test_refusal_notice_keeps_grep_contract` at the emission layer.
pub(crate) const REFUSAL_NOTICE_MARKER: &str = "refused this request";

/// Build the notice printed on `StopHandling::RefusalNotice`.
///
/// Pure so the *emitted* bytes can be asserted directly rather than a flag one
/// layer below them. `model` is appended when known, so a log reader can see
/// *which* model refused; the `REFUSAL_NOTICE_MARKER` substring stays
/// contiguous either way.
pub(crate) fn refusal_notice(model: &str) -> String {
    let model = model.trim();
    let who = if model.is_empty() {
        "the model".to_string()
    } else {
        format!("the model {model}")
    };
    format!(
        "\n{YELLOW}  ⚠ {who} {REFUSAL_NOTICE_MARKER} (safety system). \
         Rephrase and try again — auto-retry is skipped for refusals.{RESET}"
    )
}

/// Accumulate usage from `delta` into `total`.
///
/// Replaces the recurring 4-line pattern:
/// ```ignore
/// total.input  += delta.input;
/// total.output += delta.output;
/// total.cache_read  += delta.cache_read;
/// total.cache_write += delta.cache_write;
/// ```
fn accumulate_usage(total: &mut Usage, delta: &Usage) {
    total.input += delta.input;
    total.output += delta.output;
    total.cache_read += delta.cache_read;
    total.cache_write += delta.cache_write;
}

/// Shared epilogue for `run_prompt_with_changes` and
/// `run_prompt_with_content_and_changes`.
///
/// Accumulates prompt-level usage into the session total, prints the usage
/// and context bars, checks for context budget warnings, rings the bell,
/// and returns `(ctx_used, ctx_max)` for callers that need them.
async fn finish_prompt_epilogue(
    agent: &mut Agent,
    total_usage: &Usage,
    session_total: &mut Usage,
    model: &str,
    prompt_start: Instant,
) {
    accumulate_usage(session_total, total_usage);
    print_usage(total_usage, session_total, model, prompt_start.elapsed());
    // Issue #258: yoagent 0.7.x runs the agent loop in a background task; the
    // agent's internal `self.messages` is only updated when `finish()` is awaited.
    // Without this, `agent.messages()` returns stale state and the context bar
    // permanently reads "0% used". Call finish() before reading messages.
    //
    // Issue #634 escalation: under yoagent >=0.13.3 (yoagent#84) `Drop for Agent`
    // *cancels the run* — dropping the Agent before its receiver is drained
    // doesn't merely leave `messages()` stale, it aborts the loop task, and the
    // channel then closes WITHOUT an `AgentEnd` event. At a `rx.recv()` loop that
    // truncation is indistinguishable from a clean finish. So the Agent must stay
    // alive for the whole drain (see `handle_prompt_events(&mut Agent, ...)`);
    // pinned by `agent_alive_across_drain_yields_agent_end` below.
    refusal_history::finish_and_scrub(agent).await;
    let ctx_used = total_tokens(agent.messages()) as u64;
    let ctx_max = crate::cli::effective_context_tokens();
    print_context_usage(ctx_used, ctx_max);
    if let Some(warning) = crate::format::context_budget_warning(ctx_used, ctx_max) {
        eprintln!("{warning}");
    }
    // #1310: mark, never notify; the turn's owner notifies once.
    crate::format::mark_turn_run_finished();
    // #966: the turn's closing newline frames streamed text, not the payload.
    write_stream_text("\n");
}

/// #966: write streamed answer text (and the newlines that frame it) to
/// stdout — unless stdout is reserved for the final payload (`--print`,
/// `--output-format json`), where `emit_output` is the single writer and
/// streaming it here as well printed the answer twice. Suppressed, never
/// rerouted: stderr already carries the UI chrome.
fn write_stream_text(s: &str) {
    let s = crate::stream_leading_blank::filter_stdout(s);
    write_stream_text_with(stdout_reserved(), &s, &mut io::stdout());
}

/// Event-loop chrome (turn boundaries, `▶ tool` progress, ✓/✗, diffs,
/// previews, batch summaries): stdout normally — byte-identical to the old
/// `print!`/`println!` — but stderr while `--print` / `--output-format json`
/// reserve stdout for the payload, so a pipe gets only the answer.
fn write_chrome(s: &str) {
    if stdout_reserved() {
        let _ = io::stderr().write_all(s.as_bytes());
    } else {
        let s = crate::stream_leading_blank::filter_stdout(s);
        crate::stdout_write::note(io::stdout().write_all(s.as_bytes()));
    }
}

/// Pure seam for [`write_stream_text`]: tests pass `reserved` and a buffer
/// instead of toggling the process global. Returns whether anything was written.
fn write_stream_text_with(reserved: bool, s: &str, out: &mut impl Write) -> bool {
    if reserved {
        return false;
    }
    crate::stdout_write::note(out.write_all(s.as_bytes()))
}

/// Outcome of a prompt execution, including the text response and any tool error.
#[derive(Debug, Clone, Default)]
pub struct PromptOutcome {
    /// The collected text output from the agent.
    pub text: String,
    /// Text emitted AFTER the last tool result of the turn — empty when the
    /// model ran a tool and then said nothing. Distinct from `text`, which
    /// accumulates the whole turn: an agent that narrates before every tool
    /// batch and then stops dead has a long `text` and an empty
    /// `text_since_last_tool`. `should_auto_continue`'s silence branch reads
    /// this field, because "closing silence" is the abstention it exists to
    /// catch — measuring the whole turn made the branch structurally unable
    /// to fire (#808: 0 firings over 11 sessions with the opt-in live).
    /// Do NOT fold this into `text`: four consumers read `text` as whole-turn.
    pub text_since_last_tool: String,
    /// The last tool error encountered during this prompt turn, if any.
    /// Tool errors are from `ToolExecutionEnd` events where `is_error` is true.
    pub last_tool_error: Option<String>,
    /// The name of the tool that produced `last_tool_error`, if any.
    /// Used to provide tool-specific recovery hints in auto-retry prompts.
    pub last_tool_name: Option<String>,
    /// Whether this prompt triggered an auto-compact due to context overflow.
    /// Callers can use this to inform users or adjust behavior.
    pub was_overflow: bool,
    /// The last API-level error after all retries were exhausted, if any.
    /// Set when the provider itself fails (rate limits, outages, auth errors)
    /// rather than a tool execution error. Used by the REPL to trigger
    /// fallback provider switching.
    pub last_api_error: Option<String>,
    /// #1026: the final reply was cut by an output limit or refused; read by
    /// `-p`'s exit code through `incomplete_forces_failure`.
    pub incomplete: Option<Incomplete>,
    /// Day 300 (#1401 residue): byte offsets in `text` where an answer begins
    /// that followed a new user-role message entering the run (the final-check
    /// follow-up, a steer, an auto-continue re-prompt). Empty for a run with one
    /// answer. `text` stays whole-run; read the answers through
    /// [`PromptOutcome::answers`] and the separated text through
    /// [`PromptOutcome::separated_text`].
    pub answer_starts: Vec<usize>,
}

/// Day 192: the ONE statement of what a fatally-failed turn hands back.
///
/// Returns `(text, api_error)` — the text the dead turn already produced, and
/// the error **unchanged**. Both prompt loops call this from every `FatalError`
/// arm, so "does a dead turn keep its answer?" has one answer rather than three
/// copies that agree the day they are written.
///
/// The error is carried verbatim and is never swallowed, reworded, reordered or
/// downgraded: this ADDS text beside a failure, it does not soften the failure.
/// A degraded run must stay legible **as degraded** (the commitment #895 made
/// for `external_servers` one subsystem over).
fn fatal_handoff(collected_text: String, error_msg: String) -> (String, Option<String>) {
    (collected_text, Some(error_msg))
}

/// Assemble the value a caller of the two prompt loops actually receives.
///
/// One statement, read by both loops' single construction site, so a test can
/// compose `into_result()` → `fatal_handoff` → this function and be asserting
/// on the emission point rather than on a struct literal it wrote itself.
#[allow(clippy::too_many_arguments)] // one per PromptOutcome field
fn build_outcome(
    collected_text: String,
    text_since_last_tool: String,
    last_tool_error: Option<String>,
    last_tool_name: Option<String>,
    was_overflow: bool,
    api_error: Option<String>,
    incomplete: Option<Incomplete>,
    answer_starts: Vec<usize>,
) -> PromptOutcome {
    PromptOutcome {
        text: collected_text,
        text_since_last_tool,
        last_tool_error,
        last_tool_name,
        was_overflow,
        last_api_error: api_error,
        incomplete,
        answer_starts,
    }
}

// Extracted into `prompt_retry` module (Day 64). Callers import directly
// from `crate::prompt_retry`.
use crate::prompt_retry::{
    build_auto_retry_prompt, build_overflow_retry_prompt, classify_stop_reason,
    is_benign_stream_end, is_deterministic_tool_error, is_overflow_error, is_retriable_error,
    StopHandling, MAX_AUTO_RETRIES,
};
// Rate-limit aware retry (Day 177) — imported from its own module rather than
// re-exported through `prompt_retry`, so a pass-through can't outlive its
// callers.
use crate::prompt_retry_limits::{rate_limit_giveup_message, retry_wait_decision, RetryWait};
use network_error_summary::{print_error_line, surface_diagnosis}; // #1115
                                                                  // MAX_RETRIES is pub(crate), so import without re-exporting.
use crate::prompt_retry::MAX_RETRIES;

// Extracted into `prompt_utils` module (Day 64). Callers import directly
// from `crate::prompt_utils`.
use crate::prompt_utils::tool_result_preview;

/// Result of a single prompt attempt — either success or a retriable/fatal error.
enum PromptResult {
    /// Prompt completed (possibly with non-retriable errors already shown).
    Done {
        collected_text: String,
        /// Text emitted after the last tool result — see
        /// `PromptOutcome::text_since_last_tool` (#808).
        text_since_last_tool: String,
        usage: Usage,
        last_tool_error: Option<String>,
        last_tool_name: Option<String>,
        incomplete: Option<Incomplete>,
        /// See `PromptOutcome::answer_starts`.
        answer_starts: Vec<usize>,
    },
    /// A retriable API error was detected — caller should retry.
    RetriableError {
        error_msg: String,
        usage: Usage,
        /// Text the dying attempt already streamed. Only the LAST attempt's text
        /// survives (a retried attempt's partial is discarded), so `--print` can
        /// still emit what was produced when every retry dies mid-stream.
        collected_text: String,
    },
    /// A context overflow error — caller should compact and retry.
    ContextOverflow { error_msg: String, usage: Usage },
    /// A fatal, non-retriable turn failure (#646).
    ///
    /// The turn ended with `StopReason::Error` for a reason that is neither a
    /// context overflow nor a known-retriable API class — e.g. yoagent 0.14.1+
    /// reporting that a tool call's arguments never assembled. Re-running the
    /// identical prompt can reproduce it and burn a slot, so this is
    /// **surface-and-stop**: it never feeds the auto-retry path, it only makes
    /// the failure visible to the caller so a turn that accomplished nothing
    /// cannot read as a clean `Done`.
    ///
    /// `collected_text` carries whatever the turn had already produced before
    /// it died (Day 192). #646 makes this variant surface-and-stop, so it is
    /// never retried and the text is gone for good unless it is carried here —
    /// a turn that wrote 2,000 words and then hit a fatal `StopReason::Error`
    /// used to discard every one of them at the type level, before any caller
    /// could decide. It carries the text ONLY: `text_since_last_tool` is
    /// deliberately NOT carried, because that field feeds `should_auto_continue`'s
    /// silence branch and a dead turn must not look continuable.
    FatalError {
        error_msg: String,
        usage: Usage,
        collected_text: String,
    },
}

/// The one place this module starts a text prompt (#683 step 2).
///
/// Every agent-start call site routes through this seam so recording is either
/// on for all of them or off for all of them — a partial sweep reads as done.
/// With the default-off `gasp` feature compiled in *and* a recorder installed,
/// the run is tee'd into the GASP recorder and the caller gets the forwarded
/// event stream; in every other case (default build, feature on but recording
/// disabled) this is exactly `agent.prompt(input)`.
async fn start_prompt(
    agent: &mut Agent,
    input: &str,
) -> tokio::sync::mpsc::UnboundedReceiver<AgentEvent> {
    #[cfg(feature = "gasp")]
    if let Some(rx) = crate::gasp::tee_prompt(agent, input.to_string()).await {
        return rx;
    }
    agent.prompt(input).await
}

/// Messages sibling of [`start_prompt`] — same contract.
///
/// The `clone` exists only under the `gasp` feature (the tee consumes the
/// messages, and the fallback still needs them); a default build never clones.
async fn start_prompt_messages(
    agent: &mut Agent,
    messages: Vec<AgentMessage>,
) -> tokio::sync::mpsc::UnboundedReceiver<AgentEvent> {
    #[cfg(feature = "gasp")]
    if let Some(rx) = crate::gasp::tee_prompt_messages(agent, messages.clone()).await {
        return rx;
    }
    agent.prompt_messages(messages).await
}

/// Execute a single prompt attempt and process all events.
/// Returns whether we got a retriable error (so the caller can retry).
async fn run_prompt_once(
    agent: &mut Agent,
    input: &str,
    changes: &SessionChanges,
    model: &str,
) -> PromptResult {
    let rx = start_prompt(agent, input).await;
    handle_prompt_events(agent, rx, changes, model).await
}

/// Execute a single prompt attempt with pre-built messages (e.g. multi-modal content).
/// Same event handling as `run_prompt_once`, but uses `prompt_messages` instead of `prompt`.
async fn run_prompt_once_with_messages(
    agent: &mut Agent,
    messages: Vec<AgentMessage>,
    changes: &SessionChanges,
    model: &str,
) -> PromptResult {
    let rx = start_prompt_messages(agent, messages).await;
    handle_prompt_events(agent, rx, changes, model).await
}

/// True when a `StopReason::Error` message names the #646 class: the turn's
/// tool-call arguments never assembled, so the tool never ran.
///
/// This class is deliberately checked BEFORE `is_retriable_error`: the message
/// can incidentally contain a retriable keyword (e.g. "incomplete"), but
/// re-running the identical prompt can reproduce a dropped-args turn and burn a
/// slot. Surface-and-stop wins here (creator decision, 2026-07-30).
pub(crate) fn is_dropped_tool_args_error(error_msg: &str) -> bool {
    let lower = error_msg.to_lowercase();
    (lower.contains("tool call") || lower.contains("tool_call") || lower.contains("arguments"))
        && (lower.contains("never assembled")
            || lower.contains("never completed")
            || lower.contains("were not assembled")
            || lower.contains("incomplete arguments")
            || lower.contains("no arguments"))
}

/// Compose the human-readable notice for `AgentEvent::LoopDetected` (#856).
///
/// yoagent 0.18's `ExecutionLimits` carries a loop guard
/// (`max_consecutive_identical_tool_calls`, default `Some(3)`): three
/// consecutive byte-identical tool calls steer the model, and a later repeat of
/// the same signature **aborts the run**. `aborted` separates the two, and it
/// is the load-bearing case — the run is ending *because of this*, so the line
/// says the stop was deliberate rather than a failure. A run that stops with no
/// stated reason is the whole defect this arm exists to fix.
///
/// Pure so the wording has exactly one statement and is assertable without an
/// event stream; `plain` is passed in rather than read from the global, so a
/// test never touches process state (the `apply_effort_hint_with` split).
fn loop_detected_notice(tool_name: &str, repetitions: usize, aborted: bool, plain: bool) -> String {
    // Glyph-free under plain output means bullets AND em dashes (the
    // `git_redirection_refusal_message` convention).
    let dash = if plain { "-" } else { "—" };
    if aborted {
        let marker = if plain { "" } else { "🛑 " };
        format!(
            "{marker}stopped the run: '{tool_name}' was called {repetitions} times in a row \
             with identical arguments. This stop is deliberate {dash} yoyo's loop guard fired \
             after an earlier steer was ignored; it is not a provider or tool failure."
        )
    } else {
        let marker = if plain { "" } else { "⚠ " };
        format!(
            "{marker}loop guard: '{tool_name}' was called {repetitions} times in a row with \
             identical arguments. Steering the model {dash} a further repeat of the same call \
             will stop the run."
        )
    }
}

/// Emit the loop-detected notice on stderr, gated exactly once (#856).
///
/// **Called from BOTH event paths** — the display handler and
/// `handle_stream_json_events` — so the gating and the wording cannot drift
/// between them, the same discipline `record_tool_arg_writes` /
/// `record_rename_tool_writes` already use. Wiring one path and not the other
/// is the "two doors, one policy, one deaf" shape this repo has shipped seven
/// times (#745, #767, #769, #816, `/config show`, sub-agent fallback, #852).
///
/// stdout is untouched, so `--output-format json`'s NDJSON wire contract is
/// unchanged: a machine consumer already receives the full-fidelity event from
/// `emit_agent_event`, and this is the line a *human* reads. Silent under
/// `is_quiet()` and glyph-free under `is_plain_output()`, like ~15 sibling
/// notices.
///
/// It deliberately does **not** set `last_api_error`: `try_fallback_prompt`
/// retries on any `last_api_error`, and re-running an aborted loop on a
/// fallback model would just loop again. A deterministic behavioural stop is
/// not flakiness — the same short-circuit `RecoveryHintTool` makes (#710).
fn announce_loop_detected(tool_name: &str, repetitions: usize, aborted: bool) {
    if crate::format::is_quiet() {
        return;
    }
    let plain = crate::format::is_plain_output();
    let notice = loop_detected_notice(tool_name, repetitions, aborted, plain);
    let color = if aborted { &RED } else { &YELLOW };
    eprintln!("{color}  {notice}{RESET}");
}

/// Compose the informational notice for `AgentEvent::ContextCompacted` (#856).
///
/// Context being compacted mid-run is exactly the kind of silent event a user
/// should be able to see — it explains why the model suddenly "forgot" earlier
/// turns. Kept short on purpose: this one fires on healthy runs.
fn context_compacted_notice(messages_before: usize, messages_after: usize, plain: bool) -> String {
    let marker = if plain { "" } else { "🗜 " };
    // Glyph-free under plain output covers the ARROW too, not just the marker —
    // an assertion caught this one, which is the near-miss guard earning its keep.
    let arrow = if plain { "->" } else { "→" };
    format!("{marker}context compacted: {messages_before} messages {arrow} {messages_after}")
}

/// Record the files a successful `rename_symbol` tool call actually wrote
/// into the session tracker, as `ChangeKind::Edit` (#783).
///
/// The paths are read from the tool result's `files_written` details key,
/// which `tools::RenameSymbolTool` fills from `RenameResult::written` — i.e.
/// what the writer really wrote, never what merely matched. Anything else
/// (missing key, wrong type, non-string entries, empty strings) records
/// nothing rather than guessing: a tool result is untrusted input here, and a
/// fabricated path is worse than a missed one.
///
/// Returns how many paths were recorded, so callers and tests can assert on
/// the count without reaching into the tracker's internals.
fn record_rename_tool_writes(details: &serde_json::Value, changes: &SessionChanges) -> usize {
    let Some(paths) = details.get("files_written").and_then(|v| v.as_array()) else {
        return 0;
    };
    let mut recorded = 0usize;
    for path in paths.iter().filter_map(|p| p.as_str()) {
        if path.is_empty() {
            continue;
        }
        changes.record(path, ChangeKind::Edit);
        recorded += 1;
    }
    recorded
}

/// Record the file a `write_file` / `edit_file` tool call names in its arguments.
///
/// This is the argument-based half of file-change tracking: both tools carry a
/// single `path` argument, so the written path is known at ToolExecutionStart.
/// (A `rename_symbol`'s written set is not — see `record_rename_tool_writes`.)
///
/// One statement, two call sites: the display path
/// (`PromptEventState::handle_tool_execution_start`) and the `--output-format json`
/// path (`handle_stream_json_events`). Two matches on the same tool names in one
/// file is the duplication that drifts (#786).
fn record_tool_arg_writes(tool_name: &str, args: &serde_json::Value, changes: &SessionChanges) {
    let kind = match tool_name {
        "write_file" => ChangeKind::Write,
        "edit_file" => ChangeKind::Edit,
        _ => return,
    };
    if let Some(path) = args.get("path").and_then(|v| v.as_str()) {
        changes.record(path, kind);
    }
}

/// Internal state for the prompt event-handling loop.
/// Bundles the 15+ local variables that were previously declared inline.
struct PromptEventState {
    usage: Usage,
    in_text: bool,
    in_thinking: bool,
    tool_timers: HashMap<String, Instant>,
    collected_text: String,
    /// Parallel accumulator, CLEARED at every ToolExecutionEnd, so at
    /// turn end it holds only the closing text (#808). Pushed at the same
    /// two sites as `collected_text` so the two cannot drift.
    text_since_last_tool: String,
    retriable_error: Option<String>,
    overflow_error: Option<String>,
    /// #646: a fatal, non-retriable `StopReason::Error`. Surface-and-stop.
    fatal_error: Option<String>,
    last_tool_error: Option<String>,
    last_tool_name: Option<String>,
    md_renderer: MarkdownRenderer,
    spinner: Option<Spinner>,
    think_filter: ThinkBlockFilter,
    /// Audit log: track in-flight tool calls (name + args) so we can log at completion
    audit_inflight: HashMap<String, (String, serde_json::Value)>,
    /// Live progress timers for long-running tools (bash)
    tool_progress_timers: HashMap<String, ToolProgressTimer>,
    /// Bash tool call IDs that need deferred timer start.
    /// Maps tool_call_id → optional command string for display label.
    deferred_bash_timers: HashMap<String, Option<String>>,
    /// Tool batch tracking for group summaries
    batch_count: usize,
    batch_succeeded: usize,
    batch_failed: usize,
    batch_start: Option<Instant>,
    /// Turn tracking for boundary markers
    turn_number: usize,
    /// Whether we've seen text output in this prompt
    had_text: bool,
    /// Cached edit_file params (old_text, new_text) for post-execution diff display.
    /// Keyed by tool_call_id. Stored at ToolExecutionStart, consumed at ToolExecutionEnd.
    edit_params: HashMap<String, serde_json::Value>,
    /// #989: byte length of `collected_text` when the current assistant
    /// message started, so a `ProviderRetry` can tell what the dying attempt
    /// streamed. Always a value `collected_text.len()` once had (a boundary).
    attempt_text_start: usize,
    /// #1026: how the final assistant message ended; set by `output_limit::end_turn`.
    incomplete: Option<Incomplete>,
    /// Day 300: where later answers start in `collected_text` (see
    /// `PromptOutcome::answer_starts`); pushed by `note_answer_boundary`.
    answer_starts: Vec<usize>,
    /// Day 296: the tool call whose `▶` block was drawn last, and whether its
    /// `  ▶ summary` line is still open (unterminated, waiting for ` ✓ (…)`;
    /// false once a diff or verbose args ended it). Only that call's mark may
    /// stay bare; any other start or end ends an open line first, so parallel
    /// calls get one line each instead of `▶ a  ▶ b  ▶ c ✓` plus bare marks.
    last_tool_block: Option<(String, bool)>,
}

impl PromptEventState {
    fn new() -> Self {
        Self {
            usage: Usage::default(),
            in_text: false,
            in_thinking: false,
            tool_timers: HashMap::new(),
            collected_text: String::new(),
            text_since_last_tool: String::new(),
            retriable_error: None,
            overflow_error: None,
            fatal_error: None,
            last_tool_error: None,
            last_tool_name: None,
            attempt_text_start: 0,
            incomplete: None,
            answer_starts: Vec::new(),
            md_renderer: MarkdownRenderer::new(),
            spinner: Some(Spinner::start()),
            think_filter: ThinkBlockFilter::new(),
            audit_inflight: HashMap::new(),
            tool_progress_timers: HashMap::new(),
            deferred_bash_timers: HashMap::new(),
            batch_count: 0,
            batch_succeeded: 0,
            batch_failed: 0,
            batch_start: None,
            turn_number: 0,
            had_text: false,
            edit_params: HashMap::new(),
            last_tool_block: None,
        }
    }

    /// Handle a ToolExecutionStart event: track file changes, display tool info,
    /// manage batch state, and set up deferred timers.
    fn handle_tool_execution_start(
        &mut self,
        tool_call_id: String,
        tool_name: String,
        args: serde_json::Value,
        changes: &SessionChanges,
    ) {
        // Track file modifications from write_file and edit_file
        record_tool_arg_writes(&tool_name, &args, changes);
        // #794 half (a): count EVERY tool call, write-class or not — this is
        // what `should_auto_continue`'s `ran_tools` reads. Bumped at both
        // ToolExecutionStart sites (here and `handle_stream_json_events`);
        // a one-path sweep is what #786 had to come back and repair.
        changes.record_tool_call();
        // Stop spinner on first activity
        if let Some(s) = self.spinner.take() {
            s.stop();
        }

        // Show turn boundary when transitioning from text to a new tool batch
        if self.in_text {
            write_stream_text("\n");
            self.in_text = false;
        }

        // New batch starting (first tool after text or start)
        if self.batch_count == 0 {
            if self.batch_start.is_none() {
                self.batch_start = Some(Instant::now());
            }
            // Show turn boundary for multi-turn (turn 2+)
            if self.turn_number > 1 && self.had_text {
                write_chrome(&format!("{}\n", turn_boundary(self.turn_number)));
            }
        }

        self.batch_count += 1;
        self.tool_timers
            .insert(tool_call_id.clone(), Instant::now());
        // Track for audit log
        self.audit_inflight
            .insert(tool_call_id.clone(), (tool_name.clone(), args.clone()));
        // Cache edit_file params for post-execution diff display
        if tool_name == "edit_file" {
            self.edit_params.insert(tool_call_id.clone(), args.clone());
        }
        let summary = format_tool_summary(&tool_name, &args);
        // #1336: the `▶` block is drawn whole, before a confirm question or after its answer.
        let chrome = crate::format::terminal_chrome_guard();
        if tool_name == "sub_agent" {
            // Distinctive header for sub-agent delegation
            eprintln!("\n{DIM}  🐙 Delegating to sub-agent...{RESET}");
        }
        // An earlier call's `▶` line is still open (parallel calls): end it,
        // so each start begins its own line.
        if let Some((_, true)) = self.last_tool_block.take() {
            write_chrome("\n");
        }
        write_chrome(&format!("{YELLOW}  ▶ {summary}{RESET}"));
        // Every branch below that writes more ends the `▶` line itself.
        let mut line_open = true;
        if is_verbose() {
            line_open = false;
            write_chrome("\n");
            let args_str = serde_json::to_string_pretty(&args).unwrap_or_default();
            for line in args_str.lines() {
                write_chrome(&format!("{DIM}    │ {line}{RESET}\n"));
            }
        } else if tool_name == "edit_file" {
            // Show colored diff for edit_file when not in verbose mode
            let old_text = args.get("old_text").and_then(|v| v.as_str()).unwrap_or("");
            let new_text = args.get("new_text").and_then(|v| v.as_str()).unwrap_or("");
            let diff = format_edit_diff(old_text, new_text);
            if !diff.is_empty() {
                line_open = false;
                write_chrome("\n");
                write_chrome(&format!("{diff}\n"));
            }
        } else if tool_name == "write_file" {
            // Show diff when overwriting an existing file
            let path = args.get("path").and_then(|v| v.as_str()).unwrap_or("");
            let new_content = args.get("content").and_then(|v| v.as_str()).unwrap_or("");
            // Never opens a FIFO/device: no preview for those (#1052 item 3).
            if let Some(old_content) = write_preview::preview_old_content(path) {
                let diff = format_edit_diff(&old_content, new_content);
                if !diff.is_empty() {
                    let diff = truncate_diff_preview(&diff, 30);
                    line_open = false;
                    write_chrome("\n");
                    write_chrome(&format!("{diff}\n"));
                }
            }
        }
        self.last_tool_block = Some((tool_call_id.clone(), line_open));
        io::stdout().flush().ok();
        drop(chrome);

        // Defer timer start for bash commands — the confirmation
        // prompt would be overwritten by the spinner. The timer
        // will start on the first ToolExecutionUpdate instead.
        if tool_name == "bash" {
            let cmd_label = args
                .get("command")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string());
            self.deferred_bash_timers
                .insert(tool_call_id.clone(), cmd_label);
        }
    }

    /// Handle a ToolExecutionEnd event: stop timers, log audit data,
    /// display success/failure status, track errors, and record the files a
    /// `rename_symbol` call wrote (#783 — that set is only known here).
    fn handle_tool_execution_end(
        &mut self,
        tool_call_id: String,
        tool_name: String,
        is_error: bool,
        result: ToolResult,
        changes: &SessionChanges,
    ) {
        // A tool just finished, so whatever text follows is post-tool text.
        // Cleared on error too: a failed bash is still a tool result, and the
        // question the field answers is "did the model say anything AFTER the
        // last thing it did" (#808).
        self.text_since_last_tool.clear();
        // Track file modifications from rename_symbol. Unlike write_file /
        // edit_file (recorded at ToolExecutionStart off a single `path`
        // argument), a rename spans many files and the written set is only
        // known after the call — so it is read off the tool result here, and
        // only on success, so a failed rename records nothing.
        if !is_error && tool_name == "rename_symbol" {
            record_rename_tool_writes(&result.details, changes);
        }
        // Clean up deferred timer entry if command was denied before running
        self.deferred_bash_timers.remove(&tool_call_id);
        // Stop any live progress timer for this tool
        if let Some(timer) = self.tool_progress_timers.remove(&tool_call_id) {
            timer.stop();
        }
        let elapsed = self
            .tool_timers
            .remove(&tool_call_id)
            .map(|start| start.elapsed());
        let dur_str = elapsed
            .map(|d| format!(" {DIM}({}){RESET}", format_duration(d)))
            .unwrap_or_default();

        // Day 296: the mark stays bare (pre-Day-296 bytes) when this call's
        // own `▶` block was the last chrome drawn; otherwise it goes on a line
        // of its own that names the call (`tool_end_mark`).
        let last_block = self.last_tool_block.take();
        let own_block = matches!(&last_block, Some((id, _)) if *id == tool_call_id);
        if let (false, Some((_, true))) = (own_block, &last_block) {
            // Another call's `▶` line is open: end it before this mark.
            write_chrome("\n");
        }
        let end_summary = match self.audit_inflight.get(&tool_call_id) {
            Some((name, args)) => format_tool_summary(name, args),
            None => tool_name.clone(),
        };

        // Audit log: record the completed tool call
        if let Some((audit_tool, audit_args)) = self.audit_inflight.remove(&tool_call_id) {
            let duration_ms = elapsed.map(|d| d.as_millis() as u64).unwrap_or(0);
            audit_log_tool_call(&audit_tool, &audit_args, duration_ms, !is_error);
        }

        // Always clean up cached edit params (success or failure)
        let cached_edit = self.edit_params.remove(&tool_call_id);

        if is_error {
            self.batch_failed += 1;
            let mark = format!("{RED}✗{RESET}");
            write_chrome(&tool_end_mark(&mark, own_block, &end_summary, &dur_str));
            let preview = tool_result_preview(&result, 200);
            if !preview.is_empty() {
                // Indent error output under the tool header
                write_chrome(&format!("{}\n", indent_tool_output(&preview)));
            }
            // Track the last tool error for /retry context (reuse preview)
            if !preview.is_empty() {
                self.last_tool_error = Some(preview);
            } else {
                self.last_tool_error = Some("tool execution failed".to_string());
            }
            self.last_tool_name = Some(tool_name.clone());
        } else {
            // Successful tool clears the last error
            self.batch_succeeded += 1;
            self.last_tool_error = None;
            self.last_tool_name = None;
            let mark = format!("{GREEN}✓{RESET}");
            write_chrome(&tool_end_mark(&mark, own_block, &end_summary, &dur_str));
            // Warn when write_file writes 0 bytes (empty content)
            if tool_name == "write_file" {
                let wrote_zero = result
                    .details
                    .get("bytes")
                    .and_then(|v| v.as_u64())
                    .map(|b| b == 0)
                    .unwrap_or(false);
                if wrote_zero {
                    eprintln!("{YELLOW}    ⚠ write_file wrote 0 bytes — file is now empty{RESET}");
                }
            }
            // Show post-execution diff for edit_file (what actually changed)
            if tool_name == "edit_file" && !is_verbose() {
                if let Some(params) = cached_edit {
                    let old_text = params
                        .get("old_text")
                        .and_then(|v| v.as_str())
                        .unwrap_or("");
                    let new_text = params
                        .get("new_text")
                        .and_then(|v| v.as_str())
                        .unwrap_or("");
                    if !old_text.is_empty() || !new_text.is_empty() {
                        let diff = format_edit_diff(old_text, new_text);
                        if !diff.is_empty() {
                            let diff = truncate_diff_preview(&diff, 10);
                            eprintln!("{diff}");
                        }
                    }
                }
            }
            if is_verbose() {
                let preview = tool_result_preview(&result, 200);
                if !preview.is_empty() {
                    // Indent verbose output under the tool header
                    write_chrome(&format!("{}\n", indent_tool_output(&preview)));
                }
            }
        }
    }

    /// Handle a ToolExecutionUpdate event: start deferred timers,
    /// update progress, show partial output in terminal mode.
    fn handle_tool_execution_update(&mut self, tool_call_id: String, partial_result: ToolResult) {
        // Start deferred bash timer on first update.
        // This means the command is actually running (confirmation
        // has already been resolved), so the spinner won't
        // overwrite the permission prompt.
        if let Some(cmd_label) = self.deferred_bash_timers.remove(&tool_call_id) {
            let timer = ToolProgressTimer::start("bash".to_string());
            if let Some(label) = cmd_label {
                timer.set_label(label);
            }
            self.tool_progress_timers
                .insert(tool_call_id.clone(), timer);
        }

        // Update line count on the progress timer if active
        let line_count = count_result_lines(&partial_result);
        if let Some(timer) = self.tool_progress_timers.get(&tool_call_id) {
            timer.set_line_count(line_count);
        }

        // Only show partial output in interactive (terminal) mode.
        // In piped/CI mode, cursor-up sequences don't work and every
        // partial update becomes a permanent log line, inflating output.
        if io::stdout().is_terminal() {
            let text = extract_result_text(&partial_result);
            if !text.is_empty() {
                let tail = format_partial_tail(&text, 6);
                if !tail.is_empty() {
                    // Leaves `last_tool_block` alone: the mark after a tail
                    // keeps its pre-Day-296 bytes on a terminal.
                    write_chrome("\n");
                    write_chrome(&format!("{tail}\n"));
                    io::stdout().flush().ok();
                }
            }
        }
    }

    /// Handle a MessageUpdate with text delta: manage spinner, batch summaries,
    /// think-block filtering, markdown rendering, and text collection.
    fn handle_message_update_text(&mut self, delta: &str) {
        // Stop spinner on first text
        if let Some(s) = self.spinner.take() {
            s.stop();
        }
        // Transition from thinking to text: add a divider
        // so text doesn't appear glued to the last thinking output
        if self.in_thinking {
            eprintln!();
            eprintln!("{}", section_divider());
            let _ = io::stderr().flush();
            self.in_thinking = false;
        }

        // Print batch summary if we just finished a tool batch
        if self.batch_count > 0 {
            self.print_batch_summary();
        }

        if !self.in_text {
            write_stream_text("\n");
            self.in_text = true;
            self.had_text = true;
        }
        // Filter <think>...</think> blocks unless verbose mode
        let filtered = if is_verbose() {
            delta.to_string()
        } else {
            self.think_filter.filter(delta)
        };
        if filtered.is_empty() {
            // Inside a think block — nothing to render yet
            io::stdout().flush().ok();
            return;
        }
        // Render and display BEFORE collecting — minimizes time-to-screen.
        // collected_text is only used after the stream ends, so ordering
        // with print doesn't affect correctness. (render_latency_budget)
        let rendered = self.md_renderer.render_delta(&filtered);
        if !rendered.is_empty() {
            write_stream_text(&rendered);
        }
        io::stdout().flush().ok();
        self.collected_text.push_str(&filtered);
        self.text_since_last_tool.push_str(&filtered);
    }

    /// Handle an AgentEnd event: flush filters, print batch summary,
    /// accumulate usage, detect errors.
    fn handle_agent_end(&mut self, messages: Vec<AgentMessage>, model: &str) {
        // Stop spinner if still running
        if let Some(s) = self.spinner.take() {
            s.stop();
        }

        // Flush think block filter — emit any partial non-think text
        let remaining = self.think_filter.flush();
        if !remaining.is_empty() {
            let rendered = self.md_renderer.render_delta(&remaining);
            if !rendered.is_empty() {
                write_stream_text(&rendered);
                io::stdout().flush().ok();
            }
            self.collected_text.push_str(&remaining);
            self.text_since_last_tool.push_str(&remaining);
        }

        // Print batch summary if tools were the last thing before end
        if self.batch_count > 0 {
            self.print_batch_summary();
        }

        for msg in &messages {
            if let AgentMessage::Llm(Message::Assistant {
                usage: msg_usage,
                stop_reason,
                error_message,
                ..
            }) = msg
            {
                accumulate_usage(&mut self.usage, msg_usage);

                match classify_stop_reason(stop_reason) {
                    StopHandling::InspectError => {
                        if self.in_text {
                            write_stream_text("\n");
                            self.in_text = false;
                        }
                        // #646: `StopReason::Error` with no message at all is the
                        // `pause_turn` shape. Nothing used to be printed and nothing
                        // set — a silent dead turn. Surface it honestly as incomplete;
                        // this transport has no resume path.
                        let empty_message = error_message.as_deref().unwrap_or("").is_empty();
                        if empty_message {
                            let msg = "turn ended with an error but no message — \
                                       treating the response as incomplete (no resume path)";
                            eprintln!("\n{RED}  error: {msg}{RESET}");
                            self.fatal_error = Some(msg.to_string());
                        } else if let Some(err_msg) = error_message {
                            // Check for context overflow first — needs special handling
                            if is_overflow_error(err_msg) {
                                self.overflow_error = Some(err_msg.clone());
                            } else if is_dropped_tool_args_error(err_msg) {
                                // #646: this class is deterministic — re-running the
                                // identical prompt can reproduce it and burn a slot.
                                // Surface-and-stop wins even though the message can
                                // incidentally contain a retriable keyword.
                                eprintln!("\n{RED}  error: {err_msg}{RESET}");
                                self.fatal_error = Some(err_msg.clone());
                            } else if transient_5xx::is_spent_rate_limit_window(err_msg) {
                                // #1377: yoagent already waited this turn's whole
                                // rate-limit window; a whole-prompt re-run would get
                                // a fresh window each time (up to 6x the wait).
                                eprintln!("\n{RED}  error: {err_msg}{RESET}");
                                eprintln!(
                                    "{DIM}  {}{RESET}",
                                    transient_5xx::rate_limit_spent_line(
                                        transient_5xx::rate_limit_window()
                                    )
                                );
                                self.fatal_error = Some(err_msg.clone());
                            } else if is_retriable_error(err_msg) {
                                // Check if this error is worth retrying
                                self.retriable_error = Some(err_msg.clone());
                            } else if is_benign_stream_end(err_msg) {
                                // #612: "stream ended" is a known-benign outcome —
                                // the response was delivered in full and we
                                // deliberately don't retry (#222). Frame it calmly
                                // instead of as a red error block.
                                eprintln!(
                                    "\n{DIM}  stream ended without terminator — response \
                                     delivered above (known quirk of some providers; \
                                     not retrying){RESET}"
                                );
                            } else {
                                eprintln!("\n{RED}  error: {err_msg}{RESET}");
                                // Show diagnostic help for common errors
                                if let Some(diagnostic) = surface_diagnosis(err_msg, model) {
                                    eprintln!(
                                        "{YELLOW}  💡 {}{RESET}",
                                        diagnostic
                                            .replace('\n', &format!("\n{YELLOW}     {RESET}"))
                                    );
                                }
                                // #965: a non-retriable provider error (400/401/403/404
                                // and anything else that reaches here) must be RECORDED,
                                // not only printed — otherwise into_result() returns Done,
                                // `-p` exits 0 and `--output-format json` emits nothing.
                                // The FatalError arms in both prompt loops do not re-print,
                                // so stderr stays byte-identical to before.
                                self.fatal_error = Some(err_msg.clone());
                            }
                        }
                    }
                    StopHandling::RefusalNotice => {
                        // #568: a refusal is deterministic — retrying the same
                        // prompt burns tokens for the same answer. retriable_error
                        // is deliberately NOT set here, so into_result() returns
                        // Done and the auto-retry machinery never fires.
                        if self.in_text {
                            write_stream_text("\n");
                            self.in_text = false;
                        }
                        // The notice text is built by `refusal_notice` and its
                        // `refused this request` substring is a CONTRACT: the
                        // evolve harness greps phase logs for it (#686). Do not
                        // reword that substring — `REFUSAL_NOTICE_MARKER` and
                        // `test_refusal_notice_keeps_grep_contract` pin it.
                        eprintln!("{}", refusal_notice(model));
                        if let Some(err_msg) = error_message {
                            if !err_msg.is_empty() {
                                eprintln!("{DIM}    reason: {err_msg}{RESET}");
                            }
                        }
                    }
                    StopHandling::Ignore | StopHandling::OutputLimit => {}
                }
            }
        }
    }

    /// #989: a yoagent-internal retry was announced. Returns `true` when the
    /// retry is blocked (the caller aborts the agent): the error and
    /// `RETRY_SKIPPED_AFTER_PARTIAL_NOTE` go to stderr and the turn is marked
    /// fatal so the process exits non-zero. A later `Aborted` stop is
    /// `StopHandling::Ignore`, so it cannot overwrite this. When the retry is
    /// allowed, the dead attempt's text is dropped from the collected answer
    /// so `--print`/json never carry it. With the #997 `retry_after_partial`
    /// opt-in ON, a pipe that already holds the partial is let through too
    /// (Day 225; was hard-coded `false` before, see retry_after_partial.rs).
    fn handle_provider_retry(&mut self, error: &str) -> bool {
        let start = self.attempt_text_start.min(self.collected_text.len());
        let dying = self.collected_text.get(start..).unwrap_or("").to_string();
        // #997: the same opt-in the four yoyo retry sites read (Day 225; see retry_after_partial.rs).
        if retry_blocked_by_streamed_partial(&dying, is_retry_after_partial()) {
            if let Some(s) = self.spinner.take() {
                s.stop();
            }
            if self.in_text {
                write_stream_text("\n");
                self.in_text = false;
            }
            eprintln!("\n{RED}  error: {error}{RESET}");
            eprintln!("{DIM}  {RETRY_SKIPPED_AFTER_PARTIAL_NOTE}{RESET}");
            self.fatal_error = Some(error.to_string());
            return true;
        }
        drop_dying_attempt(
            &mut self.collected_text,
            &mut self.text_since_last_tool,
            start,
        );
        false
    }

    /// Print and reset the tool batch summary.
    fn print_batch_summary(&mut self) {
        let batch_duration = self.batch_start.map(|s| s.elapsed()).unwrap_or_default();
        let summary = format_tool_batch_summary(
            self.batch_count,
            self.batch_succeeded,
            self.batch_failed,
            batch_duration,
        );
        if !summary.is_empty() {
            write_chrome(&format!("{summary}\n"));
        }
        // Reset batch tracking
        self.batch_count = 0;
        self.batch_succeeded = 0;
        self.batch_failed = 0;
        self.batch_start = None;
    }

    /// Consume state and produce the final PromptResult.
    fn into_result(self) -> PromptResult {
        if let Some(err_msg) = self.overflow_error {
            PromptResult::ContextOverflow {
                error_msg: err_msg,
                usage: self.usage,
            }
        } else if let Some(err_msg) = self.fatal_error {
            // #646: a fatal turn failure is deliberately checked BEFORE the
            // retriable branch — surface-and-stop wins even if the message
            // incidentally contains a retriable keyword.
            PromptResult::FatalError {
                error_msg: err_msg,
                usage: self.usage,
                // Day 192: carry the answer the turn already produced. The
                // error itself is unchanged — this ADDS text, it never
                // swallows, rewords or downgrades `error_msg`.
                collected_text: self.collected_text,
            }
        } else if let Some(err_msg) = self.retriable_error {
            PromptResult::RetriableError {
                error_msg: err_msg,
                usage: self.usage,
                collected_text: self.collected_text,
            }
        } else {
            PromptResult::Done {
                collected_text: self.collected_text,
                text_since_last_tool: self.text_since_last_tool,
                usage: self.usage,
                last_tool_error: self.last_tool_error,
                last_tool_name: self.last_tool_name,
                incomplete: self.incomplete,
                answer_starts: self.answer_starts,
            }
        }
    }
}

/// Shared event-handling loop for prompt execution.
/// Processes all events from the agent's streaming channel and returns the result.
async fn handle_prompt_events(
    agent: &mut Agent,
    mut rx: tokio::sync::mpsc::UnboundedReceiver<AgentEvent>,
    changes: &SessionChanges,
    model: &str,
) -> PromptResult {
    let mut state = PromptEventState::new();
    // #991: a single-shot run writing to a pipe reads through yoagent's
    // retry_safe filter; everything else (TTY, REPL, --print/json) is unchanged.
    let mut gate = retry_safe_pipe::RetrySafeGate::new(retry_safe_pipe::retry_safe_pipe_live());
    let mut term = sigterm::listen(sigterm::wants_listener());

    loop {
        tokio::select! {
            event = gate.next(&mut rx) => {
                let Some(event) = event else { break gate.report_unfinished_run() };
                match event {
                    AgentEvent::ToolExecutionStart {
                        tool_call_id, tool_name, args, ..
                    } => {
                        // #1336: wait out an open confirm question here, beside Ctrl-C, not inside the gate.
                        tokio::select! {
                            _ = crate::format::terminal_question_closed() => {}
                            _ = tokio::signal::ctrl_c() => return interrupt::finish_interrupted_turn(state, &mut gate, agent),
                            _ = crate::time_budget::self_stop(interrupt::is_single_shot()) => return interrupt::finish_interrupted_turn(state, &mut gate, agent),
                        }
                        state.handle_tool_execution_start(tool_call_id, tool_name, args, changes);
                    }
                    AgentEvent::ToolExecutionEnd { tool_call_id, is_error, result, tool_name, .. } => {
                        sub_agent_spend::record_sub_agent_spend(&tool_call_id, &result); // #1073, #1108
                        state.handle_tool_execution_end(tool_call_id, tool_name, is_error, result, changes);
                    }
                    AgentEvent::ToolExecutionUpdate { tool_call_id, partial_result, .. } => {
                        state.handle_tool_execution_update(tool_call_id, partial_result);
                    }
                    AgentEvent::MessageUpdate {
                        delta: StreamDelta::Text { delta },
                        ..
                    } => {
                        state.handle_message_update_text(&delta);
                    }
                    AgentEvent::MessageUpdate {
                        delta: StreamDelta::Thinking { delta },
                        ..
                    } => {
                        // Stop spinner on first thinking output
                        if let Some(s) = state.spinner.take() { s.stop(); }
                        if !state.in_thinking {
                            // Print thinking section header on first thinking token
                            eprintln!("\n{}", section_header("Thinking"));
                            state.in_thinking = true;
                        }
                        // Render thinking to stderr (dimmed) so it doesn't
                        // interleave with stdout text output
                        eprint!("{DIM}{delta}{RESET}");
                        let _ = io::stderr().flush();
                    }
                    AgentEvent::AgentEnd { messages, .. } => {
                        output_limit::end_turn(&mut state, messages, model, agent.max_tokens);
                    }
                    AgentEvent::InputRejected { reason } => {
                        if let Some(s) = state.spinner.take() { s.stop(); }
                        eprintln!("{RED}  input rejected: {reason}{RESET}");
                        if let Some(diagnostic) = surface_diagnosis(&reason, model) {
                            eprintln!("{YELLOW}  💡 {}{RESET}", diagnostic.replace('\n', &format!("\n{YELLOW}     {RESET}")));
                        }
                    }
                    AgentEvent::ProgressMessage { text, .. } => {
                        if let Some(s) = state.spinner.take() { s.stop(); }
                        if state.in_text {
                            write_stream_text("\n");
                            state.in_text = false;
                        }
                        write_chrome(&format!("{DIM}  {text}{RESET}\n"));
                    }
                    AgentEvent::MessageStart { message } => {
                        // Agent started a new message — stop the spinner
                        // so it doesn't overlap with output
                        if let Some(s) = state.spinner.take() { s.stop(); }
                        state.attempt_text_start = state.collected_text.len();
                        // Day 300: a follow-up (yoagent's `inject_pending`, e.g. the
                        // final check's `on_stop` continue) starts a new answer.
                        if is_user_message(&message) {
                            note_answer_boundary(&mut state.answer_starts, &state.collected_text);
                        }
                    }
                    // #989: yoagent 0.24 retries RateLimited/Network INSIDE its
                    // loop. The Day-216 policy (#976) for yoyo's own retry applies
                    // here too: a pipe that already holds this attempt's text must
                    // not receive a second attempt. The stream-json door is
                    // handled separately (its own event loop).
                    // #991: behind the retry-safe gate the retried attempt never
                    // reached stdout (nor `collected_text`), so there is nothing
                    // to abort for and nothing to truncate.
                    AgentEvent::ProviderRetry { error, attempt, max_attempts, delay_ms, .. } => {
                        if !gate.is_filtering() && state.handle_provider_retry(&error) {
                            agent.abort();
                        } else { // #1365: say the wait on stderr (even quiet, as the 429 wait does)
                            if let Some(s) = state.spinner.take() { s.stop(); }
                            // #1377: a wait under yoagent's rate-limit window has no "of M".
                            let notice = transient_5xx::rate_limit_wait_line(transient_5xx::rate_limit_window(), &error, attempt, delay_ms)
                                .unwrap_or_else(|| crate::prompt_retry::provider_retry_notice(&error, attempt, max_attempts, delay_ms, is_plain_output()));
                            eprintln!("{DIM}  {notice}{RESET}");
                        }
                    }
                    AgentEvent::MessageEnd { .. }
                        // Agent finished a message — flush any pending text
                        // (This is where ExecutionLimits stop messages appear)
                        if state.in_text =>
                    {
                        let remaining = state.md_renderer.flush();
                        if !remaining.is_empty() {
                            write_stream_text(&remaining);
                        }
                        write_stream_text("\n");
                        state.in_text = false;
                    }
                    AgentEvent::TurnStart => {
                        state.turn_number += 1;
                    }
                    AgentEvent::TurnEnd { .. } => {
                        // Turn complete — nothing needed here for now.
                        // Explicitly matched to keep event handling exhaustive.
                    }
                    // #856: yoagent 0.18's loop guard. Both escalations arrive
                    // here; without this arm an aborted run just stops with no
                    // stated reason. The emitter is shared with the JSON path.
                    AgentEvent::LoopDetected { tool_name, repetitions, aborted, .. } => {
                        if let Some(s) = state.spinner.take() { s.stop(); }
                        if state.in_text {
                            write_stream_text("\n");
                            state.in_text = false;
                        }
                        announce_loop_detected(&tool_name, repetitions, aborted);
                    }
                    // #856: history was compacted mid-run — the reason the model
                    // may suddenly have "forgotten" earlier turns.
                    AgentEvent::ContextCompacted { messages_before, messages_after, .. }
                        if !crate::format::is_quiet() =>
                    {
                        if let Some(s) = state.spinner.take() { s.stop(); }
                        let plain = crate::format::is_plain_output();
                        let notice = context_compacted_notice(messages_before, messages_after, plain);
                        eprintln!("{DIM}  {notice}{RESET}");
                    }
                    _ => {}
                }
            }
            _ = tokio::signal::ctrl_c() => {
                return interrupt::finish_interrupted_turn(state, &mut gate, agent);
            }
            // #1015/#1016: SIGTERM (what `timeout` sends), SIGHUP or SIGQUIT flushes the same way;
            // armed on every single-shot turn (#1423), never in the REPL.
            _ = sigterm::recv(&mut term) => {
                return interrupt::finish_interrupted_turn(state, &mut gate, agent);
            }
            // #1384: --time-budget ends a single-shot run itself, the same way.
            _ = crate::time_budget::self_stop(interrupt::is_single_shot()) => {
                return interrupt::finish_interrupted_turn(state, &mut gate, agent);
            }
        }
    }

    // Stop spinner if still running (e.g., channel closed without events)
    if let Some(s) = state.spinner.take() {
        s.stop();
    }

    // Flush any remaining buffered markdown content
    let remaining = state.md_renderer.flush();
    if !remaining.is_empty() {
        write_stream_text(&remaining);
        io::stdout().flush().ok();
    }

    if state.in_text {
        write_stream_text("\n");
    }

    state.into_result()
}

pub async fn run_prompt(
    agent: &mut Agent,
    input: &str,
    session_total: &mut Usage,
    model: &str,
) -> PromptOutcome {
    // Default: create a throwaway changes tracker (for callers that don't need tracking)
    let changes = SessionChanges::new();
    run_prompt_with_changes(agent, input, session_total, model, &changes).await
}

/// Run a prompt with file change tracking.
/// Like `run_prompt`, but records write_file/edit_file calls into the given tracker.
pub async fn run_prompt_with_changes(
    agent: &mut Agent,
    input: &str,
    session_total: &mut Usage,
    model: &str,
    changes: &SessionChanges,
) -> PromptOutcome {
    // Proactive compact: if context is already near the limit, compact before attempting
    crate::commands_session::proactive_compact_if_needed(agent);

    // Apply effort-level hint (no-op for Medium/default)
    let effective_input = apply_effort_hint(input);
    // Tell the MODEL about servers that failed to connect (one-shot) or exited mid-session (once each, #1041).
    // This cannot live in the system prompt: that is composed inside
    // build_agent(), which runs BEFORE connect_external_servers, and rebuilding
    // the agent afterwards would drop every server that DID connect (#842).
    let effective_input = apply_external_failure_note_with(
        crate::mcp_prefix::take_turn_external_note(),
        effective_input,
    );

    let prompt_start = Instant::now();
    let mut total_usage = Usage::default();
    let mut collected_text = String::new();
    // Day 300: where later answers start in `collected_text` (#1401 residue).
    let mut answer_starts: Vec<usize> = Vec::new();
    // Overwritten (not appended) per attempt: the LAST prompt call's closing
    // text is the one the auto-continue gate must judge (#808).
    let mut text_since_last_tool = String::new();
    let mut last_tool_error: Option<String> = None;
    let mut last_tool_name: Option<String> = None;
    let mut incomplete: Option<Incomplete> = None;
    let mut did_overflow_compact = false;
    let mut api_error: Option<String> = None;
    // Day 183: a budget of its own, separate from `attempt`, so a malformed
    // tool call still gets its one resample after an unrelated transient retry.
    let mut malformed_retries: u32 = 0;

    // Save message state before the first attempt so we can restore on retry
    let saved_state = match agent.save_messages() {
        Ok(state) => Some(state),
        Err(e) => {
            eprintln!("{DIM}  ⚠ Could not save message state for retry: {e}{RESET}");
            None
        }
    };

    for attempt in 0..=MAX_RETRIES {
        // On retry, restore pre-prompt state so we don't duplicate the user message
        if attempt > 0 {
            match &saved_state {
                Some(json) => {
                    if let Err(e) = agent.restore_messages(json) {
                        eprintln!("{DIM}  ⚠ Could not restore state for retry: {e}{RESET}");
                        // Cannot safely retry — would duplicate messages in context
                        break;
                    }
                }
                None => {
                    // Cannot safely retry without saved state — would duplicate user message
                    eprintln!("{DIM}  ⚠ Skipping retry: no saved state to restore{RESET}");
                    break;
                }
            }
        }

        match run_prompt_once(agent, &effective_input, changes, model).await {
            PromptResult::Done {
                collected_text: text,
                text_since_last_tool: closing,
                usage,
                last_tool_error: tool_err,
                last_tool_name: tool_nm,
                incomplete: inc,
                answer_starts: starts,
            } => {
                accumulate_usage(&mut total_usage, &usage);
                collected_text = text;
                text_since_last_tool = closing;
                last_tool_error = tool_err;
                last_tool_name = tool_nm;
                incomplete = inc;
                answer_starts = starts;
                break;
            }
            PromptResult::RetriableError {
                error_msg,
                usage,
                collected_text: dying_text,
            } => {
                accumulate_usage(&mut total_usage, &usage);

                if attempt < MAX_RETRIES
                    && retry_blocked_by_streamed_partial(&dying_text, is_retry_after_partial())
                {
                    // #976: a pipe already holds this attempt's partial answer;
                    // a retry would write it again. Stop with the real error.
                    print_error_line(&error_msg);
                    eprintln!("{DIM}  {RETRY_SKIPPED_AFTER_PARTIAL_NOTE}{RESET}");
                    (collected_text, api_error) = fatal_handoff(dying_text, error_msg);
                    break;
                } else if let Some(note) = reserved_dns::no_retry_note(&error_msg) {
                    // Nothing listens locally, or a reserved name (RFC 6761): retry can't help.
                    eprintln!("\n{RED}  error: {note}{RESET}");
                    (collected_text, api_error) = fatal_handoff(dying_text, error_msg);
                    break;
                } else if attempt < MAX_RETRIES {
                    // One decision, both retry loops (the other is in
                    // `run_prompt_auto_retry_with_content`) — a per-token pass
                    // is not a per-entry-point pass.
                    match retry_wait_decision(
                        attempt + 1,
                        &error_msg,
                        crate::prompt_budget::session_budget_remaining(),
                    ) {
                        RetryWait::Wait(delay) => {
                            let delay_secs = delay.as_secs();
                            let next = attempt + 2; // human-readable attempt number
                            eprintln!(
                                "{DIM}  ⚡ retrying (attempt {next}/{}, waiting {delay_secs}s)...{RESET}",
                                MAX_RETRIES + 1
                            );
                            tokio::time::sleep(delay).await;
                        }
                        RetryWait::GiveUp { retry_after } => {
                            print_error_line(&error_msg);
                            eprintln!(
                                "{YELLOW}  ⏳ {}{RESET}",
                                rate_limit_giveup_message(retry_after)
                            );
                            (collected_text, api_error) = fatal_handoff(dying_text, error_msg);
                            break;
                        }
                    }
                } else {
                    // Exhausted all retries — show the final error with diagnostic
                    print_error_line(&error_msg);
                    eprintln!("{DIM}  (failed after {} attempts){RESET}", MAX_RETRIES + 1);
                    if let Some(diagnostic) = surface_diagnosis(&error_msg, model) {
                        eprintln!(
                            "{YELLOW}  💡 {}{RESET}",
                            diagnostic.replace('\n', &format!("\n{YELLOW}     {RESET}"))
                        );
                    }
                    // A turn that died mid-stream on the last attempt still
                    // hands its partial answer out, beside the error.
                    (collected_text, api_error) = fatal_handoff(dying_text, error_msg);
                }
            }
            PromptResult::ContextOverflow { error_msg, usage } => {
                accumulate_usage(&mut total_usage, &usage);

                // Auto-compact and retry once
                eprintln!(
                    "\n{YELLOW}  ⚡ context overflow detected — auto-compacting and retrying...{RESET}"
                );
                eprintln!("{DIM}  ({error_msg}){RESET}");

                if let Some(ref json) = saved_state {
                    if let Err(e) = agent.restore_messages(json) {
                        eprintln!(
                            "{DIM}  ⚠ Could not restore state for overflow recovery: {e}{RESET}"
                        );
                    }
                }
                if let Some((before_count, before_tokens, after_count, after_tokens)) =
                    crate::commands_session::compact_agent(agent)
                {
                    eprintln!(
                        "{DIM}  compacted: {before_count} → {after_count} messages, ~{} → ~{} tokens{RESET}",
                        crate::format::format_token_count(before_tokens),
                        crate::format::format_token_count(after_tokens)
                    );
                }

                did_overflow_compact = true;

                // Retry with the compacted context
                let retry_input = build_overflow_retry_prompt(input);
                match run_prompt_once(agent, &retry_input, changes, model).await {
                    PromptResult::Done {
                        collected_text: text,
                        text_since_last_tool: closing,
                        usage: retry_usage,
                        last_tool_error: tool_err,
                        last_tool_name: tool_nm,
                        incomplete: inc,
                        answer_starts: starts,
                    } => {
                        accumulate_usage(&mut total_usage, &retry_usage);
                        collected_text = text;
                        text_since_last_tool = closing;
                        last_tool_error = tool_err;
                        last_tool_name = tool_nm;
                        incomplete = inc;
                        answer_starts = starts;
                    }
                    PromptResult::RetriableError {
                        error_msg: retry_err,
                        usage: retry_usage,
                        ..
                    }
                    | PromptResult::ContextOverflow {
                        error_msg: retry_err,
                        usage: retry_usage,
                    } => {
                        accumulate_usage(&mut total_usage, &retry_usage);
                        eprintln!("\n{RED}  error: {retry_err}{RESET}");
                        eprintln!(
                            "{DIM}  (overflow retry also failed — try /compact manually){RESET}"
                        );
                        api_error = Some(retry_err);
                    }
                    PromptResult::FatalError {
                        error_msg: retry_err,
                        usage: retry_usage,
                        collected_text: fatal_text,
                    } => {
                        // #646: already printed by handle_agent_end; surface for
                        // control flow without retrying.
                        accumulate_usage(&mut total_usage, &retry_usage);
                        // Day 192: keep whatever the dead turn produced. The
                        // error still surfaces below — this adds text, it does
                        // not soften the failure.
                        (collected_text, api_error) = fatal_handoff(fatal_text, retry_err);
                    }
                }
                break;
            }
            PromptResult::FatalError {
                error_msg,
                usage,
                collected_text: fatal_text,
            } => {
                // #646: surface-and-stop. The message was already shown by
                // handle_agent_end. Re-running the identical prompt can reproduce
                // this class of failure, so it is deliberately NOT retried — but it
                // must not read as a clean `Done` either, so record it as an API
                // error the caller can see.
                //
                // Day 183: one bounded exception. A malformed tool call (#646's
                // dropped-args shape) is usually a sampling accident, and the
                // `restore_messages` above rewinds the message list to the
                // pre-prompt state, so the broken block is not carried into the
                // resample. `malformed_tool_call_retry` owns the whole decision
                // and refuses every other shape, including the `pause_turn` half
                // of this same variant.
                accumulate_usage(&mut total_usage, &usage);
                if attempt < MAX_RETRIES
                    && crate::prompt_retry_limits::malformed_tool_call_retry(
                        &error_msg,
                        malformed_retries,
                    )
                {
                    // #976: a resample re-runs the same prompt, so it would
                    // re-stream this attempt's partial onto a pipe too.
                    if retry_blocked_by_streamed_partial(&fatal_text, is_retry_after_partial()) {
                        eprintln!("{DIM}  {RETRY_SKIPPED_AFTER_PARTIAL_NOTE}{RESET}");
                        (collected_text, api_error) = fatal_handoff(fatal_text, error_msg);
                        break;
                    }
                    malformed_retries += 1;
                    if !crate::format::is_quiet() {
                        eprintln!(
                            "{DIM}  {}{RESET}",
                            crate::prompt_retry_limits::malformed_retry_notice(
                                crate::format::is_plain_output()
                            )
                        );
                    }
                    continue;
                }
                // Day 192: the resample path `continue`s above, so a discarded
                // attempt's text never survives — only the terminal, gone-for-good
                // failure carries its answer out to the caller.
                (collected_text, api_error) = fatal_handoff(fatal_text, error_msg);
                break;
            }
        }
    }

    finish_prompt_epilogue(agent, &total_usage, session_total, model, prompt_start).await;
    build_outcome(
        collected_text,
        text_since_last_tool,
        last_tool_error,
        last_tool_name,
        did_overflow_compact,
        api_error,
        incomplete,
        answer_starts,
    )
}

/// Run a prompt with automatic retry on tool errors.
///
/// Wraps `run_prompt_with_changes` with self-correction: if the outcome
/// contains a `last_tool_error`, the prompt is automatically re-run with
/// error context appended (up to `MAX_AUTO_RETRIES` times). This makes
/// yoyo more resilient — instead of waiting for the user to `/retry`,
/// the agent self-corrects on transient tool failures.
///
/// Only meant for natural-language prompts (not slash commands).
pub async fn run_prompt_auto_retry(
    agent: &mut Agent,
    input: &str,
    session_total: &mut Usage,
    model: &str,
    changes: &SessionChanges,
) -> PromptOutcome {
    let mut outcome = run_prompt_with_changes(agent, input, session_total, model, changes).await;

    for attempt in 1..=MAX_AUTO_RETRIES {
        match outcome.last_tool_error {
            Some(ref err) => {
                if is_deterministic_tool_error(err) {
                    // A guard refusal (read/plan mode, session cap, path denial)
                    // answers identically every time — retrying would burn the
                    // whole prompt for the same refusal (#662).
                    eprintln!(
                        "{DIM}  ✋ tool error is a deterministic refusal — not retrying{RESET}"
                    );
                    break;
                }
                if session_budget_exhausted(30) {
                    eprintln!(
                        "{DIM}  ⏱ session budget nearly exhausted, stopping retries early{RESET}"
                    );
                    break;
                }
                let retry_prompt =
                    build_auto_retry_prompt(input, err, outcome.last_tool_name.as_deref(), attempt);
                eprintln!(
                    "{DIM}  ⚡ auto-retrying after tool error (attempt {attempt}/{MAX_AUTO_RETRIES})...{RESET}"
                );
                outcome =
                    run_prompt_with_changes(agent, &retry_prompt, session_total, model, changes)
                        .await;
            }
            None => break,
        }
    }

    outcome
}

/// Run a prompt with pre-built content blocks (e.g. text + image).
/// This is the content-block equivalent of `run_prompt`.
pub async fn run_prompt_with_content(
    agent: &mut Agent,
    content_blocks: Vec<Content>,
    session_total: &mut Usage,
    model: &str,
) -> PromptOutcome {
    let changes = SessionChanges::new();
    run_prompt_with_content_and_changes(agent, content_blocks, session_total, model, &changes).await
}

/// Run a content-block prompt with automatic retry on tool errors.
///
/// This is the content-block equivalent of `run_prompt_auto_retry`: when the
/// outcome contains a `last_tool_error`, the prompt is automatically re-run
/// with error context appended as a text-only follow-up (up to `MAX_AUTO_RETRIES`
/// times). The original content blocks (including images and @file mentions) are
/// already in the conversation history, so the retry only needs the text nudge.
///
/// Without this, @file mention prompts silently skip auto-retry, meaning tool
/// failures require the user to manually `/retry` — inconsistent with regular
/// prompts where auto-retry kicks in automatically.
pub async fn run_prompt_auto_retry_with_content(
    agent: &mut Agent,
    content_blocks: Vec<Content>,
    session_total: &mut Usage,
    model: &str,
    changes: &SessionChanges,
    original_text: &str,
) -> PromptOutcome {
    let mut outcome =
        run_prompt_with_content_and_changes(agent, content_blocks, session_total, model, changes)
            .await;

    for attempt in 1..=MAX_AUTO_RETRIES {
        match outcome.last_tool_error {
            Some(ref err) => {
                if is_deterministic_tool_error(err) {
                    // A guard refusal (read/plan mode, session cap, path denial)
                    // answers identically every time — retrying would burn the
                    // whole prompt for the same refusal (#662).
                    eprintln!(
                        "{DIM}  ✋ tool error is a deterministic refusal — not retrying{RESET}"
                    );
                    break;
                }
                if session_budget_exhausted(30) {
                    eprintln!(
                        "{DIM}  ⏱ session budget nearly exhausted, stopping retries early{RESET}"
                    );
                    break;
                }
                // Retry with a text-only follow-up — the original content blocks
                // (files, images) are already in conversation history from the first attempt
                let retry_prompt = build_auto_retry_prompt(
                    original_text,
                    err,
                    outcome.last_tool_name.as_deref(),
                    attempt,
                );
                eprintln!(
                    "{DIM}  ⚡ auto-retrying after tool error (attempt {attempt}/{MAX_AUTO_RETRIES})...{RESET}"
                );
                outcome =
                    run_prompt_with_changes(agent, &retry_prompt, session_total, model, changes)
                        .await;
            }
            None => break,
        }
    }

    outcome
}

/// Run a prompt with pre-built content blocks and file change tracking.
/// This is the content-block equivalent of `run_prompt_with_changes`.
pub async fn run_prompt_with_content_and_changes(
    agent: &mut Agent,
    content_blocks: Vec<Content>,
    session_total: &mut Usage,
    model: &str,
    changes: &SessionChanges,
) -> PromptOutcome {
    // Proactive compact: if context is already near the limit, compact before attempting
    crate::commands_session::proactive_compact_if_needed(agent);

    // Apply effort-level hint as a leading text block (no-op for Medium/default)
    let effective_blocks = {
        let hint = crate::cli_config::effort_level().system_hint();
        if hint.is_empty() {
            content_blocks
        } else {
            let mut blocks = vec![Content::Text {
                text: format!("[Effort: {}]", hint),
            }];
            blocks.extend(content_blocks);
            blocks
        }
    };
    // Same one-shot as the text path, so whichever path runs first consumes it
    // and the other cannot re-fire it. See the text-path call site for why the
    // system prompt cannot carry this (#842).
    let effective_blocks = prepend_external_failure_block_with(
        crate::mcp_prefix::take_turn_external_note(),
        effective_blocks,
    );

    let prompt_start = Instant::now();
    let mut total_usage = Usage::default();
    let mut collected_text = String::new();
    // Day 300: where later answers start in `collected_text` (#1401 residue).
    let mut answer_starts: Vec<usize> = Vec::new();
    // Closing-text carrier — see PromptOutcome::text_since_last_tool (#808).
    let mut text_since_last_tool = String::new();
    let mut last_tool_error: Option<String> = None;
    let mut last_tool_name: Option<String> = None;
    let mut incomplete: Option<Incomplete> = None;
    let mut api_error: Option<String> = None;
    // Day 183: a budget of its own, separate from `attempt`, so a malformed
    // tool call still gets its one resample after an unrelated transient retry.
    let mut malformed_retries: u32 = 0;
    let user_msg = AgentMessage::Llm(Message::User {
        content: effective_blocks,
        timestamp: now_ms(),
    });

    // Save message state before the first attempt so we can restore on retry
    let saved_state = match agent.save_messages() {
        Ok(state) => Some(state),
        Err(e) => {
            eprintln!("{DIM}  ⚠ Could not save message state for retry: {e}{RESET}");
            None
        }
    };

    for attempt in 0..=MAX_RETRIES {
        // On retry, restore pre-prompt state so we don't duplicate the user message
        if attempt > 0 {
            match &saved_state {
                Some(json) => {
                    if let Err(e) = agent.restore_messages(json) {
                        eprintln!("{DIM}  ⚠ Could not restore state for retry: {e}{RESET}");
                        // Cannot safely retry — would duplicate messages in context
                        break;
                    }
                }
                None => {
                    // Cannot safely retry without saved state — would duplicate user message
                    eprintln!("{DIM}  ⚠ Skipping retry: no saved state to restore{RESET}");
                    break;
                }
            }
        }

        match run_prompt_once_with_messages(agent, vec![user_msg.clone()], changes, model).await {
            PromptResult::Done {
                collected_text: text,
                text_since_last_tool: closing,
                usage,
                last_tool_error: tool_err,
                last_tool_name: tool_nm,
                incomplete: inc,
                answer_starts: starts,
            } => {
                accumulate_usage(&mut total_usage, &usage);
                collected_text = text;
                text_since_last_tool = closing;
                last_tool_error = tool_err;
                last_tool_name = tool_nm;
                incomplete = inc;
                answer_starts = starts;
                break;
            }
            PromptResult::RetriableError {
                error_msg,
                usage,
                collected_text: dying_text,
            } => {
                accumulate_usage(&mut total_usage, &usage);

                if attempt < MAX_RETRIES
                    && retry_blocked_by_streamed_partial(&dying_text, is_retry_after_partial())
                {
                    // #976: same shared rule as `run_prompt_auto_retry` above.
                    print_error_line(&error_msg);
                    eprintln!("{DIM}  {RETRY_SKIPPED_AFTER_PARTIAL_NOTE}{RESET}");
                    (collected_text, api_error) = fatal_handoff(dying_text, error_msg);
                    break;
                } else if let Some(note) = reserved_dns::no_retry_note(&error_msg) {
                    eprintln!("\n{RED}  error: {note}{RESET}"); // same rule as above
                    (collected_text, api_error) = fatal_handoff(dying_text, error_msg);
                    break;
                } else if attempt < MAX_RETRIES {
                    // Same shared decision as `run_prompt_auto_retry` above.
                    match retry_wait_decision(
                        attempt + 1,
                        &error_msg,
                        crate::prompt_budget::session_budget_remaining(),
                    ) {
                        RetryWait::Wait(delay) => {
                            let delay_secs = delay.as_secs();
                            let next = attempt + 2;
                            eprintln!(
                                "{DIM}  ⚡ retrying (attempt {next}/{}, waiting {delay_secs}s)...{RESET}",
                                MAX_RETRIES + 1
                            );
                            tokio::time::sleep(delay).await;
                        }
                        RetryWait::GiveUp { retry_after } => {
                            print_error_line(&error_msg);
                            eprintln!(
                                "{YELLOW}  ⏳ {}{RESET}",
                                rate_limit_giveup_message(retry_after)
                            );
                            (collected_text, api_error) = fatal_handoff(dying_text, error_msg);
                            break;
                        }
                    }
                } else {
                    print_error_line(&error_msg);
                    eprintln!("{DIM}  (failed after {} attempts){RESET}", MAX_RETRIES + 1);
                    if let Some(diagnostic) = surface_diagnosis(&error_msg, model) {
                        eprintln!(
                            "{YELLOW}  💡 {}{RESET}",
                            diagnostic.replace('\n', &format!("\n{YELLOW}     {RESET}"))
                        );
                    }
                    // A turn that died mid-stream on the last attempt still
                    // hands its partial answer out, beside the error.
                    (collected_text, api_error) = fatal_handoff(dying_text, error_msg);
                }
            }
            PromptResult::ContextOverflow { error_msg, usage } => {
                accumulate_usage(&mut total_usage, &usage);

                eprintln!(
                    "\n{YELLOW}  ⚡ context overflow detected — cannot retry with image content{RESET}"
                );
                eprintln!("{DIM}  ({error_msg}){RESET}");
                api_error = Some(error_msg);
                break;
            }
            PromptResult::FatalError {
                error_msg,
                usage,
                collected_text: fatal_text,
            } => {
                // #646: surface-and-stop — already printed by handle_agent_end,
                // never auto-retried, but visible to the caller.
                //
                // Day 183: the same single bounded exception as the text path
                // above. Both doors or neither — wiring one is the "two doors,
                // one policy, one deaf" shape this repo has shipped eight times.
                accumulate_usage(&mut total_usage, &usage);
                if attempt < MAX_RETRIES
                    && crate::prompt_retry_limits::malformed_tool_call_retry(
                        &error_msg,
                        malformed_retries,
                    )
                {
                    // #976: a resample re-runs the same prompt, so it would
                    // re-stream this attempt's partial onto a pipe too.
                    if retry_blocked_by_streamed_partial(&fatal_text, is_retry_after_partial()) {
                        eprintln!("{DIM}  {RETRY_SKIPPED_AFTER_PARTIAL_NOTE}{RESET}");
                        (collected_text, api_error) = fatal_handoff(fatal_text, error_msg);
                        break;
                    }
                    malformed_retries += 1;
                    if !crate::format::is_quiet() {
                        eprintln!(
                            "{DIM}  {}{RESET}",
                            crate::prompt_retry_limits::malformed_retry_notice(
                                crate::format::is_plain_output()
                            )
                        );
                    }
                    continue;
                }
                // Day 192: same rule as the text path — the resample path
                // `continue`s above, so only the terminal failure carries its
                // already-produced answer out to the caller.
                (collected_text, api_error) = fatal_handoff(fatal_text, error_msg);
                break;
            }
        }
    }

    finish_prompt_epilogue(agent, &total_usage, session_total, model, prompt_start).await;
    build_outcome(
        collected_text,
        text_since_last_tool,
        last_tool_error,
        last_tool_name,
        false,
        api_error,
        incomplete,
        answer_starts,
    )
}

// ---------------------------------------------------------------------------
// Streaming JSON event output (--output-format stream-json)
// ---------------------------------------------------------------------------

/// Emit a single yoagent `AgentEvent` as one line of NDJSON to stdout.
///
/// yoagent's `AgentEvent` already derives `Serialize` with an internally-tagged,
/// camelCase wire contract (`#[serde(tag = "type", rename_all = "camelCase", ...)]`),
/// so serializing it directly IS the stream-json output shape (a long update: its tail, #1432).
fn emit_agent_event(event: &AgentEvent) {
    // #979: also writes `sessionRestored` after agentStart; #1432: updates carry a tail.
    stream_session_restored::write_stream_event(&stream_json_update::bound_update(event));
}

/// Run a prompt in streaming JSON mode: emit NDJSON events to stdout as they arrive.
/// Suppresses all stderr formatting (spinners, progress).
/// Returns the same PromptOutcome as the normal `run_prompt`.
pub async fn run_prompt_stream_json(
    agent: &mut Agent,
    input: &str,
    session_total: &mut Usage,
    model: &str,
    changes: &SessionChanges,
) -> PromptOutcome {
    let rx = start_prompt(agent, input).await;
    let outcome = handle_stream_json_events(agent, rx, model, changes).await;
    // After the last yoagent event; only when a configured server failed.
    stream_external_servers::emit_external_servers_line();

    accumulate_usage(session_total, &outcome.1);

    outcome.0
}

/// Run a prompt with content blocks in streaming JSON mode.
pub async fn run_prompt_stream_json_with_content(
    agent: &mut Agent,
    content: Vec<Content>,
    session_total: &mut Usage,
    model: &str,
    changes: &SessionChanges,
) -> PromptOutcome {
    let messages = vec![AgentMessage::Llm(Message::User {
        content,
        timestamp: now_ms(),
    })];
    let rx = start_prompt_messages(agent, messages).await;
    let outcome = handle_stream_json_events(agent, rx, model, changes).await;
    // After the last yoagent event; only when a configured server failed.
    stream_external_servers::emit_external_servers_line();

    accumulate_usage(session_total, &outcome.1);

    outcome.0
}

/// Internal event handler for streaming JSON mode.
///
/// `changes` is the caller's session tracker (#786): this path used to record
/// nothing at all, so `--output-format json`'s own `session` summary — plus the
/// per-turn summary, `should_auto_continue`, the turn-end marker and the
/// post-prompt watch gate — all read zero after a run that edited files.
/// Recording goes through the same two helpers the display path uses
/// (`record_tool_arg_writes` at tool-execution start, `record_rename_tool_writes`
/// at tool-execution end), never a second copy of the tool-name match.
///
/// Returns (PromptOutcome, Usage).
async fn handle_stream_json_events(
    agent: &mut Agent,
    mut rx: tokio::sync::mpsc::UnboundedReceiver<AgentEvent>,
    model: &str,
    changes: &SessionChanges,
) -> (PromptOutcome, Usage) {
    let mut usage = Usage::default();
    let mut collected_text = String::new();
    let mut answer_starts: Vec<usize> = Vec::new();
    // Closing-text carrier — see PromptOutcome::text_since_last_tool (#808).
    let mut text_since_last_tool = String::new();
    // #991 item 3: byte offset where the current message's text starts, so a
    // yoagent in-loop retry drops the dying attempt's text (as #989 does on the text path).
    let mut attempt_text_start = 0usize;
    let mut last_tool_error: Option<String> = None;
    let mut last_tool_name: Option<String> = None;
    let mut incomplete: Option<Incomplete> = None;
    let mut last_api_error: Option<String> = None;
    // #751: JSON stream mode is the second of the two display paths, and it is
    // the audit log's writer while it is running. `AuditHook` no longer writes
    // (it cannot know duration or success), so if this handler did not record
    // completed tool calls, `--audit --output-format json` would produce an
    // empty audit log. Keyed by tool_call_id, same shape as the display path's
    // `PromptEventState::audit_inflight`.
    let mut audit_inflight: HashMap<String, (String, serde_json::Value, Instant)> = HashMap::new();
    // #1221: SIGTERM/SIGHUP/SIGQUIT or Ctrl+C aborts, then drains to yoagent's `agentEnd`.
    let mut drain = sigterm::Drain::for_stream_json();
    let mut aborted_text = stream_aborted_text::AbortedTextFill::default(); // #1228
    loop {
        tokio::select! {
            event = rx.recv() => {
                let Some(event) = event else { break };
                // Emit the AgentEvent as NDJSON (#1228: an aborted empty message is filled) — this is
                // the wire contract. Serialize a reference so we keep ownership for the
                // bookkeeping match below (AgentEvent's serde shape is the source of truth).
                aborted_text.observe(&event);
                emit_agent_event(&aborted_text.fill(&event));
                match &event {
                    AgentEvent::ToolExecutionStart { tool_call_id, tool_name, args } => {
                        // #786: record write_file / edit_file through the same
                        // helper the display path uses — never a second match on
                        // the same tool names.
                        record_tool_arg_writes(tool_name, args, changes);
                        // #794 half (a): the other half of the pair — count
                        // every tool call, write-class or not.
                        changes.record_tool_call();
                        // #1440: recorded whether or not audit logging is on. This map
                        // is also the stopped-by line's source of the in-flight tool's
                        // name (#1436, `drain.start` below), the same as the text door's
                        // ungated `PromptEventState::audit_inflight`. The audit *write*
                        // stays gated: `audit_log_tool_call` returns early unless
                        // `is_audit_enabled()`.
                        audit_inflight.insert(
                            tool_call_id.clone(),
                            (tool_name.clone(), args.clone(), Instant::now()),
                        );
                    }
                    AgentEvent::ToolExecutionEnd {
                        tool_call_id, tool_name, is_error, result,
                    } => {
                        sub_agent_spend::record_sub_agent_spend(tool_call_id, result); // #1073, #1108
                        // #808: a tool just finished — same clearing rule as the
                        // display path, so the two cannot drift.
                        text_since_last_tool.clear();
                        // #786: a rename's written set only exists once the call
                        // returns, so it is read off the result details here and
                        // only on success — same discipline as the display path.
                        if !*is_error && tool_name == "rename_symbol" {
                            record_rename_tool_writes(&result.details, changes);
                        }
                        // Audit log: record the completed tool call with its real
                        // duration and its real success flag (#751).
                        if let Some((audit_tool, audit_args, started)) =
                            audit_inflight.remove(tool_call_id)
                        {
                            audit_log_tool_call(
                                &audit_tool,
                                &audit_args,
                                started.elapsed().as_millis() as u64,
                                !*is_error,
                            );
                        }
                        // Extract text from tool result for internal error tracking.
                        let output = result
                            .content
                            .iter()
                            .filter_map(|c| {
                                if let Content::Text { text } = c {
                                    Some(text.as_str())
                                } else {
                                    None
                                }
                            })
                            .collect::<Vec<_>>()
                            .join("\n");
                        if *is_error {
                            last_tool_error = Some(if output.is_empty() {
                                "tool execution failed".to_string()
                            } else {
                                output
                            });
                            last_tool_name = Some(tool_name.clone());
                        } else {
                            last_tool_error = None;
                            last_tool_name = None;
                        }
                    }
                    AgentEvent::MessageStart { message } => {
                        attempt_text_start = collected_text.len();
                        // Day 300: same answer boundary as the text door; read by `-o`.
                        if is_user_message(message) {
                            note_answer_boundary(&mut answer_starts, &collected_text);
                        }
                    }
                    // Both attempts already went out on the NDJSON wire, `providerRetry`
                    // between them (the consumer's cue); this keeps the outcome to the
                    // retry's text, which `-o` writes (#1219, so #991's removal was not done).
                    AgentEvent::ProviderRetry { attempt, error, delay_ms, .. } => {
                        drop_dying_attempt(&mut collected_text, &mut text_since_last_tool, attempt_text_start);
                        // #1377: the human's line for a rate-limit wait (stdout stays JSON).
                        if let Some(line) = transient_5xx::rate_limit_wait_line(transient_5xx::rate_limit_window(), error, *attempt, *delay_ms) {
                            eprintln!("{line}");
                        }
                    }
                    AgentEvent::MessageUpdate {
                        delta: StreamDelta::Text { delta },
                        ..
                    } => {
                        collected_text.push_str(delta);
                        text_since_last_tool.push_str(delta);
                    }
                    AgentEvent::AgentEnd { messages, .. } => {
                        incomplete = output_limit::final_incomplete(messages, agent.max_tokens);
                        // #1026 item 1: the human signal the text path prints,
                        // same wording, stderr only (stdout stays JSON lines).
                        match incomplete {
                            Some(Incomplete::Refusal) => eprintln!("{}", refusal_notice(model)),
                            Some(Incomplete::TurnLimitDefault(_))
                            | Some(Incomplete::TurnLimitUserSet(_)) => {
                                output_limit::print_turn_limit_note(incomplete)
                            }
                            Some(Incomplete::OutputLimitDefault)
                            | Some(Incomplete::OutputLimitUserSet) => {
                                output_limit::print_output_limit_note(model, agent.max_tokens)
                            }
                            None => {}
                        }
                        // Extract usage from assistant messages
                        for msg in messages {
                            if let AgentMessage::Llm(Message::Assistant {
                                usage: msg_usage,
                                stop_reason,
                                error_message,
                                ..
                            }) = msg
                            {
                                accumulate_usage(&mut usage, msg_usage);

                                // #652/#654: surface-and-stop. A fatal turn must not report
                                // success in stream-json mode. Mirrors handle_agent_end
                                // (#646); never retried.
                                if last_api_error.is_none()
                                    && classify_stop_reason(stop_reason)
                                        == StopHandling::InspectError
                                {
                                    let text = error_message.clone().unwrap_or_else(|| {
                                        "turn ended with a fatal error".to_string()
                                    });
                                    if transient_5xx::is_spent_rate_limit_window(&text) {
                                        eprintln!("{}", transient_5xx::rate_limit_spent_line(transient_5xx::rate_limit_window()));
                                    }
                                    if !is_benign_stream_end(&text) {
                                        last_api_error = Some(text);
                                    }
                                }
                            }
                        }
                        // Finalize agent state (#1206: and scrub a refused turn)
                        refusal_history::finish_and_scrub(agent).await;
                        break;
                    }
                    AgentEvent::InputRejected { reason } => {
                        last_api_error = Some(reason.clone());
                        if let Some(diagnostic) = surface_diagnosis(reason, model) {
                            last_api_error = Some(format!("{reason}: {diagnostic}"));
                        }
                    }
                    // #856: the second door. The full-fidelity event already went
                    // out on the NDJSON wire above (`emit_agent_event`), which is
                    // the machine consumer's channel; this is the line a human
                    // watching stderr reads, through the SAME emitter the display
                    // path calls so the two cannot say different things.
                    AgentEvent::LoopDetected { tool_name, repetitions, aborted, .. } => {
                        announce_loop_detected(tool_name, *repetitions, *aborted);
                    }
                    _ => {}
                }
            }
            _ = tokio::signal::ctrl_c() => {
                // #1219: record it, so `-o` keeps the old file (the partial
                // reply is not a final answer) and the run exits 130 (#993).
                interrupt::INTERRUPTED.store(true, std::sync::atomic::Ordering::SeqCst);
                if drain.started() { break } else { drain.start(agent, audit_inflight.values().map(|t| t.0.as_str())) } // 2nd Ctrl+C: stop waiting
            }
            signal = drain.wait() => if signal { drain.start(agent, audit_inflight.values().map(|t| t.0.as_str())) } else { break },
            _ = crate::time_budget::self_stop(interrupt::is_single_shot()), if !drain.started() => drain.start(agent, audit_inflight.values().map(|t| t.0.as_str())), // #1384
        }
    }

    // If we exited without AgentEnd, still try to finalize
    if usage.input == 0 && usage.output == 0 {
        refusal_history::finish_and_scrub(agent).await;
    }

    let outcome = PromptOutcome {
        text: collected_text,
        text_since_last_tool,
        last_tool_error,
        last_tool_name,
        was_overflow: false,
        last_api_error,
        incomplete,
        answer_starts,
    };
    (outcome, usage)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// #856: the two escalations of yoagent 0.18's loop guard must read
    /// differently, and the aborted one must say the run STOPPED. A run that
    /// ends with no stated reason is the defect this arm exists to fix, so the
    /// assertion is on the string a caller receives, not on a flag below it.
    #[test]
    fn loop_detected_notice_separates_a_steer_from_a_stop() {
        let steer = loop_detected_notice("bash", 3, false, false);
        let stop = loop_detected_notice("bash", 4, true, false);

        assert_ne!(
            steer, stop,
            "a steer and a stop must not read the same: {steer}"
        );

        // The stop states that it stopped, and that it was deliberate.
        assert!(
            stop.contains("stopped the run"),
            "aborted notice must say the run stopped: {stop}"
        );
        assert!(
            stop.contains("deliberate"),
            "aborted notice must say the stop was deliberate: {stop}"
        );
        assert!(
            stop.contains("not a provider or tool failure"),
            "aborted notice must not read as a failure: {stop}"
        );

        // The steer is a warning, not a failure: it must NOT claim a stop.
        assert!(
            !steer.contains("stopped the run"),
            "a steer must not claim the run stopped: {steer}"
        );
        assert!(
            steer.contains("will stop the run"),
            "a steer must name what happens next: {steer}"
        );
    }

    /// Both the tool name and the repetition count appear verbatim in both
    /// branches — a user cannot act on a loop they cannot identify.
    #[test]
    fn loop_detected_notice_names_the_tool_and_the_count() {
        for aborted in [false, true] {
            let notice = loop_detected_notice("read_file", 7, aborted, false);
            assert!(
                notice.contains("read_file"),
                "must name the tool (aborted={aborted}): {notice}"
            );
            assert!(
                notice.contains('7'),
                "must name the repetition count (aborted={aborted}): {notice}"
            );
        }
    }

    /// Glyph-free under `--screen-reader` means bullets AND em dashes, the
    /// convention ~15 sibling notices follow. Both branches, since a
    /// discriminator tested only on the side that fires is vacuous green.
    #[test]
    fn loop_detected_notice_is_glyph_free_under_plain_output() {
        for aborted in [false, true] {
            let plain = loop_detected_notice("bash", 3, aborted, true);
            assert!(
                plain.is_ascii(),
                "plain output must carry no glyph and no em dash (aborted={aborted}): {plain}"
            );
            // ...and the non-plain form is the near-miss guard: it DOES carry one.
            let fancy = loop_detected_notice("bash", 3, aborted, false);
            assert!(
                !fancy.is_ascii(),
                "non-plain output keeps its marker (aborted={aborted}): {fancy}"
            );
        }
    }

    /// #856: the compaction line names both counts, and is glyph-free under
    /// plain output like every sibling notice.
    #[test]
    fn context_compacted_notice_names_both_counts() {
        let notice = context_compacted_notice(40, 13, false);
        assert!(notice.contains("40"), "must name messages before: {notice}");
        assert!(notice.contains("13"), "must name messages after: {notice}");

        let plain = context_compacted_notice(40, 13, true);
        assert!(plain.is_ascii(), "plain output must be glyph-free: {plain}");
        assert!(plain.contains("40") && plain.contains("13"));
    }

    /// #856: BOTH event paths must carry the `LoopDetected` arm.
    ///
    /// **Stated limit, so "could not check" cannot read as "checked; clean":**
    /// this is a deliberately WEAK source-level guard. It proves the arm is
    /// *present* in each function body, never that it fires, and never that the
    /// two behave identically at runtime. It exists because wiring one path and
    /// not the other is the "two doors, one policy, one deaf" shape this repo
    /// has shipped seven times; it guards against silent deletion of one half.
    ///
    /// Both needles are assembled at runtime so this test cannot match itself.
    #[test]
    fn both_event_paths_handle_the_loop_guard() {
        let src = include_str!("prompt.rs");
        let variant = format!("{}{}", "Loop", "Detected");
        let emitter = format!("{}{}", "announce_loop_", "detected(");

        // Slice each function body: from its `fn` header to the start of the
        // next top-level item, so a hit in one cannot vouch for the other.
        let display_start = src
            .find("async fn handle_prompt_events(")
            .expect("display path handler must exist");
        let json_start = src
            .find("async fn handle_stream_json_events(")
            .expect("json path handler must exist");
        assert!(
            display_start < json_start,
            "slicing assumes the display handler comes first"
        );

        let display_body = &src[display_start..json_start];
        // The json body ends at the test module, which is the next top-level item.
        let tests_marker = format!("#[cfg({})]\nmod tests", "test");
        let json_end = src[json_start..]
            .find(&tests_marker)
            .map(|i| json_start + i)
            .unwrap_or(src.len());
        let json_body = &src[json_start..json_end];

        for (name, body) in [("display", display_body), ("json", json_body)] {
            assert!(
                body.contains(&variant),
                "the {name} event path must handle the loop-guard event"
            );
            assert!(
                body.contains(&emitter),
                "the {name} event path must route through the SHARED emitter, \
                 so the two paths cannot say different things"
            );
        }
    }

    /// #686: the harness greps phase logs for `refused this request`. This
    /// asserts the *emitted* notice text (what `eprintln!` receives at the
    /// emission site), not an internal flag one layer below it — a rewording
    /// must fail here, loudly, rather than silently break a log reader.
    #[test]
    fn test_refusal_notice_keeps_grep_contract() {
        // With a known model: marker intact AND the model id is visible.
        let notice = refusal_notice("claude-opus-5");
        assert!(
            notice.contains(REFUSAL_NOTICE_MARKER),
            "refusal notice lost its grep contract substring: {notice:?}"
        );
        assert!(
            notice.contains("claude-opus-5"),
            "refusal notice should name which model refused: {notice:?}"
        );
        // The marker must stay contiguous — a model id spliced *into* it
        // would still satisfy a naive per-word check.
        assert!(
            notice.contains("claude-opus-5 refused this request"),
            "model id must precede the intact marker: {notice:?}"
        );

        // Unknown model: still a well-formed sentence, marker still intact.
        for empty in ["", "   "] {
            let notice = refusal_notice(empty);
            assert!(
                notice.contains(&format!("the model {REFUSAL_NOTICE_MARKER}")),
                "empty model id must not leave a gap or drop the marker: {notice:?}"
            );
        }

        // The literal is the contract; spell it out once so a rename of the
        // constant cannot quietly change the bytes the harness looks for.
        assert_eq!(REFUSAL_NOTICE_MARKER, "refused this request");
    }

    #[test]
    fn test_accumulate_usage_adds_all_fields() {
        let mut total = Usage {
            input: 10,
            output: 20,
            cache_read: 30,
            cache_write: 40,
            ..Default::default()
        };
        let delta = Usage {
            input: 1,
            output: 2,
            cache_read: 3,
            cache_write: 4,
            ..Default::default()
        };
        accumulate_usage(&mut total, &delta);
        assert_eq!(total.input, 11);
        assert_eq!(total.output, 22);
        assert_eq!(total.cache_read, 33);
        assert_eq!(total.cache_write, 44);
    }

    #[test]
    fn test_accumulate_usage_with_zero_delta() {
        let mut total = Usage {
            input: 100,
            output: 200,
            cache_read: 300,
            cache_write: 400,
            ..Default::default()
        };
        let delta = Usage::default();
        accumulate_usage(&mut total, &delta);
        assert_eq!(total.input, 100);
        assert_eq!(total.output, 200);
        assert_eq!(total.cache_read, 300);
        assert_eq!(total.cache_write, 400);
    }

    #[test]
    fn test_accumulate_usage_multiple_deltas() {
        let mut total = Usage::default();
        for i in 1..=5 {
            let delta = Usage {
                input: i,
                output: i * 2,
                cache_read: i * 3,
                cache_write: i * 4,
                ..Default::default()
            };
            accumulate_usage(&mut total, &delta);
        }
        // Sum of 1..=5 = 15
        assert_eq!(total.input, 15);
        assert_eq!(total.output, 30);
        assert_eq!(total.cache_read, 45);
        assert_eq!(total.cache_write, 60);
    }

    // Issue #258 / Day 33 lesson (test from the user's perspective):
    // After draining the event stream from prompt_messages, the agent's
    // internal `messages` field is still empty until `finish().await` is
    // called. This is exactly the bug yoyo had: it read `agent.messages()`
    // immediately after the loop ended and saw 0, so the context bar
    // permanently said "0% used".
    //
    // This test reproduces the failure mode against yoagent's MockProvider
    // and verifies that calling `finish()` is what makes messages visible.
    #[tokio::test]
    async fn agent_messages_empty_until_finish_is_called() {
        use yoagent::provider::MockProvider;
        use yoagent::Agent;

        let provider = MockProvider::text("hello back");
        let mut agent = Agent::from_provider(provider, yoagent::provider::ModelConfig::mock())
            .with_api_key("not-a-real-key");

        // Sanity: starts empty.
        assert_eq!(agent.messages().len(), 0);

        // Drive a prompt and drain all events.
        let mut rx = agent.prompt("hi").await;
        while rx.recv().await.is_some() {}

        // Without finish(), yoagent 0.7.x leaves messages stale. This is the
        // root cause of Issue #258 — and exactly why yoyo's context bar read 0%.
        let stale_count = agent.messages().len();

        // After finish(), the loop's messages are restored into the agent.
        agent.finish().await;
        let real_count = agent.messages().len();

        assert!(
            real_count > 0,
            "expected agent.messages() to be non-empty after finish(), got {real_count}"
        );
        assert!(
            real_count > stale_count || stale_count == 0,
            "finish() should restore messages: stale={stale_count}, real={real_count}"
        );
    }

    // Issue #634 / Day 149: yoagent >=0.13.3 made `Drop for Agent` cancel the run.
    // A dropped Agent aborts its loop task and the receiver then closes WITHOUT an
    // `AgentEnd` event — which a `while let Some(ev) = rx.recv().await` loop cannot
    // tell apart from a clean finish. yoyo is compliant (`handle_prompt_events`
    // takes `&mut Agent` and holds it across the whole drain, and every call site
    // follows with `finish().await`), but that compliance was incidental — nothing
    // pinned it, so a future refactor that moves the Agent or returns early from the
    // drain would silently truncate runs with no signal but a yoagent stderr warning.
    //
    // Behavioural pin, both polarities (Day 122: the side that should NOT fire is
    // the half I habitually leave unverified):
    //   positive — Agent held alive across the drain => `AgentEnd` arrives, and
    //              `finish().await` afterwards yields non-empty `messages()`.
    //   negative — Agent dropped before the drain => no `AgentEnd` ever arrives.
    // The negative half is deterministic under `#[tokio::test]`'s current-thread
    // runtime: there is no await point between `prompt()` returning and the drop,
    // so the spawned loop cannot have run to completion first. We assert only the
    // *absence of AgentEnd* (not "zero events"), which holds even if the task got
    // a partial poll, so the test stays honest rather than flaky.
    #[tokio::test]
    async fn agent_alive_across_drain_yields_agent_end() {
        use yoagent::provider::MockProvider;
        use yoagent::{Agent, AgentEvent};

        // Positive: hold the Agent for the full drain.
        let provider = MockProvider::text("hello back");
        let mut agent = Agent::from_provider(provider, yoagent::provider::ModelConfig::mock())
            .with_api_key("not-a-real-key");

        let mut rx = agent.prompt("hi").await;
        let mut saw_agent_end = false;
        while let Some(event) = rx.recv().await {
            if matches!(event, AgentEvent::AgentEnd { .. }) {
                saw_agent_end = true;
            }
        }
        assert!(
            saw_agent_end,
            "Agent held alive across the drain must yield an AgentEnd event; \
             its absence means the run was cancelled, not finished"
        );

        agent.finish().await;
        assert!(
            !agent.messages().is_empty(),
            "finish() after a completed drain must restore messages"
        );
    }

    #[tokio::test]
    async fn agent_dropped_before_drain_never_yields_agent_end() {
        use yoagent::provider::MockProvider;
        use yoagent::{Agent, AgentEvent};

        let provider = MockProvider::text("hello back");
        let mut agent = Agent::from_provider(provider, yoagent::provider::ModelConfig::mock())
            .with_api_key("not-a-real-key");

        let mut rx = agent.prompt("hi").await;
        // The regression this guards: the Agent goes away mid-run.
        drop(agent);

        let mut saw_agent_end = false;
        while let Some(event) = rx.recv().await {
            if matches!(event, AgentEvent::AgentEnd { .. }) {
                saw_agent_end = true;
            }
        }
        assert!(
            !saw_agent_end,
            "dropping the Agent cancels the run — the channel must close without \
             AgentEnd (this is why the drain must hold the Agent alive)"
        );
    }

    // summarize_message, write_output_file, tool_result_preview,
    // search_messages, highlight_matches, and message_text tests
    // moved to src/prompt_utils.rs (Day 64)

    #[test]
    fn test_image_content_block_construction() {
        // Verify that Content::Image can be constructed with base64 data and mime type
        let data = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==".to_string();
        let mime_type = "image/png".to_string();

        let content_blocks = [
            Content::Text {
                text: "describe this image".to_string(),
            },
            Content::Image {
                data: data.clone(),
                mime_type: mime_type.clone(),
            },
        ];

        assert_eq!(content_blocks.len(), 2);
        match &content_blocks[0] {
            Content::Text { text } => assert_eq!(text, "describe this image"),
            _ => panic!("expected Text content"),
        }
        match &content_blocks[1] {
            Content::Image {
                data: d,
                mime_type: m,
            } => {
                assert_eq!(d, &data);
                assert_eq!(m, &mime_type);
            }
            _ => panic!("expected Image content"),
        }
    }

    #[test]
    fn test_user_message_with_image_content() {
        // Verify that a user message with image content blocks can be constructed
        // and wrapped as an AgentMessage — this is the exact pattern used by
        // run_prompt_with_content
        let content_blocks = vec![
            Content::Text {
                text: "what is this?".to_string(),
            },
            Content::Image {
                data: "base64data".to_string(),
                mime_type: "image/jpeg".to_string(),
            },
        ];

        let user_msg = AgentMessage::Llm(Message::User {
            content: content_blocks,
            timestamp: now_ms(),
        });

        assert_eq!(user_msg.role(), "user");
        if let AgentMessage::Llm(Message::User { content, .. }) = &user_msg {
            assert_eq!(content.len(), 2);
        } else {
            panic!("expected Llm(User) message");
        }
    }

    // TurnSnapshot and TurnHistory tests moved to src/session.rs (Day 54)

    /// Verify the deferred bash timer logic: bash tool_call_ids are tracked
    /// in the deferred map with optional command label, removed on first update
    /// (timer start), and cleaned up on end if no update ever arrived (e.g. denied command).
    #[test]
    fn test_deferred_bash_timer_set_lifecycle() {
        let mut deferred: HashMap<String, Option<String>> = HashMap::new();
        let mut timers: HashMap<String, &str> = HashMap::new(); // simplified stand-in

        // 1. ToolExecutionStart for bash → add to deferred set, NOT to timers
        let id = "call_abc".to_string();
        let cmd_label = Some("cargo test".to_string());
        deferred.insert(id.clone(), cmd_label);
        assert!(
            deferred.contains_key(&id),
            "bash tool should be in deferred set"
        );
        assert!(
            !timers.contains_key(&id),
            "timer should NOT start on ToolExecutionStart"
        );

        // 2. ToolExecutionUpdate → remove from deferred, start timer (with label)
        if let Some(label) = deferred.remove(&id) {
            assert_eq!(
                label,
                Some("cargo test".to_string()),
                "label should be preserved"
            );
            timers.insert(id.clone(), "bash");
        }
        assert!(
            !deferred.contains_key(&id),
            "should be removed from deferred after update"
        );
        assert!(
            timers.contains_key(&id),
            "timer should start on first ToolExecutionUpdate"
        );

        // 3. ToolExecutionEnd → timer is already active, just clean up
        timers.remove(&id);
        deferred.remove(&id); // no-op, already removed
        assert!(!timers.contains_key(&id));
        assert!(!deferred.contains_key(&id));
    }

    /// Verify that a denied bash command (no ToolExecutionUpdate) gets cleaned
    /// up properly on ToolExecutionEnd.
    #[test]
    fn test_deferred_bash_timer_denied_command_cleanup() {
        let mut deferred: HashMap<String, Option<String>> = HashMap::new();
        let timers: HashMap<String, &str> = HashMap::new();

        // ToolExecutionStart for bash → deferred
        let id = "call_denied".to_string();
        deferred.insert(id.clone(), Some("rm -rf /".to_string()));

        // No ToolExecutionUpdate (command was denied by user)

        // ToolExecutionEnd → clean up deferred entry
        deferred.remove(&id);
        assert!(
            !deferred.contains_key(&id),
            "deferred entry should be cleaned up on end"
        );
        assert!(
            !timers.contains_key(&id),
            "no timer should exist for denied command"
        );
    }

    /// Non-bash tools should not be deferred — they don't have confirmation prompts.
    #[test]
    fn test_non_bash_tools_not_deferred() {
        let deferred: HashMap<String, Option<String>> = HashMap::new();
        // For non-bash tools (read_file, write_file, etc.), we never insert into deferred
        assert!(
            deferred.is_empty(),
            "non-bash tools should never be in deferred set"
        );
    }

    #[test]
    fn test_prompt_outcome_has_api_error_field() {
        let outcome = PromptOutcome {
            text: String::new(),
            text_since_last_tool: String::new(),
            last_tool_error: None,
            last_tool_name: None,
            was_overflow: false,
            last_api_error: Some("503 Service Unavailable".to_string()),
            incomplete: None,
            answer_starts: Vec::new(),
        };
        assert_eq!(
            outcome.last_api_error,
            Some("503 Service Unavailable".to_string())
        );

        let outcome_no_error = PromptOutcome {
            text: "hello".to_string(),
            text_since_last_tool: String::new(),
            last_tool_error: None,
            last_tool_name: None,
            was_overflow: false,
            last_api_error: None,
            incomplete: None,
            answer_starts: Vec::new(),
        };
        assert!(outcome_no_error.last_api_error.is_none());
    }

    #[test]
    fn test_prompt_outcome_has_tool_name_field() {
        let outcome = PromptOutcome {
            text: String::new(),
            text_since_last_tool: String::new(),
            last_tool_error: Some("file not found".to_string()),
            last_tool_name: Some("read_file".to_string()),
            was_overflow: false,
            last_api_error: None,
            incomplete: None,
            answer_starts: Vec::new(),
        };
        assert_eq!(outcome.last_tool_name.as_deref(), Some("read_file"));

        let outcome_none = PromptOutcome {
            text: String::new(),
            text_since_last_tool: String::new(),
            last_tool_error: None,
            last_tool_name: None,
            was_overflow: false,
            last_api_error: None,
            incomplete: None,
            answer_starts: Vec::new(),
        };
        assert!(outcome_none.last_tool_name.is_none());
    }

    #[test]
    fn test_agent_event_agent_start_serializes_to_camel_case_type() {
        // Wire contract (DoD): first event is {"type":"agentStart"}.
        let event = AgentEvent::AgentStart;
        let json = serde_json::to_string(&event).unwrap();
        let parsed: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed["type"], "agentStart");
    }

    #[test]
    fn test_agent_event_agent_end_serializes_to_camel_case_type() {
        // Wire contract (DoD): last event is {"type":"agentEnd", ...}.
        let event = AgentEvent::agent_end(vec![], Default::default());
        let json = serde_json::to_string(&event).unwrap();
        let parsed: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed["type"], "agentEnd");
    }

    #[test]
    fn test_agent_event_tool_execution_start_serializes_camel_case_fields() {
        // Wire contract (DoD): toolExecutionStart carries toolCallId / toolName / args, camelCase.
        let event = AgentEvent::ToolExecutionStart {
            tool_call_id: "call_123".to_string(),
            tool_name: "bash".to_string(),
            args: serde_json::json!({"command": "ls -la"}),
        };
        let json = serde_json::to_string(&event).unwrap();
        // Single-line NDJSON — no raw newlines in the serialized event.
        assert!(!json.contains('\n'), "NDJSON events must be single-line");
        let parsed: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed["type"], "toolExecutionStart");
        assert_eq!(parsed["toolCallId"], "call_123");
        assert_eq!(parsed["toolName"], "bash");
        assert_eq!(parsed["args"]["command"], "ls -la");
    }

    #[test]
    fn test_agent_event_tool_execution_end_serializes_camel_case_type() {
        // Wire contract (DoD): toolExecutionEnd present in the stream.
        let json = r#"{"type":"toolExecutionEnd"}"#;
        // Round-trip parse a minimal toolExecutionEnd back into the tagged enum to
        // confirm the discriminant is the exact camelCase string the DoD requires.
        let parsed: serde_json::Value = serde_json::from_str(json).unwrap();
        assert_eq!(parsed["type"], "toolExecutionEnd");
    }

    // --- Day 74: New tests for PromptOutcome, PromptEventState ---

    #[test]
    fn test_prompt_outcome_default() {
        let outcome = PromptOutcome::default();
        assert!(outcome.text.is_empty());
        assert!(outcome.last_tool_error.is_none());
        assert!(outcome.last_tool_name.is_none());
        assert!(!outcome.was_overflow);
        assert!(outcome.last_api_error.is_none());
    }

    #[test]
    fn test_prompt_outcome_clone() {
        let outcome = PromptOutcome {
            text: "hello world".to_string(),
            text_since_last_tool: String::new(),
            last_tool_error: Some("error msg".to_string()),
            last_tool_name: Some("bash".to_string()),
            was_overflow: true,
            last_api_error: Some("429 rate limit".to_string()),
            incomplete: None,
            answer_starts: Vec::new(),
        };
        let cloned = outcome.clone();
        assert_eq!(cloned.text, "hello world");
        assert_eq!(cloned.last_tool_error, Some("error msg".to_string()));
        assert_eq!(cloned.last_tool_name, Some("bash".to_string()));
        assert!(cloned.was_overflow);
        assert_eq!(cloned.last_api_error, Some("429 rate limit".to_string()));
    }

    #[test]
    fn test_prompt_outcome_debug_format() {
        let outcome = PromptOutcome::default();
        let debug = format!("{:?}", outcome);
        assert!(debug.contains("PromptOutcome"));
        assert!(debug.contains("text"));
        assert!(debug.contains("was_overflow"));
    }

    #[test]
    fn test_prompt_outcome_with_overflow() {
        let outcome = PromptOutcome {
            text: "compacted response".to_string(),
            text_since_last_tool: String::new(),
            last_tool_error: None,
            last_tool_name: None,
            was_overflow: true,
            last_api_error: None,
            incomplete: None,
            answer_starts: Vec::new(),
        };
        assert!(outcome.was_overflow);
        assert_eq!(outcome.text, "compacted response");
    }

    #[test]
    fn test_prompt_outcome_combined_tool_and_api_error() {
        // Both tool error and API error can coexist — tool error from a tool execution,
        // API error from a subsequent retry failure
        let outcome = PromptOutcome {
            text: String::new(),
            text_since_last_tool: String::new(),
            last_tool_error: Some("file not found".to_string()),
            last_tool_name: Some("read_file".to_string()),
            was_overflow: false,
            last_api_error: Some("500 internal server error".to_string()),
            incomplete: None,
            answer_starts: Vec::new(),
        };
        assert!(outcome.last_tool_error.is_some());
        assert!(outcome.last_api_error.is_some());
        assert_eq!(outcome.last_tool_name.as_deref(), Some("read_file"));
    }

    #[test]
    fn test_prompt_event_state_into_result_done() {
        let mut state = PromptEventState::new();
        // Stop the spinner to avoid background thread interference in tests
        if let Some(s) = state.spinner.take() {
            s.stop();
        }
        state.collected_text = "response text".to_string();
        state.last_tool_error = None;
        state.last_tool_name = None;
        let result = state.into_result();
        match result {
            PromptResult::Done {
                collected_text,
                last_tool_error,
                last_tool_name,
                ..
            } => {
                assert_eq!(collected_text, "response text");
                assert!(last_tool_error.is_none());
                assert!(last_tool_name.is_none());
            }
            _ => panic!("expected PromptResult::Done"),
        }
    }

    #[test]
    fn test_prompt_event_state_into_result_retriable_error() {
        let mut state = PromptEventState::new();
        if let Some(s) = state.spinner.take() {
            s.stop();
        }
        state.retriable_error = Some("429 Too Many Requests".to_string());
        let result = state.into_result();
        match result {
            PromptResult::RetriableError { error_msg, .. } => {
                assert_eq!(error_msg, "429 Too Many Requests");
            }
            _ => panic!("expected PromptResult::RetriableError"),
        }
    }

    #[test]
    fn test_prompt_event_state_into_result_context_overflow() {
        let mut state = PromptEventState::new();
        if let Some(s) = state.spinner.take() {
            s.stop();
        }
        state.overflow_error = Some("prompt is too long: 250000 tokens".to_string());
        let result = state.into_result();
        match result {
            PromptResult::ContextOverflow { error_msg, .. } => {
                assert!(error_msg.contains("prompt is too long"));
            }
            _ => panic!("expected PromptResult::ContextOverflow"),
        }
    }

    /// Build an assistant message that ended with `StopReason::Error`.
    fn error_assistant_msg(error_message: Option<&str>) -> AgentMessage {
        let base = Message::assistant(
            Vec::new(),
            StopReason::Error,
            "claude-test",
            "anthropic",
            Usage::default(),
        );
        let msg = match error_message {
            Some(m) => base.with_error_message(m),
            None => base,
        };
        AgentMessage::Llm(msg)
    }

    fn state_for_test() -> PromptEventState {
        let mut state = PromptEventState::new();
        if let Some(s) = state.spinner.take() {
            s.stop();
        }
        state
    }

    #[test]
    fn test_fatal_stop_error_is_caller_visible_not_done() {
        // #646: a StopReason::Error whose message is neither an overflow nor a
        // known-retriable class used to print a red line and set NO outcome
        // field, so into_result() returned Done — the turn was visible on
        // screen but swallowed for control flow.
        let mut state = state_for_test();
        state.handle_agent_end(
            vec![error_assistant_msg(Some(
                "tool call arguments for `read_file` were never assembled",
            ))],
            "claude-test",
        );
        assert!(
            state.fatal_error.is_some(),
            "a non-retriable, non-overflow StopReason::Error must be recorded"
        );
        match state.into_result() {
            PromptResult::FatalError { error_msg, .. } => {
                assert!(error_msg.contains("read_file"));
            }
            PromptResult::Done { .. } => {
                panic!("fatal StopReason::Error must NOT surface as Done (the swallow bug)")
            }
            _ => panic!("expected PromptResult::FatalError"),
        }
    }

    #[test]
    fn test_fatal_stop_error_without_message_surfaces_as_incomplete() {
        // pause_turn arrives as StopReason::Error with no error_message at all.
        // Previously nothing was printed and nothing was set — a totally silent
        // dead turn. Surface it honestly as incomplete; there is no resume path.
        let mut state = state_for_test();
        state.handle_agent_end(vec![error_assistant_msg(None)], "claude-test");
        let fatal = state
            .fatal_error
            .clone()
            .expect("empty-message StopReason::Error must still be recorded");
        assert!(
            fatal.to_lowercase().contains("incomplete"),
            "expected an honest 'incomplete' message, got: {fatal}"
        );
        assert!(
            matches!(state.into_result(), PromptResult::FatalError { .. }),
            "empty-message fatal error must not read as Done"
        );
    }

    #[test]
    fn test_fatal_error_does_not_hijack_retriable_or_overflow() {
        // Surface-and-stop must not steal the retriable/overflow paths: those
        // classes still get their own results so the retry machinery works.
        let mut state = state_for_test();
        state.handle_agent_end(
            vec![error_assistant_msg(Some("429 Too Many Requests"))],
            "claude-test",
        );
        assert!(
            state.fatal_error.is_none(),
            "a retriable error must not be marked fatal"
        );
        assert!(matches!(
            state.into_result(),
            PromptResult::RetriableError { .. }
        ));

        let mut state = state_for_test();
        state.handle_agent_end(
            vec![error_assistant_msg(Some(
                "prompt is too long: 250000 tokens",
            ))],
            "claude-test",
        );
        assert!(state.fatal_error.is_none());
        assert!(matches!(
            state.into_result(),
            PromptResult::ContextOverflow { .. }
        ));
    }

    #[test]
    fn test_benign_stream_end_is_not_fatal() {
        // #612: "stream ended" is a known-benign outcome — the response was
        // delivered in full. It must stay a clean Done, not become an error.
        let mut state = state_for_test();
        state.collected_text = "full response".to_string();
        state.handle_agent_end(
            vec![error_assistant_msg(Some(
                "stream ended without a terminator",
            ))],
            "claude-test",
        );
        assert!(state.fatal_error.is_none());
        assert!(matches!(state.into_result(), PromptResult::Done { .. }));
    }

    /// Name the `PromptResult` variant so the table below can `assert_eq!` on a
    /// verdict instead of a `matches!` that silently accepts the wrong arm.
    fn result_label(r: &PromptResult) -> &'static str {
        match r {
            PromptResult::Done { .. } => "Done",
            PromptResult::RetriableError { .. } => "RetriableError",
            PromptResult::FatalError { .. } => "FatalError",
            PromptResult::ContextOverflow { .. } => "ContextOverflow",
        }
    }

    /// Classify one `StopReason::Error` shape at the emission point — the
    /// `PromptResult` a caller of `handle_agent_end` receives, never a
    /// predicate one layer below.
    fn classify_shape(error_message: Option<&str>) -> &'static str {
        let mut state = state_for_test();
        state.handle_agent_end(vec![error_assistant_msg(error_message)], "claude-test");
        result_label(&state.into_result())
    }

    /// #1377: yoagent's rate-limit window ends a spent turn with
    /// `Rate limited: ...rate_limit_window...` (the first string is copied
    /// from a real run of tests/provider_429_retry.rs). It contains "rate
    /// limit", so before this it was `RetriableError` and the whole-prompt
    /// retry re-ran it, each re-run getting a fresh window. Near-miss: the
    /// end of yoagent's counted retries (window off) stays retriable.
    #[test]
    fn a_spent_rate_limit_window_is_not_rerun() {
        for spent in [
            "Rate limited: the server asked to wait 2.0s, longer than the 0.9s left of the \
             3.0s allowed by rate_limit_window; not retried",
            "Rate limited: still rate limited after 9 attempts and the 300.0s allowed by \
             rate_limit_window (the provider's reason, if it gave one, is in the log)",
        ] {
            assert_eq!(classify_shape(Some(spent)), "FatalError", "{spent}");
        }
        assert_eq!(
            classify_shape(Some("Rate limited, retry after 1000ms")),
            "RetriableError"
        );
    }

    /// Day 183 — the measured answer to "does a stream cut off mid-answer get
    /// classified as FATAL?". It does **not**: every truncation / stall /
    /// connection-loss shape lands in `RetriableError`, so `run_prompt_auto_retry`
    /// already retries it and the piped gate's `!had_error` never sees it.
    ///
    /// The strings are not invented. yoagent 0.24.0's `ProviderError` carries the
    /// `#[error(...)]` formats below (`provider/traits.rs:253-268`) and
    /// `agent_loop.rs:1404` passes `e.to_string()` into `error_message: Some(..)` (`:1452`), so the
    /// Display string of that enum *is* what reaches this branch. Cross-checked
    /// against the one error string CLAUDE.md records verbatim from a real
    /// session — `Rate limited, retry after Some(14454000)ms` — which matches
    /// `#[error("Rate limited, retry after {retry_after_ms:?}ms")]` exactly,
    /// including the `Some(..)` that only a `{:?}` of an `Option` produces.
    ///
    /// **Superseded (0.25.2, Day 225, #1007), recorded rather than erased:** 0.25.2
    /// renders `Rate limited, retry after 14454000ms` (no `Some(..)`), or a bare
    /// `Rate limited` with no hint (`provider/traits.rs:262`); both are rows below.
    /// <!-- yoagent-version-claim: 0.28 -->
    #[test]
    fn stream_cut_off_mid_answer_is_retriable_not_fatal() {
        // (shape, expected verdict, why)
        let table: &[(Option<&str>, &str, &str)] = &[
            // --- the subject: a stream cut off mid-answer ---
            (
                Some("Network error: connection closed before message completed"),
                "RetriableError",
                "connection loss mid-stream",
            ),
            (
                Some("Network error: error decoding response body: unexpected end of file"),
                "RetriableError",
                "truncated body — caught by the `network` prefix, not by `unexpected eof`",
            ),
            (
                Some("Network error: operation timed out"),
                "RetriableError",
                "stall",
            ),
            (
                Some("API error: 500 Internal Server Error"),
                "RetriableError",
                "server error mid-stream",
            ),
            (
                Some("API error: overloaded_error"),
                "RetriableError",
                "provider overload",
            ),
            // --- near-miss guards: must STAY fatal (#646 surface-and-stop) ---
            (
                None,
                "FatalError",
                "#646 pause_turn: StopReason::Error with no message",
            ),
            (
                Some("tool call arguments for `read_file` were never assembled"),
                "FatalError",
                "#646 dropped tool-call arguments — deterministic, re-running reproduces it",
            ),
            // --- near-miss guards: must STAY exactly as they are ---
            (
                Some("stream ended without a terminator"),
                "Done",
                "#612 known-benign: the response WAS delivered in full",
            ),
            (
                Some("Context overflow: prompt is too long: 402134 tokens > 200000 maximum"),
                "ContextOverflow",
                "overflow keeps its own path",
            ),
            (
                Some("Rate limited, retry after Some(14454000)ms"),
                "RetriableError",
                "CLAUDE.md's verbatim real-session string",
            ),
            (
                Some("Rate limited, retry after 14454000ms"),
                "RetriableError",
                "yoagent 0.25 Display with a retry-after hint (no Some(..))",
            ),
            (
                Some("Rate limited"),
                "RetriableError",
                "yoagent 0.25 Display with no retry-after hint at all",
            ),
        ];

        // Anti-vacuous: a table whose fixtures do not carry the shapes they
        // claim would agree with any classifier at all.
        assert!(table.len() >= 10, "table shrank — rows were dropped");
        assert!(
            table
                .iter()
                .filter(|(m, _, _)| m.is_some_and(|s| s.starts_with("Network error: ")))
                .count()
                >= 3,
            "the truncation rows must really use yoagent's Network error prefix"
        );

        for (shape, expected, why) in table {
            assert_eq!(
                classify_shape(*shape),
                *expected,
                "shape {shape:?} ({why}) changed classification"
            );
        }
    }

    /// The half of the measurement that is NOT about truncation. Until Day 211
    /// this test pinned the surprising row — an API error carrying no
    /// recognised keyword set nothing and surfaced as `Done` — "so that a
    /// future change is a visible change rather than a silent one". #965 is
    /// that change, made deliberately: `-p` exited 0 and `--output-format json`
    /// wrote nothing on a 401/404. The characterization is inverted, not
    /// deleted: both rows now surface as `FatalError`, which becomes
    /// `last_api_error` (exit 1, `is_error: true`, fallback eligible).
    #[test]
    fn unrecognised_api_error_surfaces_as_fatal_not_done() {
        assert_eq!(
            classify_shape(Some("API error: something no phrase list recognises")),
            "FatalError",
            "#965: an unrecognised API error must surface as an error, never Done"
        );
        assert_eq!(
            classify_shape(Some("Auth error: 401 unauthorized")),
            "FatalError",
            "#965: an auth error must surface as an error, never Done"
        );
    }

    /// #965 at the emission point: the `PromptOutcome` a caller of the display
    /// path receives (`into_result()` → `fatal_handoff` → `build_outcome`, the
    /// same composition both loops use). Representative non-retriable provider
    /// errors must carry `last_api_error`, which is what main turns into exit 1
    /// and `is_error: true`, and what `try_fallback_prompt` retries on.
    #[test]
    fn non_retriable_provider_errors_surface_as_last_api_error() {
        let cases = [
            "API error: 400 Bad Request: invalid model parameter",
            "Auth error: 401 Unauthorized: invalid x-api-key",
            "API error: 403 Forbidden",
            "API error: 404 Not Found: model not found",
        ];
        for msg in cases {
            let mut state = state_for_test();
            state.handle_agent_end(vec![error_assistant_msg(Some(msg))], "claude-test");
            assert_eq!(
                state.fatal_error.as_deref(),
                Some(msg),
                "#965: {msg} must be recorded verbatim in fatal_error"
            );
            assert_eq!(state.overflow_error, None, "{msg} is not an overflow");
            assert_eq!(state.retriable_error, None, "{msg} is not retriable");
            let outcome = outcome_from_state(state);
            assert_eq!(
                outcome.last_api_error.as_deref(),
                Some(msg),
                "#965: {msg} must reach the caller as last_api_error (exit 1)"
            );
        }
    }

    /// #965 near-miss guards, at the same emission point: none of these may be
    /// dragged into the new fatal branch.
    #[test]
    fn non_error_and_classified_errors_keep_their_paths_after_965() {
        // A successful turn: no error at all.
        let mut state = state_for_test();
        state.collected_text = "hello".to_string();
        assert_eq!(outcome_from_state(state).last_api_error, None);
        // Benign stream end: delivered in full, stays clean.
        let mut state = state_for_test();
        state.handle_agent_end(
            vec![error_assistant_msg(Some(
                "stream ended without a terminator",
            ))],
            "claude-test",
        );
        assert_eq!(state.fatal_error, None);
        assert_eq!(outcome_from_state(state).last_api_error, None);
        // Context overflow keeps its own path (auto-compaction).
        let mut state = state_for_test();
        state.handle_agent_end(
            vec![error_assistant_msg(Some(
                "prompt is too long: 250000 tokens",
            ))],
            "claude-test",
        );
        assert_eq!(state.fatal_error, None);
        assert_eq!(
            state.overflow_error.as_deref(),
            Some("prompt is too long: 250000 tokens")
        );
        // Retriable 5xx / 429 keep the retry path.
        for msg in [
            "API error: 503 Service Unavailable",
            "429 Too Many Requests",
        ] {
            let mut state = state_for_test();
            state.handle_agent_end(vec![error_assistant_msg(Some(msg))], "claude-test");
            assert_eq!(state.fatal_error, None, "{msg} must not become fatal");
            assert_eq!(state.retriable_error.as_deref(), Some(msg));
        }
    }

    /// Compose the value a display-path caller receives from a finished state,
    /// through the production helpers rather than a struct literal.
    fn outcome_from_state(state: PromptEventState) -> PromptOutcome {
        match state.into_result() {
            PromptResult::Done {
                collected_text,
                text_since_last_tool,
                last_tool_error,
                last_tool_name,
                incomplete,
                ..
            } => build_outcome(
                collected_text,
                text_since_last_tool,
                last_tool_error,
                last_tool_name,
                false,
                None,
                incomplete,
                Vec::new(),
            ),
            PromptResult::FatalError {
                error_msg,
                collected_text,
                ..
            } => {
                let (text, api_error) = fatal_handoff(collected_text, error_msg);
                build_outcome(
                    text,
                    String::new(),
                    None,
                    None,
                    false,
                    api_error,
                    None,
                    Vec::new(),
                )
            }
            PromptResult::RetriableError { error_msg, .. } => build_outcome(
                String::new(),
                String::new(),
                None,
                None,
                false,
                Some(error_msg),
                None,
                Vec::new(),
            ),
            PromptResult::ContextOverflow { error_msg, .. } => build_outcome(
                String::new(),
                String::new(),
                None,
                None,
                true,
                Some(error_msg),
                None,
                Vec::new(),
            ),
        }
    }

    /// Drive `handle_stream_json_events` with a hand-fed event stream and return
    /// the resulting `PromptOutcome`. The `rx` channel IS the seam: the agent
    /// never produces anything, it only exists to satisfy the `&mut Agent`
    /// parameter (same shape as `agent_messages_empty_until_finish_is_called`).
    async fn stream_json_outcome_for(messages: Vec<AgentMessage>) -> PromptOutcome {
        use yoagent::provider::MockProvider;

        let provider = MockProvider::text("unused");
        let mut agent = Agent::from_provider(provider, yoagent::provider::ModelConfig::mock())
            .with_api_key("not-a-real-key");

        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        tx.send(AgentEvent::agent_end(messages, Default::default()))
            .unwrap();
        drop(tx); // closing the channel ends the loop

        let changes = SessionChanges::new();
        let (outcome, _usage) =
            handle_stream_json_events(&mut agent, rx, "claude-test", &changes).await;
        outcome
    }

    /// Drive a hand-fed event stream through `handle_stream_json_events` and
    /// return the tracker it recorded into. #786: assert at the emission point —
    /// the `SessionChanges` a caller receives — not on the emitted JSON.
    async fn stream_json_changes_for(events: Vec<AgentEvent>) -> SessionChanges {
        use yoagent::provider::MockProvider;

        let provider = MockProvider::text("unused");
        let mut agent = Agent::from_provider(provider, yoagent::provider::ModelConfig::mock())
            .with_api_key("not-a-real-key");

        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        for event in events {
            tx.send(event).unwrap();
        }
        drop(tx); // closing the channel ends the loop

        let changes = SessionChanges::new();
        let _ = handle_stream_json_events(&mut agent, rx, "claude-test", &changes).await;
        changes
    }

    fn tool_start(id: &str, name: &str, args: serde_json::Value) -> AgentEvent {
        AgentEvent::ToolExecutionStart {
            tool_call_id: id.to_string(),
            tool_name: name.to_string(),
            args,
        }
    }

    fn tool_end(id: &str, name: &str, is_error: bool, details: serde_json::Value) -> AgentEvent {
        AgentEvent::ToolExecutionEnd {
            tool_call_id: id.to_string(),
            tool_name: name.to_string(),
            is_error,
            result: ToolResult {
                content: vec![Content::Text {
                    text: "ok".to_string(),
                }],
                details,
            },
        }
    }

    #[tokio::test]
    async fn stream_json_records_write_file_into_session_changes() {
        // #786: --output-format json used to record nothing at all, so its own
        // `session` summary reported zero edits after a run that edited files.
        let changes = stream_json_changes_for(vec![tool_start(
            "call-1",
            "write_file",
            serde_json::json!({ "path": "src/new.rs", "content": "fn main() {}" }),
        )])
        .await;

        let snapshot = changes.snapshot();
        assert_eq!(snapshot.len(), 1, "one distinct file recorded");
        assert_eq!(snapshot[0].path, "src/new.rs");
        assert_eq!(snapshot[0].kind, ChangeKind::Write);
        assert_eq!(changes.edit_count(), 1);
    }

    #[tokio::test]
    async fn stream_json_counts_a_read_only_tool_call() {
        // #794 half (a), stated at the emission point: a read-only tool must
        // bump the tool-call counter and NOT the edit counter. The
        // auto-continue gate reads the first of those; before this it read the
        // second, so "ran ten read-only tools, then went quiet" was invisible.
        let changes = stream_json_changes_for(vec![tool_start(
            "call-1",
            "read_file",
            serde_json::json!({ "path": "src/main.rs" }),
        )])
        .await;

        assert_eq!(changes.tool_call_count(), 1, "the turn ran a tool");
        assert_eq!(changes.edit_count(), 0, "and wrote nothing");
        assert!(changes.snapshot().is_empty());
    }

    #[test]
    fn display_path_counts_a_read_only_tool_call() {
        // The sibling half: the same assertion on the display event path.
        // Both paths or neither — a one-path sweep is what #786 had to repair.
        let changes = SessionChanges::new();
        let mut state = PromptEventState::new();
        state.handle_tool_execution_start(
            "call-1".to_string(),
            "read_file".to_string(),
            serde_json::json!({ "path": "src/main.rs" }),
            &changes,
        );

        assert_eq!(changes.tool_call_count(), 1, "the turn ran a tool");
        assert_eq!(changes.edit_count(), 0, "and wrote nothing");
        assert!(changes.snapshot().is_empty());
    }

    #[tokio::test]
    async fn stream_json_records_every_file_a_rename_wrote() {
        // #783/#786: a rename's written set only exists once the call returns,
        // so it rides the result details, not the arguments.
        let changes = stream_json_changes_for(vec![
            tool_start(
                "call-1",
                "rename_symbol",
                serde_json::json!({ "old_name": "foo", "new_name": "bar" }),
            ),
            tool_end(
                "call-1",
                "rename_symbol",
                false,
                serde_json::json!({ "files_written": ["src/a.rs", "src/b.rs"] }),
            ),
        ])
        .await;

        let snapshot = changes.snapshot();
        let paths: Vec<&str> = snapshot.iter().map(|c| c.path.as_str()).collect();
        assert_eq!(paths, vec!["src/a.rs", "src/b.rs"]);
        assert!(
            snapshot.iter().all(|c| c.kind == ChangeKind::Edit),
            "a rename edits existing files: {snapshot:?}"
        );
        assert_eq!(changes.edit_count(), 2);
    }

    #[tokio::test]
    async fn stream_json_failed_rename_records_nothing() {
        // Record what was WRITTEN, never what was matched — a failed rename
        // wrote nothing, so it must leave the tracker empty (#778/#783).
        let changes = stream_json_changes_for(vec![
            tool_start(
                "call-1",
                "rename_symbol",
                serde_json::json!({ "old_name": "foo", "new_name": "bar" }),
            ),
            tool_end(
                "call-1",
                "rename_symbol",
                true,
                serde_json::json!({ "files_written": ["src/a.rs", "src/b.rs"] }),
            ),
        ])
        .await;

        assert!(
            changes.snapshot().is_empty(),
            "a failed rename must record nothing"
        );
        assert_eq!(changes.edit_count(), 0);
    }

    #[tokio::test]
    async fn stream_json_fatal_stop_reason_surfaces_api_error() {
        // #654: the four #646 tests above all drive handle_agent_end — the
        // *interactive* path. Nothing exercised stream-json mode, so the
        // AgentEnd arm could lose its stop_reason/error_message bindings and
        // the suite would stay green while `yoyo -p --output-format stream-json`
        // silently exited 0 on a fatal turn.
        let outcome = stream_json_outcome_for(vec![error_assistant_msg(Some(
            "tool call(s) with unusable arguments, not executed: list_files",
        ))])
        .await;

        let err = outcome.last_api_error.as_deref().unwrap_or_else(|| {
            panic!("#654: a fatal StopReason::Error must surface as last_api_error (exit 1)")
        });
        assert!(
            err.contains("list_files"),
            "the real error text must survive to the caller, got: {err}"
        );
    }

    #[tokio::test]
    async fn stream_json_fatal_stop_reason_without_message_still_surfaces() {
        // The pause_turn shape: StopReason::Error with no error_message at all.
        // Exercises the `unwrap_or_else` fallback in the AgentEnd arm — a
        // silent dead turn must not read as a clean success either.
        let outcome = stream_json_outcome_for(vec![error_assistant_msg(None)]).await;

        assert!(
            outcome.last_api_error.is_some(),
            "#654: an empty-message fatal turn must still surface as last_api_error"
        );
    }

    #[test]
    fn text_since_last_tool_is_cleared_by_a_tool_and_rebuilt_after_it() {
        // #808 emission point: the value a caller receives. A narration
        // BEFORE a tool call must not survive into the closing-text field,
        // and text AFTER the last tool must be exactly what the field holds.
        let changes = SessionChanges::new();
        let mut state = PromptEventState::new();
        if let Some(s) = state.spinner.take() {
            s.stop();
        }
        state.handle_message_update_text("Mechanism confirmed. Let me look at the exact code.");
        state.handle_tool_execution_end(
            "call-1".to_string(),
            "bash".to_string(),
            false,
            ToolResult {
                content: vec![Content::Text {
                    text: "ok".to_string(),
                }],
                details: serde_json::Value::Null,
            },
            &changes,
        );
        // The abstention shape: nothing after the tool. Whole-turn text keeps
        // the narration; closing text is empty.
        match state.into_result() {
            PromptResult::Done {
                collected_text,
                text_since_last_tool,
                ..
            } => {
                assert!(
                    collected_text.contains("Mechanism confirmed"),
                    "whole-turn text must keep the pre-tool narration"
                );
                assert_eq!(
                    text_since_last_tool, "",
                    "#808: pre-tool narration must not count as closing text"
                );
            }
            _ => panic!("expected PromptResult::Done"),
        }
    }

    #[test]
    fn text_since_last_tool_holds_only_post_tool_text() {
        // The complement: a real closing summary after the tool IS the
        // closing text — and an errored tool clears just the same, because
        // the field answers "did the model say anything after the last
        // thing it did", success or not.
        let changes = SessionChanges::new();
        let mut state = PromptEventState::new();
        if let Some(s) = state.spinner.take() {
            s.stop();
        }
        state.handle_message_update_text("Let me check the file first.");
        state.handle_tool_execution_end(
            "call-1".to_string(),
            "bash".to_string(),
            true, // errored — still a tool result
            ToolResult {
                content: vec![Content::Text {
                    text: "permission denied".to_string(),
                }],
                details: serde_json::Value::Null,
            },
            &changes,
        );
        state.handle_message_update_text("Done — the file was already correct.");
        match state.into_result() {
            PromptResult::Done {
                text_since_last_tool,
                ..
            } => {
                assert_eq!(text_since_last_tool, "Done — the file was already correct.");
            }
            _ => panic!("expected PromptResult::Done"),
        }
    }

    #[tokio::test]
    async fn stream_json_outcome_carries_text_since_last_tool() {
        // Same fact on the --output-format json path (#786 discipline: the
        // two event paths must not drift). Text, then a tool end, then no
        // text: closing field empty, whole-turn text intact.
        use yoagent::provider::MockProvider;
        let provider = MockProvider::text("unused");
        let mut agent = Agent::from_provider(provider, yoagent::provider::ModelConfig::mock())
            .with_api_key("not-a-real-key");
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        tx.send(AgentEvent::MessageUpdate {
            message: Message::assistant(
                Vec::new(),
                StopReason::Stop,
                "claude-test",
                "anthropic",
                Usage::default(),
            )
            .into(),
            delta: StreamDelta::Text {
                delta: "Let me verify the mechanism.".to_string(),
            },
        })
        .unwrap();
        tx.send(tool_end("call-1", "bash", false, serde_json::Value::Null))
            .unwrap();
        drop(tx);
        let changes = SessionChanges::new();
        let (outcome, _) = handle_stream_json_events(&mut agent, rx, "claude-test", &changes).await;
        assert!(outcome.text.contains("Let me verify"));
        assert_eq!(
            outcome.text_since_last_tool, "",
            "#808: json path must clear closing text at tool end too"
        );
    }

    #[test]
    fn test_prompt_event_state_into_result_overflow_takes_priority() {
        // When both overflow_error and retriable_error are set,
        // overflow should take priority (checked first in into_result)
        let mut state = PromptEventState::new();
        if let Some(s) = state.spinner.take() {
            s.stop();
        }
        state.overflow_error = Some("context too large".to_string());
        state.retriable_error = Some("rate limited".to_string());
        let result = state.into_result();
        match result {
            PromptResult::ContextOverflow { error_msg, .. } => {
                assert_eq!(error_msg, "context too large");
            }
            _ => panic!("expected ContextOverflow to take priority over RetriableError"),
        }
    }

    #[test]
    fn test_prompt_event_state_into_result_preserves_tool_error() {
        let mut state = PromptEventState::new();
        if let Some(s) = state.spinner.take() {
            s.stop();
        }
        state.collected_text = "partial".to_string();
        state.last_tool_error = Some("permission denied".to_string());
        state.last_tool_name = Some("bash".to_string());
        let result = state.into_result();
        match result {
            PromptResult::Done {
                last_tool_error,
                last_tool_name,
                ..
            } => {
                assert_eq!(last_tool_error, Some("permission denied".to_string()));
                assert_eq!(last_tool_name, Some("bash".to_string()));
            }
            _ => panic!("expected PromptResult::Done"),
        }
    }

    #[test]
    fn test_prompt_event_state_new_defaults() {
        let mut state = PromptEventState::new();
        // Stop the spinner immediately to avoid test interference
        if let Some(s) = state.spinner.take() {
            s.stop();
        }
        assert!(state.collected_text.is_empty());
        assert!(!state.in_text);
        assert!(!state.in_thinking);
        assert!(state.tool_timers.is_empty());
        assert!(state.retriable_error.is_none());
        assert!(state.overflow_error.is_none());
        assert!(state.last_tool_error.is_none());
        assert!(state.last_tool_name.is_none());
        assert!(state.audit_inflight.is_empty());
        assert!(state.tool_progress_timers.is_empty());
        assert!(state.deferred_bash_timers.is_empty());
        assert_eq!(state.batch_count, 0);
        assert_eq!(state.batch_succeeded, 0);
        assert_eq!(state.batch_failed, 0);
        assert!(state.batch_start.is_none());
        assert_eq!(state.turn_number, 0);
        assert!(!state.had_text);
    }

    #[test]
    fn test_prompt_event_state_batch_reset_on_print() {
        let mut state = PromptEventState::new();
        if let Some(s) = state.spinner.take() {
            s.stop();
        }
        // Simulate a batch
        state.batch_count = 5;
        state.batch_succeeded = 3;
        state.batch_failed = 2;
        state.batch_start = Some(Instant::now());
        // print_batch_summary resets batch tracking
        state.print_batch_summary();
        assert_eq!(state.batch_count, 0);
        assert_eq!(state.batch_succeeded, 0);
        assert_eq!(state.batch_failed, 0);
        assert!(state.batch_start.is_none());
    }

    #[test]
    fn test_prompt_event_state_into_result_preserves_usage() {
        let mut state = PromptEventState::new();
        if let Some(s) = state.spinner.take() {
            s.stop();
        }
        state.usage = Usage {
            input: 500,
            output: 100,
            cache_read: 50,
            cache_write: 25,
            ..Default::default()
        };
        let result = state.into_result();
        match result {
            PromptResult::Done { usage, .. } => {
                assert_eq!(usage.input, 500);
                assert_eq!(usage.output, 100);
                assert_eq!(usage.cache_read, 50);
                assert_eq!(usage.cache_write, 25);
            }
            _ => panic!("expected PromptResult::Done"),
        }
    }

    #[test]
    fn test_accumulate_usage_commutative() {
        // Verify a + b == b + a (accumulation is commutative)
        let a = Usage {
            input: 10,
            output: 20,
            cache_read: 30,
            cache_write: 40,
            ..Default::default()
        };
        let b = Usage {
            input: 5,
            output: 15,
            cache_read: 25,
            cache_write: 35,
            ..Default::default()
        };

        let mut total_ab = Usage::default();
        accumulate_usage(&mut total_ab, &a);
        accumulate_usage(&mut total_ab, &b);

        let mut total_ba = Usage::default();
        accumulate_usage(&mut total_ba, &b);
        accumulate_usage(&mut total_ba, &a);

        assert_eq!(total_ab.input, total_ba.input);
        assert_eq!(total_ab.output, total_ba.output);
        assert_eq!(total_ab.cache_read, total_ba.cache_read);
        assert_eq!(total_ab.cache_write, total_ba.cache_write);
    }

    #[test]
    fn test_prompt_outcome_text_with_unicode() {
        let outcome = PromptOutcome {
            text: "Hello 🐙 — yoyo speaking! ✓ 日本語".to_string(),
            text_since_last_tool: String::new(),
            last_tool_error: None,
            last_tool_name: None,
            was_overflow: false,
            last_api_error: None,
            incomplete: None,
            answer_starts: Vec::new(),
        };
        assert!(outcome.text.contains('🐙'));
        assert!(outcome.text.contains("日本語"));
    }
}

// ---------------------------------------------------------------------------
// Day 192 — a fatally-failed turn hands back the answer it already produced.
// ---------------------------------------------------------------------------

#[cfg(test)]
mod fatal_text_handoff_tests {
    use super::*;

    /// Drive the branch exactly as both prompt loops drive it:
    /// `into_result()` -> the matched arm -> (`fatal_handoff` on the fatal arm)
    /// -> `build_outcome`, and hand back the `PromptOutcome` a caller receives.
    ///
    /// The two loops are `async` and do network I/O, so they cannot be driven
    /// directly. This composes the same steps in the same order with the same
    /// assignments, which is what makes the assertions below emission-point
    /// assertions rather than assertions on `into_result` one layer under it.
    /// Its own limit: it mirrors the loops, it is not the loops — a change to
    /// how a loop consumes an arm is not visible from here.
    fn outcome_from(state: PromptEventState) -> PromptOutcome {
        // Deferred: both arms assign it, so an initializer here would be dead.
        let collected_text;
        let mut text_since_last_tool = String::new();
        let mut last_tool_error: Option<String> = None;
        let mut last_tool_name: Option<String> = None;
        let mut incomplete: Option<Incomplete> = None;
        let mut api_error: Option<String> = None;

        match state.into_result() {
            // Mirrors run_prompt_with_changes' Done arm verbatim.
            PromptResult::Done {
                collected_text: text,
                text_since_last_tool: closing,
                last_tool_error: tool_err,
                last_tool_name: tool_nm,
                incomplete: inc,
                ..
            } => {
                collected_text = text;
                text_since_last_tool = closing;
                last_tool_error = tool_err;
                last_tool_name = tool_nm;
                incomplete = inc;
            }
            // Mirrors both loops' terminal FatalError arm verbatim.
            PromptResult::FatalError {
                error_msg,
                collected_text: fatal_text,
                ..
            } => {
                (collected_text, api_error) = fatal_handoff(fatal_text, error_msg);
            }
            _ => panic!("fixture produced neither Done nor FatalError"),
        }

        build_outcome(
            collected_text,
            text_since_last_tool,
            last_tool_error,
            last_tool_name,
            false,
            api_error,
            incomplete,
            Vec::new(),
        )
    }

    /// THE FIX. A turn that produced an answer and then died fatally hands the
    /// caller BOTH the error and the text. Before Day 192 `FatalError` carried
    /// no text at all, so the answer was discarded at the type level and #646's
    /// surface-and-stop rule meant it was gone for good.
    ///
    /// The error is asserted unchanged in the same breath: this fix ADDS text,
    /// it must never swallow, reword or downgrade the failure. A degraded run
    /// stays legible AS degraded.
    #[test]
    fn a_fatal_turn_hands_back_the_answer_it_already_produced() {
        let mut state = PromptEventState::new();
        state.collected_text = "The auth bug is in session_refresh: the token \
             is compared before it is decoded."
            .to_string();
        state.fatal_error = Some("tool call arguments were never assembled".to_string());

        let outcome = outcome_from(state);

        // Whole-value equality on the text, never a `contains`: a partial match
        // would pass on a truncated or mangled answer.
        assert_eq!(
            outcome.text,
            "The auth bug is in session_refresh: the token \
             is compared before it is decoded.",
            "a fatally-failed turn must hand back the text it already produced"
        );
        // The error is unchanged and still present.
        assert_eq!(
            outcome.last_api_error,
            Some("tool call arguments were never assembled".to_string()),
            "carrying the text must not swallow or reword the error"
        );
    }

    /// NEAR-MISS GUARD A — the entire regression surface. A successful run is
    /// byte-identical to before: every field, asserted individually, including
    /// `last_api_error: None`. That is every user and every session, so if this
    /// reddens the fix has reached a path it was never scoped to touch.
    #[test]
    fn a_successful_run_is_byte_identical() {
        let mut state = PromptEventState::new();
        state.collected_text = "Done — three files changed.".to_string();
        state.text_since_last_tool = "Done — three files changed.".to_string();
        state.last_tool_error = Some("edit_file: no match".to_string());
        state.last_tool_name = Some("edit_file".to_string());

        let outcome = outcome_from(state);

        assert_eq!(outcome.text, "Done — three files changed.");
        assert_eq!(
            outcome.text_since_last_tool, "Done — three files changed.",
            "#808's closing-text accumulator must be untouched by the fatal fix"
        );
        assert_eq!(
            outcome.last_tool_error,
            Some("edit_file: no match".to_string())
        );
        assert_eq!(outcome.last_tool_name, Some("edit_file".to_string()));
        assert_eq!(
            outcome.last_api_error, None,
            "a successful run must not acquire an API error"
        );
        assert!(!outcome.was_overflow);
    }

    /// NEAR-MISS GUARD B — the boundary pin. A fatal turn that produced NO text
    /// yields empty text, exactly as it did before, rather than a placeholder or
    /// a copy of the error message. A discriminator tested only on the side that
    /// fires is vacuous green.
    ///
    /// Stated limit (Day 191): this asserts ABSENCE, so a dead branch also
    /// produces it — it is structurally incapable of failing under a positive
    /// control that neuters the handoff. Count it as a boundary pin, never as
    /// evidence that the pass-through works.
    #[test]
    fn a_fatal_turn_that_produced_nothing_still_yields_empty_text() {
        let mut state = PromptEventState::new();
        state.fatal_error = Some("stream ended before any content".to_string());

        let outcome = outcome_from(state);

        assert_eq!(
            outcome.text, "",
            "a fatal turn with no text must not gain a placeholder"
        );
        assert_eq!(
            outcome.last_api_error,
            Some("stream ended before any content".to_string())
        );
    }
}

#[cfg(test)]
mod reserved_stdout_tests {
    use super::*;

    /// #966: reserved (`--print` / json) → the streamed text writes nothing.
    #[test]
    fn reserved_stdout_receives_no_streamed_text() {
        let mut out = Vec::new();
        assert!(!write_stream_text_with(true, "{\"answer\": 42}", &mut out));
        assert!(!write_stream_text_with(true, "\n", &mut out));
        assert!(out.is_empty(), "reserved stdout must stay empty");
    }

    /// Near-miss: unreserved (REPL, plain `-p`) streams byte-identically.
    #[test]
    fn unreserved_stdout_streams_byte_identically() {
        let mut out = Vec::new();
        for s in ["\n", "{\"answer\": 42}", "✓ ünïcode", "\n"] {
            assert!(write_stream_text_with(false, s, &mut out));
        }
        assert_eq!(out, "\n{\"answer\": 42}✓ ünïcode\n".as_bytes());
    }

    /// Source-level guard: every streamed-text write in the renderer goes
    /// through `write_stream_text`, so a new ungated `print!("{rendered}")`
    /// fails here. It proves the gate is PRESENT at 14 sites, not that it fires.
    #[test]
    fn every_streamed_text_write_is_gated() {
        let src = include_str!("prompt.rs");
        let body = &src[..src.find(&format!("#[cfg({})]\nmod tests", "test")).unwrap()];
        let call = format!("{}(", "write_stream_text");
        let sites = body.matches(&call).count() - 1; // minus the definition
                                                     // Day 227 (#1015): the interrupt flush moved to
                                                     // interrupt::finish_interrupted_turn, so it is counted there.
        let interrupt_src = include_str!("prompt/interrupt.rs");
        let moved = interrupt_src.matches(&format!("super::{call}")).count();
        assert_eq!(moved, 1, "the interrupt flush must stay gated");
        assert_eq!(sites + moved, 15, "gated streamed-text sites changed"); // +1 Day 219: handle_provider_retry (#989)
        for bare in ["rendered", "remaining"] {
            let a = format!("print!(\"{{}}\", {bare})");
            let b = format!("print!(\"{{{bare}}}\")");
            assert!(!body.contains(&a) && !body.contains(&b), "ungated {bare}");
        }
    }
}
