//! yoyo — a coding agent that evolves itself.
//!
//! Started as ~200 lines. Grows one commit at a time.
//! Read IDENTITY.md and journals/JOURNAL.md for the full story.
//!
//! Usage:
//!   ANTHROPIC_API_KEY=sk-... cargo run
//!   ANTHROPIC_API_KEY=sk-... cargo run -- --model claude-opus-4-6
//!   ANTHROPIC_API_KEY=sk-... cargo run -- --thinking high
//!   ANTHROPIC_API_KEY=sk-... cargo run -- --skills ./skills
//!   ANTHROPIC_API_KEY=sk-... cargo run -- --mcp "npx -y @modelcontextprotocol/server-filesystem /tmp"
//!   ANTHROPIC_API_KEY=sk-... cargo run -- --system "You are a Rust expert."
//!   ANTHROPIC_API_KEY=sk-... cargo run -- --system-file prompt.txt
//!   ANTHROPIC_API_KEY=sk-... cargo run -- -p "explain this code"
//!   ANTHROPIC_API_KEY=sk-... cargo run -- -p "write a README" -o README.md
//!   echo "prompt" | cargo run  (piped mode: single prompt, no REPL)
//!
//! Commands:
//!   /quit, /exit    Exit the agent
//!   /add <path>     Add file contents to conversation (supports globs and line ranges)
//!   /clear          Clear conversation history
//!   /commit [msg]   Commit staged changes (AI-generates message if no msg)
//!   /docs <crate>   Look up docs.rs documentation for a Rust crate
//!   /docs <c> <i>   Look up a specific item within a crate
//!   /export [path]  Export conversation as readable markdown
//!   /find <pattern> Fuzzy-search project files by name
//!   /fix            Auto-fix build/lint errors (runs checks, sends failures to AI)
//!   /git <subcmd>   Quick git: status, log, add, diff, branch, stash
//!   /model <name>   Switch model mid-session
//!   /search <query> Search conversation history
//!   /spawn <task>   Spawn a subagent with fresh context
//!   /tree [depth]   Show project directory tree
//!   /test           Auto-detect and run project tests
//!   /lint           Auto-detect and run project linter
//!   /pr [number]    List open PRs, view/diff/comment/checkout a PR, or create one
//!   /retry          Re-send the last user input

mod agent_builder;
mod agent_defs;
mod agent_dispatch;
#[cfg(test)]
mod agent_limits_tests;
mod agent_tool_names;
#[cfg(test)]
mod anthropic_preset_tests;
mod argv_scrub;
mod auto_check_scope;
mod banner;
mod bash_output_cap;
mod bash_parse;
#[cfg(test)]
mod bash_refusal_tests;
mod bash_timeout_hint;
mod cd_allow;
mod cd_config_note;
mod cd_deny;
mod cd_hooks;
mod cd_watch;
#[cfg(test)]
mod checkpoint_stop_tests;
mod cli;
mod cli_config;
mod commands;
mod commands_ast_grep;
mod commands_bg;
mod commands_config;
mod commands_config_get;
#[cfg(test)]
mod commands_config_get_tests;
mod commands_config_mcp;
mod commands_dev;
#[cfg(test)]
mod commands_dev_tests;
mod commands_file;
mod commands_file_fence;
#[cfg(test)]
mod commands_file_fence_tests;
mod commands_fork;
mod commands_git;
mod commands_git_pr;
mod commands_git_review;
mod commands_goal;
mod commands_info;
mod commands_lint;
mod commands_map;
mod commands_memory;
mod commands_move;
mod commands_permissions;
mod commands_plan;
mod commands_project;
mod commands_refactor;
mod commands_rename;
mod commands_resume;
mod commands_retry;
mod commands_revisit;
mod commands_risk;
mod commands_risk_accuracy;
mod commands_risk_emerging;
mod commands_risk_epistemic;
#[cfg(test)]
mod commands_risk_epistemic_tests;
mod commands_risk_families;
mod commands_risk_neverforecast;
mod commands_risk_parse;
mod commands_risk_report;
mod commands_risk_snapshots;
mod commands_risk_ungraded;
mod commands_risk_unhittable;
#[cfg(test)]
mod commands_risk_unhittable_tests;
mod commands_risk_weights;
mod commands_run;
mod commands_search;
#[cfg(test)]
mod commands_search_find_status_tests;
#[cfg(test)]
mod commands_search_grep_status_tests;
mod commands_session;
mod commands_skill;
mod commands_spawn;
mod commands_stash;
mod commands_todo;
mod commands_tree;
mod commands_update;
mod commands_web;
mod config;
mod config_paths;
mod config_secret;
mod config_unknown_keys;
mod config_value;
mod context;
#[cfg(test)]
mod context_fence_tests;
mod conversations;
mod dispatch;
mod dispatch_near_miss;
mod dispatch_sub;
#[cfg(test)]
mod dispatch_sub_project_tests;
mod docs;
mod doctor_api;
mod environment_note;
mod fence_result_filter;
mod format;
#[cfg(feature = "gasp")]
mod gasp;
#[cfg(test)]
mod guessed_limits_arms_tests;
mod image_cap;
mod instruction_size;
mod mcp_prefix;
mod model_limits_note;
mod nested_instructions;
#[cfg(test)]
mod nested_yes_confirm_tests;
// The sabotage-marker gate, compiled a second time into the bin's unit tests
// so a failing unit test can't hide it behind cargo's stop-at-first-binary (#1343).
#[cfg(test)]
#[path = "../tests/neutered_guards.rs"]
mod neutered_guards_in_bin;
mod non_regular_read;
#[cfg(test)]
mod openai_preset_tests;
#[cfg(test)]
mod output_ceiling_tests;
mod outside_read;
mod partial_read_guard;
#[cfg(test)]
mod persist_offer_tests;
#[cfg(test)]
mod provider_presets_tests;
#[cfg(test)]
mod shell_form_tests;
mod spawn_worktree;
mod spawn_write_tap;
#[cfg(test)]
mod sub_agent_guidance_tests;
mod subprocess_env;
mod thinking_clamp;
mod time_budget;
#[cfg(test)]
mod tool_wrappers_cancel_tests;
#[cfg(test)]
mod tools_bash_timeout_tests;
#[cfg(test)]
mod tools_child_bash_tests;
#[cfg(test)]
mod tools_group_kill_tests;
#[cfg(test)]
mod tools_read_log_tests;
#[cfg(test)]
mod tools_search_flag_tests;
#[cfg(test)]
mod tools_user_deny_tests;
#[cfg(test)]
mod vendor_preset_tests;
mod verb_flags;
// Unconditional: the argument contract in here is compiled and table-tested by a
// plain `cargo test`, which compiles none of `gasp` above. Only the half that
// touches the store is behind the feature.
mod gasp_cli;
mod git;
mod git_commit_msg;
mod grep_status;
mod hard_deny;
mod help;
mod help_data;
#[cfg(test)]
mod help_data_guards;
mod hooks;
/// Unit tests for this file, moved out on Day 172 so `main.rs` has room under
/// the module-size gate. Sibling of `help_data_guards` / `commands_risk_epistemic_tests`.
#[cfg(test)]
mod main_tests;
mod memory;
mod project_auto_watch;
mod project_base_url;
mod prompt;
mod prompt_banner;
#[cfg(test)]
mod prompt_banner_tests;
mod prompt_budget;
mod prompt_retry;
mod prompt_retry_limits;
mod prompt_utils;
mod providers;
mod repl;
/// The `--restricted` switch's decision seam (#879 question 5): the flag and the
/// `YOYO_RESTRICTED` env var, OR-ed in exactly one place. See the module docs for
/// why it is its own file rather than four more functions in `cli.rs`.
mod restricted;
mod rtk;
mod safety;
mod server_window_probe;
mod session;
mod session_store;
mod setup;
mod shell_resolve;
mod sigpipe_safe_write;
mod skill_fence;
mod smart_edit;
mod stdout_write;
mod stream_leading_blank;
mod symbols;
mod sync_util;
mod temperature_support;
mod tls_preflight;
mod tool_truncate;
mod tool_wrappers;
mod tools;
mod update;
mod warned_policy;
mod watch;
mod watch_shell;
mod watch_wait;

use cli::*;
use format::*;
use prompt::{
    run_prompt_stream_json, run_prompt_stream_json_with_content, run_prompt_with_changes,
    run_prompt_with_content_and_changes, PromptOutcome,
};
use prompt_budget::enable_audit_log;
use prompt_utils::{skip_output_file_for_failed_run, write_output_file};
use session::SessionChanges;
use watch::{get_watch_command, run_watch_after_prompt};

use agent_builder::try_fallback_prompt;
pub(crate) use agent_builder::{connect_external_servers, AgentConfig, FallbackRetry};

use std::io::{self, IsTerminal, Read};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;
use yoagent::agent::Agent;
use yoagent::*;

/// Global flag: set to `true` when checkpoint mode's `on_before_turn` fires.
/// Checked at the end of `main()` to exit with code 2.
static CHECKPOINT_TRIGGERED: AtomicBool = AtomicBool::new(false);

/// Build a JSON output object for --json mode.
/// Used by both --prompt and piped modes to produce structured output.
///
/// Thin wrapper over [`build_json_output_with`]: this is the **only** read of
/// the process-global external-server report, so tests drive the core with an
/// explicit value and touch no global (the `context_budget_warning_with` seam,
/// which `tests/global_state_races.rs` names as its best remedy).
#[allow(clippy::too_many_arguments)]
fn build_json_output(
    response: &PromptOutcome,
    model: &str,
    usage: &Usage,
    is_error: bool,
    session_changes: &SessionChanges,
    duration: std::time::Duration,
    num_turns: usize,
    sub_agents: &yoagent::SubAgentSpend,
) -> String {
    build_json_output_with(
        response,
        model,
        usage,
        is_error,
        session_changes,
        duration,
        num_turns,
        &crate::agent_builder::external_server_report(),
        sub_agents,
    )
}

/// The whole decision, with the external-server report passed explicitly.
#[allow(clippy::too_many_arguments)]
fn build_json_output_with(
    response: &PromptOutcome,
    model: &str,
    usage: &Usage,
    is_error: bool,
    session_changes: &SessionChanges,
    duration: std::time::Duration,
    num_turns: usize,
    external: &crate::agent_builder::ExternalServerReport,
    sub_agents: &yoagent::SubAgentSpend,
) -> String {
    let cost_usd = estimate_cost(usage, model);
    let (final_answer, earlier) = json_answers(response);
    let mut json_obj = serde_json::json!({
        "response": final_answer,
        "model": model,
        "usage": {
            "input_tokens": usage.input,
            "output_tokens": usage.output,
            "cache_read_input_tokens": usage.cache_read,
            "cache_creation_input_tokens": usage.cache_write,
        },
        "cost_usd": cost_usd,
        "duration_ms": duration.as_millis() as u64,
        "num_turns": num_turns,
        // #1026 item 1: a cut or refused final reply is visible in the object,
        // and `is_error` agrees with the exit code `exit_code_for_outcome`
        // gives the same outcome (before, it read only `run_failed`, so a
        // default-limit cut or a refusal exited 1 with `is_error: false`).
        "is_error": run_failed_overall(response, is_error),
        "incomplete": prompt::incomplete_json(response.incomplete),
        "session": session_changes.to_json_summary(),
        // #895: a script must be able to tell a DEGRADED run from a healthy one.
        // Emitted always, never only on failure — a key that appears only when
        // something broke forces every consumer to handle two shapes, which is
        // the same defect one layer down. Deliberately NOT folded into
        // `is_error`: a degraded run that produced a correct answer is not an
        // error, and flipping that flag would break every script branching on it.
        "external_servers": crate::agent_builder::external_servers_json(external),
    });
    // Day 300 (#1401 residue): earlier answers, oldest first, only when there
    // were any, so a one-answer run keeps exactly the keys it had before.
    if !earlier.is_empty() {
        json_obj["earlier_responses"] = serde_json::json!(earlier);
    }
    // #1073: `usage` / `cost_usd` stay OWN spend; delegated spend rides in a
    // separate `sub_agents` object (absent with no delegation, so that output
    // is byte-identical), the same shape the audit usage record carries.
    let json_obj = prompt::attach_sub_agent_spend(json_obj, sub_agents);
    // #1092: bidi overrides, zero-width, C1 and DEL leave as \uXXXX, so a
    // human who cats the log sees escapes, not reordered text.
    serde_json::to_string(&json_obj)
        .map(|j| prompt::escape_unsafe_json_chars(&j))
        .unwrap_or_else(|_| "{}".to_string())
}

/// Day 300 (#1401 residue): the json envelope's `response` and
/// `earlier_responses`. A run that got a second answer (the final-check pass,
/// an auto-continue) used to put both in `response` glued with no separator;
/// now `response` is the LAST answer and the earlier ones are listed oldest
/// first, the shape of Claude Code's `result` / `earlier_results`. With one
/// answer `response` is exactly what it was (`answer_payload` of the whole text).
fn json_answers(response: &PromptOutcome) -> (&str, Vec<&str>) {
    let answers = response.answers();
    match answers.split_last() {
        Some((last, earlier)) if !earlier.is_empty() => (
            answer_payload(last),
            earlier
                .iter()
                .map(|a| answer_payload(a).trim_end())
                .collect(),
        ),
        _ => (answer_payload(&response.text), Vec::new()),
    }
}

/// Count the number of assistant turns in the agent's message history.
fn count_assistant_turns(agent: &Agent) -> usize {
    agent
        .messages()
        .iter()
        .filter(|m| matches!(m.as_llm(), Some(yoagent::Message::Assistant { .. })))
        .count()
}

/// The process exit code for a finished non-interactive run.
///
/// One statement of the exit ladder, read by both `run_single_prompt` and
/// `run_piped_mode`, so the two cannot answer "how did this run end" with two
/// different ladders that agree the day they are written and diverge forever
/// after.
///
/// `run_failed` is the *already-computed* `is_error` value — the same bool
/// `emit_output` and `build_json_output` are handed — never a second derivation
/// from the outcome. That is the whole point: before Day 197 the piped path
/// derived it once from the **initial** turn and never revisited it, so a
/// continuation turn that died on a terminal API error set
/// `response.last_api_error` while the exit code still said 0.
///
/// **1, not 2, and the reason is collision rather than taste:** 2 is already
/// taken twice in this binary — the Day-165 bare-word near-miss guard exits 2,
/// and `yoyo gasp` on a default build exits 2 — and `CHECKPOINT_TRIGGERED`
/// claims it here. 1 is the conventional "the thing you asked for failed".
///
/// Precedence is unchanged and is deliberate: a failed run or a failed
/// `--output` write (#766) beats a triggered checkpoint, because a checkpoint
/// is a *request to resume* and a dead turn has nothing to resume from.
///
/// `reply_incomplete` (#1026, @yuanhao's decision): the final reply was cut by
/// an output limit the user never set, or refused — no complete answer, so 1.
/// A cut under a user-set `max_tokens` is not passed as true here (exit 0 with
/// the stderr note); `prompt::incomplete_forces_failure` decides that.
fn exit_code_for_outcome(
    run_failed: bool,
    output_write_failed: bool,
    reply_incomplete: bool,
    checkpoint_triggered: bool,
) -> i32 {
    if run_failed || output_write_failed || reply_incomplete {
        1
    } else if checkpoint_triggered {
        2
    } else {
        0
    }
}

/// Emit the final response in the appropriate output mode.
///
/// Three stdout modes:
/// - `print_mode`: raw text to stdout (for shell scripting)
/// - `json_output`: JSON envelope to stdout (for structured consumers)
/// - otherwise: nothing extra (the response already streamed to the terminal)
///
/// `output_path` (`--output`) is independent of all three and is honored in
/// every one of them.
///
/// Returns `true` when an `--output` write was attempted and **failed**, so the
/// caller can set a non-zero exit code. Scripts are the only audience `-o` has,
/// and exiting 0 after writing no file tells them the opposite of the truth.
#[allow(clippy::too_many_arguments)]
fn emit_output(
    response: &PromptOutcome,
    model: &str,
    usage: &Usage,
    is_error: bool,
    session_changes: &SessionChanges,
    output_path: &Option<String>,
    json_output: bool,
    print_mode: bool,
    duration: std::time::Duration,
    num_turns: usize,
) -> bool {
    // Record usage FIRST, before any mode branch, so all three modes reach it
    // (#848). It used to survive only under `--output-format json`, which is a
    // flag this repo's own harness does not pass — and the human-facing route,
    // `print_usage`, is suppressed by quiet mode, which `cli.rs` auto-enables
    // for every piped run. A file write is the one channel neither can close.
    // #1073: the one per-run drain of delegated spend happens in there; the
    // json envelope reads the value it hands back, never a second drain.
    let sub_agents = prompt_budget::audit_log_usage(usage, model, duration, num_turns, is_error);
    // #1234: written through `stdout_write`, which records a failed write
    // (full disk) for the exit path instead of panicking like `println!`.
    if print_mode {
        // Day 300: a blank line between answers (final check), never glued.
        stdout_write::write_str(answer_payload(&response.separated_text()));
    } else if json_output {
        let envelope = build_json_output(
            response,
            model,
            usage,
            is_error,
            session_changes,
            duration,
            num_turns,
            &sub_agents,
        );
        // #1448: a final check that changed nothing rides in its own key.
        let envelope = prompt::attach_final_check_note(envelope, prompt::take_final_check_note());
        stdout_write::write_str(&format!("{envelope}\n"));
    }
    // `--output` is honored in *every* mode, not just the default one. It and
    // `--print` / `--output-format json` are all scripting flags, so reaching
    // for them together is the natural thing to do — and until #766 the file
    // write was simply skipped under the other two branches, with no file, no
    // error, and nothing on stderr to notice.
    //
    // #1218: but only a run that HAS a product writes it. #1214's reason for
    // replacing ("the file is the run's own output") does not cover a failed
    // run, which used to wipe the last good answer with its empty text. Like
    // `curl -o`, a failed run neither replaces nor creates the file, and says
    // so; the exit code stays what the failure already made it.
    write_output_for_outcome(response, is_error, output_path)
}

/// The `--output` gate every mode goes through (#1219: stream-json too, which
/// returns before `emit_output`): a failed or interrupted run keeps the file
/// as it was and says so; otherwise the answer replaces it. Returns true only
/// when a write was attempted and failed (#766: that alone fails the run).
fn write_output_for_outcome(
    response: &PromptOutcome,
    is_error: bool,
    output_path: &Option<String>,
) -> bool {
    if run_failed_overall(response, is_error) {
        skip_output_file_for_failed_run(output_path, prompt::interrupted_exit_code().is_some());
        return false;
    }
    write_output_file(output_path, &response.separated_text()).is_err()
}

/// #1219: the exit code of a finished stream-json run. stdout carried the
/// NDJSON stream; `-o` gets the final answer under the same rules as every
/// other mode, and a Ctrl+C mid-turn exits 130 like `-p` (#993).
fn stream_json_exit_code(response: &PromptOutcome, output_path: &Option<String>) -> i32 {
    let is_error = response.last_api_error.is_some();
    let output_write_failed = write_output_for_outcome(response, is_error, output_path);
    let code = i32::from(
        is_error || prompt::incomplete_forces_failure(response.incomplete) || output_write_failed,
    );
    prompt::interrupted_exit_code().unwrap_or(code)
}

/// #1218: the "no complete answer" half of the exit-1 rule, the same value
/// the json envelope reports as `is_error`: the caller's failure (API error,
/// dead turn) or a final reply that `incomplete_forces_failure` (a refusal,
/// a cut at a limit nobody set). One function so `-o` and `is_error` agree.
///
/// #1220: a run a signal cut short (exit 130/143/129/131, the same
/// `interrupted_exit_code` the exit ladder reads) is not a complete answer
/// either, so it is in this predicate and `-o` keeps the old file.
fn run_failed_overall(response: &PromptOutcome, is_error: bool) -> bool {
    is_error
        || prompt::incomplete_forces_failure(response.incomplete)
        || prompt::interrupted_exit_code().is_some()
}

/// #966: `--print` and the JSON envelope both make `emit_output` the single
/// writer of stdout, so the streaming renderer must stay off it in EITHER
/// mode — fixing only `--print` left `| jq` failing with "Extra data".
fn reserves_stdout(print_mode: bool, json_output: bool) -> bool {
    print_mode || json_output
}

/// Day 212: the answer as the reserved stdout payload (`--print` text and the
/// JSON envelope's `response`), minus any leading whitespace-only LINES.
/// Measured: `claude-opus-4-6` opens its first text delta with `"\n\nPONG"`
/// (stream-json shows it in the provider delta itself), so `--print` stdout
/// began `\n\n`. Only whole blank lines are cut: the first real line keeps
/// its indentation, and everything after it — including trailing newlines —
/// is byte-identical. The streamed (unreserved) surface and `--output` files
/// are deliberately untouched.
fn answer_payload(text: &str) -> &str {
    // Day 215: one statement of the rule, shared with the streamed `-p` door.
    stream_leading_blank::strip_leading_blank_lines(text)
}

/// #965: `--output-format json` set only `output_format`, while `emit_output`
/// reads the legacy `--json` bool alone, so it wrote no JSON at all. Both
/// spellings now reach the envelope; `stream-json` keeps its own NDJSON path.
fn wants_json_envelope(legacy_json_flag: bool, output_format: cli::OutputFormat) -> bool {
    legacy_json_flag || output_format == cli::OutputFormat::Json
}

/// Every exit door reachable after `connect_external_servers` leaves through
/// here (#1099): stdio MCP servers run in their own process group (#1098),
/// so nothing else stops one that ignores stdin EOF. Bounded by
/// [`mcp_prefix::MCP_CLOSE_BOUND`]. Exits before the connect keep their
/// plain `std::process::exit`: no server can be live there.
async fn exit_after_shutdown(code: i32) -> ! {
    commands_bg::stop_session_jobs().await; // #1428: the model's background jobs
    mcp_prefix::close_live_mcp_servers(mcp_prefix::MCP_CLOSE_BOUND).await;
    std::process::exit(code)
}

/// Handle `--prompt / -p` single-shot mode: run one prompt (optionally with an
/// image), print the result (or write to `--output`), and return. Calls
/// `exit_after_shutdown` on fatal errors (bad image, API failure with no
/// fallback).
#[allow(clippy::too_many_arguments)]
async fn run_single_prompt(
    agent_config: &mut AgentConfig,
    agent: &mut Agent,
    prompt_text: &str,
    image_path: &Option<String>,
    output_path: &Option<String>,
    json_output: bool,
    output_format: cli::OutputFormat,
    print_mode: bool,
    save_session: &Option<std::path::PathBuf>,
) {
    // #786: the one tracker for this whole function. Constructed above the
    // stream-json early return so that branch records into the *same* tracker
    // the later `build_json_output` / `emit_output` read — a second throwaway
    // one here is the exact defect of #678.
    let session_changes = SessionChanges::new();

    // Stream-JSON mode: emit NDJSON events and return early
    if output_format == cli::OutputFormat::StreamJson {
        let mut session_total = Usage::default();
        let response = if let Some(ref img_path) = image_path {
            match commands_file::read_image_for_add(img_path, &agent_config.dir_restrictions) {
                Ok((data, mime_type)) => {
                    let content_blocks = vec![
                        Content::Text {
                            text: prompt_text.trim().to_string(),
                        },
                        Content::Image { data, mime_type },
                    ];
                    run_prompt_stream_json_with_content(
                        agent,
                        content_blocks,
                        &mut session_total,
                        &agent_config.model,
                        &session_changes,
                    )
                    .await
                }
                Err(e) => {
                    eprintln!("{RED}  error: {e}{RESET}");
                    exit_after_shutdown(1).await;
                }
            }
        } else {
            run_prompt_stream_json(
                agent,
                prompt_text.trim(),
                &mut session_total,
                &agent_config.model,
                &session_changes,
            )
            .await
        };
        let code = stream_json_exit_code(&response, output_path);
        let code = save_session_after_turn(agent, save_session, code).await;
        let code = stdout_write::exit_code_after_stdout(code); // #1234
        if code != 0 {
            exit_after_shutdown(code).await;
        }
        return;
    }

    if !print_mode {
        // #1281: fit a narrow terminal. Only a stderr tty is laid out; piped
        // stderr keeps the old single line whatever $COLUMNS says.
        let provider =
            (agent_config.provider != "anthropic").then_some(agent_config.provider.as_str());
        let width = io::stderr().is_terminal().then(format::terminal_width);
        for line in prompt_banner::prompt_mode_banner_lines(provider, &agent_config.model, width) {
            eprintln!("{DIM}{line}{RESET}");
        }
    }

    // Auto-enable watch mode if a project type is detected and config allows it
    if get_watch_command().is_none() && agent_config.auto_watch {
        watch::arm_auto_watch("auto_watch = false", print_mode);
    } else if get_watch_command().is_none() && !agent_config.auto_watch && !print_mode {
        watch::hint_auto_watch_available();
    }

    let mut session_total = Usage::default();
    let prompt_start = Instant::now();
    format::notify_wait::mark_turn_started();
    let response = if let Some(ref img_path) = image_path {
        // Multi-modal prompt: text + image
        match commands_file::read_image_for_add(img_path, &agent_config.dir_restrictions) {
            Ok((data, mime_type)) => {
                let content_blocks = vec![
                    Content::Text {
                        text: prompt_text.trim().to_string(),
                    },
                    Content::Image {
                        data: data.clone(),
                        mime_type: mime_type.clone(),
                    },
                ];
                let initial = run_prompt_with_content_and_changes(
                    agent,
                    content_blocks,
                    &mut session_total,
                    &agent_config.model,
                    &session_changes,
                )
                .await;
                // Fallback retry for multi-modal prompts
                let retry_blocks = vec![
                    Content::Text {
                        text: prompt_text.trim().to_string(),
                    },
                    Content::Image { data, mime_type },
                ];
                let (final_response, should_exit_error) = try_fallback_prompt(
                    agent_config,
                    agent,
                    FallbackRetry::Content(retry_blocks),
                    &mut session_total,
                    initial,
                )
                .await;
                if should_exit_error {
                    format::notify_turn_finished(prompt_start.elapsed());
                    // Return ignored on purpose: this branch already exits 1.
                    let _ = emit_output(
                        &final_response,
                        &agent_config.model,
                        &session_total,
                        true,
                        &session_changes,
                        output_path,
                        json_output,
                        print_mode,
                        prompt_start.elapsed(),
                        count_assistant_turns(agent),
                    );
                    exit_after_shutdown(save_session_after_turn(agent, save_session, 1).await)
                        .await;
                }
                final_response
            }
            Err(e) => {
                eprintln!("{RED}  error: {e}{RESET}");
                exit_after_shutdown(1).await;
            }
        }
    } else {
        // Text-only prompt
        let initial = run_prompt_with_changes(
            agent,
            prompt_text.trim(),
            &mut session_total,
            &agent_config.model,
            &session_changes,
        )
        .await;
        // Fallback retry for text-only prompts
        let (final_response, should_exit_error) = try_fallback_prompt(
            agent_config,
            agent,
            FallbackRetry::Text(prompt_text.trim()),
            &mut session_total,
            initial,
        )
        .await;
        if should_exit_error {
            format::notify_turn_finished(prompt_start.elapsed());
            // Return ignored on purpose: this branch already exits 1.
            let _ = emit_output(
                &final_response,
                &agent_config.model,
                &session_total,
                true,
                &session_changes,
                output_path,
                json_output,
                print_mode,
                prompt_start.elapsed(),
                count_assistant_turns(agent),
            );
            exit_after_shutdown(save_session_after_turn(agent, save_session, 1).await).await;
        }
        final_response
    };

    // #1016: a turn whose event stream closed before `AgentEnd` (the agent
    // task died mid-run) is a failed run: exit 1, json `is_error: true`, and
    // no watch pass on an agent that lost its tools with the task.
    let run_failed = prompt::stream_cut_short();

    // Run watch command after prompt if active (auto lint/test loop)
    if !run_failed {
        run_watch_after_prompt(
            agent,
            &mut session_total,
            &agent_config.model,
            &session_changes,
            // Per-process entry point: this tracker was created for this run, so
            // its session-wide state IS the turn's state and the baseline is 0.
            0,
        )
        .await;
    }

    format::notify_turn_finished(prompt_start.elapsed());
    let output_write_failed = emit_output(
        &response,
        &agent_config.model,
        &session_total,
        run_failed,
        &session_changes,
        output_path,
        json_output,
        print_mode,
        prompt_start.elapsed(),
        count_assistant_turns(agent),
    );
    // A failed `--output` write is a failed run, whatever the model said (#766).
    // Every API-error path in this function has already exited 1 above, so
    // `run_failed` is only the #1016 dead-agent ending. Sharing the ladder is
    // what keeps the two modes from drifting.
    let code = exit_code_for_outcome(
        run_failed,
        output_write_failed,
        prompt::incomplete_forces_failure(response.incomplete),
        CHECKPOINT_TRIGGERED.load(Ordering::SeqCst),
    );
    // #993/#1015: SIGINT mid-turn exits 130 (SIGTERM on a pipe: 143),
    // partial answer kept on stdout.
    let code = prompt::interrupted_exit_code().unwrap_or(code);
    let code = save_session_after_turn(agent, save_session, code).await;
    let code = stdout_write::exit_code_after_stdout(code); // #1234
    if code != 0 {
        exit_after_shutdown(code).await;
    }
}

/// Handle piped mode: read all of stdin, run a single prompt, print/write the
/// result, and return. Calls `exit_after_shutdown` on empty input or fatal API
/// errors.
/// Returns true if `input` looks like a slash command (its first non-whitespace
/// character is `/`). Slash commands belong to the REPL; piped mode can't
/// dispatch them, so we use this to warn the user instead of wasting a turn.
fn looks_like_slash_command(input: &str) -> bool {
    matches!(input.trim_start().chars().next(), Some('/'))
}

/// Which non-interactive door a prompt arrived through.
///
/// There are two: the piped/stdin door (`echo "/risk" | yoyo`) and the
/// single-prompt door (`yoyo -p "/risk"`). Slash commands need REPL state, so
/// neither can dispatch them — but only the piped door used to say so, and the
/// `-p` door shipped the literal string to the model, which spent a whole paid
/// turn reasoning about the text `"/risk"` instead of answering.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PromptDoor {
    /// `echo "/risk" | yoyo` — input read from stdin.
    Piped,
    /// `yoyo -p "/risk"` — input taken from `--prompt`.
    SinglePrompt,
}

/// Build the refusal printed when a non-interactive prompt looks like a slash
/// command. `None` when it does not, so the predicate itself stays the single
/// authority for *which* inputs are refused (see the residue on the detector's
/// breadth in ARCHITECTURE.md).
///
/// Pure and door-aware: both doors call this one builder, so they cannot drift
/// into two copies that agree today. The [`PromptDoor::Piped`] arm is
/// byte-identical to the five inline `eprintln!` lines it replaced — a
/// pre-existing test pins it — including the `{YELLOW}`/`{RESET}` wrapping,
/// which renders as the empty string when colour is off.
///
/// The [`PromptDoor::SinglePrompt`] arm names the door by its short `-p`
/// spelling and offers only doors that work (`yoyo`, `yoyo <subcommand>`) plus
/// the escape hatch, because a reader already standing in the `-p` door gains
/// nothing from being sent back to it.
fn slash_command_refusal(input: &str, door: PromptDoor) -> Option<String> {
    if !looks_like_slash_command(input) {
        return None;
    }
    Some(match door {
        PromptDoor::Piped => format!(
            "{YELLOW}yoyo: slash commands aren't available in piped mode.{RESET}\n\
             \x20 Try one of:\n\
             \x20   yoyo doctor                    # run a subcommand directly\n\
             \x20   yoyo --prompt \"{input}\"        # send the literal text to the agent\n\
             \x20   yoyo                           # interactive REPL\n"
        ),
        PromptDoor::SinglePrompt => format!(
            "{YELLOW}yoyo: slash commands aren't available in -p (single-prompt) mode.{RESET}\n\
             \x20 Try one of:\n\
             \x20   yoyo                           # interactive REPL (slash commands work here)\n\
             \x20   yoyo doctor                    # run a subcommand directly\n\
             \x20 Refused on stderr with exit code 2; no API call is made.\n\
             \x20 A prompt that merely *begins* with \"/\" counts as a command; rephrase it\n\
             \x20 (for example, drop the leading slash) if you meant the text literally.\n"
        ),
    })
}

/// Per-iteration stop/continue decision for piped mode's auto-continue loop
/// (#794 half (b)).
///
/// Pure on purpose: the loop body it guards is async and does network I/O, so
/// this is the only part of the loop that can be driven by a test. Every input
/// is a stop condition copied from the REPL's `while` guard
/// (`src/repl.rs`, the auto-continue block) — none of them are dropped:
///
/// * `opted_in`   — `cli::is_continue_on_silence()`. Piped mode's loop is
///   gated on the existing opt-in flag rather than on REPL parity; see the
///   comment at the call site for why.
/// * `count`/`max` — the bounded budget from `repl::get_max_auto_continues`.
/// * `had_error`  — `last_tool_error` or `last_api_error` from the last turn.
/// * `budget_exhausted` — `prompt_budget::session_budget_exhausted(30)`.
/// * `predicate`  — `repl::should_auto_continue(..)`, the shared decision.
/// * `checkpoint_stopped` — `CHECKPOINT_TRIGGERED` (sticky: one run). #1161.
fn piped_should_continue(
    opted_in: bool,
    count: u32,
    max: u32,
    had_error: bool,
    budget_exhausted: bool,
    predicate: bool,
    checkpoint_stopped: bool,
) -> bool {
    opted_in
        && count < max
        && !had_error
        && !budget_exhausted
        && repl::auto_continue_allowed(checkpoint_stopped, predicate)
}

async fn run_piped_mode(
    agent_config: &mut AgentConfig,
    agent: &mut Agent,
    output_path: &Option<String>,
    json_output: bool,
    output_format: cli::OutputFormat,
    print_mode: bool,
    save_session: &Option<std::path::PathBuf>,
) {
    let mut input = String::new();
    if let Err(e) = io::stdin().read_to_string(&mut input) {
        eprintln!("Error reading stdin: {e}");
        exit_after_shutdown(1).await;
    }
    let input = input.trim();
    if input.is_empty() {
        eprintln!("No input on stdin.");
        exit_after_shutdown(1).await;
    }

    // Piped mode can't dispatch slash commands (they need REPL state). If the
    // user piped one in, warn them and exit instead of burning tokens letting
    // the model puzzle over the literal string. The message comes from the
    // shared door-aware builder (`slash_command_refusal`) so this door and the
    // `-p` door cannot drift apart.
    if let Some(msg) = slash_command_refusal(input, PromptDoor::Piped) {
        eprint!("{msg}");
        exit_after_shutdown(2).await;
    }

    // #786: the one tracker for this whole function. Constructed above the
    // stream-json early return so that branch records into the *same* tracker
    // the later `build_json_output` / `emit_output` read — a second throwaway
    // one here is the exact defect of #678.
    let session_changes = SessionChanges::new();

    // Stream-JSON mode: emit NDJSON events and return early
    if output_format == cli::OutputFormat::StreamJson {
        let mut session_total = Usage::default();
        let response = run_prompt_stream_json(
            agent,
            input,
            &mut session_total,
            &agent_config.model,
            &session_changes,
        )
        .await;
        let code = stream_json_exit_code(&response, output_path);
        let code = save_session_after_turn(agent, save_session, code).await;
        let code = stdout_write::exit_code_after_stdout(code); // #1234
        if code != 0 {
            exit_after_shutdown(code).await;
        }
        return;
    }

    if !print_mode {
        eprintln!(
            "{DIM}  yoyo (piped mode) — model: {}{RESET}",
            agent_config.model
        );
    }

    // Auto-enable watch mode if a project type is detected and config allows it
    if get_watch_command().is_none() && agent_config.auto_watch {
        watch::arm_auto_watch("auto_watch = false", print_mode);
    } else if get_watch_command().is_none() && !agent_config.auto_watch && !print_mode {
        watch::hint_auto_watch_available();
    }

    let mut session_total = Usage::default();
    let prompt_start = Instant::now();
    format::notify_wait::mark_turn_started();
    // #794 half (a): the auto-continue gate needs "did this turn run any
    // tool", which the edit counter cannot answer (it sees write-class only).
    let tools_before = session_changes.tool_call_count();
    let initial = run_prompt_with_changes(
        agent,
        input,
        &mut session_total,
        &agent_config.model,
        &session_changes,
    )
    .await;
    // Fallback retry for piped mode
    let (mut response, should_exit_error) = try_fallback_prompt(
        agent_config,
        agent,
        FallbackRetry::Text(input),
        &mut session_total,
        initial,
    )
    .await;

    // ── Auto-continue (#794 half (b)) ────────────────────────────────────
    //
    // Every agent in `scripts/evolve.sh` runs THIS path, not the REPL: the
    // prompt arrives on stdin, so `run_repl` is never reached and the only
    // reader of `cli::is_continue_on_silence()` used to live inside the REPL
    // loop. The flag was set and never read.
    //
    // This is a deliberate duplicate of the REPL's *sequencing*, not a hoist
    // of its loop: that loop is entangled with REPL-only state (turn_count,
    // TurnSnapshot, handle_post_prompt, spawn_tracker) which piped mode does
    // not have. What is SHARED is the decision — `should_auto_continue` and
    // `get_max_auto_continues` are called here, so the two paths cannot
    // disagree about *whether* to continue. Please don't "fix" the ~20 lines
    // of duplicated sequencing by dragging the REPL loop out; the bodies
    // genuinely differ.
    //
    // Why the gate is narrower than REPL parity: full parity would let the
    // `looks_incomplete` / follow-up-queue branches fire for every existing
    // `yoyo -p` user, turning one-turn scripts into multi-turn ones with no
    // opt-in — an evolve-loop convenience shipped as a product default, which
    // is #448 verbatim. So the LOOP is gated on `--continue-on-silence`
    // (default OFF, unchanged); once opted in, the full predicate runs, so
    // queue-pending and `looks_incomplete` do drive continuation. Widening
    // the gate to unconditional parity is a separate, arguable task.
    // #1016: nor after a dead agent task (stream closed before `AgentEnd`).
    if !should_exit_error && !prompt::was_interrupted() && !prompt::stream_cut_short() {
        let opted_in = cli::is_continue_on_silence();
        let piped_file_config = crate::repl::effective_file_config(); // #1318: no reload
        let max_continues = crate::repl::get_max_auto_continues(
            &piped_file_config,
            crate::commands::is_plan_apply_active(),
        );
        let mut auto_continue_count: u32 = 0;
        let mut last_text = response.text.clone();
        let mut last_closing = response.text_since_last_tool.clone();
        let mut had_error = response.last_tool_error.is_some() || response.last_api_error.is_some();
        // #794 half (a): a real tool-call count. The edit tracker only sees
        // write-class tools, so a turn that only READ files used to read as
        // "no tools ran" here — the abstention shape this gate exists for.
        let mut ran_tools = session_changes.tool_call_count() > tools_before;

        while piped_should_continue(
            opted_in,
            auto_continue_count,
            max_continues,
            had_error,
            crate::prompt_budget::session_budget_exhausted(30),
            crate::repl::should_auto_continue(
                &last_text,
                // #808: closing text for the silence branch — see repl.rs.
                &last_closing,
                agent.follow_up_queue_len(),
                ran_tools,
                opted_in,
            ),
            CHECKPOINT_TRIGGERED.load(Ordering::SeqCst),
        ) {
            auto_continue_count += 1;
            if !print_mode && !format::is_quiet() {
                eprintln!(
                    "\n{DIM}  ⚡ auto-continuing ({auto_continue_count}/{max_continues} \
                     — more work pending)...{RESET}"
                );
            }

            let cont_tools_before = session_changes.tool_call_count();
            let cont_outcome = prompt::run_prompt_auto_retry(
                agent,
                "Continue with the remaining work. Pick up where you left off.",
                &mut session_total,
                &agent_config.model,
                // The caller's own tracker — a fresh SessionChanges here is
                // #678's defect verbatim.
                &session_changes,
            )
            .await;

            last_text = cont_outcome.text.clone();
            last_closing = cont_outcome.text_since_last_tool.clone();
            had_error =
                cont_outcome.last_tool_error.is_some() || cont_outcome.last_api_error.is_some();
            ran_tools = session_changes.tool_call_count() > cont_tools_before;

            // Accumulate so `emit_output` (and `--output` / `--output-format
            // json`) report the whole turn, not just its first slice.
            // Day 300: each continuation's answer is a later answer, so the
            // json `response` is the last one (`earlier_responses` the rest).
            if !cont_outcome.text.trim().is_empty() {
                response.append_turn(&cont_outcome);
            }
            response.last_tool_error = cont_outcome.last_tool_error;
            response.last_tool_name = cont_outcome.last_tool_name;
            response.last_api_error = cont_outcome.last_api_error;
            // #1026: the last turn decides how the reply ended.
            response.incomplete = cont_outcome.incomplete;
        }
    }

    // ONE statement of "did this run fail", computed after the auto-continue
    // loop rather than before it. `should_exit_error` answers only "did the
    // INITIAL turn fail" — the loop below it overwrites
    // `response.last_api_error` and never revisited that flag, so a
    // continuation turn killed by a terminal API error exited 0 while
    // `--output-format json` reported `is_error: false`. Both read this now.
    // #1016: or the turn's event stream closed before `AgentEnd`.
    let run_failed =
        should_exit_error || response.last_api_error.is_some() || prompt::stream_cut_short();

    // Run watch command after prompt if active (auto lint/test loop)
    if !run_failed {
        run_watch_after_prompt(
            agent,
            &mut session_total,
            &agent_config.model,
            &session_changes,
            // Per-process entry point: baseline 0 (see run_single_prompt).
            0,
        )
        .await;
    }

    format::notify_turn_finished(prompt_start.elapsed());
    let output_write_failed = emit_output(
        &response,
        &agent_config.model,
        &session_total,
        run_failed,
        &session_changes,
        output_path,
        json_output,
        print_mode,
        prompt_start.elapsed(),
        count_assistant_turns(agent),
    );
    // A failed `--output` write is a failed run, whatever the model said (#766).
    let code = exit_code_for_outcome(
        run_failed,
        output_write_failed,
        prompt::incomplete_forces_failure(response.incomplete),
        CHECKPOINT_TRIGGERED.load(Ordering::SeqCst),
    );
    // #993/#1015: a turn cut short by SIGINT exits 130 (SIGTERM on a pipe:
    // 143; the shell convention), so a script can tell a partial answer
    // from a complete one.
    let code = prompt::interrupted_exit_code().unwrap_or(code);
    let code = save_session_after_turn(agent, save_session, code).await;
    let code = stdout_write::exit_code_after_stdout(code); // #1234
    if code != 0 {
        exit_after_shutdown(code).await;
    }
}

/// Apply early CLI flags that must take effect before `parse_args()` produces
/// any output.  Handles `--no-color`, `--no-bell`, `--no-notify`, and `--no-rtk`,
/// read from the options half only: after `--` they are prompt text (#1112).
fn apply_cli_flags(args: &[String]) {
    // Auto-disable color when stdout is not a terminal (piped output)
    if cli_config::has_option(args, &["--no-color"]) || !io::stdout().is_terminal() {
        disable_color();
    }

    if cli_config::has_option(args, &["--no-bell"]) {
        disable_bell();
    }

    if cli_config::has_option(args, &["--no-notify"]) {
        disable_notify();
    }

    // Also respects YOYO_NO_RTK env var
    if cli_config::has_option(args, &["--no-rtk"])
        || std::env::var("YOYO_NO_RTK")
            .map(|v| v == "1")
            .unwrap_or(false)
    {
        rtk::disable_rtk();
    }
}

/// Apply config-level flags that don't need the agent.  Handles
/// `--print-system-prompt` (early exit), `--verbose`, and `--audit`.
/// Returns `false` if main should exit immediately (early-exit path handled).
fn apply_config_flags(config: &Config) -> bool {
    if config.print_system_prompt {
        println!("{}", config.system_prompt);
        return false;
    }

    if config.verbose {
        enable_verbose();
    }

    if config.auto_edit {
        crate::cli_config::enable_auto_edit();
    }

    if config.safe_mode {
        crate::cli_config::set_safe_mode(true);
    }

    if config.audit {
        enable_audit_log();
    }

    true
}

/// Run the interactive setup wizard if needed and apply its results to `agent_config`.
/// Returns `false` if the user cancelled and main should exit.
/// `key_from_cli`: `Config::api_key_from_cli`, so `--api-key` skips it (#1062).
fn run_setup_wizard_if_needed(
    is_interactive: bool,
    key_from_cli: bool,
    agent_config: &mut AgentConfig,
) -> bool {
    if !is_interactive || !setup::needs_setup(&agent_config.provider, key_from_cli) {
        return true;
    }

    if let Some(result) = setup::run_setup_wizard() {
        agent_config.provider = result.provider.clone();
        agent_config.api_key = result.api_key.clone();
        agent_config.model = result.model;
        if result.base_url.is_some() {
            agent_config.base_url = result.base_url;
        }
        // Set the env var so the provider builder picks it up
        if let Some(env_var) = cli::provider_api_key_env(&result.provider) {
            // SAFETY: This runs during setup, before any concurrent agent work.
            // The env var is read later by the provider builder on the same thread.
            unsafe {
                std::env::set_var(env_var, &result.api_key);
            }
        }
        true
    } else {
        // User cancelled — show the static welcome screen
        cli::print_welcome();
        false
    }
}

/// Assemble combined AWS credentials for Bedrock if the api_key is a bare
/// access key (no `:` separator).
fn apply_bedrock_credentials(agent_config: &mut AgentConfig) {
    if agent_config.provider != "bedrock" || agent_config.api_key.contains(':') {
        return;
    }
    let access_key = agent_config.api_key.clone();
    if let Ok(secret) = std::env::var("AWS_SECRET_ACCESS_KEY") {
        agent_config.api_key = match std::env::var("AWS_SESSION_TOKEN") {
            Ok(token) if !token.is_empty() => format!("{access_key}:{secret}:{token}"),
            _ => format!("{access_key}:{secret}"),
        };
    }
}

/// #978: write exactly what `/save <path>` writes (`agent.save_messages()`).
/// Never creates a missing parent directory: a bad path must fail loudly.
fn save_session_to(agent: &Agent, path: &std::path::Path) -> Result<(), String> {
    // #1214: re-checked at write time, since the file may have appeared mid-run.
    if let Some(why) = save_session_target_problem(path) {
        return Err(why);
    }
    let json = agent.save_messages().map_err(|e| e.to_string())?;
    std::fs::write(path, json).map_err(|e| e.to_string())
}

/// #1214: why `--save-session` must not replace `path`, or None. A missing
/// path is written; an existing one is replaced only if it parses the way
/// `restore_messages` (/load, --continue) parses a session, so re-runs and
/// resumes still work while a user's other file is never clobbered.
fn save_session_target_problem(path: &std::path::Path) -> Option<String> {
    if !path.exists() {
        return None;
    }
    let detail = match non_regular_read::read_regular_to_string(path) {
        Ok(text) => match serde_json::from_str::<Vec<yoagent::AgentMessage>>(&text) {
            Ok(_) => return None,
            Err(e) => e.to_string(),
        },
        Err(e) => format!("could not read it: {e}"),
    };
    Some(format!(
        "it exists and is not a yoyo session file ({detail}), so it was not replaced"
    ))
}

/// #1214: the startup refusal, checked before any request is sent.
fn save_session_target_refusal(path: &std::path::Path) -> Option<String> {
    let why = save_session_target_problem(path)?;
    Some(format!(
        "error: --save-session: {}: {}. Choose another path, or move that file away first.",
        cli::sanitize_for_display(&path.display().to_string()),
        cli::sanitize_for_display(&why)
    ))
}

/// The `--save-session` failure line; both strings are sanitized.
fn save_session_error(path: &std::path::Path, reason: &str) -> String {
    format!(
        "error: --save-session: could not write {}: {}",
        cli::sanitize_for_display(&path.display().to_string()),
        cli::sanitize_for_display(reason)
    )
}

/// #978: run after every non-interactive turn, success OR failure. Calls
/// `finish()` first (yoagent #258: `messages()` is stale until then) and
/// returns the exit code to use: a failed save turns 0 into 1 but never
/// replaces a turn's own non-zero code.
async fn save_session_after_turn(
    agent: &mut Agent,
    save_session: &Option<std::path::PathBuf>,
    code: i32,
) -> i32 {
    let Some(path) = save_session else {
        return code;
    };
    agent.finish().await;
    match save_session_to(agent, path) {
        Ok(()) => {
            // #1005: the /todo list rides beside the session file.
            if let Some(w) = commands_todo::save_session_todos(path) {
                eprintln!("{w}");
            }
            code
        }
        Err(e) => {
            eprintln!("{}", save_session_error(path, &e));
            if code != 0 {
                code
            } else {
                1
            }
        }
    }
}

/// Why a `--continue` restore did not happen (#979).
#[derive(Debug)]
enum RestoreError {
    /// The session file could not be read (usually: it does not exist).
    Unreadable(String),
    /// The file was read but is not a session the agent accepts.
    Unparsable(String),
    /// The path is a FIFO, device or socket: refused unopened, since reading
    /// it could block startup forever (#1052). Not "no session".
    NotRegular(String),
}

/// Pure-ish seam: load `path` into `agent`, returning the restored message count.
fn restore_session_result(
    agent: &mut Agent,
    path: &std::path::Path,
) -> Result<usize, RestoreError> {
    let json = non_regular_read::read_regular_to_string(path).map_err(|e| {
        if e.kind() == std::io::ErrorKind::InvalidInput {
            RestoreError::NotRegular(e.to_string())
        } else {
            RestoreError::Unreadable(e.to_string())
        }
    })?;
    agent
        .restore_messages(&json)
        .map_err(|e| RestoreError::Unparsable(e.to_string()))?;
    Ok(agent.messages().len())
}

/// The `--continue-strict` refusal (#979). Both strings are sanitized: the
/// path can be repo-influenced and the reason quotes file contents.
fn continue_strict_refusal(path: &str, err: &RestoreError) -> String {
    let reason = match err {
        RestoreError::Unreadable(e) => format!("no session file ({e})"),
        RestoreError::Unparsable(e) => format!("unparsable session ({e})"),
        RestoreError::NotRegular(e) => e.clone(),
    };
    format!(
        "error: --continue-strict: could not restore {}: {}",
        cli::sanitize_for_display(path),
        cli::sanitize_for_display(&reason)
    )
}

/// Restore a previously-saved session into the agent. Lenient: a failure
/// is a stderr note and the run continues (byte-identical to pre-#979).
/// Under `strict`, any failure exits 1 before a model call is made.
async fn restore_session(agent: &mut Agent, strict: bool) {
    let session_path = commands_session::continue_session_path();
    match restore_session_result(agent, std::path::Path::new(session_path)) {
        Ok(n) => {
            // #1211: the restored file is this process's own; /save may replace it.
            commands_session::record_own_session_file(session_path);
            // #1005: restore the /todo list saved with this session.
            if let Some(w) =
                commands_todo::restore_session_todos(std::path::Path::new(session_path))
            {
                eprintln!("{w}");
            }
            // #979: stream-json acknowledges the restore after agentStart.
            prompt::record_session_restored(n);
            let summary = commands_session::session_resume_summary(agent.messages());
            eprint!("{DIM}{summary}{RESET}");
        }
        Err(e) if strict => {
            eprintln!("{}", continue_strict_refusal(session_path, &e));
            exit_after_shutdown(1).await;
        }
        Err(RestoreError::Unparsable(e)) | Err(RestoreError::NotRegular(e)) => {
            let e = cli::sanitize_for_display(&e);
            eprintln!("{YELLOW}warning:{RESET} Failed to restore session: {e}")
        }
        Err(RestoreError::Unreadable(_)) => {
            eprintln!("{DIM}  no previous session found ({session_path}){RESET}")
        }
    }
}

/// A plain `main` so the #1323 CA step runs first, before any HTTP client
/// exists: `yoagent::tls::add_root_certificates` reaches only clients built
/// after it (an OpenAPI client keeps the one it was built with).
/// Until Day 294 the step called `set_var("SSL_CERT_FILE")`, which is why it
/// ran before `#[tokio::main]`'s workers; it no longer touches the
/// environment. Then the same runtime `#[tokio::main]` built.
fn main() {
    match tls_preflight::use_builtin_roots_if_needed() {
        Ok(Some(note)) => eprintln!("{note}"),
        Ok(None) => {}
        Err(msg) => {
            eprintln!("{msg}");
            dispatch_sub::exit_process(1);
        }
    }
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("Failed building the Runtime")
        .block_on(async_main());
}

async fn async_main() {
    // #1142: count panics (the default hook still prints them) so a turn
    // whose agent task panics is reported as a crash, not "reply cut off".
    prompt::install_panic_counter();
    // #1302: SIGPIPE stays as Rust leaves it (ignored). It used to be reset
    // to SIG_DFL here so `yoyo … | head` died quietly, but the disposition is
    // process-wide: yoagent's write to an MCP server that had closed its stdin
    // then killed the whole session (status 141, no message). Ignored, that
    // write is an EPIPE yoagent reports as a failed connect. The quiet death
    // on a closed stdout/stderr is kept by stdout_write: `note` for the
    // answer's writers, and this hook for every `println!`/`eprintln!`
    // (which would otherwise panic with "failed printing to stdout").
    #[cfg(unix)]
    stdout_write::install_closed_pipe_hook();

    let args: Vec<String> = std::env::args().collect();

    // #879: anchor the opt-in outside-read fence on the launch dir, before any
    // tool or `/cd` can run, so `/cd ~` does not make `~/.ssh` "inside".
    outside_read::record_launch_dir();

    apply_cli_flags(&args);

    // Near-miss guard on the bare-word path: `yoyo tokens` / `yoyo statsu` used to
    // fall through to the single-prompt path and be answered by the model — a paid
    // API call with write-capable tools attached, for a typo. This runs before any
    // agent is built and spends zero tokens. It fires only on `yoyo <single-word>`
    // where the word is a near miss; anything else (including a single word that
    // resembles nothing) still becomes a prompt.
    if let Some(word) = dispatch_sub::bare_word_arg(&args) {
        if let Some(msg) = dispatch_sub::bare_word_near_miss(word) {
            eprintln!("{msg}");
            std::process::exit(2);
        }
    }

    // The same refusal for the MULTI-token shape (#886, Day 199): `yoyo tokens today`
    // used to sail past the guard above — which admits only `yoyo <word>` — into the
    // single-prompt path and start a BILLED turn to answer a question with a
    // deterministic answer. Sibling block on purpose: the two-token path above stays
    // byte-identical, and this sits at the same point in the sequence, before
    // `parse_args` and before any agent is built, so a fired guard exits 2 having
    // spent zero tokens.
    if let Some(msg) = dispatch_sub::repl_only_multi_token_refusal(&args) {
        eprintln!("{msg}");
        std::process::exit(2);
    }

    let Some(mut config) = parse_args(&args) else {
        return; // --help or --version was handled
    };
    // #1420: the prompt is in `config` now; hide it from our own command line
    // so a model's `pkill -f <word from the prompt>` cannot match yoyo.
    if let Err(why) = argv_scrub::hide_prompt_args(&args) {
        eprintln!("note: the prompt is still visible in the process list ({why})");
    }
    // #1277: started from a yoyo bash tool that asks a person before commands,
    // --yes must not approve what that session would have asked about.
    let parent_confirms = warned_policy::parent_confirms(
        std::env::var_os(warned_policy::PARENT_CONFIRMS_ENV).as_deref(),
    );
    warned_policy::set_under_confirming_parent(parent_confirms);
    if warned_policy::drop_yes_under_parent(&mut config, parent_confirms) {
        eprintln!("{}", warned_policy::YES_IGNORED_NOTE);
    }

    if !apply_config_flags(&config) {
        return;
    }

    // #1138 (fixed upstream in yoagent 0.27.1, which returns an error where
    // it used to panic): an SSL_CERT_FILE / SSL_CERT_DIR that loads zero CA
    // certificates cannot build the provider's HTTP client. This refuses at
    // startup and names the variable; why it stays: tls_preflight.rs. Shell
    // subcommands were dispatched inside `parse_args`, so only agent paths
    // (REPL, -p, piped) reach here; refuse before the wizard or any agent.
    if let Some(msg) = tls_preflight::preflight_ca_env() {
        eprintln!("{msg}");
        std::process::exit(1);
    }

    if config.no_tools {
        eprintln!(
            "{}note:{} All tools disabled (--no-tools). Running in chat-only mode.",
            crate::format::YELLOW,
            crate::format::RESET,
        );
    }

    if crate::cli_config::is_safe_mode() {
        eprintln!(
            "{}⚠ Safe mode:{} MCP servers, skills, custom commands, and config disabled",
            crate::format::YELLOW,
            crate::format::RESET,
        );
    }

    // #1214: refuse a --save-session target that is someone else's file
    // before any server is spawned or request sent.
    if let Some(msg) = config
        .save_session
        .as_deref()
        .and_then(save_session_target_refusal)
    {
        eprintln!("{msg}");
        dispatch_sub::exit_process(2);
    }
    let continue_session = config.continue_session;
    let output_path = config.output_path;
    // In safe mode, skip MCP servers, skills, custom commands, and config
    let mcp_servers = if crate::cli_config::is_safe_mode() {
        vec![]
    } else {
        config.mcp_servers
    };
    let mcp_server_configs = if crate::cli_config::is_safe_mode() {
        vec![]
    } else {
        config.mcp_server_configs
    };
    let openapi_specs = if crate::cli_config::is_safe_mode() {
        vec![]
    } else {
        config.openapi_specs
    };
    let image_path = config.image_path;
    let no_update_check = config.no_update_check;
    let json_output = wants_json_envelope(config.json_output, config.output_format);
    let output_format = config.output_format;
    let print_mode = config.print_mode;
    let is_interactive = io::stdin().is_terminal() && config.prompt_arg.is_none();
    let auto_approve = config.auto_approve || !is_interactive;
    // #1231: a prompt on the command line without --yes refuses warned commands.
    // #1277: under a confirming parent, no flag or pipe of this run approves.
    warned_policy::set_refuse_warned(
        warned_policy::under_parent(
            warned_policy::warned_command_policy(
                config.auto_approve,
                config.explicit_yes,
                config.prompt_arg.is_some(),
                io::stdin().is_terminal(),
            ),
            parent_confirms,
        ) == warned_policy::WarnedCommandPolicy::Refuse,
    );

    let mut agent_config = AgentConfig {
        model: config.model,
        api_key: config.api_key,
        provider: config.provider,
        base_url: config.base_url,
        skills: if crate::cli_config::is_safe_mode() {
            yoagent::skills::SkillSet::empty()
        } else {
            config.skills
        },
        system_prompt: config.system_prompt,
        thinking: config.thinking,
        max_tokens: config.max_tokens,
        temperature: config.temperature,
        max_turns: config.max_turns,
        auto_approve,
        auto_commit: config.auto_commit,
        permissions: if crate::cli_config::is_safe_mode() {
            cli::PermissionConfig::default()
        } else {
            config.permissions
        },
        // #879: safe mode drops project customizations, but --restricted BUILDS
        // a working-directory fence and also turns safe mode on — so dropping
        // here would silently un-fence the very flag that just fenced, which is
        // the false-confinement failure #879 exists to prevent. Keeping the
        // restrictions can only ever NARROW (an allow-list confines, a deny
        // confines), so this direction is safe. Plain --safe-mode is unchanged.
        dir_restrictions: if crate::cli_config::is_safe_mode() && !cli::is_restricted() {
            cli::DirectoryRestrictions::default()
        } else {
            config.dir_restrictions
        },
        context_strategy: config.context_strategy,
        context_window: config.context_window,
        shell_hooks: if crate::cli_config::is_safe_mode() {
            vec![]
        } else {
            config.shell_hooks
        },
        fallback_provider: config.fallback_provider,
        fallback_model: config.fallback_model,
        auto_watch: if crate::cli_config::is_safe_mode() {
            false
        } else {
            config.auto_watch
        },
        allowed_tools: config.allowed_tools,
        disallowed_tools: config.disallowed_tools,
        no_tools: config.no_tools,
        lite: config.lite,
        bash_cwd: None,
        appended_prompt: config.appended_prompt,
    };

    let key_from_cli = config.api_key_from_cli;
    if !run_setup_wizard_if_needed(is_interactive, key_from_cli, &mut agent_config) {
        return;
    }
    // #1012: xAI bills grok-4.6/4.7 10% more on us.api.x.ai; the endpoint decides.
    // After the wizard, which can set base_url on a first run.
    format::set_xai_us_region(format::is_xai_us_endpoint(agent_config.base_url.as_deref()));

    apply_bedrock_credentials(&mut agent_config);

    // #1287: a self-hosted server is asked for its loaded window when the user
    // gave none (≤1 s, silent on failure, skipped otherwise). A `-p` run on a
    // cold Ollama loads the model first (its first request would anyway).
    server_window_probe::probe_and_record(&agent_config, config.prompt_arg.is_some()).await;

    // Record the resolved provider so error diagnosis names the *configured*
    // provider's env var (not one guessed from the model name) on auth failures (#590).
    cli::set_configured_provider(&agent_config.provider);

    // GASP recording (default-off `gasp` feature, opt-in via env). Installing
    // the recorder here is what makes the four agent-start call sites in
    // `prompt.rs` tee their event streams into the store (#683 step 2); without
    // the install they fall back to the plain `agent.prompt*` path.
    #[cfg(feature = "gasp")]
    {
        let recorder = gasp::open_recorder_from_env().await;
        if cli::is_verbose() {
            match &recorder {
                Some(r) => eprintln!(
                    "gasp: recording into goal {} — all four prompt paths tee'd \
                     (failures are logged by yoagent, not surfaced here)",
                    r.goal()
                ),
                None => eprintln!("gasp: recording disabled"),
            }
        }
        if let Some(r) = recorder {
            gasp::install(r);
        }
    }

    let mut agent = agent_config.build_agent();

    // Connect to external servers (MCP + OpenAPI) — skip when --no-tools is active
    // since external servers only add more tools which won't be used.
    let plugin_cmds = if crate::cli_config::is_safe_mode() {
        vec![]
    } else {
        config.plugins
    };
    let (mcp_count, openapi_count) = if config.no_tools {
        if !plugin_cmds.is_empty() {
            eprintln!(
                "{}",
                agent_builder::plugins::no_tools_skip_note(plugin_cmds.len())
            );
        }
        (0, 0)
    } else {
        let (updated_agent, mc, oa) = connect_external_servers(
            &agent_config,
            agent,
            &mcp_servers,
            &mcp_server_configs,
            &openapi_specs,
            &plugin_cmds,
        )
        .await;
        agent = updated_agent;
        (mc, oa)
    };

    if continue_session {
        restore_session(&mut agent, config.continue_strict).await;
    }

    // --prompt / -p: single-shot mode
    if let Some(prompt_text) = config.prompt_arg {
        // --print: suppress color on terminal stdout and disable color codes
        if print_mode {
            disable_color();
        }
        // #966: stdout carries only the final payload in --print / json.
        // #993: single-shot doors print a plain interrupt note, never the REPL hint.
        prompt::mark_single_shot();
        if reserves_stdout(print_mode, json_output) {
            format::reserve_stdout_for_payload();
        } else {
            // Day 215: the streamed non-interactive stdout drops leading blank lines.
            stream_leading_blank::arm();
        }
        // Slash commands need REPL state, so `-p` can't dispatch them either.
        // Refuse at the dispatch site — before `run_single_prompt` builds an
        // agent and before the image/text branch splits — so no API turn is
        // ever paid for. Same exit code (2) as the piped door, so a wrapper
        // sees one contract across both non-interactive prompt doors.
        if let Some(msg) = slash_command_refusal(&prompt_text, PromptDoor::SinglePrompt) {
            eprint!("{msg}");
            exit_after_shutdown(2).await;
        }
        run_single_prompt(
            &mut agent_config,
            &mut agent,
            &prompt_text,
            &image_path,
            &output_path,
            json_output,
            output_format,
            print_mode,
            &config.save_session,
        )
        .await;
        commands_bg::stop_session_jobs().await; // #1428: the model's background jobs
        mcp_prefix::close_live_mcp_servers(mcp_prefix::MCP_CLOSE_BOUND).await;
        return;
    }

    // Piped mode: read all of stdin as a single prompt, run once, exit
    if !io::stdin().is_terminal() {
        if print_mode {
            disable_color();
        }
        // #993: single-shot doors print a plain interrupt note, never the REPL hint.
        prompt::mark_single_shot();
        if reserves_stdout(print_mode, json_output) {
            format::reserve_stdout_for_payload();
        } else {
            // Day 215: the streamed non-interactive stdout drops leading blank lines.
            stream_leading_blank::arm();
        }
        run_piped_mode(
            &mut agent_config,
            &mut agent,
            &output_path,
            json_output,
            output_format,
            print_mode,
            &config.save_session,
        )
        .await;
        commands_bg::stop_session_jobs().await; // #1428: the model's background jobs
        mcp_prefix::close_live_mcp_servers(mcp_prefix::MCP_CLOSE_BOUND).await;
        return;
    }

    // --print without -p or piped input: warn and ignore
    if print_mode {
        eprintln!("{YELLOW}warning:{RESET} --print requires -p/--prompt or piped input, ignoring");
    }

    // Interactive REPL mode
    let update_available = if !no_update_check {
        update::check_for_update(cli::VERSION)
    } else {
        None
    };

    repl::run_repl(
        &mut agent_config,
        &mut agent,
        repl::ReplConfig {
            mcp_count,
            openapi_count,
            continue_session,
            update_available,
            mcp_cli_servers: mcp_servers,
            mcp_server_configs,
        },
    )
    .await;
    // #1099: `/quit`, `/exit` and EOF all return here.
    commands_bg::stop_session_jobs().await; // #1428: the model's background jobs
    mcp_prefix::close_live_mcp_servers(mcp_prefix::MCP_CLOSE_BOUND).await;
}
