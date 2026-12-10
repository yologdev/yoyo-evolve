//! Session-related command handlers: /save, /load, /compact, /history, /search,
//! /mark, /jump, /marks, /export.

use crate::format::*;
use crate::prompt_utils::{
    format_context_summary, search_messages, summarize_context_topics, summarize_message,
};

use crate::session_store::Kept;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering};
use yoagent::agent::Agent;
use yoagent::context::{compact_messages, total_tokens, ContextConfig};
use yoagent::types::{AgentMessage, Content, Message};

use crate::cli::{
    AUTO_COMPACT_THRESHOLD, AUTO_SAVE_SESSION_PATH, DEFAULT_SESSION_PATH,
    PROACTIVE_COMPACT_THRESHOLD,
};

// ── compact thrash detection ─────────────────────────────────────────────

/// Tracks consecutive low-yield compactions to avoid thrashing.
static COMPACT_THRASH_COUNT: AtomicU32 = AtomicU32::new(0);

/// Number of consecutive low-yield compactions before we stop auto-compacting.
const COMPACT_THRASH_THRESHOLD: u32 = 2;

/// Minimum token reduction ratio to count as a "meaningful" compaction.
const COMPACT_MIN_REDUCTION: f64 = 0.10;

/// Reset the thrash counter (call when context changes significantly, e.g. /clear, /load).
pub fn reset_compact_thrash() {
    reset_compact_thrash_with(&COMPACT_THRASH_COUNT);
}

/// Check whether auto-compaction is currently suppressed due to thrashing.
pub fn is_compact_thrashing() -> bool {
    is_compact_thrashing_with(&COMPACT_THRASH_COUNT)
}

// The `_with` seams below take the counter as a PARAMETER so tests can drive a
// local `AtomicU32` instead of the process-global one (#963: two tests mutating
// `COMPACT_THRASH_COUNT` raced under libtest's parallel scheduler). Production
// always passes `&COMPACT_THRASH_COUNT`; the logic lives here exactly once.

fn reset_compact_thrash_with(counter: &AtomicU32) {
    counter.store(0, Ordering::Relaxed);
}

fn is_compact_thrashing_with(counter: &AtomicU32) -> bool {
    counter.load(Ordering::Relaxed) >= COMPACT_THRASH_THRESHOLD
}

/// Record one compaction's yield: a reduction under `COMPACT_MIN_REDUCTION`
/// counts toward thrashing, anything at or above it resets the streak.
fn record_compaction_with(counter: &AtomicU32, before_tokens: u64, after_tokens: u64) {
    let reduction = if before_tokens > 0 {
        (before_tokens - after_tokens) as f64 / before_tokens as f64
    } else {
        0.0
    };
    if reduction < COMPACT_MIN_REDUCTION {
        counter.fetch_add(1, Ordering::Relaxed);
    } else {
        counter.store(0, Ordering::Relaxed);
    }
}

// ── compact ──────────────────────────────────────────────────────────────

/// Result of parsing a `/compact` argument.
#[derive(Debug, PartialEq)]
pub enum CompactArg {
    /// No argument — use default keep_recent (10).
    Default,
    /// Explicit number of recent messages to keep.
    KeepRecent(usize),
    /// Preview what compaction would do without performing it.
    Preview,
    /// Invalid input — contains the original string for error reporting.
    Invalid(String),
}

/// Parse the argument to `/compact`.
///
/// - `""` → `Default`
/// - `"5"` → `KeepRecent(5)`
/// - `"all"` → `KeepRecent(2)` (minimum safe value)
/// - `"0"` or `"1"` → clamped to `KeepRecent(2)`
/// - anything else → `Invalid`
pub fn parse_compact_arg(arg: &str) -> CompactArg {
    let arg = arg.trim();
    if arg.is_empty() {
        return CompactArg::Default;
    }
    if arg.eq_ignore_ascii_case("all") {
        return CompactArg::KeepRecent(2);
    }
    if arg == "--preview" || arg.eq_ignore_ascii_case("preview") {
        return CompactArg::Preview;
    }
    match arg.parse::<usize>() {
        Ok(n) => CompactArg::KeepRecent(n.max(2)),
        Err(_) => CompactArg::Invalid(arg.to_string()),
    }
}

/// Compact the agent's conversation and return (before_count, before_tokens, after_count, after_tokens).
/// Returns None if nothing changed. Updates the thrash counter based on reduction quality.
pub fn compact_agent(agent: &mut Agent) -> Option<(usize, u64, usize, u64)> {
    compact_agent_with_keep(agent, None)
}

/// Compact the agent's conversation with an explicit `keep_recent` value.
///
/// If `keep_recent` is `None`, uses the default (10). When a value is provided,
/// `max_context_tokens` is set to 0 to force compaction regardless of current usage,
/// and `keep_recent` controls how many recent messages survive at full fidelity.
pub fn compact_agent_with_keep(
    agent: &mut Agent,
    keep_recent: Option<usize>,
) -> Option<(usize, u64, usize, u64)> {
    let messages = agent.messages().to_vec();
    let before_tokens = total_tokens(&messages) as u64;
    let before_count = messages.len();
    let config = match keep_recent {
        Some(kr) => ContextConfig {
            // Force compaction by setting budget to 0 — all tiers will trigger.
            max_context_tokens: 0,
            system_prompt_tokens: 0,
            keep_recent: kr,
            ..ContextConfig::default()
        },
        None => ContextConfig::default(),
    };
    let compacted = compact_messages(messages, &config);
    let after_tokens = total_tokens(&compacted) as u64;
    let after_count = compacted.len();
    agent.replace_messages(compacted);
    if before_tokens == after_tokens {
        None
    } else {
        // Track whether the compaction was meaningful for thrash detection
        record_compaction_with(&COMPACT_THRASH_COUNT, before_tokens, after_tokens);
        Some((before_count, before_tokens, after_count, after_tokens))
    }
}

/// Auto-compact conversation if context window usage exceeds threshold.
/// Skips compaction if recent attempts haven't freed meaningful tokens (thrash detection).
pub fn auto_compact_if_needed(agent: &mut Agent) {
    let messages = agent.messages().to_vec();
    let used = total_tokens(&messages) as u64;
    let ratio = used as f64 / crate::cli::effective_context_tokens() as f64;

    if ratio > AUTO_COMPACT_THRESHOLD {
        if is_compact_thrashing() {
            eprintln!(
                "{DIM}  ⚠ Context is mostly incompressible — consider /clear or starting a new session{RESET}"
            );
            return;
        }
        if let Some((before_count, before_tokens, after_count, after_tokens)) = compact_agent(agent)
        {
            println!(
                "{DIM}  ⚡ auto-compacted: {before_count} → {after_count} messages, ~{} → ~{} tokens{RESET}",
                format_token_count(before_tokens),
                format_token_count(after_tokens)
            );
        }
    }
}

/// Proactively compact conversation if context usage exceeds the proactive threshold.
/// This runs BEFORE a prompt attempt (not after) to prevent overflow during agentic execution.
/// Uses a tighter threshold (0.70) than the post-turn auto-compact (0.80).
/// Skips compaction if recent attempts haven't freed meaningful tokens (thrash detection).
/// Returns true if compaction was performed.
pub fn proactive_compact_if_needed(agent: &mut Agent) -> bool {
    let messages = agent.messages().to_vec();
    let used = total_tokens(&messages) as u64;
    let ratio = used as f64 / crate::cli::effective_context_tokens() as f64;

    if ratio > PROACTIVE_COMPACT_THRESHOLD {
        if is_compact_thrashing() {
            eprintln!(
                "{DIM}  ⚠ Context is mostly incompressible — consider /clear or starting a new session{RESET}"
            );
            return false;
        }
        if let Some((before_count, before_tokens, after_count, after_tokens)) = compact_agent(agent)
        {
            eprintln!(
                "{DIM}  ⚡ proactive compact: {before_count} → {after_count} messages, ~{} → ~{} tokens{RESET}",
                format_token_count(before_tokens),
                format_token_count(after_tokens)
            );
            return true;
        }
    }
    false
}

/// Show what compaction would do without performing it.
/// Read-only operation: inspects messages, estimates savings, shows topics.
fn handle_compact_preview(agent: &Agent) {
    let messages = agent.messages();
    let msg_count = messages.len();
    let current_tokens = total_tokens(messages) as u64;
    let context_window = crate::cli::effective_context_tokens();
    let usage_pct = if context_window > 0 {
        (current_tokens as f64 / context_window as f64 * 100.0) as u64
    } else {
        0
    };

    if msg_count == 0 {
        println!("{DIM}  📋 Compact preview: nothing to compact (empty conversation){RESET}\n");
        return;
    }

    // Determine what compaction would keep vs compress.
    // Default keep_recent is 10 (from ContextConfig::default()).
    let keep_recent: usize = 10;
    let would_keep = msg_count.min(keep_recent);
    let would_compress = msg_count.saturating_sub(keep_recent);

    // Estimate post-compaction tokens by simulating compaction on a clone
    let cloned = messages.to_vec();
    let config = ContextConfig {
        max_context_tokens: 0,
        system_prompt_tokens: 0,
        keep_recent,
        ..ContextConfig::default()
    };
    let simulated = compact_messages(cloned, &config);
    let after_tokens = total_tokens(&simulated) as u64;
    let after_count = simulated.len();
    let savings = current_tokens.saturating_sub(after_tokens);

    let after_pct = if context_window > 0 {
        (after_tokens as f64 / context_window as f64 * 100.0) as u64
    } else {
        0
    };

    // Scan messages for file paths and tool call counts
    let mut file_paths: Vec<String> = Vec::new();
    let mut tool_counts: HashMap<String, usize> = HashMap::new();
    let mut topics: Vec<String> = Vec::new();
    let mut user_topic_count = 0;

    for msg in messages {
        match msg {
            AgentMessage::Llm(Message::Assistant { content, .. }) => {
                for c in content {
                    if let Content::ToolCall {
                        name, arguments, ..
                    } = c
                    {
                        *tool_counts.entry(name.clone()).or_insert(0) += 1;
                        // Extract file path from arguments if present
                        if let Some(path) = arguments.get("path").and_then(|v| v.as_str()) {
                            if !file_paths.contains(&path.to_string()) && file_paths.len() < 10 {
                                file_paths.push(path.to_string());
                            }
                        }
                    }
                }
            }
            AgentMessage::Llm(Message::User { content, .. }) if user_topic_count < 5 => {
                let text: String = content
                    .iter()
                    .filter_map(|c| {
                        if let Content::Text { text } = c {
                            Some(text.as_str())
                        } else {
                            None
                        }
                    })
                    .collect::<Vec<_>>()
                    .join(" ");
                let text = text.trim();
                if !text.is_empty() && !text.starts_with('/') && text.len() > 3 {
                    let topic = truncate_at_word_boundary(text, 50);
                    topics.push(topic);
                    user_topic_count += 1;
                }
            }
            _ => {}
        }
    }

    // Print the preview
    println!("  📋 Compact preview:");
    println!(
        "    Current: {msg_count} messages, ~{} tokens ({usage_pct}% of context)",
        format_token_count(current_tokens)
    );
    println!(
        "    After:   ~{after_count} messages, ~{} tokens (~{after_pct}% of context, estimated)",
        format_token_count(after_tokens)
    );
    println!("    Savings: ~{} tokens freed", format_token_count(savings));

    if would_compress > 0 {
        println!();
        println!("    Would compress: {would_compress} older messages covering:");
        if !file_paths.is_empty() {
            let display_paths: Vec<&str> = file_paths.iter().take(8).map(|s| s.as_str()).collect();
            let suffix = if file_paths.len() > 8 {
                format!(" (+{} more)", file_paths.len() - 8)
            } else {
                String::new()
            };
            println!("      • Files: {}{suffix}", display_paths.join(", "));
        }
        if !tool_counts.is_empty() {
            let mut sorted_tools: Vec<_> = tool_counts.iter().collect();
            sorted_tools.sort_by(|a, b| b.1.cmp(a.1));
            let tool_parts: Vec<String> = sorted_tools
                .iter()
                .take(5)
                .map(|(name, count)| format!("{count} {name}"))
                .collect();
            println!("      • Tool calls: {}", tool_parts.join(", "));
        }
        if !topics.is_empty() {
            println!("      • Topics: {}", topics.join("; "));
        }
    }

    println!("    Would keep: last {would_keep} messages (recent conversation)");

    if savings == 0 {
        println!();
        println!(
            "{DIM}    (compaction would not reduce tokens — conversation is already compact){RESET}"
        );
    }
    println!();
}

pub fn handle_compact(agent: &mut Agent, input: &str) {
    let arg_str = input.strip_prefix("/compact").unwrap_or("").trim();
    let parsed = parse_compact_arg(arg_str);

    let keep_recent = match parsed {
        CompactArg::Default => None,
        CompactArg::KeepRecent(n) => Some(n),
        CompactArg::Preview => {
            handle_compact_preview(agent);
            return;
        }
        CompactArg::Invalid(s) => {
            println!(
                "{DIM}  invalid argument: \"{s}\" — use a number, \"all\", or \"--preview\"\n  usage: /compact [N|all|--preview]{RESET}\n"
            );
            return;
        }
    };

    let messages = agent.messages();
    let before_count = messages.len();
    let before_tokens = total_tokens(messages) as u64;
    match compact_agent_with_keep(agent, keep_recent) {
        Some((_, _, after_count, after_tokens)) => {
            reset_context_budget_warning();
            let keep_label = match keep_recent {
                Some(n) => format!(" (kept last {n})"),
                None => String::new(),
            };
            println!(
                "{DIM}  compacted{keep_label}: {before_count} → {after_count} messages, ~{} → ~{} tokens{RESET}",
                format_token_count(before_tokens),
                format_token_count(after_tokens)
            );
            // Show what topics/files survived compaction
            let topics = summarize_context_topics(agent.messages());
            if let Some(summary) = format_context_summary(&topics) {
                println!("{DIM}  {summary}{RESET}");
            }
            println!();
        }
        None => {
            println!(
                "{DIM}  (nothing to compact — {before_count} messages, ~{} tokens){RESET}\n",
                format_token_count(before_tokens)
            );
        }
    }
}

// ── auto-save ────────────────────────────────────────────────────────────

/// Auto-save the current conversation to `.yoyo/last-session.json`.
/// Creates the `.yoyo/` directory if it doesn't exist.
/// A failed save is reported with one stderr warning (never a panic).
pub fn auto_save_on_exit(agent: &Agent) {
    auto_save_on_exit_in(agent, std::path::Path::new("."));
}

/// Outcome of an auto-save attempt. Separating this from the printing lets
/// tests assert that a failed save is surfaced, not swallowed — "nothing to
/// save", "saved", and "save failed" are three distinct answers (the absence
/// case gets its own value, never absorbed by a neighbor).
#[derive(Debug)]
enum AutoSaveOutcome {
    NothingToSave,
    Saved { message_count: usize, kept: Kept },
    Failed { path: String, err: String },
}

/// Like [`auto_save_on_exit`] but writes session files under an explicit `root`
/// directory instead of the process CWD. This avoids `set_current_dir` in tests.
fn auto_save_on_exit_in(agent: &Agent, root: &std::path::Path) {
    match auto_save_on_exit_result(agent, root) {
        AutoSaveOutcome::NothingToSave => {}
        AutoSaveOutcome::Saved {
            message_count,
            kept,
        } => {
            let kept_as = crate::session_store::kept_label(&kept);
            eprintln!(
                "{DIM}  session auto-saved to {AUTO_SAVE_SESSION_PATH} ({message_count} messages{kept_as}){RESET}"
            );
            // #1005: the /todo list is session state; it rides beside the session.
            if let Some(w) =
                crate::commands_todo::save_session_todos(&root.join(AUTO_SAVE_SESSION_PATH))
            {
                eprintln!("{w}");
            }
            for note in crate::session_store::after_store(root, &kept) {
                eprintln!("{DIM}  {note}{RESET}");
            }
        }
        AutoSaveOutcome::Failed { path, err } => {
            eprintln!("warning: could not auto-save session to {path}: {err} — session not saved");
        }
    }
}

/// Attempt the auto-save and report what happened, without printing.
fn auto_save_on_exit_result(agent: &Agent, root: &std::path::Path) -> AutoSaveOutcome {
    if agent.messages().is_empty() {
        return AutoSaveOutcome::NothingToSave;
    }
    let save_path = root.join(AUTO_SAVE_SESSION_PATH);
    let json = match agent.save_messages() {
        Ok(json) => json,
        Err(e) => {
            return AutoSaveOutcome::Failed {
                path: save_path.display().to_string(),
                err: e.to_string(),
            }
        }
    };
    // Ensure .yoyo/ directory exists; a failure here surfaces via the write below.
    let _ = std::fs::create_dir_all(root.join(".yoyo"));
    // #1312: each session also gets its own file in .yoyo/sessions/.
    let kept = crate::session_store::store_session(root, &json);
    match crate::session_store::write_atomic(&save_path, json.as_bytes()) {
        Ok(()) => AutoSaveOutcome::Saved {
            message_count: agent.messages().len(),
            kept,
        },
        Err(e) => AutoSaveOutcome::Failed {
            path: save_path.display().to_string(),
            err: e.to_string(),
        },
    }
}

/// Return the path to load for `--continue`: use `.yoyo/last-session.json` if it exists,
/// otherwise fall back to the legacy `yoyo-session.json`.
pub fn continue_session_path() -> &'static str {
    continue_session_path_in(std::path::Path::new("."))
}

/// Like [`continue_session_path`] but checks for the auto-save file under an
/// explicit `root` directory instead of the process CWD.
fn continue_session_path_in(root: &std::path::Path) -> &'static str {
    if root.join(AUTO_SAVE_SESSION_PATH).exists() {
        AUTO_SAVE_SESSION_PATH
    } else {
        DEFAULT_SESSION_PATH
    }
}

// ── /save ────────────────────────────────────────────────────────────────

/// What `/save [path] [--force]` asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaveArgs {
    pub path: String,
    pub force: bool,
}

/// Parse `/save [path] [--force]` the same way as `/export`.
pub fn parse_save_args(input: &str) -> Result<SaveArgs, String> {
    let (path, force) = parse_path_and_force(input, "/save", DEFAULT_SESSION_PATH)?;
    Ok(SaveArgs { path, force })
}

/// The session file this yoyo process last wrote with `/save` or read with
/// `/load` / `--continue` (canonical path). Saving over it again is the
/// ordinary save-as-you-go workflow, so it needs no `--force` (#1211).
static OWN_SESSION_FILE: std::sync::Mutex<Option<std::path::PathBuf>> = std::sync::Mutex::new(None);

/// Remember `path` as this process's own session file.
pub fn record_own_session_file(path: &str) {
    if let Ok(c) = std::path::Path::new(path).canonicalize() {
        *crate::sync_util::lock_or_recover(&OWN_SESSION_FILE) = Some(c);
    }
}

/// Is `target` the same file as `own` (compared after canonicalizing)?
pub fn is_own_session_file(target: &std::path::Path, own: Option<&std::path::Path>) -> bool {
    match (own, target.canonicalize()) {
        (Some(own), Ok(t)) => t == own,
        _ => false,
    }
}

/// Pure decision for `/save` (#1211): like `/export`, except that the file
/// this process saved or loaded may be replaced without `--force`.
pub fn save_target_verdict(exists: bool, is_dir: bool, force: bool, own: bool) -> ExportVerdict {
    export_target_verdict(exists, is_dir, force || own)
}

/// The refusal text for `/save`; its `--force` remedy parses back to the same path.
pub fn save_refusal_message(path: &str, verdict: ExportVerdict) -> String {
    refusal_message("/save", DEFAULT_SESSION_PATH, path, verdict)
}

/// Write a session file, refusing to replace an existing file that is not
/// `own` unless `force`. `own` is passed in, so this has no global read.
pub fn write_save(
    path: &str,
    json: &str,
    force: bool,
    own: Option<&std::path::Path>,
) -> Result<(), String> {
    let p = std::path::Path::new(path);
    let exists = std::fs::symlink_metadata(p).is_ok();
    let own = is_own_session_file(p, own);
    let verdict = save_target_verdict(exists, p.is_dir(), force, own);
    if verdict != ExportVerdict::Write {
        return Err(save_refusal_message(path, verdict));
    }
    write_checked(path, json, force || own, |v| save_refusal_message(path, v))
}

pub fn handle_save(agent: &Agent, input: &str) {
    let args = match parse_save_args(input) {
        Ok(a) => a,
        Err(msg) => return eprintln!("{RED}  {msg}{RESET}\n"),
    };
    let path = args.path.as_str();
    let own = crate::sync_util::lock_or_recover(&OWN_SESSION_FILE).clone();
    match agent.save_messages() {
        Ok(json) => match write_save(path, &json, args.force, own.as_deref()) {
            Ok(_) => {
                record_own_session_file(path);
                println!(
                    "{DIM}  (session saved to {path}, {} messages){RESET}\n",
                    agent.messages().len()
                );
                // #1005: save the /todo list beside the session file.
                if let Some(w) =
                    crate::commands_todo::save_session_todos(std::path::Path::new(path))
                {
                    eprintln!("{w}");
                }
            }
            Err(e) => eprintln!("{RED}  {e}{RESET}\n"),
        },
        Err(e) => eprintln!("{RED}  error serializing: {e}{RESET}\n"),
    }
}

pub fn handle_load(agent: &mut Agent, input: &str) {
    let path = input.strip_prefix("/load").unwrap_or("").trim();
    let path = if path.is_empty() {
        DEFAULT_SESSION_PATH
    } else {
        path
    };
    load_session_from(agent, path);
}

/// The one restore path: `/load` and `/resume <n>` (#1312) both come here.
/// Replaces the conversation and the /todo list; true when it restored.
pub fn load_session_from(agent: &mut Agent, path: &str) -> bool {
    let restored = std::fs::read_to_string(path)
        .map_err(|e| format!("error reading {path}: {e}"))
        .and_then(|j| (agent.restore_messages(&j)).map_err(|e| format!("error parsing: {e}")));
    if let Err(e) = restored {
        eprintln!("{RED}  {e}{RESET}\n");
        return false;
    }
    record_own_session_file(path);
    let n = agent.messages().len();
    println!("{DIM}  (session loaded from {path}, {n} messages){RESET}\n");
    // #1005: the /todo list comes back with the session it was saved with.
    if let Some(w) = crate::commands_todo::restore_session_todos(std::path::Path::new(path)) {
        eprintln!("{w}");
    }
    true
}

pub fn handle_history(agent: &Agent) {
    let messages = agent.messages();
    if messages.is_empty() {
        println!("{DIM}  (no messages in conversation){RESET}\n");
    } else {
        println!("{DIM}  Conversation ({} messages):", messages.len());
        for (i, msg) in messages.iter().enumerate() {
            let (role, preview) = summarize_message(msg);
            let idx = i + 1;
            println!("    {idx:>3}. [{role}] {preview}");
        }
        println!("{RESET}");
    }
}

/// Count tool calls by name from an assistant message's content blocks.
fn count_tool_calls(content: &[Content]) -> HashMap<String, usize> {
    let mut counts = HashMap::new();
    for block in content {
        if let Content::ToolCall { name, .. } = block {
            *counts.entry(name.clone()).or_insert(0) += 1;
        }
    }
    counts
}

/// Format tool call counts as a compact summary like "bash ×2, read_file ×1".
fn format_tool_summary(counts: &HashMap<String, usize>) -> String {
    if counts.is_empty() {
        return "no tool calls".to_string();
    }
    let mut entries: Vec<_> = counts.iter().collect();
    entries.sort_by(|a, b| b.1.cmp(a.1).then_with(|| a.0.cmp(b.0)));
    entries
        .iter()
        .map(|(name, count)| format!("{name} ×{count}"))
        .collect::<Vec<_>>()
        .join(", ")
}

/// Extract the text preview from a user message's content blocks.
fn extract_user_text(content: &[Content]) -> String {
    content
        .iter()
        .filter_map(|c| match c {
            Content::Text { text } => Some(text.as_str()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Show per-turn breakdown with tools used and token counts.
pub fn handle_history_detail(agent: &Agent) {
    let messages = agent.messages();
    if messages.is_empty() {
        println!("{DIM}  (no messages in conversation){RESET}\n");
        return;
    }

    // Group into turns: a turn = user message + following assistant/tool messages
    // until the next user message (or end).
    let mut turns: Vec<(Option<&[Content]>, Vec<&Message>)> = Vec::new();

    for msg in messages {
        match msg {
            AgentMessage::Llm(m @ Message::User { content, .. }) => {
                // Start a new turn
                turns.push((Some(content), vec![m]));
            }
            AgentMessage::Llm(m) => {
                // Assistant or ToolResult — append to current turn (or create orphan turn)
                if let Some(turn) = turns.last_mut() {
                    turn.1.push(m);
                } else {
                    turns.push((None, vec![m]));
                }
            }
            AgentMessage::Custom(_) => {}
        }
    }

    println!();
    let mut total_input_tokens: u64 = 0;
    let mut total_output_tokens: u64 = 0;

    for (turn_idx, (user_content, msgs)) in turns.iter().enumerate() {
        let turn_num = turn_idx + 1;

        // Extract user text preview
        let user_preview = if let Some(content) = user_content {
            let text = extract_user_text(content);
            if text.is_empty() {
                "(no text)".to_string()
            } else {
                format!("\"{}\"", truncate_with_ellipsis(&text, 60))
            }
        } else {
            "(system)".to_string()
        };

        // Gather assistant stats: tool calls, tokens
        let mut all_tool_counts: HashMap<String, usize> = HashMap::new();
        let mut turn_input: u64 = 0;
        let mut turn_output: u64 = 0;
        let mut has_assistant = false;

        for m in msgs {
            if let Message::Assistant { content, usage, .. } = m {
                has_assistant = true;
                turn_input += usage.input + usage.cache_read + usage.cache_write;
                turn_output += usage.output;
                for (name, count) in count_tool_calls(content) {
                    *all_tool_counts.entry(name).or_insert(0) += count;
                }
            }
        }

        total_input_tokens += turn_input;
        total_output_tokens += turn_output;

        println!("  {BOLD}Turn {turn_num}{RESET}");
        println!("    {GREEN}You:{RESET}   {user_preview}");
        if has_assistant {
            let tool_total: usize = all_tool_counts.values().sum();
            let tool_summary = format_tool_summary(&all_tool_counts);
            println!(
                "    {CYAN}Agent:{RESET} {tool_total} tool call{}, {}, {} tok in / {} tok out",
                if tool_total == 1 { "" } else { "s" },
                tool_summary,
                format_token_count(turn_input),
                format_token_count(turn_output),
            );
        } else {
            println!("    {DIM}(no assistant response){RESET}");
        }
        println!();
    }

    let total = total_input_tokens + total_output_tokens;
    println!(
        "  {BOLD}Total:{RESET} {} turn{}, ~{} tokens ({} in + {} out)",
        turns.len(),
        if turns.len() == 1 { "" } else { "s" },
        format_token_count(total),
        format_token_count(total_input_tokens),
        format_token_count(total_output_tokens),
    );
    println!();
}

// ── /search ──────────────────────────────────────────────────────────────

pub fn handle_search(agent: &Agent, input: &str) {
    if input == "/search" {
        println!("{DIM}  usage: /search <query>");
        println!("  Search conversation history for messages containing <query>.{RESET}\n");
        return;
    }
    let query = input.trim_start_matches("/search ").trim();
    if query.is_empty() {
        println!("{DIM}  usage: /search <query>{RESET}\n");
        return;
    }
    let messages = agent.messages();
    if messages.is_empty() {
        println!("{DIM}  (no messages to search){RESET}\n");
        return;
    }
    let results = search_messages(messages, query);
    if results.is_empty() {
        println!(
            "{DIM}  No matches for '{query}' in {len} messages.{RESET}\n",
            len = messages.len()
        );
    } else {
        println!(
            "{DIM}  {count} match{es} for '{query}':",
            count = results.len(),
            es = if results.len() == 1 { "" } else { "es" }
        );
        for (idx, role, preview) in &results {
            println!("    {idx:>3}. [{role}] {preview}");
        }
        println!("{RESET}");
    }
}

// ── /mark, /jump, /marks (bookmarks) ─────────────────────────────────────

/// Storage for conversation bookmarks: named snapshots of the message list.
pub type Bookmarks = HashMap<String, String>;

/// Parse the bookmark name from `/mark <name>` input.
/// Returns None if no name is provided.
pub fn parse_bookmark_name(input: &str, prefix: &str) -> Option<String> {
    let name = input.strip_prefix(prefix).unwrap_or("").trim().to_string();
    if name.is_empty() {
        None
    } else {
        Some(name)
    }
}

/// Handle `/mark <name>`: save the current conversation state as a named bookmark.
pub fn handle_mark(agent: &Agent, input: &str, bookmarks: &mut Bookmarks) {
    let name = match parse_bookmark_name(input, "/mark") {
        Some(n) => n,
        None => {
            println!("{DIM}  usage: /mark <name>");
            println!("  Save a bookmark at the current point in the conversation.");
            println!("  Use /jump <name> to return to this point later.{RESET}\n");
            return;
        }
    };

    match agent.save_messages() {
        Ok(json) => {
            let msg_count = agent.messages().len();
            let overwriting = bookmarks.contains_key(&name);
            bookmarks.insert(name.clone(), json);
            if overwriting {
                println!("{GREEN}  ✓ bookmark '{name}' updated ({msg_count} messages){RESET}\n");
            } else {
                println!("{GREEN}  ✓ bookmark '{name}' saved ({msg_count} messages){RESET}\n");
            }
        }
        Err(e) => eprintln!("{RED}  error saving bookmark: {e}{RESET}\n"),
    }
}

/// Handle `/jump <name>`: restore conversation to a previously saved bookmark.
pub fn handle_jump(agent: &mut Agent, input: &str, bookmarks: &Bookmarks) {
    let name = match parse_bookmark_name(input, "/jump") {
        Some(n) => n,
        None => {
            println!("{DIM}  usage: /jump <name>");
            println!("  Restore the conversation to a previously saved bookmark.");
            println!("  Messages added after the bookmark will be discarded.{RESET}\n");
            return;
        }
    };

    match bookmarks.get(&name) {
        Some(json) => match agent.restore_messages(json) {
            Ok(_) => {
                let msg_count = agent.messages().len();
                println!("{GREEN}  ✓ jumped to bookmark '{name}' ({msg_count} messages){RESET}\n");
            }
            Err(e) => eprintln!("{RED}  error restoring bookmark: {e}{RESET}\n"),
        },
        None => {
            let available: Vec<&str> = bookmarks.keys().map(|k| k.as_str()).collect();
            if available.is_empty() {
                eprintln!("{RED}  bookmark '{name}' not found — no bookmarks saved yet.");
                eprintln!("  Use /mark <name> to save one.{RESET}\n");
            } else {
                eprintln!("{RED}  bookmark '{name}' not found.");
                eprintln!("{DIM}  available: {}{RESET}\n", available.join(", "));
            }
        }
    }
}

/// Handle `/marks`: list all saved bookmarks.
pub fn handle_marks(bookmarks: &Bookmarks) {
    if bookmarks.is_empty() {
        println!("{DIM}  (no bookmarks saved)");
        println!("  Use /mark <name> to save a bookmark.{RESET}\n");
    } else {
        println!("{DIM}  Saved bookmarks:");
        let mut names: Vec<&String> = bookmarks.keys().collect();
        names.sort();
        for name in names {
            println!("    • {name}");
        }
        println!("{RESET}");
    }
}

// ── /export ───────────────────────────────────────────────────────────────

/// Default export file path.
const DEFAULT_EXPORT_PATH: &str = "conversation.md";

/// Format a conversation as readable markdown.
///
/// For each message:
/// - User messages → `## User\n\n{text}\n\n`
/// - Assistant messages → `## Assistant\n\n{text}\n\n` (text and thinking blocks, skips tool calls)
/// - Tool results → `### Tool: {name}\n\n```\n{output}\n```\n\n`
pub fn format_conversation_as_markdown(messages: &[AgentMessage]) -> String {
    let mut out = String::new();
    out.push_str("# Conversation\n\n");

    for msg in messages {
        match msg {
            AgentMessage::Llm(Message::User { content, .. }) => {
                out.push_str("## User\n\n");
                for c in content {
                    if let Content::Text { text } = c {
                        out.push_str(text);
                        out.push_str("\n\n");
                    }
                }
            }
            AgentMessage::Llm(Message::Assistant { content, .. }) => {
                out.push_str("## Assistant\n\n");
                for c in content {
                    match c {
                        Content::Text { text } if !text.is_empty() => {
                            out.push_str(text);
                            out.push_str("\n\n");
                        }
                        Content::Thinking { thinking, .. } if !thinking.is_empty() => {
                            out.push_str("*Thinking:*\n\n> ");
                            // Indent thinking text as a blockquote
                            out.push_str(&thinking.replace('\n', "\n> "));
                            out.push_str("\n\n");
                        }
                        _ => {} // skip tool calls, empty text/thinking
                    }
                }
            }
            AgentMessage::Llm(Message::ToolResult {
                tool_name, content, ..
            }) => {
                out.push_str(&format!("### Tool: {tool_name}\n\n"));
                let text: String = content
                    .iter()
                    .filter_map(|c| match c {
                        Content::Text { text } => Some(text.as_str()),
                        _ => None,
                    })
                    .collect::<Vec<_>>()
                    .join("\n");
                if !text.is_empty() {
                    out.push_str("```\n");
                    out.push_str(&text);
                    out.push_str("\n```\n\n");
                }
            }
            AgentMessage::Custom(_) => {} // skip extension messages
        }
    }

    out
}

/// What `/export [path] [--force]` asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportArgs {
    pub path: String,
    pub force: bool,
}

/// Parse `/export [path] [--force]`. A `--force` word anywhere sets `force` and
/// is not part of the path; the rest of the text (internal spacing kept) is the
/// path, or `conversation.md` when nothing is left. Any other `--word` is a typo
/// (`--forse`) and is refused, so it never becomes part of a file name.
pub fn parse_export_args(input: &str) -> Result<ExportArgs, String> {
    let (path, force) = parse_path_and_force(input, "/export", DEFAULT_EXPORT_PATH)?;
    Ok(ExportArgs { path, force })
}

/// Shared by `/export` and `/save`: `<cmd> [path] [--force]`, path words joined
/// with the user's own spacing, any other `--word` refused.
fn parse_path_and_force(input: &str, cmd: &str, default: &str) -> Result<(String, bool), String> {
    let rest = input.strip_prefix(cmd).unwrap_or("").trim();
    let mut force = false;
    // Byte spans of the words that belong to the path, in order.
    let mut spans: Vec<(usize, usize, bool)> = Vec::new(); // (start, end, force_before)
    let mut pending_force_gap = false;
    for word in rest.split_whitespace() {
        let start = word.as_ptr() as usize - rest.as_ptr() as usize;
        if word == "--force" {
            force = true;
            pending_force_gap = true;
            continue;
        }
        if word.starts_with("--") {
            return Err(format!(
                "unknown flag '{word}' for {cmd} (the only flag is --force). Nothing was written."
            ));
        }
        spans.push((start, start + word.len(), pending_force_gap));
        pending_force_gap = false;
    }
    let mut path = String::new();
    for (i, &(start, end, force_before)) in spans.iter().enumerate() {
        if i > 0 {
            if force_before {
                path.push(' ');
            } else {
                // Keep the user's own spacing between two path words.
                path.push_str(&rest[spans[i - 1].1..start]);
            }
        }
        path.push_str(&rest[start..end]);
    }
    if path.is_empty() {
        path = default.to_string();
    }
    Ok((path, force))
}

/// Whether `/export` may write to its target, decided from what is on disk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportVerdict {
    /// Nothing there, or something there and `--force` was given.
    Write,
    /// A file (or other non-directory) is there and `--force` was not given.
    RefuseExists,
    /// A directory is there; `--force` cannot help.
    RefuseDirectory,
}

/// Pure decision for `/export`: never overwrite without `--force`, never write
/// over a directory.
pub fn export_target_verdict(path_exists: bool, is_dir: bool, force: bool) -> ExportVerdict {
    if is_dir {
        ExportVerdict::RefuseDirectory
    } else if path_exists && !force {
        ExportVerdict::RefuseExists
    } else {
        ExportVerdict::Write
    }
}

/// The refusal text for a verdict other than `Write`. The `--force` remedy is a
/// command that parses back to the same path with force set.
pub fn export_refusal_message(path: &str, verdict: ExportVerdict) -> String {
    refusal_message("/export", DEFAULT_EXPORT_PATH, path, verdict)
}

fn refusal_message(cmd: &str, default: &str, path: &str, verdict: ExportVerdict) -> String {
    match verdict {
        ExportVerdict::RefuseDirectory => format!(
            "{path} is a directory. Nothing was written. Give a file name, e.g. {cmd} {}/{default}",
            path.trim_end_matches('/')
        ),
        _ => format!(
            "{path} already exists. Nothing was written. To replace it: {cmd} {path} --force (or choose another file name)"
        ),
    }
}

/// Write the export. Without `force` the file is created with `create_new`, so a
/// file that appears between the check and the write is still not overwritten.
pub fn write_export(path: &str, markdown: &str, force: bool) -> Result<(), String> {
    let p = std::path::Path::new(path);
    // symlink_metadata: a dangling symlink still counts as "something is there".
    let meta = std::fs::symlink_metadata(p).ok();
    let is_dir = p.is_dir();
    let verdict = export_target_verdict(meta.is_some(), is_dir, force);
    if verdict != ExportVerdict::Write {
        return Err(export_refusal_message(path, verdict));
    }
    write_checked(path, markdown, force, |v| export_refusal_message(path, v))
}

/// The write half shared by `/export` and `/save`, after the verdict said
/// Write. Without `replace` the file is opened `create_new`. Also `/spawn -o`'s.
pub(crate) fn write_checked(
    path: &str,
    text: &str,
    replace: bool,
    refusal: impl Fn(ExportVerdict) -> String,
) -> Result<(), String> {
    let p = std::path::Path::new(path);
    let result = if replace {
        std::fs::write(p, text)
    } else {
        use std::io::Write;
        std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(p)
            .and_then(|mut f| f.write_all(text.as_bytes()))
    };
    result.map_err(|e| {
        if e.kind() == std::io::ErrorKind::AlreadyExists {
            refusal(ExportVerdict::RefuseExists)
        } else {
            format!("error writing to {path}: {e}")
        }
    })
}

/// Handle `/export [path] [--force]`: save the current conversation as a readable
/// markdown file, refusing to replace an existing file unless `--force` is given.
pub fn handle_export(agent: &Agent, input: &str) {
    let args = match parse_export_args(input) {
        Ok(a) => a,
        Err(msg) => {
            eprintln!("{RED}  {msg}{RESET}\n");
            return;
        }
    };
    let messages = agent.messages();

    if messages.is_empty() {
        println!("{DIM}  (no messages to export){RESET}\n");
        return;
    }

    let markdown = format_conversation_as_markdown(messages);
    let path = &args.path;
    match write_export(path, &markdown, args.force) {
        Ok(()) => println!(
            "{GREEN}  ✓ conversation exported to {path} ({} messages){RESET}\n",
            messages.len()
        ),
        Err(msg) => eprintln!("{RED}  {msg}{RESET}\n"),
    }
}

/// Build a short summary of a restored session for display after `--continue`.
///
/// Returns a multi-line string showing message/tool counts and snippets of
/// the last user prompt and assistant reply.
pub fn session_resume_summary(messages: &[AgentMessage]) -> String {
    if messages.is_empty() {
        return "  📋 resumed session (empty)\n".to_string();
    }

    let msg_count = messages.len();

    // Count tool calls across all assistant messages
    let mut total_tool_calls: usize = 0;
    for msg in messages {
        if let AgentMessage::Llm(Message::Assistant { content, .. }) = msg {
            total_tool_calls += content
                .iter()
                .filter(|c| matches!(c, Content::ToolCall { .. }))
                .count();
        }
    }

    // Find last user message text (scan in reverse)
    let last_user_text: Option<String> = messages.iter().rev().find_map(|msg| {
        if let AgentMessage::Llm(Message::User { content, .. }) = msg {
            let text = extract_user_text(content);
            if text.is_empty() {
                None
            } else {
                Some(text)
            }
        } else {
            None
        }
    });

    // Find last assistant text (scan in reverse)
    let last_assistant_text: Option<String> = messages.iter().rev().find_map(|msg| {
        if let AgentMessage::Llm(Message::Assistant { content, .. }) = msg {
            let text: String = content
                .iter()
                .filter_map(|c| match c {
                    Content::Text { text } if !text.is_empty() => Some(text.as_str()),
                    _ => None,
                })
                .collect::<Vec<_>>()
                .join(" ");
            if text.is_empty() {
                None
            } else {
                Some(text)
            }
        } else {
            None
        }
    });

    let mut out =
        format!("  📋 resumed session ({msg_count} messages, {total_tool_calls} tool calls)\n");

    if let Some(user_text) = last_user_text {
        let truncated = truncate_with_ellipsis(&user_text, 80);
        out.push_str(&format!("  last prompt: \"{truncated}\"\n"));
    }

    if let Some(asst_text) = last_assistant_text {
        let truncated = truncate_with_ellipsis(&asst_text, 120);
        out.push_str(&format!("  last reply:  \"{truncated}\"\n"));
    }

    out
}

#[cfg(test)]
#[path = "commands_session_export_tests.rs"]
mod commands_session_export_tests;

#[cfg(test)]
#[path = "commands_session_save_tests.rs"]
mod commands_session_save_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::AUTO_SAVE_SESSION_PATH;
    use crate::commands::{is_unknown_command, KNOWN_COMMANDS};
    use yoagent::types::Usage;

    // ── compact thrash detection tests ────────────────────────────────────

    #[test]
    fn test_compact_thrash_constants() {
        assert_eq!(COMPACT_THRASH_THRESHOLD, 2);
        assert!((COMPACT_MIN_REDUCTION - 0.10).abs() < f64::EPSILON);
    }

    // The four tests below drive a LOCAL counter through the `_with` seams
    // rather than the process-global `COMPACT_THRASH_COUNT`: libtest runs them
    // in parallel, and on the shared global they raced (#963).

    #[test]
    fn test_reset_compact_thrash() {
        // Set to some value, then reset
        let counter = AtomicU32::new(5);
        reset_compact_thrash_with(&counter);
        assert_eq!(counter.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn test_compact_thrash_detection_increments_on_low_reduction() {
        let counter = AtomicU32::new(0);
        assert!(!is_compact_thrashing_with(&counter));

        // Simulate two low-yield compactions (5% < 10%) through the real recorder
        record_compaction_with(&counter, 100, 95);
        assert_eq!(counter.load(Ordering::Relaxed), 1);
        assert!(!is_compact_thrashing_with(&counter)); // 1 < 2
        record_compaction_with(&counter, 100, 95);
        assert_eq!(counter.load(Ordering::Relaxed), 2);
        assert!(is_compact_thrashing_with(&counter)); // 2 >= 2
    }

    #[test]
    fn test_compact_thrash_detection_resets_on_meaningful_reduction() {
        let counter = AtomicU32::new(0);

        // Simulate hitting thrash state
        counter.store(2, Ordering::Relaxed);
        assert!(is_compact_thrashing_with(&counter));

        // A meaningful compaction resets it — exactly 10% is the near-miss:
        // `reduction < COMPACT_MIN_REDUCTION` is strict, so 10% counts as meaningful.
        record_compaction_with(&counter, 100, 90);
        assert_eq!(counter.load(Ordering::Relaxed), 0);
        assert!(!is_compact_thrashing_with(&counter));

        // One token less freed (9%) is low-yield and counts again.
        record_compaction_with(&counter, 100, 91);
        assert_eq!(counter.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn test_is_compact_thrashing_boundary() {
        let counter = AtomicU32::new(0);

        // Below threshold
        counter.store(1, Ordering::Relaxed);
        assert!(!is_compact_thrashing_with(&counter));

        // At threshold
        counter.store(2, Ordering::Relaxed);
        assert!(is_compact_thrashing_with(&counter));

        // Above threshold
        counter.store(10, Ordering::Relaxed);
        assert!(is_compact_thrashing_with(&counter));
    }

    #[test]
    fn test_parse_compact_arg_default() {
        assert_eq!(parse_compact_arg(""), CompactArg::Default);
        assert_eq!(parse_compact_arg("  "), CompactArg::Default);
    }

    #[test]
    fn test_parse_compact_arg_number() {
        assert_eq!(parse_compact_arg("5"), CompactArg::KeepRecent(5));
        assert_eq!(parse_compact_arg("  10  "), CompactArg::KeepRecent(10));
        assert_eq!(parse_compact_arg("2"), CompactArg::KeepRecent(2));
        assert_eq!(parse_compact_arg("100"), CompactArg::KeepRecent(100));
    }

    #[test]
    fn test_parse_compact_arg_clamps_low_values() {
        // 0 and 1 are clamped to 2 (minimum safe)
        assert_eq!(parse_compact_arg("0"), CompactArg::KeepRecent(2));
        assert_eq!(parse_compact_arg("1"), CompactArg::KeepRecent(2));
    }

    #[test]
    fn test_parse_compact_arg_all() {
        assert_eq!(parse_compact_arg("all"), CompactArg::KeepRecent(2));
        assert_eq!(parse_compact_arg("ALL"), CompactArg::KeepRecent(2));
        assert_eq!(parse_compact_arg("  All  "), CompactArg::KeepRecent(2));
    }

    #[test]
    fn test_parse_compact_arg_invalid() {
        assert_eq!(
            parse_compact_arg("abc"),
            CompactArg::Invalid("abc".to_string())
        );
        assert_eq!(
            parse_compact_arg("-5"),
            CompactArg::Invalid("-5".to_string())
        );
        assert_eq!(
            parse_compact_arg("3.5"),
            CompactArg::Invalid("3.5".to_string())
        );
    }

    #[test]
    fn test_parse_compact_arg_preview() {
        assert_eq!(parse_compact_arg("--preview"), CompactArg::Preview);
        assert_eq!(parse_compact_arg("preview"), CompactArg::Preview);
        assert_eq!(parse_compact_arg("Preview"), CompactArg::Preview);
        assert_eq!(parse_compact_arg("  --preview  "), CompactArg::Preview);
        assert_eq!(parse_compact_arg("  preview  "), CompactArg::Preview);
    }

    #[test]
    fn test_compact_preview_empty_conversation() {
        // handle_compact_preview should not panic on an agent with no messages
        use yoagent::agent::Agent;
        use yoagent::provider::AnthropicProvider;
        let agent = Agent::from_provider(AnthropicProvider, yoagent::provider::ModelConfig::mock())
            .with_system_prompt("test")
            .with_api_key("test-key");
        // Just call it — should print the empty message and return without panic
        handle_compact_preview(&agent);
    }

    #[test]
    fn test_auto_save_session_path_constant() {
        assert_eq!(AUTO_SAVE_SESSION_PATH, ".yoyo/last-session.json");
    }

    #[test]
    fn test_continue_session_path_fallback() {
        // When .yoyo/last-session.json doesn't exist, should fall back to yoyo-session.json
        // (In CI, .yoyo/last-session.json won't exist unless created by a prior test)
        let path = continue_session_path();
        // Should be one of the two valid paths
        assert!(
            path == AUTO_SAVE_SESSION_PATH || path == DEFAULT_SESSION_PATH,
            "continue_session_path should return a valid session path, got: {path}"
        );
    }

    #[test]
    fn test_auto_save_creates_directory_and_file() {
        use yoagent::agent::Agent;
        use yoagent::provider::AnthropicProvider;

        // Use a temp directory to avoid polluting the project
        let tmp_dir = tempfile::Builder::new()
            .prefix("yoyo_test_autosave_")
            .tempdir()
            .unwrap();

        // Create an agent with an empty conversation — should NOT save
        let agent = Agent::from_provider(AnthropicProvider, yoagent::provider::ModelConfig::mock())
            .with_system_prompt("test")
            .with_api_key("test-key");
        auto_save_on_exit_in(&agent, tmp_dir.path());
        assert!(
            !tmp_dir.path().join(AUTO_SAVE_SESSION_PATH).exists(),
            "Should not save empty conversations"
        );
    }

    /// Build a test agent carrying one user message so the auto-save path
    /// actually attempts a write (empty conversations short-circuit).
    fn agent_with_one_message() -> yoagent::agent::Agent {
        use yoagent::provider::AnthropicProvider;
        let mut agent = yoagent::agent::Agent::from_provider(
            AnthropicProvider,
            yoagent::provider::ModelConfig::mock(),
        )
        .with_system_prompt("test")
        .with_api_key("test-key");
        agent.append_message(AgentMessage::Llm(Message::User {
            content: vec![Content::Text {
                text: "hello".to_string(),
            }],
            timestamp: 0,
        }));
        agent
    }

    #[test]
    fn test_auto_save_failure_is_surfaced_not_swallowed() {
        // Day 144: "fail-soft is fail-silent" — a failed auto-save must be
        // reported, not silently indistinguishable from "nothing to save".
        let tmp_dir = tempfile::Builder::new()
            .prefix("yoyo_test_autosave_fail_")
            .tempdir()
            .unwrap();
        // Make `.yoyo` a FILE so create_dir_all/write must fail.
        std::fs::write(tmp_dir.path().join(".yoyo"), "not a directory").unwrap();

        let agent = agent_with_one_message();
        match auto_save_on_exit_result(&agent, tmp_dir.path()) {
            AutoSaveOutcome::Failed { path, err } => {
                assert!(
                    path.contains("last-session.json"),
                    "failure should name the destination path, got: {path}"
                );
                assert!(!err.is_empty(), "failure should carry the OS error");
            }
            other => {
                panic!("expected Failed outcome when the save path is blocked, got: {other:?}")
            }
        }
    }

    #[test]
    fn test_auto_save_success_writes_file_and_reports_saved() {
        let tmp_dir = tempfile::Builder::new()
            .prefix("yoyo_test_autosave_ok_")
            .tempdir()
            .unwrap();

        let agent = agent_with_one_message();
        match auto_save_on_exit_result(&agent, tmp_dir.path()) {
            AutoSaveOutcome::Saved { message_count, .. } => {
                assert_eq!(message_count, 1);
                let store = tmp_dir.path().join(".yoyo/sessions");
                assert_eq!(std::fs::read_dir(store).unwrap().count(), 1);
                assert!(
                    tmp_dir.path().join(AUTO_SAVE_SESSION_PATH).exists(),
                    "auto-save file should exist after a Saved outcome"
                );
            }
            other => panic!("expected Saved outcome, got: {other:?}"),
        }
    }

    #[test]
    fn test_continue_session_path_prefers_auto_save() {
        // Create a temp directory with .yoyo/last-session.json
        let tmp_dir = tempfile::Builder::new()
            .prefix("yoyo_test_continue_path_")
            .tempdir()
            .unwrap();
        std::fs::create_dir_all(tmp_dir.path().join(".yoyo")).unwrap();
        std::fs::write(tmp_dir.path().join(".yoyo/last-session.json"), "[]").unwrap();

        let path = continue_session_path_in(tmp_dir.path());
        assert_eq!(
            path, AUTO_SAVE_SESSION_PATH,
            "Should prefer .yoyo/last-session.json when it exists"
        );
    }

    #[test]
    fn test_continue_session_path_falls_back_to_default() {
        // Create a temp directory WITHOUT .yoyo/last-session.json
        let tmp_dir = tempfile::Builder::new()
            .prefix("yoyo_test_continue_fallback_")
            .tempdir()
            .unwrap();

        let path = continue_session_path_in(tmp_dir.path());
        assert_eq!(
            path, DEFAULT_SESSION_PATH,
            "Should fall back to yoyo-session.json when .yoyo/last-session.json doesn't exist"
        );
    }

    // ── /export tests ────────────────────────────────────────────────────

    #[test]
    fn test_format_conversation_as_markdown_empty() {
        let messages: Vec<AgentMessage> = vec![];
        let md = format_conversation_as_markdown(&messages);
        assert_eq!(md, "# Conversation\n\n");
    }

    #[test]
    fn test_format_conversation_as_markdown_user_message() {
        let messages = vec![AgentMessage::Llm(Message::user("Hello, world!"))];
        let md = format_conversation_as_markdown(&messages);
        assert!(md.contains("## User"));
        assert!(md.contains("Hello, world!"));
    }

    #[test]
    fn test_format_conversation_as_markdown_mixed_messages() {
        let messages = vec![
            AgentMessage::Llm(Message::user("What is 2+2?")),
            AgentMessage::Llm(
                Message::assistant(
                    vec![Content::Text {
                        text: "The answer is 4.".to_string(),
                    }],
                    yoagent::types::StopReason::Stop,
                    "test",
                    "test",
                    Usage::default(),
                )
                .with_timestamp(0),
            ),
            AgentMessage::Llm(Message::ToolResult {
                tool_call_id: "tc_1".to_string(),
                tool_name: "bash".to_string(),
                content: vec![Content::Text {
                    text: "file.txt".to_string(),
                }],
                is_error: false,
                timestamp: 0,
            }),
        ];
        let md = format_conversation_as_markdown(&messages);
        assert!(md.contains("## User"), "Should have user heading");
        assert!(md.contains("What is 2+2?"), "Should have user text");
        assert!(md.contains("## Assistant"), "Should have assistant heading");
        assert!(
            md.contains("The answer is 4."),
            "Should have assistant text"
        );
        assert!(md.contains("### Tool: bash"), "Should have tool heading");
        assert!(md.contains("file.txt"), "Should have tool output");
        assert!(md.contains("```"), "Tool output should be in code block");
    }

    #[test]
    fn test_format_conversation_as_markdown_thinking_block() {
        let messages = vec![AgentMessage::Llm(
            Message::assistant(
                vec![
                    Content::thinking("Let me think about this.".to_string()),
                    Content::Text {
                        text: "Here's my answer.".to_string(),
                    },
                ],
                yoagent::types::StopReason::Stop,
                "test".to_string(),
                "test".to_string(),
                Usage::default(),
            )
            .with_timestamp(0),
        )];
        let md = format_conversation_as_markdown(&messages);
        assert!(md.contains("*Thinking:*"), "Should contain thinking label");
        assert!(
            md.contains("Let me think about this."),
            "Should contain thinking text"
        );
        assert!(
            md.contains("Here's my answer."),
            "Should contain response text"
        );
    }

    #[test]
    fn test_format_conversation_as_markdown_skips_tool_calls() {
        let messages = vec![AgentMessage::Llm(
            Message::assistant(
                vec![
                    Content::Text {
                        text: "I'll check that.".to_string(),
                    },
                    Content::tool_call(
                        "tc_1".to_string(),
                        "bash".to_string(),
                        serde_json::json!({"command": "ls"}),
                    ),
                ],
                yoagent::types::StopReason::Stop,
                "test".to_string(),
                "test".to_string(),
                Usage::default(),
            )
            .with_timestamp(0),
        )];
        let md = format_conversation_as_markdown(&messages);
        assert!(
            md.contains("I'll check that."),
            "Should include text blocks"
        );
        // Tool calls should not appear as raw JSON in the output
        assert!(
            !md.contains("\"command\""),
            "Should not include tool call arguments"
        );
    }

    fn export_path(input: &str) -> String {
        parse_export_args(input).unwrap().path
    }

    #[test]
    fn test_parse_export_path_default() {
        assert_eq!(export_path("/export"), "conversation.md");
    }

    #[test]
    fn test_parse_export_path_custom() {
        assert_eq!(export_path("/export myfile.md"), "myfile.md");
    }

    #[test]
    fn test_parse_export_path_with_directory() {
        assert_eq!(export_path("/export output/chat.md"), "output/chat.md");
    }

    #[test]
    fn test_parse_export_path_whitespace() {
        assert_eq!(export_path("/export   notes.md  "), "notes.md");
    }

    // ── proactive compact tests ──────────────────────────────────────────

    #[test]
    fn test_proactive_compact_threshold_is_lower_than_auto() {
        // Proactive compact (0.70) fires before auto-compact (0.80).
        // This ensures we try to shrink the context BEFORE hitting the API limit,
        // rather than only reacting after an overflow error.
        use crate::cli::{AUTO_COMPACT_THRESHOLD, PROACTIVE_COMPACT_THRESHOLD};
        const {
            assert!(PROACTIVE_COMPACT_THRESHOLD < AUTO_COMPACT_THRESHOLD);
        }
    }

    #[test]
    fn test_proactive_compact_threshold_in_valid_range() {
        use crate::cli::PROACTIVE_COMPACT_THRESHOLD;
        // Should be between 0.5 and 0.8 — not so aggressive it compacts tiny contexts,
        // not so high it's redundant with auto-compact.
        const {
            assert!(PROACTIVE_COMPACT_THRESHOLD > 0.5);
            assert!(PROACTIVE_COMPACT_THRESHOLD < 0.8);
        }
    }

    // ── Tests moved from commands.rs — session command tests ──────────

    #[test]
    fn test_save_load_command_matching() {
        // /save and /load should only match exact word or with space separator
        // This tests the fix for /savefile being treated as /save
        let save_matches = |s: &str| s == "/save" || s.starts_with("/save ");
        let load_matches = |s: &str| s == "/load" || s.starts_with("/load ");

        assert!(save_matches("/save"));
        assert!(save_matches("/save myfile.json"));
        assert!(!save_matches("/savefile"));
        assert!(!save_matches("/saveXYZ"));

        assert!(load_matches("/load"));
        assert!(load_matches("/load myfile.json"));
        assert!(!load_matches("/loadfile"));
        assert!(!load_matches("/loadXYZ"));
    }

    #[test]
    fn test_mark_command_recognized() {
        assert!(!is_unknown_command("/mark"));
        assert!(!is_unknown_command("/mark checkpoint"));
        assert!(
            KNOWN_COMMANDS.contains(&"/mark"),
            "/mark should be in KNOWN_COMMANDS"
        );
    }

    #[test]
    fn test_jump_command_recognized() {
        assert!(!is_unknown_command("/jump"));
        assert!(!is_unknown_command("/jump checkpoint"));
        assert!(
            KNOWN_COMMANDS.contains(&"/jump"),
            "/jump should be in KNOWN_COMMANDS"
        );
    }

    #[test]
    fn test_marks_command_recognized() {
        assert!(!is_unknown_command("/marks"));
        assert!(
            KNOWN_COMMANDS.contains(&"/marks"),
            "/marks should be in KNOWN_COMMANDS"
        );
    }

    #[test]
    fn test_parse_bookmark_name_with_name() {
        let name = parse_bookmark_name("/mark checkpoint", "/mark");
        assert_eq!(name, Some("checkpoint".to_string()));
    }

    #[test]
    fn test_parse_bookmark_name_with_spaces() {
        let name = parse_bookmark_name("/mark  my bookmark  ", "/mark");
        assert_eq!(name, Some("my bookmark".to_string()));
    }

    #[test]
    fn test_parse_bookmark_name_empty() {
        let name = parse_bookmark_name("/mark", "/mark");
        assert_eq!(name, None);
    }

    #[test]
    fn test_parse_bookmark_name_whitespace_only() {
        let name = parse_bookmark_name("/mark   ", "/mark");
        assert_eq!(name, None);
    }

    #[test]
    fn test_parse_bookmark_name_for_jump() {
        let name = parse_bookmark_name("/jump start", "/jump");
        assert_eq!(name, Some("start".to_string()));
    }

    #[test]
    fn test_bookmarks_create_and_list() {
        let mut bookmarks = Bookmarks::new();
        assert!(bookmarks.is_empty());

        bookmarks.insert("start".to_string(), "[]".to_string());
        assert_eq!(bookmarks.len(), 1);
        assert!(bookmarks.contains_key("start"));
    }

    #[test]
    fn test_bookmarks_overwrite_same_name() {
        let mut bookmarks = Bookmarks::new();
        bookmarks.insert("checkpoint".to_string(), "[1]".to_string());
        bookmarks.insert("checkpoint".to_string(), "[1,2]".to_string());
        // Should still have just one entry
        assert_eq!(bookmarks.len(), 1);
        assert_eq!(bookmarks.get("checkpoint").unwrap(), "[1,2]");
    }

    #[test]
    fn test_bookmarks_nonexistent_returns_none() {
        let bookmarks = Bookmarks::new();
        assert!(!bookmarks.contains_key("nonexistent"));
    }

    #[test]
    fn test_bookmarks_multiple_entries() {
        let mut bookmarks = Bookmarks::new();
        bookmarks.insert("start".to_string(), "[]".to_string());
        bookmarks.insert("middle".to_string(), "[1]".to_string());
        bookmarks.insert("end".to_string(), "[1,2,3]".to_string());
        assert_eq!(bookmarks.len(), 3);
        assert!(bookmarks.contains_key("start"));
        assert!(bookmarks.contains_key("middle"));
        assert!(bookmarks.contains_key("end"));
    }

    #[test]
    fn test_handle_marks_empty_does_not_panic() {
        let bookmarks = Bookmarks::new();
        // Should not panic — just prints a message
        handle_marks(&bookmarks);
    }

    #[test]
    fn test_handle_marks_with_entries_does_not_panic() {
        let mut bookmarks = Bookmarks::new();
        bookmarks.insert("alpha".to_string(), "[]".to_string());
        bookmarks.insert("beta".to_string(), "[]".to_string());
        // Should not panic
        handle_marks(&bookmarks);
    }

    #[test]
    fn test_mark_command_matching() {
        // /mark should match exact or with space, not /marker
        let mark_matches = |s: &str| s == "/mark" || s.starts_with("/mark ");
        assert!(mark_matches("/mark"));
        assert!(mark_matches("/mark checkpoint"));
        assert!(!mark_matches("/marker"));
        assert!(!mark_matches("/marking"));
    }

    #[test]
    fn test_jump_command_matching() {
        // /jump should match exact or with space
        let jump_matches = |s: &str| s == "/jump" || s.starts_with("/jump ");
        assert!(jump_matches("/jump"));
        assert!(jump_matches("/jump checkpoint"));
        assert!(!jump_matches("/jumping"));
        assert!(!jump_matches("/jumped"));
    }

    #[test]
    fn test_count_tool_calls_empty() {
        let content: Vec<Content> = vec![Content::Text {
            text: "hello".to_string(),
        }];
        let counts = count_tool_calls(&content);
        assert!(counts.is_empty());
    }

    #[test]
    fn test_count_tool_calls_multiple() {
        let content = vec![
            Content::tool_call("1".to_string(), "bash".to_string(), serde_json::Value::Null),
            Content::Text {
                text: "thinking...".to_string(),
            },
            Content::tool_call("2".to_string(), "bash".to_string(), serde_json::Value::Null),
            Content::tool_call(
                "3".to_string(),
                "read_file".to_string(),
                serde_json::Value::Null,
            ),
        ];
        let counts = count_tool_calls(&content);
        assert_eq!(counts.get("bash"), Some(&2));
        assert_eq!(counts.get("read_file"), Some(&1));
        assert_eq!(counts.len(), 2);
    }

    #[test]
    fn test_format_tool_summary_empty() {
        let counts = HashMap::new();
        assert_eq!(format_tool_summary(&counts), "no tool calls");
    }

    #[test]
    fn test_format_tool_summary_sorted() {
        let mut counts = HashMap::new();
        counts.insert("read_file".to_string(), 1);
        counts.insert("bash".to_string(), 3);
        counts.insert("edit_file".to_string(), 2);
        let summary = format_tool_summary(&counts);
        // Should be sorted by count descending, then name ascending
        assert_eq!(summary, "bash ×3, edit_file ×2, read_file ×1");
    }

    #[test]
    fn test_extract_user_text() {
        let content = vec![
            Content::Text {
                text: "hello".to_string(),
            },
            Content::Text {
                text: "world".to_string(),
            },
        ];
        assert_eq!(extract_user_text(&content), "hello world");
    }

    #[test]
    fn test_extract_user_text_empty() {
        let content: Vec<Content> = vec![];
        assert_eq!(extract_user_text(&content), "");
    }

    #[test]
    fn test_handle_history_detail_empty() {
        use yoagent::agent::Agent;
        use yoagent::provider::AnthropicProvider;

        let agent = Agent::from_provider(AnthropicProvider, yoagent::provider::ModelConfig::mock())
            .with_system_prompt("test")
            .with_api_key("test-key");
        // Should not panic with no messages
        handle_history_detail(&agent);
    }

    #[test]
    fn test_session_resume_summary_empty() {
        let messages: Vec<AgentMessage> = vec![];
        let summary = session_resume_summary(&messages);
        assert!(summary.contains("empty"));
    }

    #[test]
    fn test_session_resume_summary_mixed_messages() {
        let messages = vec![
            AgentMessage::Llm(Message::user("Can you fix the test failures?")),
            AgentMessage::Llm(
                Message::assistant(
                    vec![
                        Content::Text {
                            text: "I found 3 failing tests.".to_string(),
                        },
                        Content::tool_call(
                            "tc_1".to_string(),
                            "bash".to_string(),
                            serde_json::json!({"command": "cargo test"}),
                        ),
                        Content::tool_call(
                            "tc_2".to_string(),
                            "edit_file".to_string(),
                            serde_json::json!({}),
                        ),
                    ],
                    yoagent::types::StopReason::ToolUse,
                    "test".to_string(),
                    "test".to_string(),
                    Usage::default(),
                )
                .with_timestamp(0),
            ),
            AgentMessage::Llm(Message::ToolResult {
                tool_call_id: "tc_1".to_string(),
                tool_name: "bash".to_string(),
                content: vec![Content::Text {
                    text: "ok".to_string(),
                }],
                is_error: false,
                timestamp: 0,
            }),
        ];
        let summary = session_resume_summary(&messages);
        assert!(summary.contains("3 messages"));
        assert!(summary.contains("2 tool calls"));
        assert!(summary.contains("Can you fix the test failures?"));
        assert!(summary.contains("I found 3 failing tests."));
    }

    #[test]
    fn test_session_resume_summary_truncates_long_messages() {
        let long_prompt = "x".repeat(200);
        let long_reply = "y".repeat(300);
        let messages = vec![
            AgentMessage::Llm(Message::user(long_prompt.as_str())),
            AgentMessage::Llm(
                Message::assistant(
                    vec![Content::Text {
                        text: long_reply.clone(),
                    }],
                    yoagent::types::StopReason::Stop,
                    "test".to_string(),
                    "test".to_string(),
                    Usage::default(),
                )
                .with_timestamp(0),
            ),
        ];
        let summary = session_resume_summary(&messages);
        // The prompt should be truncated (80 chars + ellipsis)
        assert!(summary.contains("last prompt:"));
        // Should not contain the full 200-char string
        assert!(!summary.contains(&long_prompt));
        // The reply should be truncated (120 chars + ellipsis)
        assert!(summary.contains("last reply:"));
        assert!(!summary.contains(&long_reply));
    }

    #[test]
    fn test_session_resume_summary_only_tool_calls_no_text() {
        let messages = vec![AgentMessage::Llm(
            Message::assistant(
                vec![
                    Content::tool_call(
                        "tc_1".to_string(),
                        "bash".to_string(),
                        serde_json::json!({}),
                    ),
                    Content::tool_call(
                        "tc_2".to_string(),
                        "bash".to_string(),
                        serde_json::json!({}),
                    ),
                ],
                yoagent::types::StopReason::ToolUse,
                "test".to_string(),
                "test".to_string(),
                Usage::default(),
            )
            .with_timestamp(0),
        )];
        let summary = session_resume_summary(&messages);
        assert!(summary.contains("1 messages"));
        assert!(summary.contains("2 tool calls"));
        // No user prompt or assistant text lines
        assert!(!summary.contains("last prompt:"));
        assert!(!summary.contains("last reply:"));
    }
}
