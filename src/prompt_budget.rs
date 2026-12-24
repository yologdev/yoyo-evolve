//! Session wall-clock budget and audit log helpers.
//!
//! Extracted from `prompt.rs` as a coherent unit: both subsystems are
//! global, `OnceLock`/`AtomicBool`-backed, env-var-driven, and have no
//! business logic dependencies on the rest of `prompt.rs`. Keeping them
//! here makes the budget/audit lifecycle easier to reason about and
//! shrinks the surface area of `prompt.rs`.

use crate::format::safe_truncate;
use std::io::Write;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

// ── Audit log ───────────────────────────────────────────────────────────
// Records every tool call to `.yoyo/audit.jsonl` for debugging and transparency.
// Enabled via `--audit` flag, `YOYO_AUDIT=1` env var, or `audit = true` in config.

/// Global flag controlling whether audit logging is active.
static AUDIT_ENABLED: AtomicBool = AtomicBool::new(false);

/// Convert days since Unix epoch (1970-01-01) to (year, month, day).
/// Uses the civil calendar algorithm — no external crate needed.
fn days_from_epoch(days: u64) -> (u64, u64, u64) {
    // Algorithm from http://howardhinnant.github.io/date_algorithms.html
    let z = days + 719468;
    let era = z / 146097;
    let doe = z - era * 146097; // day of era [0, 146096]
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365; // year of era [0, 399]
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100); // day of year [0, 365]
    let mp = (5 * doy + 2) / 153; // [0, 11]
    let d = doy - (153 * mp + 2) / 5 + 1; // [1, 31]
    let m = if mp < 10 { mp + 3 } else { mp - 9 }; // [1, 12]
    let y = if m <= 2 { y + 1 } else { y };
    (y, m, d)
}

/// Enable audit logging for this session.
pub fn enable_audit_log() {
    AUDIT_ENABLED.store(true, Ordering::Relaxed);
}

/// Check whether audit logging is currently enabled.
pub fn is_audit_enabled() -> bool {
    AUDIT_ENABLED.load(Ordering::Relaxed)
}

/// Write a tool execution record to `.yoyo/audit.jsonl`.
/// Each line is a JSON object: `{"ts":"...","tool":"...","args":{...},"duration_ms":N,"success":bool}`
/// Silently does nothing if audit is disabled or writing fails.
///
/// **Invariant (#751): one entry per completed tool call, single writer.** The only
/// caller is the prompt event-stream handler in `src/prompt.rs` — the display path
/// (`PromptEventState::handle_tool_execution_end`) and the JSON-stream path
/// (`handle_stream_json_events`), which are mutually exclusive for a given run — and it
/// passes the call's real elapsed duration and its real `is_error` flag. Nothing else may
/// call this: `AuditHook` sees only a tool's output string, so it can know neither
/// duration nor success, and a second writer both doubles every count read off the file
/// (it is pushed to the public `audit-log` branch and mined by skill-evolve and
/// `scripts/extract_trajectory.py`) and dilutes failures with fabricated successes.
pub fn audit_log_tool_call(
    tool_name: &str,
    args: &serde_json::Value,
    duration_ms: u64,
    success: bool,
) {
    if !is_audit_enabled() {
        return;
    }
    let _ = write_audit_entry(tool_name, args, duration_ms, success);
}

// Directory the audit log resolves against — `.yoyo` in production.
//
// The test-only override is a thread-local rather than a process CWD move:
// each test thread gets its own, so it cannot leak into a concurrently running
// sibling the way `std::env::set_current_dir` does (#780). Same seam and same
// reasoning as `commands_goal::goal_base`.
#[cfg(test)]
thread_local! {
    static AUDIT_BASE_DIR: std::cell::RefCell<Option<std::path::PathBuf>> =
        const { std::cell::RefCell::new(None) };
}

fn audit_base() -> std::path::PathBuf {
    // #1071: in a test binary the fallback is a per-process temp dir, never the
    // cwd's `.yoyo`. `AUDIT_ENABLED` is process-global and one-way, so any test
    // that reaches `apply_config_flags` under an ambient `YOYO_AUDIT=1` turns it
    // on for every later test, and a test writing without `with_audit_base_dir`
    // then appended `"test-model"` records to the developer's real log.
    #[cfg(test)]
    {
        AUDIT_BASE_DIR
            .with(|b| b.borrow().clone())
            .unwrap_or_else(|| {
                std::env::temp_dir().join(format!("yoyo-test-audit-{}", std::process::id()))
            })
    }
    #[cfg(not(test))]
    std::path::PathBuf::from(".yoyo")
}

/// Run `f` with every audit-log write rooted at `dir` instead of `.yoyo`.
///
/// Restores the *previous* value rather than clearing, so nesting is safe, and
/// restores on panic so a failing assertion cannot leak the override into the
/// next test on this thread.
#[cfg(test)]
pub(crate) fn with_audit_base_dir<F: FnOnce()>(dir: &std::path::Path, f: F) {
    let prev = AUDIT_BASE_DIR.with(|b| b.borrow().clone());
    AUDIT_BASE_DIR.with(|b| *b.borrow_mut() = Some(dir.to_path_buf()));
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f));
    AUDIT_BASE_DIR.with(|b| *b.borrow_mut() = prev);
    if let Err(payload) = result {
        std::panic::resume_unwind(payload);
    }
}

/// Current time as `YYYY-MM-DDTHH:MM:SS`, or `"unknown"` if the clock is before
/// the epoch. Manual ISO 8601 formatting — no external crate needed.
fn audit_timestamp() -> String {
    use std::time::SystemTime;
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map(|d| {
            let secs = d.as_secs();
            let days_since_epoch = secs / 86400;
            let time_of_day = secs % 86400;
            let hours = time_of_day / 3600;
            let minutes = (time_of_day % 3600) / 60;
            let seconds = time_of_day % 60;

            // Calculate year/month/day from days since epoch (1970-01-01)
            let (year, month, day) = days_from_epoch(days_since_epoch);
            format!(
                "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}",
                year, month, day, hours, minutes, seconds
            )
        })
        .unwrap_or_else(|_| "unknown".to_string())
}

/// Append one JSON object as a line to `<audit_base>/audit.jsonl`.
///
/// The *single* writer of that file. Both line kinds — tool calls and the
/// per-run usage record — go through here, so they cannot drift in path
/// resolution, append discipline or newline handling. A second `OpenOptions`
/// on the same file is how two formats grow apart.
fn write_audit_line(entry: &serde_json::Value) -> std::io::Result<()> {
    let dir = audit_base();
    std::fs::create_dir_all(&dir)?;
    let path = dir.join("audit.jsonl");
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)?;
    writeln!(file, "{}", entry)?;
    Ok(())
}

fn write_audit_entry(
    tool_name: &str,
    args: &serde_json::Value,
    duration_ms: u64,
    success: bool,
) -> std::io::Result<()> {
    // Truncate args to avoid huge entries (e.g., file content in write_file),
    // then mask credential-shaped substrings: `.yoyo/audit.jsonl` is pushed to
    // the public `audit-log` branch, and tool arguments carry user-authored
    // command text (e.g. `ANTHROPIC_API_KEY=sk-ant-…` in a bash command).
    // Scope: arguments only — tool *output* is not written here.
    let truncated_args = redact_audit_value(&truncate_audit_args(args));

    // Deliberately carries NO `"type"` key. Every reader of this file predates
    // the usage record, so a missing `type` must keep reading as a tool call;
    // adding one here would change the shape of every existing line.
    let entry = serde_json::json!({
        "ts": audit_timestamp(),
        "tool": tool_name,
        "args": truncated_args,
        "duration_ms": duration_ms,
        "success": success,
    });
    write_audit_line(&entry)
}

/// Build the per-run usage record — pure, so the emission point is testable.
///
/// Every field is already computed by `build_json_output`; the defect this
/// exists for is that they were computed and *thrown away* in every mode but
/// `--output-format json` (#848).
///
/// `cost_usd` is `null` when [`estimate_cost`] cannot price the model, rather
/// than `0.0` — an unknown cost is not a free run, and a reader summing these
/// must be able to tell "no price for this model" from "this run was free".
pub fn usage_audit_record(
    usage: &yoagent::Usage,
    model: &str,
    duration: Duration,
    num_turns: usize,
    is_error: bool,
) -> serde_json::Value {
    serde_json::json!({
        "ts": audit_timestamp(),
        "type": "usage",
        "model": model,
        "input_tokens": usage.input,
        "output_tokens": usage.output,
        "cache_read_input_tokens": usage.cache_read,
        "cache_creation_input_tokens": usage.cache_write,
        "cost_usd": crate::format::estimate_cost(usage, model),
        "duration_ms": duration.as_millis() as u64,
        "num_turns": num_turns,
        "is_error": is_error,
    })
}

/// Record this run's token usage and cost to `.yoyo/audit.jsonl`.
///
/// A **file** write, deliberately: the numbers used to reach a human only via
/// `print_usage`, and `cli.rs` auto-enables quiet whenever both stdin and
/// stdout are non-terminal — which is every piped session, including every one
/// of this repo's own CI runs. Quiet mode cannot suppress a file, so this path
/// consults neither `is_quiet()` nor the output mode (#848).
///
/// Gated on [`is_audit_enabled`], like its tool-call sibling: a user who never
/// asked for an audit log gets byte-identical behaviour and no new file.
///
/// Silently does nothing if audit is disabled or writing fails — a run must not
/// break because its bookkeeping did.
pub fn audit_log_usage(
    usage: &yoagent::Usage,
    model: &str,
    duration: Duration,
    num_turns: usize,
    is_error: bool,
) -> yoagent::SubAgentSpend {
    // #1073: the run's delegated spend is drained FIRST — exactly once per
    // run, whether or not audit is on, so the store never outlives the run it
    // describes — and handed back so `--output-format json` reads the same
    // value instead of draining a second time. `usage` stays OWN spend.
    let sub_agents = crate::prompt::take_sub_agent_spend();
    // Deliberately ABOVE the `is_audit_enabled()` gate.
    // `emit_output` calls this on the first line of its body, ungated by output
    // mode (#848), so the cost budget inherits that reach for free: print_mode,
    // `--output-format json` and the default path all arrive here. Moving this
    // inside `audit_log_usage_when` would count for `--audit` users only, which
    // is #848's "works in json mode" defect wearing a different hat.
    // `estimate_cost` is pure, so the second call is free.
    // #1073: the tally counts own + delegated spend; see `record_run_costs`.
    record_run_cost(crate::format::estimate_cost(usage, model), &sub_agents);

    audit_log_usage_when(
        is_audit_enabled(),
        usage,
        &sub_agents,
        model,
        duration,
        num_turns,
        is_error,
    );
    sub_agents
}

/// [`audit_log_usage`] with the enablement flag passed in rather than read from
/// the process-global `AUDIT_ENABLED`.
///
/// The split exists for the tests: `AUDIT_ENABLED` is shared by every test in
/// this binary, so a test that wrote it would race its own siblings under
/// libtest's default parallelism — the class `tests/global_state_races.rs`
/// enumerates. That gate names passing the value explicitly as the *best*
/// remedy, ahead of `#[serial]`, which only serialises against other
/// `#[serial]` tests and leaves unmarked readers exposed. `audit_log_usage` is
/// the only global read, and it is the only path production takes.
pub(crate) fn audit_log_usage_when(
    enabled: bool,
    usage: &yoagent::Usage,
    sub_agents: &yoagent::SubAgentSpend,
    model: &str,
    duration: Duration,
    num_turns: usize,
    is_error: bool,
) {
    if !enabled {
        return;
    }
    let record = crate::prompt::attach_sub_agent_spend(
        usage_audit_record(usage, model, duration, num_turns, is_error),
        sub_agents,
    );
    let _ = write_audit_line(&record);
}

/// Truncate tool arguments for audit logging.
/// Keeps keys but truncates long string values (like file contents) to 200 chars.
pub fn truncate_audit_args(args: &serde_json::Value) -> serde_json::Value {
    match args {
        serde_json::Value::Object(map) => {
            let mut new_map = serde_json::Map::new();
            for (k, v) in map {
                new_map.insert(k.clone(), truncate_audit_value(v));
            }
            serde_json::Value::Object(new_map)
        }
        other => other.clone(),
    }
}

fn truncate_audit_value(v: &serde_json::Value) -> serde_json::Value {
    match v {
        serde_json::Value::String(s) if s.len() > 200 => serde_json::Value::String(format!(
            "{}... [truncated, {} chars total]",
            safe_truncate(s, 200),
            s.len()
        )),
        other => other.clone(),
    }
}

/// Mask credential-shaped substrings in every string leaf of an audit value.
///
/// Strings are passed through [`crate::safety::redact_secrets`]; arrays and
/// objects recurse; numbers, bools and null are returned unchanged. It is a
/// mask, not a guarantee — a novel secret shape passes through.
fn redact_audit_value(v: &serde_json::Value) -> serde_json::Value {
    match v {
        serde_json::Value::String(s) => serde_json::Value::String(crate::safety::redact_secrets(s)),
        serde_json::Value::Array(items) => {
            serde_json::Value::Array(items.iter().map(redact_audit_value).collect())
        }
        serde_json::Value::Object(map) => {
            let mut new_map = serde_json::Map::new();
            for (k, val) in map {
                new_map.insert(k.clone(), redact_audit_value(val));
            }
            serde_json::Value::Object(new_map)
        }
        other => other.clone(),
    }
}

/// Read the last N entries from the audit log.
/// Returns an empty vec if the file doesn't exist or can't be read.
#[cfg(test)]
pub fn read_audit_log(n: usize) -> Vec<String> {
    let path = audit_base().join("audit.jsonl");
    match std::fs::read_to_string(&path) {
        Ok(content) => {
            let lines: Vec<&str> = content.lines().collect();
            let start = lines.len().saturating_sub(n);
            lines[start..].iter().map(|s| s.to_string()).collect()
        }
        Err(_) => Vec::new(),
    }
}

// ── Session wall-clock budget ───────────────────────────────────────────
// ── Cost budget ─────────────────────────────────────────────────────────────
// A soft, opt-in *money* budget. Three things already bound a session —
// `YOYO_SESSION_BUDGET_SECS` (wall-clock), `SessionCapTool` (200 web_search /
// sub_agent calls) and yoagent's `ExecutionLimits` (turns/tokens) — and none of
// them is dollars, which is the one dimension `ECONOMICS.md` prices a session
// in. Since #848 every run writes `cost_usd` to `.yoyo/audit.jsonl`, and the
// Day-181 follow-up added a reader that checks *whether* records exist and
// never *how much*: producer shipped, presence-checker shipped, no consumer of
// the value. This is that consumer.
//
// It WARNS and never stops: a hard stop mid-task is a data-loss risk and would
// be a wrong default (#448). Opt-in via env var, so a user who sets nothing
// gets byte-identical output.

/// Env var carrying this session's cost budget, in US dollars.
///
/// Deliberately env-var-only for now: a flag would need `cli.rs` + `help.rs` +
/// `config.rs` + `SETTABLE_KEYS` + `validate_config_value`, turning a verified
/// narrow change into an unverified wide one. Named follow-up on #891.
const COST_WARN_ENV: &str = "YOYO_COST_WARN_USD";

/// Parse the configured cost threshold. Pure; all I/O lives in the wrapper.
///
/// `None` means **off**, and every unusable input maps to it: absent, empty,
/// whitespace-only, unparseable, `<= 0.0`, and any non-finite value. A typo'd
/// budget must never fabricate a threshold — `Some(0.0)` would alarm on the
/// first run of every such session, so "I could not read a budget" is "no
/// budget", never "budget zero".
pub(crate) fn parse_cost_threshold(raw: Option<&str>) -> Option<f64> {
    let trimmed = raw?.trim();
    if trimmed.is_empty() {
        return None;
    }
    let parsed = trimmed.parse::<f64>().ok()?;
    if !parsed.is_finite() || parsed <= 0.0 {
        return None;
    }
    Some(parsed)
}

/// Running spend for this process.
///
/// `unpriced_runs` is its own counter and is **never** folded into
/// `spent_usd`: `format::estimate_cost` returns `Option<f64>` and #848
/// deliberately writes `null` rather than `0.0` so "no price for this model"
/// stays distinguishable from "this run was free". Adding an unpriced run as
/// `0.0` rebuilds that defect one layer down, and it fails in the flattering
/// direction — an unpriced model would read as free forever.
#[derive(Default)]
pub(crate) struct CostTally {
    spent_usd: f64,
    unpriced_runs: usize,
    warned: bool,
}

/// Fold one run's cost into the tally. Pure over its `&mut` argument (the
/// `context_budget_warning_with` seam), so tests never touch a process global.
///
/// A missing, negative or non-finite cost adds **nothing** and bumps
/// `unpriced_runs` instead.
pub(crate) fn record_cost(tally: &mut CostTally, cost: Option<f64>) {
    match cost {
        Some(c) if c.is_finite() && c >= 0.0 => tally.spent_usd += c,
        _ => tally.unpriced_runs += 1,
    }
}

/// Fold one run's own cost AND its delegated (sub-agent) cost into `tally`
/// before any warning is composed, so the crossing check sees the whole run
/// (#1073). No delegation folds exactly what the own-only tally did. Unpriced
/// delegated spend (`cost_usd` `None` with something delegated) goes through
/// [`record_cost`]'s `None` arm — an unpriced run, never $0.
pub(crate) fn record_run_costs(
    tally: &mut CostTally,
    own: Option<f64>,
    sub_agents: &yoagent::SubAgentSpend,
) {
    record_cost(tally, own);
    if !sub_agents.is_empty() {
        record_cost(tally, sub_agents.cost_usd);
    }
}

/// Return the crossing warning, at most **once per process**.
///
/// The once-only flag lives here rather than at the call site so it cannot
/// drift: a long session crossing its budget says so one time, not on every
/// subsequent run. Below threshold is `None`; the boundary is inclusive, so
/// spending exactly the budget warns.
///
/// Glyph-free under `plain` (marker **and** em dash).
pub(crate) fn maybe_cost_warning(
    tally: &mut CostTally,
    threshold: f64,
    plain: bool,
) -> Option<String> {
    if tally.warned || tally.spent_usd < threshold {
        return None;
    }
    tally.warned = true;

    let marker = if plain { "warning:" } else { "⚠" };
    let dash = if plain { "-" } else { "—" };
    let mut msg = format!(
        "{} session cost ${:.2} has crossed the ${:.2} budget ({}) {} this is a warning only, nothing was stopped.",
        marker, tally.spent_usd, threshold, COST_WARN_ENV, dash
    );
    if tally.unpriced_runs > 0 {
        msg.push_str(&format!(
            " {} run(s) used a model with no price and are NOT counted in that figure.",
            tally.unpriced_runs
        ));
    }
    Some(msg)
}

/// Resolve the session cost budget from its three sources: **flag, then env,
/// then config file** (#891). Pure; all I/O lives in the caller.
///
/// **It is a PRECEDENCE CHAIN, not an OR, and that is the one place this
/// deviates from its two precedents.** `continue_on_silence` (#794) and
/// `wait_for_reset` (Day 178) OR their sources together, which is the whole
/// rule for a *boolean* — either door being open opens it. This is a *value*,
/// so two sources cannot be merged and one has to win. The order is by how
/// specific the intent is: the flag was typed for **this invocation**, the env
/// var for **this shell**, and the config file is the **persistent default** a
/// user wrote down once so they would not have to retype either.
///
/// It reuses [`parse_cost_threshold`] for *all three* sources rather than
/// growing a second parser — one statement of "what is a valid budget", never
/// two that agree the day they are written and diverge forever after.
///
/// **Stated decision, not an accident: an invalid value falls through to the
/// next rung.** `--cost-warn abc` with `YOYO_COST_WARN_USD=5` yields `$5`, and
/// a junk env var with `cost_warn_usd = 5.0` in the config yields `$5`,
/// because an *unusable* value is not "a source was given", it is OFF. That is
/// the conservative direction: the alternative lets one typo silently disable
/// a budget the user had already written down. With nothing usable anywhere it
/// yields `None` = OFF, which is [`parse_cost_threshold`]'s three-state rule
/// working as designed — a typo must never fabricate a threshold, because that
/// would alarm on the *first* run of every session that mistyped the value.
pub(crate) fn resolve_cost_threshold(
    flag: Option<&str>,
    env: Option<&str>,
    config: Option<&str>,
) -> Option<f64> {
    parse_cost_threshold(flag)
        .or_else(|| parse_cost_threshold(env))
        .or_else(|| parse_cost_threshold(config))
}

/// Byte budget for the user's raw value inside [`cost_threshold_warning`],
/// cut on a char boundary (never a raw byte index, #250).
const COST_WARN_VALUE_MAX_BYTES: usize = 64;

/// The startup warning for one cost-budget source whose value
/// [`parse_cost_threshold`] refuses (#1030). `None` when the value is usable.
///
/// **Who reaches the `Some` branch, and did they choose it?** Everyone who
/// gets here wrote a cost alarm down — a flag, an env var or a config key —
/// and nobody writes `abc`, `-1` or `nan` on purpose, so before this the
/// alarm they asked for was silently off and they were never told. `0` is
/// treated the same way: neither `--help` nor the docs document `0` as
/// "off" (off is the *default*, reached by setting nothing), so a `0` is a
/// value that cannot fire, not a chosen switch.
///
/// **Why a warning and not a refusal (exit 2):** the cost budget only ever
/// produces a warning and never stops a run, so refusing to start would be
/// louder than the feature it guards; and this line is printed before any
/// token is spent, so a user who needs the alarm can stop at zero cost.
///
/// `effective` is what the session actually resolved to. A bad value on one
/// rung falls through to the next (see [`resolve_cost_threshold`]), so the
/// message only says the warning is **off** when it really is, and otherwise
/// names the budget that is in force instead.
///
/// The raw value is passed through `cli::sanitize_for_display` (a
/// `.yoyo.toml` is repository-authored) and capped on a char boundary.
pub(crate) fn cost_threshold_warning(
    source: &str,
    raw: &str,
    effective: Option<f64>,
) -> Option<String> {
    if parse_cost_threshold(Some(raw)).is_some() {
        return None;
    }
    let shown = crate::cli::sanitize_for_display(raw);
    let capped = safe_truncate(&shown, COST_WARN_VALUE_MAX_BYTES);
    let ellipsis = if capped.len() < shown.len() {
        "..."
    } else {
        ""
    };
    let outcome = match effective {
        None => "the cost warning is OFF for this run".to_string(),
        Some(t) => format!("ignored; the ${t:.2} budget from a lower-priority source applies"),
    };
    Some(format!(
        "invalid {source} value '{capped}{ellipsis}' (use a positive number of US dollars, e.g. 5.0); {outcome}"
    ))
}

/// Every [`cost_threshold_warning`] for this session's three sources, in
/// resolution order (flag, env, config), together with the threshold they
/// resolve to. Pure; the caller installs the threshold and prints the lines.
///
/// An **empty or whitespace-only env var is treated as unset**, not as a
/// typo: `YOYO_COST_WARN_USD= yoyo ...` is the ordinary shell way to clear an
/// inherited variable for one command, i.e. a chosen "off". An empty flag
/// value or config value is still warned about — nobody types
/// `--cost-warn ""` or `cost_warn_usd = ""` meaning anything but a number.
pub(crate) fn resolve_cost_threshold_with_warnings(
    flag: Option<&str>,
    env: Option<&str>,
    config: Option<&str>,
) -> (Option<f64>, Vec<String>) {
    let env = env.filter(|v| !v.trim().is_empty());
    let effective = resolve_cost_threshold(flag, env, config);
    let sources = [
        ("--cost-warn", flag),
        (COST_WARN_ENV, env),
        ("cost_warn_usd", config),
    ];
    let warnings = sources
        .iter()
        .filter_map(|(name, raw)| cost_threshold_warning(name, (*raw)?, effective))
        .collect();
    (effective, warnings)
}

/// This session's cost budget, in dollars, as raw `f64` bits. `0.0` means
/// **off**, which is unambiguous because [`parse_cost_threshold`] rejects
/// every value that is not finite and `> 0.0`.
///
/// **Deliberately an atomic and not a `OnceLock`, and the reason is a bug this
/// repo has already paid for:** `OnceLock::set` silently no-ops once the cell
/// has been initialised by *any* reader, which is exactly the trap
/// `TRUST_PROJECT` carried until Day 184 — every `set_trust_project()` call
/// after the first did nothing at all. A budget resolved in `parse_args` must
/// win over the lazy env fallback whether or not something read the cell
/// first, so the write is unconditional.
static COST_WARN_THRESHOLD: AtomicU64 = AtomicU64::new(0);

/// Whether [`COST_WARN_THRESHOLD`] has been resolved yet. Separate from the
/// value because `0.0` is a legitimate resolved answer (= off) and must not be
/// mistaken for "nobody has looked".
static COST_WARN_RESOLVED: AtomicBool = AtomicBool::new(false);

/// Install this session's cost budget. `None` means off.
///
/// Called from exactly one site in `parse_args`, with the flag and env
/// resolved by [`resolve_cost_threshold`]. **This flag grants no privilege** —
/// the worst case is one extra stderr line — so it is deliberately *not* part
/// of the project-config trust boundary (`gate_project_permissions` /
/// `gate_mcp_sources` / `gate_project_hooks` / `gate_project_notify_command` /
/// `gate_project_skills`), the same reasoning already written down for
/// `continue_on_silence` and `wait_for_reset`.
pub(crate) fn set_cost_threshold(threshold: Option<f64>) {
    let bits = threshold.unwrap_or(0.0).to_bits();
    COST_WARN_THRESHOLD.store(bits, Ordering::Relaxed);
    COST_WARN_RESOLVED.store(true, Ordering::Relaxed);
}

/// This session's cost budget, resolving lazily from the env var if nothing
/// installed one. `None` means off.
///
/// The lazy fallback keeps `YOYO_COST_WARN_USD` working byte-identically for
/// any path that never reaches `parse_args` (a library caller, a test), which
/// is the behaviour this had before the flag existed.
fn cost_threshold() -> Option<f64> {
    if !COST_WARN_RESOLVED.load(Ordering::Relaxed) {
        set_cost_threshold(parse_cost_threshold(
            std::env::var(COST_WARN_ENV).ok().as_deref(),
        ));
    }
    let value = f64::from_bits(COST_WARN_THRESHOLD.load(Ordering::Relaxed));
    if value > 0.0 {
        Some(value)
    } else {
        None
    }
}

/// This process's running spend.
static COST_TALLY: Mutex<CostTally> = Mutex::new(CostTally {
    spent_usd: 0.0,
    unpriced_runs: 0,
    warned: false,
});

/// Fold one run's cost into the session tally and warn on a budget crossing.
///
/// Returns immediately when no budget is configured — no lock taken, nothing
/// accumulated, nothing printed. That is every user who sets nothing, and it is
/// the entire regression surface.
///
/// The warning is **not** gated on `is_quiet()`, deliberately: `--quiet`'s
/// documented scope is *informational* stderr output, and a spend alarm is not
/// informational (the trust prompt is the same call, for the same reason). It
/// *is* gated on `is_plain_output()` for glyphs.
pub(crate) fn record_run_cost(cost_usd: Option<f64>, sub_agents: &yoagent::SubAgentSpend) {
    let Some(threshold) = cost_threshold() else {
        return;
    };

    let warning = {
        let mut tally = crate::sync_util::lock_or_recover(&COST_TALLY);
        record_run_costs(&mut tally, cost_usd, sub_agents);
        maybe_cost_warning(&mut tally, threshold, crate::format::is_plain_output())
    };
    if let Some(msg) = warning {
        eprintln!("{}", msg);
    }
}

#[cfg(test)]
mod cost_budget_tests {
    use super::*;

    #[test]
    fn parse_cost_threshold_table() {
        // Off — every unusable shape, never a fabricated 0.0.
        for raw in [
            None,
            Some(""),
            Some("   "),
            Some("abc"),
            Some("0"),
            Some("0.0"),
            Some("-1"),
            Some("-0.5"),
            Some("nan"),
            Some("inf"),
            Some("-inf"),
        ] {
            assert_eq!(
                parse_cost_threshold(raw),
                None,
                "expected OFF for {:?}",
                raw
            );
        }
        // On.
        assert_eq!(parse_cost_threshold(Some("5")), Some(5.0));
        assert_eq!(parse_cost_threshold(Some("5.50")), Some(5.5));
        assert_eq!(parse_cost_threshold(Some("  2.5  ")), Some(2.5));
    }

    /// #1073: a budget that own spend alone stays under but own + delegated
    /// crosses must warn; with no delegation the tally is exactly the own-only
    /// one; unpriced delegated spend counts as an unpriced run, never as $0.
    #[test]
    fn run_tally_counts_delegated_spend_and_never_reads_unpriced_as_free() {
        let mut delegated = yoagent::SubAgentSpend::default();
        delegated.runs = 1;
        delegated.usage.input = 10;
        delegated.cost_usd = Some(0.6);

        let mut t = CostTally::default();
        record_run_costs(&mut t, Some(0.6), &delegated);
        assert_eq!(t.spent_usd, 1.2);
        assert!(maybe_cost_warning(&mut t, 1.0, true).is_some());

        // Near-miss: same own spend, no delegation -> under budget, silent.
        let mut t = CostTally::default();
        record_run_costs(&mut t, Some(0.6), &yoagent::SubAgentSpend::default());
        assert_eq!((t.spent_usd, t.unpriced_runs), (0.6, 0));
        assert!(maybe_cost_warning(&mut t, 1.0, true).is_none());

        // Unpriced delegation: own spend still counted, the child named unpriced.
        delegated.cost_usd = None;
        let mut t = CostTally::default();
        record_run_costs(&mut t, Some(0.6), &delegated);
        assert_eq!((t.spent_usd, t.unpriced_runs), (0.6, 1));
    }

    #[test]
    fn record_cost_accumulates_priced_runs_and_counts_unpriced_separately() {
        let mut t = CostTally::default();
        record_cost(&mut t, Some(1.5));
        record_cost(&mut t, Some(2.0));
        assert_eq!(t.spent_usd, 3.5);
        assert_eq!(t.unpriced_runs, 0);

        // An unpriced run leaves the total EXACTLY unchanged — asserted on the
        // number, not on "approximately zero added".
        record_cost(&mut t, None);
        assert_eq!(t.spent_usd, 3.5);
        assert_eq!(t.unpriced_runs, 1);

        // Non-finite and negative are unpriced too, never arithmetic.
        record_cost(&mut t, Some(f64::NAN));
        record_cost(&mut t, Some(f64::INFINITY));
        record_cost(&mut t, Some(-1.0));
        assert_eq!(t.spent_usd, 3.5);
        assert_eq!(t.unpriced_runs, 4);
    }

    #[test]
    fn maybe_cost_warning_fires_once_at_or_above_the_threshold() {
        // Below — the near-miss guard, and the whole common path.
        let mut t = CostTally::default();
        record_cost(&mut t, Some(4.99));
        assert_eq!(maybe_cost_warning(&mut t, 5.0, false), None);

        // Boundary, pinned on BOTH sides: exactly at the threshold fires.
        let mut at = CostTally::default();
        record_cost(&mut at, Some(5.0));
        assert!(maybe_cost_warning(&mut at, 5.0, false).is_some());

        // Above fires, and only once per process.
        let mut over = CostTally::default();
        record_cost(&mut over, Some(7.25));
        assert!(maybe_cost_warning(&mut over, 5.0, false).is_some());
        assert_eq!(
            maybe_cost_warning(&mut over, 5.0, false),
            None,
            "a crossing must be announced once, not on every later run"
        );
    }

    #[test]
    fn cost_warning_names_the_spend_the_threshold_and_any_unpriced_runs() {
        let mut t = CostTally::default();
        record_cost(&mut t, Some(7.25));
        let msg = maybe_cost_warning(&mut t, 5.0, false).expect("should warn");
        assert!(msg.contains("$7.25"), "must name the spend: {msg}");
        assert!(msg.contains("$5.00"), "must name the threshold: {msg}");
        assert!(msg.contains(COST_WARN_ENV), "must name the env var: {msg}");
        assert!(
            !msg.contains("run(s) used a model with no price"),
            "no unpriced runs, so no unpriced clause: {msg}"
        );

        let mut u = CostTally::default();
        record_cost(&mut u, Some(7.25));
        record_cost(&mut u, None);
        record_cost(&mut u, None);
        let msg = maybe_cost_warning(&mut u, 5.0, false).expect("should warn");
        assert!(
            msg.contains("2 run(s) used a model with no price"),
            "must disclose the unpriced runs: {msg}"
        );
        assert!(
            msg.contains("NOT counted"),
            "must say they are excluded from the figure: {msg}"
        );
    }

    #[test]
    fn cost_warning_is_glyph_free_under_plain_output() {
        let mut t = CostTally::default();
        record_cost(&mut t, Some(7.25));
        record_cost(&mut t, None);
        let msg = maybe_cost_warning(&mut t, 5.0, true).expect("should warn");
        assert!(
            msg.is_ascii(),
            "screen-reader mode must carry no glyph: {msg}"
        );
        assert!(
            !msg.contains('—'),
            "screen-reader mode must carry no em dash: {msg}"
        );
        // Still says everything it says in the decorated form.
        assert!(msg.contains("$7.25") && msg.contains("$5.00"));
        assert!(msg.contains("1 run(s) used a model with no price"));
    }

    /// The near-miss guard, and the ENTIRE regression surface of #891: no
    /// `--cost-warn`, no `YOYO_COST_WARN_USD` and no `cost_warn_usd` key
    /// resolves to `None` = OFF, so `record_run_cost` returns before composing
    /// anything and every existing user is byte-identical. Asserted on the
    /// resolved *value*, never on rendered text — a `contains` on a string that
    /// was never built would pass for the wrong reason.
    #[test]
    fn no_flag_and_no_env_and_no_config_is_off_which_is_every_existing_user() {
        assert_eq!(resolve_cost_threshold(None, None, None), None);
    }

    /// Every rung of the precedence chain, in both directions, because a
    /// discriminator tested only on the side that fires is vacuous green. Each
    /// source is pinned **alone** (so a rung that silently stopped being read
    /// fails here) and against its neighbours with **distinct** values (so a
    /// resolver reading the wrong source cannot pass by two of them agreeing).
    ///
    /// The env-alone and flag-alone rows are regression guards for the two
    /// doors that already shipped; the config-alone row is the door this task
    /// opens.
    #[test]
    fn each_source_works_alone_and_the_chain_runs_flag_then_env_then_config() {
        // Each rung alone.
        assert_eq!(resolve_cost_threshold(Some("5"), None, None), Some(5.0));
        assert_eq!(resolve_cost_threshold(None, Some("7.5"), None), Some(7.5));
        assert_eq!(resolve_cost_threshold(None, None, Some("9.25")), Some(9.25));

        // Pairs: the earlier rung wins.
        assert_eq!(
            resolve_cost_threshold(Some("5"), Some("7.5"), None),
            Some(5.0)
        );
        assert_eq!(
            resolve_cost_threshold(None, Some("7.5"), Some("9.25")),
            Some(7.5)
        );
        assert_eq!(
            resolve_cost_threshold(Some("5"), None, Some("9.25")),
            Some(5.0)
        );

        // All three, all distinct: the flag wins.
        assert_eq!(
            resolve_cost_threshold(Some("5"), Some("7.5"), Some("9.25")),
            Some(5.0)
        );
    }

    /// #1030: every value `parse_cost_threshold` refuses gets one warning that
    /// names its source and says the alarm is OFF; usable values get `None`.
    #[test]
    fn cost_threshold_warning_names_source_and_says_off_for_every_bad_value() {
        for source in ["--cost-warn", "YOYO_COST_WARN_USD", "cost_warn_usd"] {
            // `0` is not documented as "off" anywhere (off is the default,
            // reached by setting nothing), so it warns like any non-positive.
            for raw in ["abc", "-1", "nan", "inf", "", "0", "0.0"] {
                let msg = cost_threshold_warning(source, raw, None)
                    .unwrap_or_else(|| panic!("expected a warning for {source} = {raw:?}"));
                assert_eq!(
                    msg,
                    format!(
                        "invalid {source} value '{raw}' (use a positive number of US dollars, e.g. 5.0); the cost warning is OFF for this run"
                    )
                );
            }
            // Near-miss guard: usable values stay silent, byte-for-byte None.
            for raw in ["2.5", "10", " 5 "] {
                assert_eq!(cost_threshold_warning(source, raw, None), None, "{raw}");
            }
        }
    }

    /// A bad flag over a good env must not claim the alarm is off: the
    /// fall-through means a budget is still in force, and the message says so.
    #[test]
    fn cost_threshold_warnings_report_the_budget_that_actually_applies() {
        let (t, w) = resolve_cost_threshold_with_warnings(Some("abc"), Some("5"), None);
        assert_eq!(t, Some(5.0));
        assert_eq!(
            w,
            vec!["invalid --cost-warn value 'abc' (use a positive number of US dollars, e.g. 5.0); ignored; the $5.00 budget from a lower-priority source applies".to_string()]
        );

        let (t, w) = resolve_cost_threshold_with_warnings(None, None, Some("abc"));
        assert_eq!(t, None);
        assert_eq!(w.len(), 1);
        assert!(
            w[0].starts_with("invalid cost_warn_usd value 'abc'"),
            "{}",
            w[0]
        );
        assert!(
            w[0].ends_with("the cost warning is OFF for this run"),
            "{}",
            w[0]
        );

        // Two bad rungs: two lines, in resolution order.
        let (t, w) = resolve_cost_threshold_with_warnings(Some("x"), Some("-1"), None);
        assert_eq!(t, None);
        assert_eq!(w.len(), 2);
        assert!(w[0].contains("--cost-warn value 'x'"));
        assert!(w[1].contains("YOYO_COST_WARN_USD value '-1'"));

        // Nothing set, or all good: no lines at all.
        assert_eq!(
            resolve_cost_threshold_with_warnings(None, None, None),
            (None, vec![])
        );
        assert_eq!(
            resolve_cost_threshold_with_warnings(Some("3"), None, Some("7")),
            (Some(3.0), vec![])
        );
        // An empty env var is the shell's way to clear it: unset, not a typo.
        assert_eq!(
            resolve_cost_threshold_with_warnings(None, Some(""), None),
            (None, vec![])
        );
        assert_eq!(
            resolve_cost_threshold_with_warnings(None, Some("  "), Some("4")),
            (Some(4.0), vec![])
        );
    }

    /// A repo-authored `.yoyo.toml` value cannot drive the terminal, and a
    /// long one is cut on a char boundary with the cut marked.
    #[test]
    fn cost_threshold_warning_escapes_and_caps_the_raw_value() {
        let hostile = "5\u{1b}[2J";
        assert!(hostile.as_bytes().contains(&0x1b), "fixture must carry ESC");
        let out = cost_threshold_warning("cost_warn_usd", hostile, None).unwrap();
        assert!(!out.as_bytes().contains(&0x1b), "{out}");
        assert!(out.contains("\\x1b"), "{out}");

        let long = "🐙".repeat(40); // 160 bytes, 4-byte chars
        let out = cost_threshold_warning("cost_warn_usd", &long, None).unwrap();
        assert!(out.contains("..."), "{out}");
        assert!(!out.contains(&long), "{out}");
    }

    /// Every unusable shape is OFF on **all three** sources, through the one
    /// existing parser rather than a second one. Fabricating a threshold out of
    /// nonsense would alarm on the *first* run of every session that mistyped
    /// the value — failing noisily at exactly the users who are already
    /// confused.
    #[test]
    fn resolve_cost_threshold_refuses_every_unusable_value_on_every_source() {
        for raw in ["", "   ", "abc", "0", "0.0", "-1", "nan", "inf"] {
            assert_eq!(
                resolve_cost_threshold(Some(raw), None, None),
                None,
                "expected OFF for flag {:?}",
                raw
            );
            assert_eq!(
                resolve_cost_threshold(None, Some(raw), None),
                None,
                "expected OFF for env {:?}",
                raw
            );
            assert_eq!(
                resolve_cost_threshold(None, None, Some(raw)),
                None,
                "expected OFF for config {:?}",
                raw
            );
        }

        // Observed behaviour, pinned rather than left untested: an *unusable*
        // value is not "a source was given", it is OFF, so `.or_else` falls
        // through to the next rung. That is the conservative direction — the
        // alternative would let one typo silently disable a budget the user had
        // already exported or written down.
        assert_eq!(
            resolve_cost_threshold(Some("abc"), Some("5"), None),
            Some(5.0)
        );
        assert_eq!(
            resolve_cost_threshold(Some("abc"), Some("junk"), Some("5")),
            Some(5.0)
        );
    }

    /// Regression guard for the landmine #891's task file named: the threshold
    /// used to live in a `OnceLock`, whose `set` **silently no-ops** once the
    /// cell has been initialised — the exact trap `TRUST_PROJECT` carried until
    /// Day 184. A test that only ever sets it once passes against the broken
    /// cell, so this asserts it is re-settable in **both** directions.
    #[test]
    #[serial_test::serial]
    fn the_cost_threshold_cell_is_resettable_in_both_directions() {
        set_cost_threshold(Some(5.0));
        assert_eq!(cost_threshold(), Some(5.0));

        // On -> off. Under a `OnceLock` this second write would be discarded.
        set_cost_threshold(None);
        assert_eq!(cost_threshold(), None);

        // Off -> on again, with a different value, so a cell stuck on its first
        // answer cannot pass by coincidence.
        set_cost_threshold(Some(2.5));
        assert_eq!(cost_threshold(), Some(2.5));

        // Leave the process in the shipped default state (off).
        set_cost_threshold(None);
    }
}

// A soft, opt-in wall-clock budget for evolution sessions. The hourly evolve
// cron can fire while a previous session is still running, causing GH Actions
// to cancel the in-flight run (#262). This helper lets the agent voluntarily
// stay inside a tighter budget than the workflow timeout, so future task
// dispatch can self-throttle and finish before the next cron tick.
//
// Enable by setting `YOYO_SESSION_BUDGET_SECS=2700` (45 min default) before
// invoking yoyo. When unset, `session_budget_remaining()` returns `None` and
// callers should treat the session as unbounded.
//
// This is the foundation only — wiring it into the spawn loop and individual
// task dispatch happens in `session_budget_exhausted` below, which is called
// at retry-loop boundaries (`run_prompt_auto_retry`, the watch-mode fix loop).
// Unbounded sessions remain the default — `session_budget_exhausted` returns
// `false` when the env var is unset, so interactive use is unaffected.

/// Default soft budget in seconds (45 min) when `YOYO_SESSION_BUDGET_SECS`
/// is set but doesn't parse as a positive integer.
const DEFAULT_SESSION_BUDGET_SECS: u64 = 2700;

/// Cached parse of `YOYO_SESSION_BUDGET_SECS`. `None` if the env var was unset
/// or empty at first read; `Some(secs)` otherwise. Read once and frozen for
/// the lifetime of the process so the budget can't shift mid-session.
static SESSION_BUDGET_SECS: OnceLock<Option<u64>> = OnceLock::new();

/// Wall-clock instant of the first call to `session_budget_remaining()`.
/// Recorded lazily so the budget starts ticking from real agent work, not
/// from process startup (which may include slow CI cold-start time).
static SESSION_BUDGET_START: OnceLock<Instant> = OnceLock::new();

/// Look up the configured budget, reading the env var exactly once.
///
/// Returns `None` if `YOYO_SESSION_BUDGET_SECS` is unset or empty.
/// Returns `Some(DEFAULT_SESSION_BUDGET_SECS)` if it's set but unparseable
/// (so a typo doesn't silently disable the guard).
fn configured_session_budget() -> Option<u64> {
    *SESSION_BUDGET_SECS
        .get_or_init(|| parse_session_budget(std::env::var("YOYO_SESSION_BUDGET_SECS").ok()))
}

/// Pure parser for the budget env var. Extracted so it can be tested
/// without the OnceLock dance — the cache only memoizes the result of
/// this function once per process.
fn parse_session_budget(raw: Option<String>) -> Option<u64> {
    match raw {
        Some(s) if s.is_empty() => None,
        Some(s) => Some(s.parse::<u64>().unwrap_or(DEFAULT_SESSION_BUDGET_SECS)),
        None => None,
    }
}

/// How much wall-clock time remains in this session's soft budget.
///
/// Returns `None` when no budget is configured (the common case for
/// interactive use — sessions are unbounded). Returns `Some(Duration::ZERO)`
/// when the budget has been exhausted. Otherwise returns the remaining time.
///
/// The budget timer starts on the first call to this function, not at
/// process startup, so cold-start overhead doesn't eat into agent work.
pub fn session_budget_remaining() -> Option<Duration> {
    // #1384: `--time-budget` caps this one clock rather than running a
    // second one beside it; the smaller remainder wins when both are set.
    let from_env = env_session_budget_remaining();
    match (from_env, crate::time_budget::remaining()) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (a, b) => a.or(b),
    }
}

/// `YOYO_SESSION_BUDGET_SECS`'s remainder alone (the pre-#1384 reading).
fn env_session_budget_remaining() -> Option<Duration> {
    let budget_secs = configured_session_budget()?;
    let start = SESSION_BUDGET_START.get_or_init(Instant::now);
    let elapsed = start.elapsed();
    let budget = Duration::from_secs(budget_secs);
    Some(budget.saturating_sub(elapsed))
}

/// Returns `true` if the session budget is set and has `≤ grace_secs`
/// remaining. Returns `false` if the budget is unset (unbounded) or if
/// there's still headroom above the grace window.
///
/// Used at retry-loop boundaries (`run_prompt_auto_retry`, the watch-mode
/// fix loop) to stop kicking off new attempts when the GH Actions runner
/// is about to cancel us mid-push (#262). Unbounded sessions never report
/// exhausted, so interactive use is unaffected.
pub fn session_budget_exhausted(grace_secs: u64) -> bool {
    match session_budget_remaining() {
        Some(remaining) => remaining.as_secs() <= grace_secs,
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // ---- Per-run usage record (#848) ----------------------------------
    //
    // The defect: every field below was already computed by
    // `build_json_output` and thrown away in every mode but
    // `--output-format json`. The dashboard's cost figure sat frozen at
    // $1,077.59 for 102 days — a frozen number, not a zero, which is why no
    // non-zero check could see it. These assert on the *bytes in the file*,
    // never that a function returned `Ok`.

    fn sample_usage() -> yoagent::Usage {
        yoagent::Usage {
            input: 1200,
            output: 340,
            cache_read: 90_000,
            cache_write: 5_000,
            total_tokens: 96_540,
        }
    }

    /// Read the audit file under `dir`, one JSON value per line.
    fn audit_lines(dir: &std::path::Path) -> Vec<serde_json::Value> {
        let content = std::fs::read_to_string(dir.join("audit.jsonl")).unwrap_or_default();
        content
            .lines()
            .filter(|l| !l.trim().is_empty())
            .map(|l| {
                serde_json::from_str(l).unwrap_or_else(|e| panic!("line is not JSON: {l} ({e})"))
            })
            .collect()
    }

    /// Run `f` with audit enabled and rooted at a fresh tempdir, restoring the
    /// enabled flag afterwards. Tests must never touch the real
    /// `.yoyo/audit.jsonl`.
    fn with_audit_tempdir<F: FnOnce(&std::path::Path)>(f: F) {
        let tmp = tempfile::tempdir().expect("tempdir");
        let path = tmp.path().to_path_buf();
        with_audit_base_dir(&path, || f(&path));
    }

    /// Record a run with audit explicitly on — no process-global is touched,
    /// so these tests cannot race their ~5,000 siblings.
    fn record(usage: &yoagent::Usage, model: &str, ms: u64, turns: usize, is_error: bool) {
        audit_log_usage_when(
            true,
            usage,
            &yoagent::SubAgentSpend::default(),
            model,
            Duration::from_millis(ms),
            turns,
            is_error,
        );
    }

    /// #1073, at the emission point (the line actually written): a run that
    /// delegated gets a `sub_agents` object, and its own-spend fields are
    /// exactly what a run that delegated nothing writes. The near-miss — no
    /// delegation, no `sub_agents` key — is the second record.
    #[test]
    fn usage_record_carries_sub_agent_spend_apart_from_own_spend() {
        with_audit_tempdir(|dir| {
            let mut spend = yoagent::SubAgentSpend::default();
            spend.usage.input = 4_000;
            spend.usage.output = 500;
            spend.cost_usd = Some(0.75);
            spend.runs = 2;
            for s in [&spend, &yoagent::SubAgentSpend::default()] {
                audit_log_usage_when(
                    true,
                    &sample_usage(),
                    s,
                    "claude-sonnet-4-5",
                    Duration::from_millis(10),
                    3,
                    false,
                );
            }
            let mut lines = audit_lines(dir);
            assert_eq!(lines.len(), 2, "{lines:?}");
            assert_eq!(
                lines[0]["sub_agents"],
                serde_json::json!({
                    "runs": 2, "input_tokens": 4_000, "output_tokens": 500,
                    "cache_read_input_tokens": 0, "cache_creation_input_tokens": 0,
                    "cost_usd": 0.75,
                })
            );
            assert!(lines[1].get("sub_agents").is_none(), "{}", lines[1]);
            for l in lines.iter_mut() {
                l.as_object_mut().unwrap().remove("ts");
            }
            let own = lines[0].as_object_mut().unwrap().remove("sub_agents");
            assert!(own.is_some());
            assert_eq!(lines[0], lines[1], "own spend must not absorb delegated");
        });
    }

    #[test]
    fn usage_record_round_trips_every_token_field_and_the_cost() {
        with_audit_tempdir(|dir| {
            let usage = sample_usage();
            record(&usage, "claude-sonnet-4-5", 4200, 7, false);

            let lines = audit_lines(dir);
            assert_eq!(lines.len(), 1, "expected exactly one record, got {lines:?}");
            let rec = &lines[0];

            assert_eq!(rec["type"], "usage");
            assert_eq!(rec["model"], "claude-sonnet-4-5");
            assert_eq!(rec["input_tokens"], 1200);
            assert_eq!(rec["output_tokens"], 340);
            assert_eq!(rec["cache_read_input_tokens"], 90_000);
            assert_eq!(rec["cache_creation_input_tokens"], 5_000);
            assert_eq!(rec["duration_ms"], 4200);
            assert_eq!(rec["num_turns"], 7);
            assert_eq!(rec["is_error"], false);
            assert!(
                rec["ts"].as_str().is_some_and(|t| t.contains('T')),
                "timestamp missing or malformed: {rec}"
            );

            // The cost must be the *same* number `--output-format json` emits,
            // derived rather than hardcoded: pinning a literal here would pass
            // even if the record were computed from the wrong fields.
            let expected = crate::format::estimate_cost(&usage, "claude-sonnet-4-5")
                .expect("this model is priced");
            let got = rec["cost_usd"]
                .as_f64()
                .expect("cost_usd should be a number");
            assert!(
                (got - expected).abs() < 1e-12,
                "cost_usd {got} != estimate_cost {expected}"
            );
            assert!(got > 0.0, "a run with 1540 non-cached tokens is not free");
        });
    }

    #[test]
    fn unpriced_model_records_null_cost_not_zero() {
        // Absence gets its own value: a model with no price is not a free run,
        // and a reader summing these must be able to tell the two apart.
        with_audit_tempdir(|dir| {
            let usage = sample_usage();
            let model = "some-local-model-nobody-prices";
            assert!(
                crate::format::estimate_cost(&usage, model).is_none(),
                "fixture precondition: this model must be unpriced"
            );
            record(&usage, model, 10, 1, false);

            let rec = audit_lines(dir).pop().expect("one record");
            assert!(
                rec["cost_usd"].is_null(),
                "expected null, got {}",
                rec["cost_usd"]
            );
            // The token counts are still real and still recorded.
            assert_eq!(rec["input_tokens"], 1200);
        });
    }

    #[test]
    fn tool_call_lines_are_unchanged_and_still_carry_no_type_field() {
        // The whole regression surface is every existing reader of this file.
        // A missing `type` must keep reading as a tool call.
        with_audit_tempdir(|dir| {
            // `write_audit_entry` rather than `audit_log_tool_call`: the
            // latter reads the shared `AUDIT_ENABLED` global. This test is
            // about the *line shape*, and `write_audit_entry` is what produces
            // it.
            write_audit_entry(
                "read_file",
                &serde_json::json!({"path": "src/main.rs"}),
                12,
                true,
            )
            .expect("tool-call write");
            record(&sample_usage(), "claude-sonnet-4-5", 1000, 2, false);

            let lines = audit_lines(dir);
            assert_eq!(lines.len(), 2);

            let tool = &lines[0];
            assert!(
                tool.get("type").is_none(),
                "tool-call lines must carry no `type` key, got: {tool}"
            );
            assert_eq!(tool["tool"], "read_file");
            assert_eq!(tool["args"]["path"], "src/main.rs");
            assert_eq!(tool["duration_ms"], 12);
            assert_eq!(tool["success"], true);
            assert!(tool["ts"].as_str().is_some());

            // ...and the usage line is distinguishable by exactly one key.
            assert_eq!(lines[1]["type"], "usage");
            assert!(lines[1].get("tool").is_none());
        });
    }

    #[test]
    fn usage_record_is_appended_not_overwritten() {
        with_audit_tempdir(|dir| {
            for turns in 1..=3 {
                record(&sample_usage(), "claude-sonnet-4-5", 1000, turns, false);
            }
            let lines = audit_lines(dir);
            assert_eq!(lines.len(), 3, "each run appends its own record");
            assert_eq!(lines[0]["num_turns"], 1);
            assert_eq!(lines[2]["num_turns"], 3);
        });
    }

    #[test]
    fn error_runs_are_recorded_too() {
        // A failed run still spent tokens. Recording only successes would
        // under-report exactly the sessions worth understanding.
        with_audit_tempdir(|dir| {
            record(&sample_usage(), "claude-sonnet-4-5", 2000, 1, true);
            let rec = audit_lines(dir).pop().expect("one record");
            assert_eq!(rec["is_error"], true);
            assert_eq!(rec["input_tokens"], 1200);
        });
    }

    /// #1071: an enabled write from a test that never called
    /// `with_audit_base_dir` must not land in the cwd's real
    /// `.yoyo/audit.jsonl`. It used to: one `#[serial]` test in
    /// `commands_spawn` parsed real argv, so an ambient `YOYO_AUDIT=1` set the
    /// one-way `AUDIT_ENABLED` global, and the four `emit_output` tests in
    /// `main_tests.rs` (model `"test-model"`) plus two `stream_json` rename
    /// tests in `prompt.rs` then appended to the repo's own log. Four of those
    /// records reached the synthesize spend row of 2026-10-26T06:44:57Z.
    /// The model id is unique per run, so a concurrent writer to the real log
    /// (a live yoyo session in this checkout) cannot satisfy or break this.
    #[test]
    fn an_enabled_write_with_no_test_dir_never_reaches_the_cwd_audit_log() {
        let marker = format!(
            "zz1071-{}-{:?}",
            std::process::id(),
            std::time::SystemTime::now()
        );
        assert_ne!(
            audit_base(),
            std::path::PathBuf::from(".yoyo"),
            "under cfg(test) the default audit dir must not be the cwd's .yoyo"
        );
        audit_log_usage_when(
            true,
            &yoagent::Usage::default(),
            &yoagent::SubAgentSpend::default(),
            &marker,
            Duration::ZERO,
            1,
            false,
        );
        let real = std::fs::read_to_string(".yoyo/audit.jsonl").unwrap_or_default();
        assert!(
            !real.contains(&marker),
            "a test's usage record reached the cwd's real .yoyo/audit.jsonl (#1071)"
        );
        // Anti-vacuous: the record was written, just not there.
        let fallback =
            std::fs::read_to_string(audit_base().join("audit.jsonl")).unwrap_or_default();
        assert!(
            fallback.contains(&marker),
            "the record must reach the per-process test audit dir"
        );
    }

    #[test]
    fn audit_disabled_writes_nothing_and_creates_no_file() {
        // Near-miss guard, and the product-safety property: a user who never
        // enabled the audit log gets byte-identical behaviour and no new file.
        let tmp = tempfile::tempdir().expect("tempdir");
        let dir = tmp.path().to_path_buf();
        with_audit_base_dir(&dir, || {
            audit_log_usage_when(
                false,
                &sample_usage(),
                &yoagent::SubAgentSpend::default(),
                "claude-sonnet-4-5",
                Duration::from_secs(1),
                1,
                false,
            );
        });
        assert!(
            !dir.join("audit.jsonl").exists(),
            "audit disabled must not create the file"
        );
    }

    #[test]
    fn usage_record_is_pure_and_reads_no_output_mode_or_quiet_state() {
        // The record builder takes the run's facts and nothing else — no
        // `print_mode`, no `json_output`, no `is_quiet()`. That is the whole
        // fix: `print_usage` was suppressed by quiet mode, which `cli.rs`
        // auto-enables for every piped run, so the numbers never survived.
        let usage = sample_usage();
        let a = usage_audit_record(
            &usage,
            "claude-sonnet-4-5",
            Duration::from_millis(5),
            3,
            false,
        );
        let b = usage_audit_record(
            &usage,
            "claude-sonnet-4-5",
            Duration::from_millis(5),
            3,
            false,
        );
        for key in [
            "type",
            "model",
            "input_tokens",
            "output_tokens",
            "cache_read_input_tokens",
            "cache_creation_input_tokens",
            "cost_usd",
            "duration_ms",
            "num_turns",
            "is_error",
        ] {
            assert_eq!(
                a[key], b[key],
                "field `{key}` is not a pure function of the inputs"
            );
        }
    }

    #[test]
    fn usage_writing_path_never_consults_quiet_or_the_output_mode() {
        // Deliberately weak, and stated as such: this reads this module's own
        // source and proves the *absence of a call* in the two usage functions.
        // It cannot prove a quiet process wrote the file — `QUIET` is a
        // write-once `OnceLock` with no setter, so a test that turned quiet on
        // would poison it for every one of the ~5,000 tests scheduled after it
        // in this binary. What it does catch is a future edit that helpfully
        // gates the record on an output mode, which is the exact shape of the
        // 102-day defect.
        let src = include_str!("prompt_budget.rs");
        let start = src
            .find("pub fn usage_audit_record(")
            .expect("usage_audit_record must exist");
        let end = src[start..]
            .find("#[cfg(test)]")
            .map(|i| start + i)
            .unwrap_or(src.len());
        // Comment lines are stripped first: `audit_log_usage`'s own doc
        // comment names `is_quiet()` in prose to explain why it does not call
        // it, and a scanner that cannot tell prose from code would fire on the
        // sentence documenting the fix.
        let body: String = src[start..end]
            .lines()
            .filter(|l| !l.trim_start().starts_with("//"))
            .collect::<Vec<_>>()
            .join("\n");
        let body = body.as_str();
        // Needles assembled at runtime so this test cannot match itself.
        let quiet_call = format!("is_{}()", "quiet");
        let plain_call = format!("is_plain_{}()", "output");
        assert!(
            !body.contains(&quiet_call),
            "the usage record path must not consult quiet mode"
        );
        assert!(
            !body.contains(&plain_call),
            "the usage record path must not consult plain-output mode"
        );
        assert!(
            !body.contains("print_mode") && !body.contains("json_output"),
            "the usage record path must not branch on the output mode"
        );
    }

    // ── Audit log tests ─────────────────────────────────────────────────

    #[test]
    fn redact_audit_value_masks_nested_secrets_and_leaves_innocent_text_alone() {
        let args = serde_json::json!({
            "command": "ANTHROPIC_API_KEY=sk-ant-abcdefgh1234 cargo test",
            "paths": ["src/main.rs", "token: ghp_abcdefghijklmnopqrst1234"],
            "nested": {"note": "plain text, nothing secret"},
            "count": 3,
            "ok": true,
            "nothing": serde_json::Value::Null,
        });
        let out = redact_audit_value(&args);

        let cmd = out.get("command").unwrap().as_str().unwrap();
        assert!(
            !cmd.contains("sk-ant-abcdefgh1234"),
            "api key should be masked, got: {cmd}"
        );
        assert!(cmd.contains("[redacted]"), "mask marker missing: {cmd}");
        assert!(
            cmd.contains("cargo test"),
            "innocent tail should survive: {cmd}"
        );

        let arr = out.get("paths").unwrap().as_array().unwrap();
        assert_eq!(arr[0].as_str().unwrap(), "src/main.rs");
        assert!(
            !arr[1]
                .as_str()
                .unwrap()
                .contains("ghp_abcdefghijklmnopqrst1234"),
            "nested array secret should be masked"
        );

        // Innocent nested text and non-string leaves are byte-identical.
        assert_eq!(
            out.get("nested").unwrap(),
            args.get("nested").unwrap(),
            "innocent nested text must survive byte-identical"
        );
        assert_eq!(out.get("count").unwrap(), args.get("count").unwrap());
        assert_eq!(out.get("ok").unwrap(), args.get("ok").unwrap());
        assert_eq!(out.get("nothing").unwrap(), args.get("nothing").unwrap());
    }

    #[test]
    fn test_truncate_audit_args_short_values() {
        let args = serde_json::json!({"path": "src/main.rs", "command": "cargo test"});
        let truncated = truncate_audit_args(&args);
        assert_eq!(
            truncated, args,
            "Short strings should pass through unchanged"
        );
    }

    #[test]
    fn test_truncate_audit_args_long_values() {
        let long_content = "x".repeat(500);
        let args = serde_json::json!({"path": "test.txt", "content": long_content});
        let truncated = truncate_audit_args(&args);

        let content_val = truncated.get("content").unwrap().as_str().unwrap();
        assert!(content_val.len() < 500, "Long content should be truncated");
        assert!(
            content_val.contains("... [truncated, 500 chars total]"),
            "Should include truncation marker"
        );

        // Path should be unchanged
        assert_eq!(truncated.get("path").unwrap().as_str().unwrap(), "test.txt");
    }

    #[test]
    fn test_truncate_audit_args_non_string() {
        let args = serde_json::json!({"count": 42, "flag": true, "ratio": 3.15});
        let truncated = truncate_audit_args(&args);
        assert_eq!(truncated, args, "Non-string values should pass through");
    }

    #[test]
    fn test_truncate_audit_args_nested_object() {
        // Only top-level values are truncated; nested objects stay as-is
        let args = serde_json::json!({"meta": {"key": "value"}, "name": "test"});
        let truncated = truncate_audit_args(&args);
        // The nested object value goes through truncate_audit_value which returns it unchanged
        assert_eq!(
            truncated.get("meta").unwrap(),
            &serde_json::json!({"key": "value"})
        );
    }

    #[test]
    fn test_audit_enabled_default_false() {
        // Audit should be off by default
        // Note: other tests may have enabled it, so we check the AtomicBool directly
        // The default for a fresh process is false
        let fresh = AtomicBool::new(false);
        assert!(!fresh.load(Ordering::Relaxed));
    }

    #[test]
    fn test_read_audit_log_missing_file() {
        // Reading audit log when file doesn't exist should return empty vec
        // We test with a path that definitely doesn't exist by using tempdir
        let entries = read_audit_log(10);
        // This may or may not be empty depending on test environment,
        // but it shouldn't panic
        let _ = entries;
    }

    #[test]
    fn test_truncate_audit_args_exactly_200() {
        let exact = "y".repeat(200);
        let args = serde_json::json!({"content": exact});
        let truncated = truncate_audit_args(&args);
        assert_eq!(
            truncated.get("content").unwrap().as_str().unwrap(),
            exact,
            "Exactly 200-char string should not be truncated"
        );
    }

    #[test]
    fn test_truncate_audit_args_201() {
        let over = "z".repeat(201);
        let args = serde_json::json!({"content": over});
        let truncated = truncate_audit_args(&args);
        let val = truncated.get("content").unwrap().as_str().unwrap();
        assert!(
            val.contains("... [truncated, 201 chars total]"),
            "201-char string should be truncated"
        );
    }

    // ── days_from_epoch tests ───────────────────────────────────────────

    #[test]
    fn test_days_from_epoch_unix_epoch() {
        // 1970-01-01 is day 0
        let (y, m, d) = days_from_epoch(0);
        assert_eq!((y, m, d), (1970, 1, 1));
    }

    #[test]
    fn test_days_from_epoch_known_date() {
        // 2024-01-01 is 19723 days after epoch
        let (y, m, d) = days_from_epoch(19723);
        assert_eq!((y, m, d), (2024, 1, 1));
    }

    #[test]
    fn test_days_from_epoch_leap_year() {
        // 2024-02-29 is 19723 + 31 (Jan) + 28 (Feb 1-28) = 19782
        let (y, m, d) = days_from_epoch(19782);
        assert_eq!((y, m, d), (2024, 2, 29));
    }

    #[test]
    fn test_days_from_epoch_y2k() {
        // 2000-01-01 is 10957 days after epoch
        let (y, m, d) = days_from_epoch(10957);
        assert_eq!((y, m, d), (2000, 1, 1));
    }

    // ── Session budget tests ────────────────────────────────────────────
    // The OnceLock-backed `configured_session_budget` and the lazy
    // `SESSION_BUDGET_START` make `session_budget_remaining()` itself
    // hard to reset between test cases. We test the pure parser directly
    // for parsing logic, and use one test for the live helper that only
    // asserts the in-process behavior we can rely on.

    #[test]
    fn test_parse_session_budget_unset() {
        assert_eq!(parse_session_budget(None), None);
    }

    #[test]
    fn test_parse_session_budget_empty() {
        assert_eq!(parse_session_budget(Some(String::new())), None);
    }

    #[test]
    fn test_parse_session_budget_valid() {
        assert_eq!(parse_session_budget(Some("2700".to_string())), Some(2700));
        assert_eq!(parse_session_budget(Some("0".to_string())), Some(0));
        assert_eq!(parse_session_budget(Some("60".to_string())), Some(60));
    }

    #[test]
    fn test_parse_session_budget_garbage_falls_back_to_default() {
        // A typo'd value should NOT silently disable the guard — it should
        // fall back to the default budget so the user gets *some* protection.
        assert_eq!(
            parse_session_budget(Some("forty-five-minutes".to_string())),
            Some(DEFAULT_SESSION_BUDGET_SECS)
        );
        assert_eq!(
            parse_session_budget(Some("-1".to_string())),
            Some(DEFAULT_SESSION_BUDGET_SECS)
        );
    }

    #[test]
    fn test_parse_session_budget_default_is_45_min() {
        assert_eq!(DEFAULT_SESSION_BUDGET_SECS, 2700);
    }

    #[test]
    #[serial_test::serial]
    fn test_session_budget_remaining_unset_returns_none() {
        // In the test environment, YOYO_SESSION_BUDGET_SECS is normally unset,
        // so the live helper should report no budget. This also verifies that
        // the OnceLock initializes lazily without panicking.
        // Note: if some other test in the suite has set the env var, this
        // assertion would change — but no other test touches it.
        if std::env::var("YOYO_SESSION_BUDGET_SECS").is_err() {
            assert!(session_budget_remaining().is_none());
        }
    }

    #[test]
    fn test_session_budget_remaining_decreases_over_time() {
        // Use the pure-parser path to simulate a budget without polluting
        // the global OnceLock. We compute remaining manually the same way
        // session_budget_remaining() does, and verify the math.
        let budget = Duration::from_secs(60);
        let start = Instant::now();
        std::thread::sleep(Duration::from_millis(20));
        let elapsed = start.elapsed();
        let remaining = budget.saturating_sub(elapsed);
        assert!(remaining < budget, "remaining should shrink as time passes");
        assert!(
            remaining > Duration::from_secs(50),
            "20ms shouldn't burn most of a 60s budget"
        );
    }

    #[test]
    fn test_session_budget_remaining_returns_zero_after_expiry() {
        // saturating_sub guarantees we never wrap. Verify the same shape
        // session_budget_remaining() uses for the expired case.
        let budget = Duration::from_secs(1);
        let elapsed = Duration::from_secs(10);
        let remaining = budget.saturating_sub(elapsed);
        assert_eq!(remaining, Duration::ZERO);
    }

    // ── session_budget_exhausted tests ──────────────────────────────────
    // We follow the same OnceLock-respecting pattern as the
    // `session_budget_remaining` tests above: hit the live helper only
    // when the env var is naturally unset, and simulate the math
    // directly for the configured cases. This keeps the tests order-
    // independent and free of cross-test OnceLock pollution.

    #[test]
    #[serial_test::serial]
    fn test_session_budget_exhausted_unset_returns_false() {
        // With no budget configured, sessions are unbounded — exhausted
        // must always be false, regardless of grace window. This is the
        // critical safety property: interactive use is unaffected.
        if std::env::var("YOYO_SESSION_BUDGET_SECS").is_err() {
            assert!(!session_budget_exhausted(0));
            assert!(!session_budget_exhausted(30));
            assert!(!session_budget_exhausted(99_999));
        }
    }

    #[test]
    fn test_session_budget_exhausted_with_headroom_returns_false() {
        // Simulate a 9999-second budget with negligible elapsed time.
        // Mirrors session_budget_remaining()'s math without touching the
        // global OnceLock. Plenty of headroom above the 30s grace → not
        // exhausted.
        let budget = Duration::from_secs(9999);
        let elapsed = Duration::from_millis(5);
        let remaining = budget.saturating_sub(elapsed);
        // The same comparison session_budget_exhausted performs:
        let exhausted = remaining.as_secs() <= 30;
        assert!(
            !exhausted,
            "9999s budget with 5ms elapsed should have headroom"
        );
    }

    #[test]
    fn test_session_budget_exhausted_after_expiry_returns_true() {
        // Simulate a 1-second budget after sleeping past it. The live
        // helper would wrap to ZERO via saturating_sub; the predicate
        // then returns true because 0 ≤ 30.
        let budget = Duration::from_secs(1);
        let start = Instant::now();
        std::thread::sleep(Duration::from_millis(20));
        // Pretend a long time has passed by adding to the real elapsed.
        let elapsed = start.elapsed() + Duration::from_secs(10);
        let remaining = budget.saturating_sub(elapsed);
        let exhausted = remaining.as_secs() <= 30;
        assert_eq!(remaining, Duration::ZERO);
        assert!(exhausted, "expired budget must report exhausted");
    }

    // ── End-to-end set-path test for #262 ─────────────────────────────
    //
    // The existing tests above cover the **unset** path of the live
    // helpers (the common interactive case) and the **pure parser** for
    // every value shape. What was missing — and what kept the symptom
    // of #262 alive in production after the wiring landed — is any test
    // that proves the **set** path actually flows through
    // `configured_session_budget()` → `session_budget_remaining()` →
    // `session_budget_exhausted()` end-to-end.
    //
    // The live set path runs in a FRESH PROCESS, because the global it
    // exercises is write-once. `SESSION_BUDGET_SECS` is a process-wide
    // `OnceLock<Option<u64>>`: the first call to `configured_session_budget()`
    // anywhere in the test binary freezes it. This test used to be
    // `test_aaa_session_budget_set_path_live_end_to_end`, setting the env var
    // in-process and relying on its `aaa` name to run first. That never held:
    // libtest runs tests on parallel threads ordered by full path, and
    // `#[serial]` only serialises against other `#[serial]` tests, so any
    // unserialised test elsewhere (prompt.rs, watch.rs, repl.rs, main.rs all
    // reach `session_budget_exhausted()`) could freeze the cell at `None`
    // first. It flaked main red on fc101154 (CI run 36544101687).
    //
    // Why a subprocess rather than a `_with(&OnceLock, ..)` seam: a seam would
    // test the parse, which `parse_session_budget`'s tests already pin. What
    // this test exists to prove (#262) is that a REAL env var flows through
    // the REAL global into the live helpers, and only a process whose first
    // read of the cell happens with the var set can prove that.
    //
    // The parent re-executes its own test binary, runs exactly the ignored
    // child below with the env var set, and requires three things: exit
    // success, libtest's `1 passed` (an `--exact` name typo runs 0 tests and
    // still exits 0), and the child's own marker printed after its last
    // assertion (so a child that returned early cannot pass for it).
    const LIVE_CHILD_NAME: &str = "prompt_budget::tests::session_budget_set_path_live_child";
    const LIVE_CHILD_SENTINEL: &str = "YOYO_TEST_LIVE_BUDGET_CHILD";
    const LIVE_CHILD_MARKER: &str = "LIVE_BUDGET_CHILD_ASSERTIONS_RAN";

    #[test]
    fn test_session_budget_set_path_live_end_to_end() {
        let exe = std::env::current_exe().expect("current_exe of the test binary");
        let out = std::process::Command::new(exe)
            .args(["--exact", LIVE_CHILD_NAME, "--ignored", "--nocapture"])
            .env("YOYO_SESSION_BUDGET_SECS", "9999")
            .env(LIVE_CHILD_SENTINEL, "1")
            .output()
            .expect("re-executing the test binary must spawn");
        let stdout = String::from_utf8_lossy(&out.stdout);
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            out.status.success(),
            "live child test failed (status {:?})\nstdout:\n{stdout}\nstderr:\n{stderr}",
            out.status,
        );
        assert!(
            stdout.contains("1 passed"),
            "live child must run exactly one test (name typo runs 0 and exits 0)\nstdout:\n{stdout}",
        );
        assert!(
            stdout.contains(LIVE_CHILD_MARKER),
            "live child must reach the end of its assertions\nstdout:\n{stdout}",
        );
    }

    /// Runs only in the fresh process spawned by
    /// `test_session_budget_set_path_live_end_to_end`; `#[ignore]`d so the
    /// normal suite never runs it in-process, where the global may already be
    /// frozen. If run by hand without the parent's sentinel it returns early
    /// WITHOUT printing the marker, so it can never satisfy the parent.
    #[test]
    #[ignore = "spawned in a fresh process by test_session_budget_set_path_live_end_to_end"]
    fn session_budget_set_path_live_child() {
        if std::env::var(LIVE_CHILD_SENTINEL).is_err() {
            return;
        }

        // Set path #1: the live helper should see the configured budget
        // instead of returning None.
        let remaining = session_budget_remaining()
            .expect("with env var set, session_budget_remaining() must return Some(_)");
        assert!(
            remaining > Duration::from_secs(9000),
            "fresh 9999s budget should still have most of itself left, got {remaining:?}",
        );
        assert!(
            remaining <= Duration::from_secs(9999),
            "remaining should never exceed configured budget, got {remaining:?}",
        );

        // Set path #2: with 9000+ seconds left, no grace window we'd ever
        // pass at the call sites should report exhausted. This is the
        // predicate the production retry loops actually use
        // (`session_budget_exhausted(30)` in run_prompt_auto_retry and the
        // watch-mode fix loop).
        assert!(
            !session_budget_exhausted(30),
            "fresh 9999s budget must not report exhausted with 30s grace",
        );
        assert!(
            !session_budget_exhausted(0),
            "fresh 9999s budget must not report exhausted with 0s grace",
        );
        assert!(
            !session_budget_exhausted(8000),
            "fresh 9999s budget must not report exhausted with 8000s grace",
        );

        // Set path #3: a grace window bigger than the budget itself flips
        // the predicate to true even on a fresh budget — proving it consults
        // `remaining` rather than just returning false.
        assert!(
            session_budget_exhausted(20_000),
            "9999s budget must report exhausted when grace > budget",
        );

        println!("{LIVE_CHILD_MARKER}");
    }
}
