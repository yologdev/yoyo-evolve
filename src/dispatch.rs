//! REPL slash-command routing.
//!
//! The [`dispatch_command`] function routes `/`-prefixed REPL commands to their
//! handlers. It was extracted from `repl.rs` to keep the REPL loop focused on
//! readline mechanics and the command table easy to navigate.
//!
//! The pure routing layer ([`route_command`]) maps input strings to
//! [`CommandRoute`] variants without any side effects — making command dispatch
//! fully testable without a live agent.
//!
//! CLI subcommand dispatch (`yoyo <subcmd>`) lives in [`crate::dispatch_sub`].

use std::time::Instant;

use crate::cli::{effective_context_tokens, parse_thinking_level, McpServerConfig};
use crate::commands::{
    self, auto_compact_if_needed, clear_confirmation_message, is_unknown_command,
    reset_compact_thrash, suggest_command, thinking_level_name, ConfigDisplay,
};
use crate::format::*;
use crate::prompt::run_prompt_with_changes;
use crate::session::{SessionChanges, TurnHistory};
use crate::AgentConfig;
use yoagent::context::total_tokens;
use yoagent::*;

/// What category of command the input maps to, determined purely from the input
/// string. This is the testable, pure routing layer — no agent state needed.
#[derive(Debug, PartialEq)]
pub(crate) enum CommandRoute {
    Quit,
    Help,
    Version,
    Status,
    Tokens,
    Cost,
    Profile,
    Changelog,
    Evolution,
    Clear,
    ClearForce,
    Model,
    Provider,
    Think,
    Save,
    Load,
    Resume,
    Stash,
    Rewind,
    Fork,
    Checkpoint,
    Diff,
    Blame,
    Undo,
    Health,
    Doctor,
    /// #1261: what this session's `agent` tool loaded.
    Agents,
    Test,
    LintFix,
    Lint,
    Fix,
    Security,
    History,
    Search,
    Marks,
    Changes,
    Export,
    Mark,
    Jump,
    Config,
    ConfigShow,
    ConfigEdit,
    ConfigSet,
    ConfigGet,
    Hooks,
    Permissions,
    Compact,
    Commit,
    Context,
    Add,
    Docs,
    Find,
    Grep,
    Init,
    Rename,
    Extract,
    Move,
    Refactor,
    Remember,
    Memories,
    Forget,
    Index,
    Map,
    Outline,
    Def,
    Refs,
    Retry,
    Tree,
    Web,
    Open,
    Copy,
    Watch,
    Loop,
    Todo,
    Teach,
    Read,
    Architect,
    Mcp,
    Ast,
    Apply,
    Bg,
    Run,
    Pr,
    Git,
    Goal,
    Spawn,
    Review,
    Revisit,
    Update,
    Skill,
    Explain,
    Plan,
    Extended,
    Side,
    Quick,
    Tips,
    Risk,
    Effort,
    Cd,
    /// Input starts with `/` but doesn't match any known command.
    UnknownSlash,
    /// Input is not a slash command at all.
    NotACommand,
}

/// Pure routing: maps an input string to a [`CommandRoute`] without side effects.
///
/// This extracts the pattern-matching logic from [`dispatch_command`] so it can
/// be tested without constructing a full [`DispatchContext`].
pub(crate) fn route_command(input: &str) -> CommandRoute {
    // Trim trailing whitespace before exact-matching: users type stray trailing
    // spaces constantly (`/status `), and without this those no-arg commands fell
    // through to route_command_prefix — which has no "status"/"version"/... entry —
    // and returned UnknownSlash for a command that plainly exists. We trim ONLY the
    // trailing side: a leading space means it isn't a command at all (preserve
    // NotACommand), and argument-bearing commands are unaffected because their args
    // come from split_whitespace, which already ignores trailing spaces.
    let input = input.trim_end();
    match input {
        "/quit" | "/exit" => CommandRoute::Quit,
        "/version" => CommandRoute::Version,
        "/status" => CommandRoute::Status,
        "/tokens" | "/tokens detail" => CommandRoute::Tokens,
        "/cost" => CommandRoute::Cost,
        "/profile" => CommandRoute::Profile,
        "/clear" => CommandRoute::Clear,
        "/clear!" => CommandRoute::ClearForce,
        "/model" => CommandRoute::Model,
        "/provider" => CommandRoute::Provider,
        "/think" => CommandRoute::Think,
        "/health" => CommandRoute::Health,
        "/doctor" => CommandRoute::Doctor,
        "/agents" => CommandRoute::Agents,
        "/test" => CommandRoute::Test,
        "/security" => CommandRoute::Security,
        "/lint fix" => CommandRoute::LintFix,
        "/fix" => CommandRoute::Fix,
        "/marks" => CommandRoute::Marks,
        "/config" => CommandRoute::Config,
        "/hooks" => CommandRoute::Hooks,
        "/permissions" => CommandRoute::Permissions,
        "/init" => CommandRoute::Init,
        "/index" => CommandRoute::Index,
        "/retry" => CommandRoute::Retry,
        "/run" => CommandRoute::Run,
        "/update" => CommandRoute::Update,
        "/docs" => CommandRoute::Docs,
        "/find" => CommandRoute::Find,
        "/def" => CommandRoute::Def,
        "/refs" => CommandRoute::Refs,
        "/grep" => CommandRoute::Grep,
        "/search" => CommandRoute::Search,
        "/tips" => CommandRoute::Tips,
        "/risk" => CommandRoute::Risk,
        _ => route_command_prefix(input),
    }
}

/// Helper for prefix-based and fallback routing.
fn route_command_prefix(input: &str) -> CommandRoute {
    // Special case: `!cmd` is equivalent to `/run cmd`
    if input.starts_with('!') && input.len() > 1 {
        return CommandRoute::Run;
    }

    if let Some(rest) = input.strip_prefix('/') {
        // Commands with subcommands that need ordering (e.g. /config show before /config set)
        if rest == "help" || rest.starts_with("help ") {
            return CommandRoute::Help;
        }
        if rest.starts_with("config show") {
            return CommandRoute::ConfigShow;
        }
        if rest.starts_with("config edit") {
            return CommandRoute::ConfigEdit;
        }
        if rest.starts_with("config set") {
            return CommandRoute::ConfigSet;
        }
        if rest == "config get" || rest.starts_with("config get ") {
            return CommandRoute::ConfigGet;
        }
        // /lint fix is handled as exact match above; /lint <other> falls here
        if rest == "lint" || rest.starts_with("lint ") {
            return CommandRoute::Lint;
        }

        // Simple prefix commands: "cmd" or "cmd ..."
        let cmd = rest.split_whitespace().next().unwrap_or(rest);
        match cmd {
            // #745: `/test --lib` used to reach no arm here and be reported as an
            // unknown command, for a command that plainly exists.
            "test" => CommandRoute::Test,
            "changelog" => CommandRoute::Changelog,
            "evolution" => CommandRoute::Evolution,
            "model" => CommandRoute::Model,
            "provider" => CommandRoute::Provider,
            "think" => CommandRoute::Think,
            "save" => CommandRoute::Save,
            "load" => CommandRoute::Load,
            "resume" => CommandRoute::Resume,
            "stash" => CommandRoute::Stash,
            "rewind" => CommandRoute::Rewind,
            "fork" => CommandRoute::Fork,
            "checkpoint" => CommandRoute::Checkpoint,
            "diff" => CommandRoute::Diff,
            "blame" => CommandRoute::Blame,
            "undo" => CommandRoute::Undo,
            "history" => CommandRoute::History,
            "search" => CommandRoute::Search,
            "changes" => CommandRoute::Changes,
            "export" => CommandRoute::Export,
            "mark" => CommandRoute::Mark,
            "jump" => CommandRoute::Jump,
            "commit" => CommandRoute::Commit,
            "context" => CommandRoute::Context,
            "add" => CommandRoute::Add,
            "docs" => CommandRoute::Docs,
            "find" => CommandRoute::Find,
            "grep" => CommandRoute::Grep,
            "rename" => CommandRoute::Rename,
            "extract" => CommandRoute::Extract,
            "move" => CommandRoute::Move,
            "refactor" => CommandRoute::Refactor,
            "remember" => CommandRoute::Remember,
            "memories" => CommandRoute::Memories,
            "forget" => CommandRoute::Forget,
            "map" => CommandRoute::Map,
            "outline" => CommandRoute::Outline,
            "def" => CommandRoute::Def,
            "tree" => CommandRoute::Tree,
            "web" => CommandRoute::Web,
            "open" => CommandRoute::Open,
            "copy" => CommandRoute::Copy,
            "watch" => CommandRoute::Watch,
            "loop" => CommandRoute::Loop,
            "todo" => CommandRoute::Todo,
            "teach" => CommandRoute::Teach,
            "read" => CommandRoute::Read,
            "architect" => CommandRoute::Architect,
            "mcp" => CommandRoute::Mcp,
            "compact" => CommandRoute::Compact,
            "ast" => CommandRoute::Ast,
            "apply" => CommandRoute::Apply,
            "bg" => CommandRoute::Bg,
            "run" => CommandRoute::Run,
            "pr" => CommandRoute::Pr,
            "git" => CommandRoute::Git,
            "goal" => CommandRoute::Goal,
            "spawn" => CommandRoute::Spawn,
            "review" => CommandRoute::Review,
            "revisit" => CommandRoute::Revisit,
            "skill" => CommandRoute::Skill,
            "explain" => CommandRoute::Explain,
            "plan" => CommandRoute::Plan,
            "extended" => CommandRoute::Extended,
            "side" => CommandRoute::Side,
            "quick" => CommandRoute::Quick,
            "effort" => CommandRoute::Effort,
            "cd" => CommandRoute::Cd,
            _ => CommandRoute::UnknownSlash,
        }
    } else {
        CommandRoute::NotACommand
    }
}

/// Resolve the target directory for `/cd`.
///
/// Expands a leading `~` / `~/` via `$HOME`, resolves relative paths against
/// `current`, and validates that the target exists and is a directory.
/// Returns a clear error message otherwise. The path logic is delegated to
/// [`resolve_cd_target_with_home`] so it can be unit-tested without mutating
/// process-global state (env vars or the cwd).
pub(crate) fn resolve_cd_target(
    current: &std::path::Path,
    arg: &str,
) -> Result<std::path::PathBuf, String> {
    let home = std::env::var_os("HOME").map(std::path::PathBuf::from);
    resolve_cd_target_with_home(current, arg, home.as_deref())
}

/// Inner, fully testable variant of [`resolve_cd_target`]: `home` is passed
/// in explicitly so tests never need to set `$HOME` (env vars are
/// process-global and racy across test threads).
fn resolve_cd_target_with_home(
    current: &std::path::Path,
    arg: &str,
    home: Option<&std::path::Path>,
) -> Result<std::path::PathBuf, String> {
    let arg = arg.trim();
    if arg.is_empty() {
        return Err("usage: /cd <path>".to_string());
    }
    let expanded: std::path::PathBuf = if arg == "~" {
        home.ok_or_else(|| "cannot expand ~: $HOME is not set".to_string())?
            .to_path_buf()
    } else if let Some(rest) = arg.strip_prefix("~/") {
        home.ok_or_else(|| "cannot expand ~: $HOME is not set".to_string())?
            .join(rest)
    } else {
        std::path::PathBuf::from(arg)
    };
    let target = if expanded.is_absolute() {
        expanded
    } else {
        current.join(expanded)
    };
    if !target.exists() {
        return Err(format!("no such directory: {}", target.display()));
    }
    if !target.is_dir() {
        return Err(format!("not a directory: {}", target.display()));
    }
    // Canonicalize to normalize `..` segments and symlinks; fall back to the
    // joined path if canonicalization fails (e.g. permission issues).
    Ok(target.canonicalize().unwrap_or(target))
}

/// The working directory that status/config views should *report*.
///
/// [`DispatchContext::cwd`] is captured once when the REPL starts and is held
/// as a shared `&str`: `/cd` changes the process-global cwd via
/// `std::env::set_current_dir` and structurally cannot write back through it.
/// A view that renders `ctx.cwd` directly therefore keeps reporting the
/// directory the session STARTED in — confidently, with no warning — for the
/// rest of the session. That is the quiet failure: the line is true about the
/// wrong object. Read the live value instead, and keep the captured one only
/// as a fallback for when `current_dir()` fails (deleted or unreadable cwd),
/// which is the one case it is still the best answer available.
///
/// Split from [`current_cwd_display`] so the decision is unit-testable without
/// mutating the process-global cwd (racy across test threads).
fn effective_cwd(startup: &str, live: Option<std::path::PathBuf>) -> String {
    match live {
        Some(p) => p.display().to_string(),
        None => startup.to_string(),
    }
}

/// [`effective_cwd`] applied to the real process cwd.
fn current_cwd_display(startup: &str) -> String {
    effective_cwd(startup, std::env::current_dir().ok())
}

/// Result of dispatching a slash command in the REPL.
#[derive(Debug)]
pub(crate) enum CommandResult {
    /// Command handled, go to next prompt.
    Continue,
    /// User wants to exit.
    Quit,
    /// Command produced a prompt to send to the agent.
    SendToAgent(String),
    /// Input isn't a slash command, fall through to agent.
    NotACommand,
}

/// Bundles the full REPL state needed by slash-command dispatch.
///
/// Introduced to replace the 20-parameter `dispatch_command` signature — adding
/// new state no longer requires touching every call-site.
pub(crate) struct DispatchContext<'a> {
    pub input: &'a str,
    pub agent: &'a mut yoagent::agent::Agent,
    pub agent_config: &'a mut AgentConfig,
    pub session_total: &'a mut Usage,
    pub session_changes: &'a SessionChanges,
    pub turn_history: &'a mut TurnHistory,
    pub bg_tracker: &'a commands::BackgroundJobTracker,
    pub spawn_tracker: &'a commands::SpawnTracker,
    pub undo_context: &'a mut Option<String>,
    pub last_input: &'a mut Option<String>,
    pub last_error: &'a mut Option<String>,
    /// The tool that produced `last_error`, carried from `PromptOutcome::last_tool_name`
    /// so `/retry` need not guess it from the error text (#742). Assigned wherever
    /// `last_error` is, so the two never disagree.
    pub last_error_tool: &'a mut Option<String>,
    pub bookmarks: &'a mut commands::Bookmarks,
    pub checkpoint_store: &'a mut commands::CheckpointStore,
    pub session_start: Instant,
    pub turn_count: usize,
    pub cwd: &'a str,
    pub mcp_cli_servers: &'a [String],
    pub mcp_server_configs: &'a [McpServerConfig],
    pub mcp_count: u32,
    pub openapi_count: u32,
}

/// Dispatch info/status commands to their handlers.
///
/// Returns `Some(CommandResult)` if `route` is an info command (version, status,
/// tokens, cost, profile, changelog, evolution, tips), `None` otherwise.
async fn dispatch_info_command(
    route: &CommandRoute,
    ctx: &mut DispatchContext<'_>,
) -> Option<CommandResult> {
    match route {
        CommandRoute::Version => {
            commands::handle_version();
            Some(CommandResult::Continue)
        }
        CommandRoute::Status => {
            let ctx_used = total_tokens(ctx.agent.messages()) as u64;
            let ctx_max = effective_context_tokens();
            commands::handle_status(
                &ctx.agent_config.model,
                &current_cwd_display(ctx.cwd),
                &ctx.agent_config.session_disabled_tools(),
                ctx.session_total,
                ctx.session_start.elapsed(),
                ctx.turn_count,
                ctx_used,
                ctx_max,
                ctx.agent.follow_up_queue_len(),
            );
            Some(CommandResult::Continue)
        }
        CommandRoute::Tokens => {
            commands::handle_tokens(
                ctx.agent,
                ctx.session_total,
                &ctx.agent_config.model,
                ctx.input,
            );
            Some(CommandResult::Continue)
        }
        CommandRoute::Cost => {
            commands::handle_cost(
                ctx.session_total,
                &ctx.agent_config.model,
                ctx.agent.messages(),
            );
            Some(CommandResult::Continue)
        }
        CommandRoute::Profile => {
            commands::handle_profile(
                ctx.agent,
                &ctx.agent_config.model,
                &ctx.agent_config.provider,
                ctx.session_start,
                ctx.session_total,
            );
            Some(CommandResult::Continue)
        }
        CommandRoute::Changelog => {
            commands::handle_changelog(ctx.input);
            Some(CommandResult::Continue)
        }
        CommandRoute::Evolution => {
            commands::handle_evolution(ctx.input);
            Some(CommandResult::Continue)
        }
        CommandRoute::Tips => {
            commands::handle_tips();
            Some(CommandResult::Continue)
        }
        CommandRoute::Risk => {
            commands::handle_risk(ctx.input, crate::commands_dev::DoctorSurface::Repl);
            Some(CommandResult::Continue)
        }
        _ => None,
    }
}

/// Dispatch git-related slash commands (diff, blame, undo, commit, pr, git, review).
async fn dispatch_git_command(
    route: &CommandRoute,
    ctx: &mut DispatchContext<'_>,
) -> Option<CommandResult> {
    match route {
        CommandRoute::Diff => {
            let opts = commands::parse_diff_args(ctx.input);
            if opts.explain {
                if let Some(prompt) = commands::handle_diff_explain(
                    ctx.input,
                    ctx.agent,
                    ctx.session_total,
                    &ctx.agent_config.model,
                )
                .await
                {
                    *ctx.last_input = Some(prompt);
                }
            } else {
                commands::handle_diff(ctx.input);
            }
            Some(CommandResult::Continue)
        }
        CommandRoute::Blame => {
            commands::handle_blame(ctx.input);
            Some(CommandResult::Continue)
        }
        CommandRoute::Undo => {
            if let Some(undo_ctx) = commands::handle_undo(ctx.input, ctx.turn_history) {
                *ctx.undo_context = Some(undo_ctx);
            }
            Some(CommandResult::Continue)
        }
        CommandRoute::Commit => {
            if commands::wants_ai_commit(ctx.input) {
                commands::handle_commit_ai(ctx.input, ctx.agent_config).await;
            } else {
                commands::handle_commit(ctx.input);
            }
            Some(CommandResult::Continue)
        }
        CommandRoute::Pr => {
            commands::handle_pr(
                ctx.input,
                ctx.agent,
                ctx.session_total,
                &ctx.agent_config.model,
            )
            .await;
            Some(CommandResult::Continue)
        }
        CommandRoute::Git => {
            commands::handle_git(ctx.input);
            Some(CommandResult::Continue)
        }
        CommandRoute::Review => {
            if let Some(review_prompt) = commands::handle_review(
                ctx.input,
                ctx.agent,
                ctx.session_total,
                &ctx.agent_config.model,
            )
            .await
            {
                *ctx.last_input = Some(review_prompt);
            }
            Some(CommandResult::Continue)
        }
        _ => None,
    }
}

/// Dispatch a slash command entered at the REPL prompt.
///
/// Dispatch session/conversation management slash commands.
async fn dispatch_session_command(
    route: &CommandRoute,
    ctx: &mut DispatchContext<'_>,
) -> Option<CommandResult> {
    match route {
        CommandRoute::Save => {
            commands::handle_save(ctx.agent, ctx.input);
            Some(CommandResult::Continue)
        }
        CommandRoute::Load => {
            commands::handle_load(ctx.agent, ctx.input);
            reset_compact_thrash();
            Some(CommandResult::Continue)
        }
        CommandRoute::Resume => {
            if crate::commands_resume::handle_resume(ctx.agent, ctx.input) {
                reset_compact_thrash();
            }
            Some(CommandResult::Continue)
        }
        CommandRoute::Stash => {
            let result = commands::handle_stash(ctx.agent, ctx.input);
            print!("{result}");
            Some(CommandResult::Continue)
        }
        CommandRoute::Rewind => {
            let result = commands::handle_rewind(ctx.agent);
            print!("{result}");
            Some(CommandResult::Continue)
        }
        CommandRoute::Fork => {
            let result = commands::handle_fork(ctx.agent, ctx.input);
            print!("{result}");
            Some(CommandResult::Continue)
        }
        CommandRoute::Checkpoint => {
            commands::handle_checkpoint(ctx.input, ctx.checkpoint_store, ctx.session_changes);
            Some(CommandResult::Continue)
        }
        CommandRoute::History => {
            let sub = ctx.input.strip_prefix("/history").unwrap_or("").trim();
            if sub == "detail" {
                commands::handle_history_detail(ctx.agent);
            } else {
                commands::handle_history(ctx.agent);
            }
            Some(CommandResult::Continue)
        }
        CommandRoute::Search => {
            commands::handle_search(ctx.agent, ctx.input);
            Some(CommandResult::Continue)
        }
        CommandRoute::Changes => {
            if let Some(msg) = commands::changes_conflict_message(ctx.input) {
                eprintln!("{msg}");
            } else if commands::wants_summary(ctx.input) {
                commands::handle_changes_summary(ctx.session_changes, ctx.agent_config).await;
            } else {
                commands::handle_changes(ctx.session_changes, ctx.input);
            }
            Some(CommandResult::Continue)
        }
        CommandRoute::Export => {
            commands::handle_export(ctx.agent, ctx.input);
            Some(CommandResult::Continue)
        }
        CommandRoute::Mark => {
            commands::handle_mark(ctx.agent, ctx.input, ctx.bookmarks);
            Some(CommandResult::Continue)
        }
        CommandRoute::Jump => {
            commands::handle_jump(ctx.agent, ctx.input, ctx.bookmarks);
            Some(CommandResult::Continue)
        }
        CommandRoute::Marks => {
            commands::handle_marks(ctx.bookmarks);
            Some(CommandResult::Continue)
        }
        CommandRoute::Compact => {
            commands::handle_compact(ctx.agent, ctx.input);
            Some(CommandResult::Continue)
        }
        _ => None,
    }
}

/// Dispatch dev/lint/test commands related to project health and code quality.
async fn dispatch_dev_command(
    route: &CommandRoute,
    ctx: &mut DispatchContext<'_>,
) -> Option<CommandResult> {
    match route {
        CommandRoute::Health => {
            commands::handle_health();
            Some(CommandResult::Continue)
        }
        CommandRoute::Doctor => {
            commands::handle_doctor(
                &ctx.agent_config.provider,
                &ctx.agent_config.model,
                &ctx.agent_config.dir_restrictions,
                crate::commands_dev::DoctorSurface::Repl,
                &crate::doctor_api::ApiTarget {
                    provider: ctx.agent_config.provider.clone(),
                    model: ctx.agent_config.model.clone(),
                    base_url: ctx.agent_config.base_url.clone(),
                    api_key: ctx.agent_config.api_key.clone(),
                },
            );
            Some(CommandResult::Continue)
        }
        CommandRoute::Agents => {
            crate::agent_defs::handle_session_agents(&crate::agent_defs::RunModels {
                provider: ctx.agent_config.provider.clone(),
                main_model: ctx.agent_config.model.clone(),
                sub_agent_model: crate::config::configured_sub_agent_model(),
            });
            Some(CommandResult::Continue)
        }
        CommandRoute::Test => {
            // #745: forward everything after `/test` to the detected runner.
            let extra = crate::commands_search::tokenize_quoted(
                ctx.input.trim().strip_prefix("/test").unwrap_or("").trim(),
            );
            commands::handle_test(&extra);
            Some(CommandResult::Continue)
        }
        CommandRoute::Security => {
            commands::handle_security();
            Some(CommandResult::Continue)
        }
        CommandRoute::LintFix => {
            if let Some(fix_prompt) =
                commands::handle_lint_fix(ctx.agent, ctx.session_total, &ctx.agent_config.model)
                    .await
            {
                *ctx.last_input = Some(fix_prompt);
            }
            Some(CommandResult::Continue)
        }
        CommandRoute::Lint => {
            if let Some(lint_result) = commands::handle_lint(ctx.input) {
                if lint_result.starts_with("Lint FAILED")
                    || lint_result.starts_with("Failed to run")
                {
                    *ctx.last_input = Some(lint_result);
                }
            }
            Some(CommandResult::Continue)
        }
        CommandRoute::Fix => {
            if let Some(fix_prompt) =
                commands::handle_fix(ctx.agent, ctx.session_total, &ctx.agent_config.model).await
            {
                *ctx.last_input = Some(fix_prompt);
            }
            Some(CommandResult::Continue)
        }
        _ => None,
    }
}

/// Dispatch configuration and mode-switching slash commands.
async fn dispatch_config_command(
    route: &CommandRoute,
    ctx: &mut DispatchContext<'_>,
) -> Option<CommandResult> {
    match route {
        CommandRoute::Model => {
            let s = ctx.input;
            if s == "/model" {
                commands::handle_model_show(&ctx.agent_config.model);
                return Some(CommandResult::Continue);
            }
            let arg = s.trim_start_matches("/model ").trim();
            if arg.is_empty() {
                // Same output as the `s == "/model"` branch above, so the usage line
                // has ONE statement rather than two copies that agree today (#883).
                commands::handle_model_show(&ctx.agent_config.model);
                return Some(CommandResult::Continue);
            }
            if arg == "list" || arg.starts_with("list ") {
                let filter = arg.strip_prefix("list").unwrap_or("").trim();
                commands::handle_model_list(
                    &ctx.agent_config.model,
                    &ctx.agent_config.provider,
                    filter,
                );
                return Some(CommandResult::Continue);
            }
            if arg == "info" || arg.starts_with("info ") {
                let model_name = arg.strip_prefix("info").unwrap_or("").trim();
                let target = if model_name.is_empty() {
                    &ctx.agent_config.model
                } else {
                    model_name
                };
                commands::handle_model_info(target, &ctx.agent_config.model);
                return Some(CommandResult::Continue);
            }
            switch_model(arg, ctx.agent_config, ctx.agent);
            Some(CommandResult::Continue)
        }
        CommandRoute::Provider => {
            let s = ctx.input;
            if s == "/provider" {
                commands::handle_provider_show(&ctx.agent_config.provider);
                return Some(CommandResult::Continue);
            }
            let new_provider = s.trim_start_matches("/provider ").trim();
            if new_provider.is_empty() {
                commands::handle_provider_show(&ctx.agent_config.provider);
                return Some(CommandResult::Continue);
            }
            commands::handle_provider_switch(new_provider, ctx.agent_config, ctx.agent);
            Some(CommandResult::Continue)
        }
        CommandRoute::Think => {
            let s = ctx.input;
            if s == "/think" {
                commands::handle_think_show(ctx.agent_config.thinking);
                return Some(CommandResult::Continue);
            }
            let level_str = s.trim_start_matches("/think ").trim();
            if level_str.is_empty() {
                let current = thinking_level_name(ctx.agent_config.thinking);
                println!("{DIM}  thinking: {current}");
                println!("  usage: /think <off|minimal|low|medium|high|xhigh|max>{RESET}\n");
                return Some(CommandResult::Continue);
            }
            // #1396: an accepted word is an ask, even when it equals the
            // current level (`/think off` at the default off), so a later
            // switch door can say "off asked". An unknown word (which falls
            // back to medium with a warning) records nothing.
            if crate::cli::thinking_level_from_str(level_str).is_some() {
                crate::thinking_clamp::record_thinking_asked();
            }
            let new_thinking = parse_thinking_level(level_str);
            if new_thinking == ctx.agent_config.thinking {
                let current = thinking_level_name(ctx.agent_config.thinking);
                println!("{DIM}  thinking already set to {current}{RESET}\n");
                return Some(CommandResult::Continue);
            }
            ctx.agent_config.thinking = new_thinking;
            // Rebuild ctx.agent with new thinking level, preserving conversation
            let restored = ctx.agent_config.rebuild_preserving_messages(ctx.agent);
            let level_name = thinking_level_name(ctx.agent_config.thinking);
            if restored {
                println!("{DIM}  (thinking set to {level_name}, conversation preserved){RESET}\n");
            } else {
                println!("{YELLOW}  (thinking set to {level_name}, conversation could not be preserved){RESET}\n");
            }
            // #1373: same notes as startup when the level is not sent as asked.
            let cfg = &ctx.agent_config;
            for note in crate::cli::thinking_not_sent_as_asked_notes(
                &cfg.provider,
                &cfg.model,
                cfg.base_url.as_deref(),
                level_str,
            ) {
                println!("{DIM}  note: {note}{RESET}\n");
            }
            Some(CommandResult::Continue)
        }
        CommandRoute::Config => {
            let cwd_display = current_cwd_display(ctx.cwd);
            commands::handle_config(&ConfigDisplay {
                provider: &ctx.agent_config.provider,
                model: &ctx.agent_config.model,
                base_url: &ctx.agent_config.base_url,
                thinking: ctx.agent_config.thinking,
                max_tokens: ctx.agent_config.max_tokens,
                max_turns: ctx.agent_config.max_turns,
                temperature: ctx.agent_config.temperature,
                skills: &ctx.agent_config.skills,
                system_prompt: &ctx.agent_config.system_prompt,
                mcp_count: ctx.mcp_count,
                openapi_count: ctx.openapi_count,
                hook_count: ctx.agent_config.shell_hooks.len(),
                agent: ctx.agent,
                cwd: &cwd_display,
            });
            Some(CommandResult::Continue)
        }
        CommandRoute::ConfigShow => {
            let _ = commands::handle_config_show(crate::cli::is_trust_project()); // #1306
            Some(CommandResult::Continue)
        }
        CommandRoute::ConfigEdit => {
            commands::handle_config_edit();
            Some(CommandResult::Continue)
        }
        CommandRoute::ConfigSet => {
            commands::handle_config_set(ctx.input, ctx.agent_config, ctx.agent);
            Some(CommandResult::Continue)
        }
        CommandRoute::ConfigGet => {
            commands::handle_config_get(ctx.input);
            Some(CommandResult::Continue)
        }
        CommandRoute::Hooks => {
            commands::handle_hooks(&ctx.agent_config.shell_hooks);
            Some(CommandResult::Continue)
        }
        CommandRoute::Permissions => {
            commands::handle_permissions(
                ctx.agent_config.auto_approve,
                &ctx.agent_config.permissions,
                &ctx.agent_config.dir_restrictions,
            );
            Some(CommandResult::Continue)
        }
        CommandRoute::Teach => {
            commands::handle_teach(ctx.input);
            Some(CommandResult::Continue)
        }
        CommandRoute::Effort => {
            crate::commands_config::handle_effort(ctx.input);
            Some(CommandResult::Continue)
        }
        CommandRoute::Read => {
            commands::handle_read(ctx.input);
            Some(CommandResult::Continue)
        }
        CommandRoute::Architect => {
            commands::handle_architect(ctx.input);
            Some(CommandResult::Continue)
        }
        CommandRoute::Mcp => {
            commands::handle_mcp(
                ctx.input,
                ctx.mcp_cli_servers,
                ctx.mcp_server_configs,
                ctx.mcp_count,
            );
            Some(CommandResult::Continue)
        }
        _ => None,
    }
}

/// Dispatch file, search, navigation, and refactoring slash commands.
async fn dispatch_file_command(
    route: &CommandRoute,
    ctx: &mut DispatchContext<'_>,
) -> Option<CommandResult> {
    match route {
        CommandRoute::Add => {
            let (results, added_paths) =
                commands::handle_add(ctx.input, &ctx.agent_config.dir_restrictions);
            if !results.is_empty() {
                // Print summaries
                for result in &results {
                    match result {
                        commands::AddResult::Text { summary, .. } => println!("{summary}"),
                        commands::AddResult::Image { summary, .. } => println!("{summary}"),
                    }
                }

                // Suggest related files for each added source file
                let mut all_suggestions: Vec<String> = Vec::new();
                for path in &added_paths {
                    let suggestions = commands::suggest_related_files(path, &added_paths);
                    for s in suggestions {
                        if !all_suggestions.contains(&s) && all_suggestions.len() < 3 {
                            all_suggestions.push(s);
                        }
                    }
                }
                if !all_suggestions.is_empty() {
                    let list = all_suggestions.join(", ");
                    eprintln!("{DIM}  💡 Related: {list} (use /add to include){RESET}");
                }

                // Build content blocks with proper text context for images
                let content_blocks = crate::conversations::build_add_content_blocks(&results);
                let word = crate::format::pluralize(results.len(), "file", "files");
                println!(
                    "{}  ({} {word} added to conversation){}\n",
                    DIM,
                    results.len(),
                    RESET
                );
                // Inject as a user message so the AI sees the file contents
                let msg = yoagent::types::AgentMessage::Llm(yoagent::types::Message::User {
                    content: content_blocks,
                    timestamp: yoagent::types::now_ms(),
                });
                ctx.agent.append_message(msg);
            }
            Some(CommandResult::Continue)
        }
        CommandRoute::Apply => {
            commands::handle_apply(ctx.input);
            Some(CommandResult::Continue)
        }
        CommandRoute::Open => {
            commands::handle_open(ctx.input);
            Some(CommandResult::Continue)
        }
        CommandRoute::Docs => {
            commands::handle_docs(ctx.input);
            Some(CommandResult::Continue)
        }
        CommandRoute::Find => {
            commands::handle_find(ctx.input);
            Some(CommandResult::Continue)
        }
        CommandRoute::Grep => {
            commands::handle_grep(ctx.input);
            Some(CommandResult::Continue)
        }
        CommandRoute::Index => {
            commands::handle_index();
            Some(CommandResult::Continue)
        }
        CommandRoute::Map => {
            commands::handle_map(ctx.input);
            Some(CommandResult::Continue)
        }
        CommandRoute::Outline => {
            commands::handle_outline(ctx.input);
            Some(CommandResult::Continue)
        }
        CommandRoute::Def => {
            commands::handle_def(ctx.input);
            Some(CommandResult::Continue)
        }
        CommandRoute::Refs => {
            commands::handle_refs(ctx.input);
            Some(CommandResult::Continue)
        }
        CommandRoute::Tree => {
            commands::handle_tree(ctx.input);
            Some(CommandResult::Continue)
        }
        CommandRoute::Web => {
            commands::handle_web(ctx.input);
            Some(CommandResult::Continue)
        }
        CommandRoute::Rename => {
            commands::handle_rename(ctx.input, ctx.session_changes);
            Some(CommandResult::Continue)
        }
        CommandRoute::Move => {
            commands::handle_move(ctx.input);
            Some(CommandResult::Continue)
        }
        CommandRoute::Extract => {
            commands::handle_extract(ctx.input);
            Some(CommandResult::Continue)
        }
        CommandRoute::Refactor => {
            commands::handle_refactor(ctx.input, ctx.session_changes);
            Some(CommandResult::Continue)
        }
        CommandRoute::Copy => {
            commands::handle_copy(ctx.input, ctx.agent.messages());
            Some(CommandResult::Continue)
        }
        CommandRoute::Ast => {
            commands::handle_ast_grep(ctx.input);
            Some(CommandResult::Continue)
        }
        _ => None,
    }
}

/// Dispatch utility commands (watch, todo, run, goal, revisit, update, skill, memory).
async fn dispatch_utility_command(
    route: &CommandRoute,
    ctx: &mut DispatchContext<'_>,
) -> Option<CommandResult> {
    match route {
        CommandRoute::Watch => {
            commands::handle_watch(ctx.input);
            Some(CommandResult::Continue)
        }
        CommandRoute::Todo => {
            let result = commands::handle_todo(ctx.input);
            println!("{result}\n");
            Some(CommandResult::Continue)
        }
        CommandRoute::Run => {
            if ctx.input == "/run" {
                commands::handle_run_usage();
            } else {
                commands::handle_run(ctx.input);
            }
            Some(CommandResult::Continue)
        }
        CommandRoute::Goal => Some(commands::handle_goal_fenced(
            ctx.input,
            &ctx.agent_config.dir_restrictions,
        )),
        CommandRoute::Revisit => {
            let result = commands::handle_revisit(ctx.input);
            println!("{result}\n");
            Some(CommandResult::Continue)
        }
        CommandRoute::Update => {
            match commands::handle_update() {
                Ok(_) => println!(
                    "Update completed successfully. Please restart yoyo to use the new version."
                ),
                Err(e) => eprintln!("Update failed: {}", e),
            }
            Some(CommandResult::Continue)
        }
        CommandRoute::Skill => {
            commands::handle_skill(ctx.input, &ctx.agent_config.skills);
            Some(CommandResult::Continue)
        }
        CommandRoute::Remember => {
            commands::handle_remember(ctx.input);
            Some(CommandResult::Continue)
        }
        CommandRoute::Memories => {
            commands::handle_memories(ctx.input, crate::commands_dev::DoctorSurface::Repl);
            Some(CommandResult::Continue)
        }
        CommandRoute::Forget => {
            commands::handle_forget(ctx.input);
            Some(CommandResult::Continue)
        }
        _ => None,
    }
}

/// `/model <id>`: switch the model, rebuild preserving the conversation,
/// and say so. Returns the thinking clamp notes it printed (#1390: the new
/// model may not accept the asked `xhigh`/`max`, which `/think` and startup
/// already said out loud but this door did not).
pub(crate) fn switch_model(
    new_model: &str,
    cfg: &mut AgentConfig,
    agent: &mut Agent,
) -> Vec<String> {
    cfg.model = new_model.to_string();
    // Rebuild the agent with the new model, preserving conversation
    let restored = cfg.rebuild_preserving_messages(agent);
    if restored {
        println!("{DIM}  (switched to {new_model}, conversation preserved){RESET}\n");
    } else {
        println!(
            "{YELLOW}  (switched to {new_model}, conversation could not be preserved){RESET}\n"
        );
    }
    cfg.print_thinking_clamp_notes()
}

/// Handles all `/`-prefixed commands, returning a [`CommandResult`] that tells
/// the main loop what to do next.  This was extracted from `run_repl` to keep
/// the outer loop small and the command table easy to navigate.
///
/// Routing is delegated to the pure [`route_command`] function, keeping the
/// dispatch logic testable without a live agent.
pub(crate) async fn dispatch_command(ctx: &mut DispatchContext<'_>) -> CommandResult {
    let route = route_command(ctx.input);

    // Delegate info/status commands to a focused helper.
    if let Some(result) = dispatch_info_command(&route, ctx).await {
        return result;
    }

    // Delegate git-related commands to a focused helper.
    if let Some(result) = dispatch_git_command(&route, ctx).await {
        return result;
    }

    // Delegate session/conversation management commands to a focused helper.
    if let Some(result) = dispatch_session_command(&route, ctx).await {
        return result;
    }

    // Delegate dev/lint/test commands to a focused helper.
    if let Some(result) = dispatch_dev_command(&route, ctx).await {
        return result;
    }

    // Delegate configuration and mode-switching commands to a focused helper.
    if let Some(result) = dispatch_config_command(&route, ctx).await {
        return result;
    }

    // Delegate file, search, navigation, and refactoring commands to a focused helper.
    if let Some(result) = dispatch_file_command(&route, ctx).await {
        return result;
    }

    // Delegate utility commands (watch, todo, goal, memory, etc.)
    if let Some(result) = dispatch_utility_command(&route, ctx).await {
        return result;
    }

    match route {
        CommandRoute::Quit => CommandResult::Quit,
        CommandRoute::Help => {
            if !commands::handle_help_command(ctx.input) {
                commands::handle_help();
            }
            CommandResult::Continue
        }
        CommandRoute::Clear => {
            let messages = ctx.agent.messages();
            let msg_count = messages.len();
            let token_count = yoagent::context::total_tokens(messages) as u64;
            if let Some(prompt) = clear_confirmation_message(msg_count, token_count) {
                use std::io::Write;
                print!("{DIM}  {prompt}{RESET}");
                let _ = std::io::stdout().flush();
                let mut answer = String::new();
                if std::io::stdin().read_line(&mut answer).is_ok() {
                    let answer = answer.trim().to_lowercase();
                    if answer != "y" && answer != "yes" {
                        println!("{DIM}  (clear cancelled){RESET}\n");
                        return CommandResult::Continue;
                    }
                } else {
                    println!("{DIM}  (clear cancelled){RESET}\n");
                    return CommandResult::Continue;
                }
            }
            let stashed = commands::stash_pre_clear(ctx.agent);
            *ctx.agent = ctx.agent_config.build_agent();
            ctx.session_changes.clear();
            ctx.turn_history.clear();
            reset_compact_thrash();
            reset_context_budget_warning();
            // The side-chat slot belongs to the discarded conversation: without
            // this, a later `/side pull` injects an answer from a thread that no
            // longer exists (silent wrong-object success).
            crate::conversations::clear_last_side();
            if stashed {
                println!("{DIM}  (conversation cleared — /stash pop to restore){RESET}\n");
            } else {
                println!("{DIM}  (conversation cleared){RESET}\n");
            }
            CommandResult::Continue
        }
        CommandRoute::ClearForce => {
            let stashed = commands::stash_pre_clear(ctx.agent);
            *ctx.agent = ctx.agent_config.build_agent();
            ctx.session_changes.clear();
            ctx.turn_history.clear();
            reset_compact_thrash();
            reset_context_budget_warning();
            crate::conversations::clear_last_side();
            if stashed {
                println!("{DIM}  (conversation force-cleared — /stash pop to restore){RESET}\n");
            } else {
                println!("{DIM}  (conversation force-cleared){RESET}\n");
            }
            CommandResult::Continue
        }
        CommandRoute::Context => {
            commands::handle_context(
                ctx.input,
                &ctx.agent_config.system_prompt,
                ctx.agent,
                &ctx.agent_config.dir_restrictions,
            );
            CommandResult::Continue
        }
        CommandRoute::Init => {
            // The exit status is the shell's business, never the REPL's (#1137).
            let _ = commands::handle_init();
            CommandResult::Continue
        }
        CommandRoute::Retry => {
            let (err, tool) = commands::handle_retry(
                ctx.agent,
                ctx.input,
                ctx.last_input,
                ctx.last_error,
                ctx.last_error_tool.as_deref(),
                ctx.session_total,
                &ctx.agent_config.model,
            )
            .await;
            *ctx.last_error = err;
            *ctx.last_error_tool = tool;
            CommandResult::Continue
        }
        CommandRoute::Loop => {
            commands::handle_loop(
                ctx.input,
                ctx.agent,
                ctx.session_total,
                ctx.agent_config,
                ctx.session_changes,
            )
            .await;
            CommandResult::Continue
        }
        CommandRoute::Bg => {
            let args = ctx.input.strip_prefix("/bg").unwrap_or("").trim();
            commands::handle_bg(args, ctx.bg_tracker).await;
            CommandResult::Continue
        }
        CommandRoute::Spawn => {
            if let Some(context_msg) = commands::handle_spawn(
                ctx.input,
                ctx.agent_config,
                ctx.session_total,
                &ctx.agent_config.model,
                ctx.agent.messages(),
                ctx.spawn_tracker,
            )
            .await
            {
                *ctx.last_input = Some(context_msg.clone());
                let outcome = run_prompt_with_changes(
                    ctx.agent,
                    &context_msg,
                    ctx.session_total,
                    &ctx.agent_config.model,
                    ctx.session_changes,
                )
                .await;
                *ctx.last_error_tool = crate::commands_retry::error_tool_of(&outcome);
                *ctx.last_error = outcome.last_tool_error;
                auto_compact_if_needed(ctx.agent);
            }
            CommandResult::Continue
        }
        CommandRoute::Explain => {
            if let Some(prompt) =
                commands::build_explain_prompt(ctx.input, &ctx.agent_config.dir_restrictions)
            {
                *ctx.last_input = Some(prompt.clone());
                let outcome = run_prompt_with_changes(
                    ctx.agent,
                    &prompt,
                    ctx.session_total,
                    &ctx.agent_config.model,
                    ctx.session_changes,
                )
                .await;
                *ctx.last_error_tool = crate::commands_retry::error_tool_of(&outcome);
                *ctx.last_error = outcome.last_tool_error;
                auto_compact_if_needed(ctx.agent);
            }
            CommandResult::Continue
        }
        CommandRoute::Plan => {
            match commands::handle_plan(
                ctx.input,
                ctx.agent,
                ctx.session_total,
                &ctx.agent_config.model,
            )
            .await
            {
                commands::PlanResult::PlanGenerated(plan_prompt) => {
                    *ctx.last_input = Some(plan_prompt);
                    *ctx.last_error = None;
                    *ctx.last_error_tool = None;
                    auto_compact_if_needed(ctx.agent);
                    CommandResult::Continue
                }
                commands::PlanResult::Apply(apply_prompt) => {
                    *ctx.last_error = None;
                    *ctx.last_error_tool = None;
                    commands::set_plan_apply_active(true);
                    CommandResult::SendToAgent(apply_prompt)
                }
                commands::PlanResult::Handled => CommandResult::Continue,
            }
        }
        CommandRoute::Extended => {
            if let Some(extended_prompt) = crate::conversations::handle_extended(
                ctx.input,
                ctx.agent,
                ctx.session_total,
                &ctx.agent_config.model,
                ctx.session_changes,
            )
            .await
            {
                *ctx.last_input = Some(extended_prompt);
                *ctx.last_error = None; // Clear — handle_extended reports its own errors
                *ctx.last_error_tool = None;
                auto_compact_if_needed(ctx.agent);
            }
            CommandResult::Continue
        }
        CommandRoute::Side => {
            crate::conversations::handle_side(ctx.input, ctx.agent, ctx.agent_config).await;
            CommandResult::Continue
        }
        CommandRoute::Quick => {
            crate::conversations::handle_quick(ctx.input, ctx.agent_config).await;
            CommandResult::Continue
        }
        // Custom slash commands: loaded from .yoyo/commands/ and ~/.yoyo/commands/
        // route_command returns UnknownSlash for anything starting with '/' not
        // matched above — we check custom commands here (requires file I/O).
        CommandRoute::UnknownSlash => {
            let s = ctx.input;
            let cmd_name = s[1..].split_whitespace().next().unwrap_or(&s[1..]);
            if let Some(content) = crate::commands::get_custom_command_content(cmd_name) {
                eprintln!("{DIM}  running custom command /{cmd_name}{RESET}");
                CommandResult::SendToAgent(content)
            } else if is_unknown_command(s) {
                let cmd = s.split_whitespace().next().unwrap_or(s);
                eprintln!("{RED}  unknown command: {cmd}{RESET}");
                if let Some(suggestion) = suggest_command(s) {
                    eprintln!("{YELLOW}  did you mean {suggestion}?{RESET}");
                }
                eprintln!("{DIM}  type /help for available commands{RESET}\n");
                CommandResult::Continue
            } else {
                // Shouldn't happen — known command not matched above
                CommandResult::Continue
            }
        }
        // Info commands are handled by dispatch_info_command above.
        CommandRoute::Version
        | CommandRoute::Status
        | CommandRoute::Tokens
        | CommandRoute::Cost
        | CommandRoute::Profile
        | CommandRoute::Changelog
        | CommandRoute::Evolution
        | CommandRoute::Tips
        | CommandRoute::Risk => unreachable!("handled by dispatch_info_command"),

        // Git commands are handled by dispatch_git_command above.
        CommandRoute::Diff
        | CommandRoute::Blame
        | CommandRoute::Undo
        | CommandRoute::Commit
        | CommandRoute::Pr
        | CommandRoute::Git
        | CommandRoute::Review => unreachable!("handled by dispatch_git_command"),

        // Session/conversation commands are handled by dispatch_session_command above.
        CommandRoute::Save
        | CommandRoute::Load
        | CommandRoute::Resume
        | CommandRoute::Stash
        | CommandRoute::Rewind
        | CommandRoute::Fork
        | CommandRoute::Checkpoint
        | CommandRoute::History
        | CommandRoute::Search
        | CommandRoute::Changes
        | CommandRoute::Export
        | CommandRoute::Mark
        | CommandRoute::Jump
        | CommandRoute::Marks
        | CommandRoute::Compact => unreachable!("handled by dispatch_session_command"),

        // Dev/lint/test commands are handled by dispatch_dev_command above.
        CommandRoute::Health
        | CommandRoute::Doctor
        | CommandRoute::Agents
        | CommandRoute::Test
        | CommandRoute::Security
        | CommandRoute::LintFix
        | CommandRoute::Lint
        | CommandRoute::Fix => unreachable!("handled by dispatch_dev_command"),

        // Config/mode commands are handled by dispatch_config_command above.
        CommandRoute::Model
        | CommandRoute::Provider
        | CommandRoute::Think
        | CommandRoute::Config
        | CommandRoute::ConfigShow
        | CommandRoute::ConfigEdit
        | CommandRoute::ConfigSet
        | CommandRoute::ConfigGet
        | CommandRoute::Hooks
        | CommandRoute::Permissions
        | CommandRoute::Teach
        | CommandRoute::Effort
        | CommandRoute::Read
        | CommandRoute::Architect
        | CommandRoute::Mcp => unreachable!("handled by dispatch_config_command"),

        // File, search, navigation, and refactoring commands are handled by dispatch_file_command above.
        CommandRoute::Add
        | CommandRoute::Apply
        | CommandRoute::Open
        | CommandRoute::Docs
        | CommandRoute::Find
        | CommandRoute::Grep
        | CommandRoute::Index
        | CommandRoute::Map
        | CommandRoute::Outline
        | CommandRoute::Def
        | CommandRoute::Refs
        | CommandRoute::Tree
        | CommandRoute::Web
        | CommandRoute::Rename
        | CommandRoute::Move
        | CommandRoute::Extract
        | CommandRoute::Refactor
        | CommandRoute::Copy
        | CommandRoute::Ast => unreachable!("handled by dispatch_file_command"),

        // Utility commands are handled by dispatch_utility_command above.
        CommandRoute::Watch
        | CommandRoute::Todo
        | CommandRoute::Run
        | CommandRoute::Goal
        | CommandRoute::Revisit
        | CommandRoute::Update
        | CommandRoute::Skill
        | CommandRoute::Remember
        | CommandRoute::Memories
        | CommandRoute::Forget => unreachable!("handled by dispatch_utility_command"),

        CommandRoute::Cd => {
            let arg = ctx.input.strip_prefix("/cd").unwrap_or("").trim();
            if arg.is_empty() {
                // `/cd` with no args behaves like pwd.
                match std::env::current_dir() {
                    Ok(cwd) => println!("  {}\n", cwd.display()),
                    Err(e) => {
                        eprintln!("{RED}  ✗ cannot determine current directory: {e}{RESET}\n")
                    }
                }
            } else {
                let current =
                    std::env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from("."));
                match resolve_cd_target(&current, arg) {
                    Ok(target) => match std::env::set_current_dir(&target) {
                        Ok(()) => {
                            // Trust is per-directory, and the startup answer belonged to
                            // the *startup* directory. Re-ask the user-level store for the
                            // directory we just moved into, in the safe direction only:
                            // the store may grant, a project-local file never can, and a
                            // `--trust-project` flag does not follow the user here (Day 184).
                            let change = crate::cli::reevaluate_trust_on_cd(&target);
                            println!("  {}", target.display());
                            if !crate::format::is_quiet() {
                                if let Some(msg) = crate::cli::trust_changed_on_cd_message(
                                    &target,
                                    change.was_trusted,
                                    change.now_trusted,
                                    crate::format::is_plain_output(),
                                ) {
                                    eprintln!("{YELLOW}{msg}{RESET}");
                                }
                            }
                            // #1291: a watch runs the cwd's build files, so it pauses
                            // in an untrusted dir. Printed even under --quiet.
                            if let Some(note) = crate::cd_watch::apply_watch_on_cd(
                                &current,
                                change.was_trusted,
                                &target,
                                change.now_trusted,
                            ) {
                                eprintln!("{YELLOW}{note}{RESET}");
                            }
                            println!(
                                "{DIM}  (project context was loaded from the original \
                                 directory and is not reloaded — use /context to review){RESET}\n"
                            );
                            // #869 slice (Day 218): the new directory's deny entries
                            // only narrow, so they apply now (bash, both executors,
                            // append-only; Day 226: [directories] deny, file tools; Day 228:
                            // [directories] allow, replaced by each /cd);
                            // everything else is still only disclosed.
                            // Day 230: minus what startup already enforces, when this is
                            // the loaded file (back home): nothing re-appended or re-announced.
                            let reading = crate::cd_config_note::reading_for_cd(
                                &target,
                                &crate::cd_config_note::read_cd_config(&target),
                            );
                            crate::cd_deny::append_cd_deny(crate::cd_config_note::deny_entries(
                                &reading,
                            ));
                            crate::cd_config_note::apply_cd_dir_fence(&target, &reading);
                            crate::cd_allow::apply_cd_allow_suspension(&target); // Day 229
                            crate::cd_config_note::print_cd_config_note(&target, &reading);
                        }
                        Err(e) => {
                            eprintln!("{RED}  ✗ cannot cd to {}: {e}{RESET}\n", target.display())
                        }
                    },
                    Err(msg) => eprintln!("{RED}  ✗ {msg}{RESET}\n"),
                }
            }
            CommandResult::Continue
        }

        CommandRoute::NotACommand => CommandResult::NotACommand,
    }
}

#[cfg(test)]
#[path = "dispatch_tests.rs"]
mod dispatch_tests;
