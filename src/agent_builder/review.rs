//! #1402: an independent reviewer before "done" in a non-interactive run.
//!
//! The final check (`final_check.rs`, #1401) asks the author to re-read the
//! request, and the author re-reads it the same way: in the owner's #1401
//! measurement one run's cross-check disagreed with its output and the model
//! rewrote the cross-check. This extension hands the request and the location
//! of the result, **and nothing else**, to a fresh read-only child (the
//! `explore_agent` shape: bash kept, no write/edit/rename tool), which checks
//! the result by running its own commands and ends with `VERDICT: PASS` or
//! `VERDICT: FAIL`. A `FAIL` goes back to the run once as a continuation.
//!
//! What the child receives is built by [`reviewer_task`], a pure function of
//! the original request and a [`ReviewInput`] (working directory + the paths
//! the run's file tools wrote). No assistant text, thinking, tool arguments
//! other than those paths, tool results or final answer reach it, and the
//! writer model never authors the reviewer's prompt.
//!
//! **Ordering: after the final check.** yoagent 0.28.3 (`extension.rs`,
//! `Extensions::on_stop`) calls every extension's `on_stop` at every stop, in
//! registration order, and sends every `Continue` (one line each). So both
//! hooks see the same stop; this one asks the final check's own predicate
//! ([`final_check::would_continue_now`]) and accepts at any stop where the
//! final check continues. It runs at the first stop the final check lets
//! through: the stop after the final-check round, or the first stop when the
//! final check is off or does not qualify. Why not "instead of" or "only when
//! the final check changed nothing": the owner's failure case was a run whose
//! final check passed wrongly, which "only when unchanged" would skip.
//!
//! One round per run: after the review ran (or was skipped for time), every
//! later stop is `Accept`. Final check (1) + review (1) stays under yoagent's
//! `max_stop_continues` default of 3.
//!
//! Trigger, the final check's: `-p`/piped, the current request used a work
//! tool, and time allows: skipped when 25% or less of `--time-budget` is left,
//! and the child gets at most half of what is left.
//!
//! **Opt-in since #1412.** It runs only when `--review` is passed, `review = true`
//! is read from config (#1414; ignored from an untrusted project), or
//! [`ENABLE_ENV`] (`YOYO_REVIEW`) is `1`/`true`/`yes`; [`DISABLE_ENV`]
//! (`YOYO_NO_REVIEW`) still forces it off and wins over all three ([`switched_on`]). The owner's 100-attempt measurement: 85 PASS,
//! 0 FAIL, 13 no verdict (8 at the 1M-token cap, 5 at 300 s), so on for everyone
//! charged every script for a second agent run that changed no outcome. The
//! final check is not affected and stays on by default.
//!
//! The child is `tools::build_review_agent_tool`: the `explore_agent` child
//! with its own turn cap, [`REVIEWER_MAX_TURNS`], built per review with its
//! duration bound in its own limits ([`child_limits`]). A missing verdict prints
//! [`missing_verdict_note`]: the child's stop line, turns and last lines.
//!
//! **Spend when cut short (#1412).** Until Day 301 the bound was an outer
//! `tokio::time::timeout`: on expiry the child's future was dropped, no
//! `ToolResult` existed, and its spend never reached `record_sub_agent_spend`
//! (yoagent's `SubAgentTool` returns `Err(Cancelled)` with no usage when
//! cancelled, so cancel-and-await does not help either). Now yoagent stops the
//! child itself at the bound (`Max duration reached`, checked between turns)
//! and returns a result that carries its usage; the outer timeout is only a
//! backstop, the bound plus [`BACKSTOP_GRACE`] for a last turn still streaming,
//! and if it fires the note says the spend is not in the totals.

use std::sync::Arc;
use std::time::Duration;

use yoagent::context::ExecutionLimits;
use yoagent::extension::{
    Extension, ExtensionError, RunContext, RunHooks, StopContext, StopDecision,
    DEFAULT_MAX_STOP_CONTINUES,
};
use yoagent::types::{AgentTool, ToolContext};
use yoagent::{AgentMessage, Content, Message, StopReason};

use super::final_check;
use crate::format::{DIM, RESET};

/// The extension's name.
pub(crate) const EXTENSION_NAME: &str = "review";

/// The env var that turns the review off for a run (any non-empty value).
/// Wins over [`ENABLE_ENV`], `--review` and `review = true`.
pub(crate) const DISABLE_ENV: &str = "YOYO_NO_REVIEW";

/// The env var that turns the review on (#1412: off by default); `--review`
/// and `review = true` are the other two ways (#1414).
pub(crate) const ENABLE_ENV: &str = "YOYO_REVIEW";

/// The child's duration bound when the run has no `--time-budget`: yoagent's
/// own sub-agent default, which the reviewer ran under before #1412.
pub(crate) const REVIEW_MAX_DURATION: Duration = Duration::from_secs(300);

/// The child's token cap: yoagent's sub-agent default, carried explicitly
/// because [`child_limits`] replaces the whole limits value.
const REVIEW_MAX_TOTAL_TOKENS: usize = 1_000_000;

/// How long past its duration bound the outer backstop waits. yoagent checks
/// the bound between turns, so a turn started just before it may still be
/// streaming; only a turn longer than this loses the child's spend.
pub(crate) const BACKSTOP_GRACE: Duration = Duration::from_secs(60);

/// The review is skipped when no more than this fraction of `--time-budget` is left.
const MIN_TIME_LEFT_FRACTION: f64 = 0.25;

/// The tools whose `path` argument names a file the run wrote.
const WRITE_TOOLS: &[&str] = &["write_file", "edit_file", "rename_symbol"];

/// The reviewer child's turn cap. `explore_agent` has 25
/// (`tools::SUB_AGENT_MAX_TURNS`); the owner's by-hand reviewer runs on
/// #1402, which never lost a verdict (12/12), ran top-level with
/// `--max-turns 40`. A child stopped by its cap ends on yoagent's
/// `[Agent stopped: …]` line, never on a verdict (see `review_tests.rs`).
pub(crate) const REVIEWER_MAX_TURNS: usize = 40;

/// How many of the child's last non-empty lines a missing verdict shows.
const MISSING_TAIL_LINES: usize = 5;

/// Each shown line is cut to this many characters (not bytes).
const MISSING_LINE_MAX_CHARS: usize = 200;

/// The verdict lines the child must end with.
const PASS_LINE: &str = "VERDICT: PASS";
const FAIL_LINE: &str = "VERDICT: FAIL";

/// Where the result is. Paths only: never contents or other arguments.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ReviewInput {
    pub(crate) cwd: String,
    pub(crate) written: Vec<String>,
}

/// The text of the current request: the last user message that is not an
/// extension's continuation (`final_check::request_start`).
pub(crate) fn original_request(messages: &[AgentMessage]) -> String {
    match messages.get(final_check::request_start(messages)) {
        Some(AgentMessage::Llm(Message::User { content, .. })) => content
            .iter()
            .filter_map(|c| match c {
                Content::Text { text } => Some(text.as_str()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    }
}

/// The `path` arguments of the current request's file-writing tool calls,
/// first-seen order, no duplicates.
pub(crate) fn written_paths(messages: &[AgentMessage]) -> Vec<String> {
    let start = final_check::request_start(messages);
    let mut out: Vec<String> = Vec::new();
    for m in &messages[start..] {
        let AgentMessage::Llm(Message::Assistant { content, .. }) = m else {
            continue;
        };
        for c in content {
            let Content::ToolCall {
                name, arguments, ..
            } = c
            else {
                continue;
            };
            if !WRITE_TOOLS.contains(&name.as_str()) {
                continue;
            }
            if let Some(p) = arguments.get("path").and_then(|v| v.as_str()) {
                if !p.is_empty() && !out.iter().any(|o| o == p) {
                    out.push(p.to_string());
                }
            }
        }
    }
    out
}

/// The reviewer's whole task. Pure: the request and where the result is, and
/// nothing from how the work was done. Generic on purpose: no task's words.
pub(crate) fn reviewer_task(request: &str, input: &ReviewInput) -> String {
    let written = if input.written.is_empty() {
        "none recorded (the work may have been done with shell commands)".to_string()
    } else {
        input
            .written
            .iter()
            .map(|p| format!("\n  - {p}"))
            .collect::<String>()
    };
    format!(
        "You are an independent reviewer. Someone was given the request below and says \
the work is done. You did not see the work being done, and you are not told what they \
think they did. Your job is to find any requirement of the request that the result does \
not meet.\n\n\
The request, as written:\n<<<\n{request}\n>>>\n\n\
Where the result is:\n\
- Working directory: {cwd}\n\
- Files written or edited there with file tools: {written}\n\
- If the directory is a git repository, you may run `git status` and `git diff` there \
yourself to see what changed. Changes made by commands may not be in the list above.\n\n\
How to review:\n\
1. List each requirement the request states: outputs and where they go, formats, numeric \
conditions, and how the request says a value is computed or judged.\n\
2. Check each one against the actual files and state by running your own commands. Where \
the request names a method, tool or reference, use that one.\n\
3. Never modify, create or delete anything the request asks for. You are reading, not \
fixing. Put any scratch file outside the working directory.\n\
4. Mark a requirement met only when a check you ran shows it. If one cannot be checked, \
say so and why. Do not report preferences or problems the request does not ask about.\n\
5. In your final message, list each requirement with what you ran and what you saw, then \
the problems you found. The very last line must be exactly `{PASS_LINE}` (every requirement \
you could check is met) or `{FAIL_LINE}` (at least one is not met), with nothing after it.",
        cwd = input.cwd,
    )
}

/// What the child's final text says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Verdict {
    Pass,
    /// The findings: everything above the verdict line.
    Fail(String),
    /// No verdict on the last non-empty line (inside a fence, mid-text, absent).
    Missing,
}

/// Read only the last non-empty line. A yoyo provenance header in front of
/// the child's text (`tool_wrappers::SUB_AGENT_OUTPUT_HEADER`) is dropped
/// from the findings.
pub(crate) fn parse_verdict(text: &str) -> Verdict {
    let body = text
        .strip_prefix(crate::tool_wrappers::SUB_AGENT_OUTPUT_HEADER)
        .unwrap_or(text);
    let mut lines: Vec<&str> = body.lines().collect();
    while lines.last().is_some_and(|l| l.trim().is_empty()) {
        lines.pop();
    }
    let Some(last) = lines.pop() else {
        return Verdict::Missing;
    };
    match last.trim() {
        PASS_LINE => Verdict::Pass,
        FAIL_LINE => Verdict::Fail(lines.join("\n").trim().to_string()),
        _ => Verdict::Missing,
    }
}

/// The stderr note for [`Verdict::Missing`]: why the child stopped, how many
/// turns it took, and its last lines, so the next missing verdict can be
/// diagnosed (#1402, the owner's ask 1). `turns` is the child's own count
/// (`SessionStats::turns` from the tool result), `None` when it reported none.
/// Every shown line is sanitized for the terminal and cut on a char boundary.
pub(crate) fn missing_verdict_note(text: &str, turns: Option<u32>) -> String {
    let body = text
        .strip_prefix(crate::tool_wrappers::SUB_AGENT_OUTPUT_HEADER)
        .unwrap_or(text);
    let lines: Vec<&str> = body.lines().filter(|l| !l.trim().is_empty()).collect();
    let stop = match lines.last() {
        Some(l)
            if l.trim()
                .starts_with(yoagent::agent_loop::AGENT_STOPPED_PREFIX) =>
        {
            crate::cli::sanitize_for_display(l.trim())
        }
        _ => "ended normally (no stop marker)".to_string(),
    };
    let turns = match turns {
        Some(n) => format!("{n} (cap {REVIEWER_MAX_TURNS})"),
        None => "not reported".to_string(),
    };
    let mut out = format!(
        "review gave no verdict; the answer stands unreviewed\n  \
         reviewer stop: {stop}\n  reviewer turns: {turns}\n  reviewer's last lines:"
    );
    if lines.is_empty() {
        out.push_str(" (none: it wrote no text)");
    }
    for line in &lines[lines.len().saturating_sub(MISSING_TAIL_LINES)..] {
        let shown = crate::cli::sanitize_for_display(line.trim_end());
        let mut cut: String = shown.chars().take(MISSING_LINE_MAX_CHARS).collect();
        if cut.len() < shown.len() {
            cut.push('…');
        }
        out.push_str("\n    | ");
        out.push_str(&cut);
    }
    out
}

/// The child's text blocks, joined the way the verdict is read from them.
pub(crate) fn result_text(result: &yoagent::types::ToolResult) -> String {
    result
        .content
        .iter()
        .filter_map(|c| match c {
            Content::Text { text } => Some(text.as_str()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// The continuation a `FAIL` sends back to the run.
pub(crate) fn findings_message(findings: &str) -> String {
    let findings = if findings.trim().is_empty() {
        "(it gave no details)"
    } else {
        findings.trim()
    };
    format!(
        "An independent reviewer, who saw only your request and the files, checked the \
result and reports:\n\n{findings}\n\nFix what it found, or say in your final message what \
it found and why you left it."
    )
}

/// What this stop gets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Gate {
    Accept,
    /// Skipped: this percentage of the time budget was left.
    SkipBudget(u32),
    /// Review, with the child bounded by this long (`None`: no `--time-budget`).
    Review(Option<Duration>),
}

/// Whether this stop gets the review. Pure: every input is passed in.
/// `budget` is `(fraction left, time left)`, `None` without `--time-budget`.
pub(crate) fn gate(
    stop: &StopContext<'_>,
    reviewed: bool,
    enabled: bool,
    final_check_continues: bool,
    budget: Option<(f64, Duration)>,
) -> Gate {
    let finished = matches!(
        stop.answer,
        Message::Assistant {
            stop_reason: StopReason::Stop,
            ..
        }
    );
    // A Continue past yoagent's cap would be dropped, findings and all.
    if reviewed
        || !enabled
        || !finished
        || final_check_continues
        || stop.continues >= DEFAULT_MAX_STOP_CONTINUES
        || !final_check::did_real_work(stop.messages)
    {
        return Gate::Accept;
    }
    match budget {
        Some((fraction, _)) if fraction <= MIN_TIME_LEFT_FRACTION => {
            Gate::SkipBudget((fraction.max(0.0) * 100.0).round() as u32)
        }
        Some((_, left)) => Gate::Review(Some(left / 2)),
        None => Gate::Review(None),
    }
}

/// `--review` or a read `review = true` (#1414). `cli.rs` records it at
/// startup, after the project-trust view, so an untrusted project's
/// `review = true` never reaches it.
static ASKED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Called by `cli.rs` when `--review` is passed or `review = true` is read.
pub(crate) fn record_asked() {
    ASKED.store(true, std::sync::atomic::Ordering::Relaxed);
}

/// Whether the switches turn the review on: `asked` (`--review` or
/// `review = true`), or [`ENABLE_ENV`] is `1`, `true` or `yes` (any case,
/// surrounding space ignored); and [`DISABLE_ENV`] is unset or empty, since
/// it beats all three. Pure: the values are passed in.
pub(crate) fn switched_on(asked: bool, enable: Option<&str>, disable: Option<&str>) -> bool {
    let asked = asked
        || enable.is_some_and(|v| {
            matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes")
        });
    asked && disable.is_none_or(|v| v.is_empty())
}

/// Non-interactive (`main.rs` marks `-p`/piped single-shot) and switched on
/// ([`switched_on`]). Independent of the final check's switch.
fn enabled_now() -> bool {
    crate::prompt::interrupt::is_single_shot()
        && switched_on(
            ASKED.load(std::sync::atomic::Ordering::Relaxed),
            std::env::var(ENABLE_ENV).ok().as_deref(),
            std::env::var(DISABLE_ENV).ok().as_deref(),
        )
}

/// The reviewer child's limits: its turn cap, yoagent's sub-agent token cap,
/// and `max_duration`, so yoagent stops it at the bound and its result (usage
/// included) comes back instead of being dropped by an outer timeout.
pub(crate) fn child_limits(max_turns: usize, max_duration: Duration) -> ExecutionLimits {
    ExecutionLimits::default()
        .with_max_turns(max_turns)
        .with_max_total_tokens(REVIEW_MAX_TOTAL_TOKENS)
        .with_max_duration(max_duration)
}

/// Builds the reviewer child for one review, given its duration bound.
pub(crate) type ChildFactory = Arc<dyn Fn(Duration) -> Arc<dyn AgentTool> + Send + Sync>;

fn budget_now() -> Option<(f64, Duration)> {
    let budget = crate::time_budget::configured()?;
    let left = crate::time_budget::remaining()?;
    Some((
        left.as_secs_f64() / budget.as_secs_f64().max(f64::MIN_POSITIVE),
        left,
    ))
}

fn cwd_now() -> String {
    std::env::current_dir()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|_| ".".to_string())
}

/// `git status --porcelain` here, or `None` outside a git repo. Read-only,
/// through the `src/git.rs` chokepoint.
fn git_state_now() -> Option<String> {
    crate::git::run_git(&["status", "--porcelain"]).ok()
}

fn note(text: &str) {
    eprintln!("{DIM}  {text}{RESET}");
}

/// The extension. Holds the built child; its inputs are read at stop time,
/// because `main.rs` marks a run single-shot after building the agent.
#[derive(Clone)]
pub(crate) struct ReviewExtension {
    child: ChildFactory,
    /// [`BACKSTOP_GRACE`]; a test shortens it.
    grace: Duration,
    enabled: fn() -> bool,
    budget: fn() -> Option<(f64, Duration)>,
    final_check_continues: fn(&StopContext<'_>) -> bool,
    cwd: fn() -> String,
    git_state: fn() -> Option<String>,
}

impl ReviewExtension {
    /// `child` must be read-only by construction and carry neither this
    /// extension nor the final check (`build_review_agent_tool` does neither).
    /// `child` is called once per review, with the duration bound.
    pub(crate) fn new(
        child: impl Fn(Duration) -> Box<dyn AgentTool> + Send + Sync + 'static,
    ) -> Self {
        Self {
            child: Arc::new(move |d| Arc::from(child(d))),
            grace: BACKSTOP_GRACE,
            enabled: enabled_now,
            budget: budget_now,
            final_check_continues: final_check::would_continue_now,
            cwd: cwd_now,
            git_state: git_state_now,
        }
    }
}

#[async_trait::async_trait]
impl Extension for ReviewExtension {
    fn name(&self) -> &str {
        EXTENSION_NAME
    }

    async fn start_run(&self, run: &RunContext<'_>) -> Result<Box<dyn RunHooks>, ExtensionError> {
        Ok(Box::new(ReviewHooks {
            ext: self.clone(),
            reviewed: false,
            cancel: run.cancel.clone(),
        }))
    }
}

struct ReviewHooks {
    ext: ReviewExtension,
    /// Set once the review ran or was skipped for time: one round per run.
    reviewed: bool,
    cancel: tokio_util::sync::CancellationToken,
}

impl ReviewHooks {
    async fn review(&self, stop: &StopContext<'_>, limit: Option<Duration>) -> StopDecision {
        let input = ReviewInput {
            cwd: (self.ext.cwd)(),
            written: written_paths(stop.messages),
        };
        let task = reviewer_task(&original_request(stop.messages), &input);
        note(&format!(
            "review: an independent reader, given only the request and the files, is checking \
             the result (on because {why}; {DISABLE_ENV}=1 turns it off)",
            why = if ASKED.load(std::sync::atomic::Ordering::Relaxed) {
                "--review or review = true asked for it"
            } else {
                "YOYO_REVIEW is set"
            }
        ));
        let before = (self.ext.git_state)();
        // The bound is the child's own (yoagent stops it and returns its
        // usage); the outer timeout is only a backstop past it.
        let bound = limit.unwrap_or(REVIEW_MAX_DURATION);
        let child = (self.ext.child)(bound);
        let token = self.cancel.child_token();
        let ctx = ToolContext::new("yoyo-review", child.name()).with_cancel(token.clone());
        let run = child.execute(serde_json::json!({ "task": task }), ctx);
        let outcome = match tokio::time::timeout(bound + self.ext.grace, run).await {
            Ok(r) => Some(r),
            Err(_) => {
                token.cancel();
                None
            }
        };
        if before.is_some() && (self.ext.git_state)() != before {
            note("review: the reviewer changed files (git status differs from before it ran)");
        }
        let result = match outcome {
            None => {
                note(&format!(
                    "review cut short: still running {}s past its {}s bound; the answer stands \
                     unreviewed, and the reviewer's spend is NOT in this run's totals",
                    self.ext.grace.as_secs(),
                    bound.as_secs()
                ));
                return StopDecision::Accept;
            }
            Some(Err(e)) => {
                note(&format!("review failed: {e}; the answer stands unreviewed"));
                return StopDecision::Accept;
            }
            Some(Ok(result)) => result,
        };
        // The child's spend joins the run's delegated spend (`sub_agents` in
        // `-p --output-format json`), the same record an `explore_agent` call
        // makes; `usage`/`cost_usd` stay the run's own, as for every child.
        crate::prompt::record_sub_agent_spend("yoyo-review", &result);
        let text = result_text(&result);
        match parse_verdict(&text) {
            Verdict::Pass => {
                note("review: PASS");
                StopDecision::Accept
            }
            Verdict::Fail(findings) => {
                note("review: FAIL, its findings go back to the run once");
                StopDecision::Continue(findings_message(&findings))
            }
            Verdict::Missing => {
                let turns = yoagent::SessionStats::from_sub_agent_result(&result).map(|s| s.turns);
                note(&missing_verdict_note(&text, turns));
                StopDecision::Accept
            }
        }
    }
}

#[async_trait::async_trait]
impl RunHooks for ReviewHooks {
    async fn on_stop(&mut self, stop: &StopContext<'_>) -> StopDecision {
        match gate(
            stop,
            self.reviewed,
            (self.ext.enabled)(),
            (self.ext.final_check_continues)(stop),
            (self.ext.budget)(),
        ) {
            Gate::Accept => StopDecision::Accept,
            Gate::SkipBudget(pct) => {
                self.reviewed = true;
                note(&format!("review skipped: {pct}% of the time budget left"));
                StopDecision::Accept
            }
            Gate::Review(limit) => {
                self.reviewed = true;
                self.review(stop, limit).await
            }
        }
    }
}

#[cfg(test)]
#[path = "review_tests.rs"]
mod review_tests;
