//! Config, hooks, permissions, teach, and MCP command handlers.
//!
//! Extracted from `commands.rs` (issue #260) — these are all
//! "settings/state inspection" handlers that form a coherent module.

use crate::cli::{is_verbose, AUTO_COMPACT_THRESHOLD};
use crate::commands::thinking_level_name;
use crate::commands_config_mcp::mcp_list_text;
use crate::config_paths::{
    demoted_config_file, demoted_write_warning, detect_loaded_config_path, existing_config_paths,
    shadowed_write_warning, shadowing_config_file, skipped_config_sources,
};
use crate::format::{
    format_token_count, truncate_with_ellipsis, BOLD, DIM, GREEN, RED, RESET, YELLOW,
};
use crate::git::git_branch;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use yoagent::agent::Agent;
use yoagent::ThinkingLevel;

// ── Teach mode state ──────────────────────────────────────────────────────
// Session toggle: when enabled, a teaching instruction is prepended to
// each user message so the agent explains its reasoning as it works.

static TEACH_MODE: AtomicBool = AtomicBool::new(false);

/// Enable or disable teach mode.
pub fn set_teach_mode(enabled: bool) {
    TEACH_MODE.store(enabled, Ordering::Relaxed);
}

/// Check whether teach mode is currently active.
pub fn is_teach_mode() -> bool {
    TEACH_MODE.load(Ordering::Relaxed)
}

/// Instruction prepended to user messages when teach mode is on.
pub const TEACH_MODE_PROMPT: &str = "\
[TEACH MODE] You are in teach mode. For every change you make:
1. Explain WHY you're making the change before showing the code
2. Use clear, readable code patterns — prefer clarity over cleverness
3. Add brief comments on non-obvious lines
4. After completing a task, summarize what the user should learn from it
Keep explanations concise but educational.";

// ── Read mode ──
//
// Read-only oracle mode: the agent can read, search, list, and analyze code
// but must not write, edit, or run destructive commands. Competitive with
// Amp's "Oracle mode."

static READ_MODE: AtomicBool = AtomicBool::new(false);

/// Enable or disable read-only mode.
pub fn set_read_mode(enabled: bool) {
    READ_MODE.store(enabled, Ordering::Relaxed);
}

/// Check whether read-only mode is currently active.
pub fn is_read_mode() -> bool {
    READ_MODE.load(Ordering::Relaxed)
}

/// Instruction prepended to user messages when read mode is on.
pub const READ_MODE_PROMPT: &str = "\
READ-ONLY MODE ACTIVE. You may ONLY:\n\
- Read files (read_file)\n\
- Search code (search, bash with grep/find/cat/head/wc/rg)\n\
- List files (list_files)\n\
- Run non-destructive bash commands for analysis\n\n\
You MUST NOT:\n\
- Use write_file or edit_file\n\
- Run bash commands that modify files (rm, mv, cp, tee, sed -i, git commit, etc.)\n\
- Create, delete, or modify any file\n\n\
Focus on understanding the code and answering the user's question.";

/// Toggle or set read-only mode.
pub fn handle_read(input: &str) {
    let arg = input.trim();
    match arg {
        "on" => {
            set_read_mode(true);
            println!("{BOLD}  🔍 Read-only mode ON{RESET} — analyze but not modify\n");
        }
        "off" => {
            set_read_mode(false);
            println!("  🔍 Read-only mode OFF — full access restored\n");
        }
        "" => {
            let new_state = !is_read_mode();
            set_read_mode(new_state);
            if new_state {
                println!("{BOLD}  🔍 Read-only mode ON{RESET} — analyze but not modify\n");
            } else {
                println!("  🔍 Read-only mode OFF — full access restored\n");
            }
        }
        _ => {
            println!("  Usage: /read [on|off]\n");
        }
    }
}

// ── Architect mode ──
//
// Dual-model workflow: a strong reasoning model plans the changes (text-only,
// no tools), then a cheaper editor model implements the plan with full tool
// access. Inspired by Aider's architect mode — saves 60-80% on costs for
// complex tasks.

static ARCHITECT_MODE: AtomicBool = AtomicBool::new(false);

/// The model override for the architect (planning) phase.
/// `None` means use the current model.
static ARCHITECT_MODEL: Mutex<Option<String>> = Mutex::new(None);

/// Enable or disable architect mode, optionally setting a specific architect model.
pub fn set_architect_mode(on: bool, model: Option<String>) {
    ARCHITECT_MODE.store(on, Ordering::Relaxed);
    if let Ok(mut m) = ARCHITECT_MODEL.lock() {
        *m = if on { model } else { None };
    }
}

/// Check whether architect mode is currently active.
pub fn is_architect_mode() -> bool {
    ARCHITECT_MODE.load(Ordering::Relaxed)
}

/// Get the architect model override (if set). Returns `None` to use the current model.
pub fn architect_model() -> Option<String> {
    ARCHITECT_MODEL.lock().ok().and_then(|m| m.clone())
}

/// Explicit editor-model override for architect mode (issue #542).
/// `None` means the editor uses the same model as the architect.
static EDITOR_MODEL: Mutex<Option<String>> = Mutex::new(None);

/// Set (or clear) the explicit editor model for architect mode.
pub fn set_editor_model(model: Option<String>) {
    if let Ok(mut m) = EDITOR_MODEL.lock() {
        *m = model;
    }
}

/// Get the explicit editor model override (if set).
pub fn editor_model() -> Option<String> {
    EDITOR_MODEL.lock().ok().and_then(|m| m.clone())
}

/// Choose the editor model given the current (architect) model.
///
/// Models are named explicitly in config, never inferred (issue #542): if an
/// explicit editor model was set via `/architect <arch> <editor>` or
/// `--editor-model`, return it; otherwise the editor is the current model.
/// The old auto-downgrade map (opus → sonnet, gpt-4o → gpt-4o-mini, …) is gone
/// — inferred model IDs go stale and 404 when providers retire them.
pub fn default_editor_model(current_model: &str) -> String {
    if let Some(explicit) = editor_model() {
        return explicit;
    }
    current_model.to_string()
}

/// System prompt suffix for the architect (planning) phase.
pub const ARCHITECT_PROMPT: &str = "\
[ARCHITECT MODE] You are in architect mode. Your job is to PLAN, not implement.

Describe exactly what changes to make:
- Which files to create, modify, or delete
- What code to add, remove, or change — include specific code snippets
- The order of operations if it matters

Be specific and precise. Reference line numbers when helpful.
Do NOT use any tools. Do NOT write code to files. Just describe the plan.";

/// The complete argument vocabulary of `/architect` that is **not** a model name —
/// `handle_architect`'s catch-all arm takes a model id, so only these two tokens are
/// unambiguous. `yoyo architect <model>` still bills; that is a known limit, not a bug.
pub const ARCHITECT_ARGS: &[&str] = &["on", "off"];

/// Handle the `/architect` command.
pub fn handle_architect(input: &str) {
    let arg = input.strip_prefix("/architect").unwrap_or("").trim();
    match arg {
        "on" => {
            set_architect_mode(true, None);
            let current = "current model";
            let editor = editor_model().unwrap_or_else(|| "same as architect model".to_string());
            eprintln!(
                "{GREEN}  ✓ architect mode: ON{RESET}\n\
                 {DIM}    architect: {current}\n\
                 {DIM}    editor: {editor}{RESET}\n"
            );
        }
        "off" => {
            set_architect_mode(false, None);
            eprintln!("{YELLOW}  ✗ architect mode: OFF{RESET}\n");
        }
        "" => {
            // Toggle
            let was_on = is_architect_mode();
            if was_on {
                set_architect_mode(false, None);
                eprintln!("{YELLOW}  ✗ architect mode: OFF{RESET}\n");
            } else {
                set_architect_mode(true, None);
                let editor =
                    editor_model().unwrap_or_else(|| "same as architect model".to_string());
                eprintln!(
                    "{GREEN}  ✓ architect mode: ON{RESET}\n\
                     {DIM}    architect: current model\n\
                     {DIM}    editor: {editor}{RESET}\n"
                );
            }
        }
        model => {
            // Enable with a specific architect model, and optionally an
            // explicit editor model as a second token (issue #542):
            //   /architect <arch-model> [editor-model]
            let mut tokens = model.split_whitespace();
            let arch = tokens.next().unwrap_or(model).to_string();
            let editor = tokens.next().map(|t| t.to_string());
            set_architect_mode(true, Some(arch.clone()));
            set_editor_model(editor.clone());
            let editor_desc = editor.unwrap_or_else(|| "same as architect model".to_string());
            eprintln!(
                "{GREEN}  ✓ architect mode: ON{RESET}\n\
                 {DIM}    architect: {arch}\n\
                 {DIM}    editor: {editor_desc}{RESET}\n"
            );
        }
    }
}

/// Format a status line for architect mode (used by /status).
pub fn architect_status(current_model: &str) -> Option<String> {
    if !is_architect_mode() {
        return None;
    }
    let arch_model = architect_model().unwrap_or_else(|| current_model.to_string());
    let editor = editor_model().unwrap_or_else(|| "same as architect model".to_string());
    Some(format!("architect: {arch_model} → editor: {editor}"))
}

// ── /config ──────────────────────────────────────────────────────────────

/// Bundled parameters for `/config` display, replacing a long argument list.
pub struct ConfigDisplay<'a> {
    pub provider: &'a str,
    pub model: &'a str,
    pub base_url: &'a Option<String>,
    pub thinking: ThinkingLevel,
    pub max_tokens: Option<u32>,
    pub max_turns: Option<usize>,
    pub temperature: Option<f32>,
    pub skills: &'a yoagent::skills::SkillSet,
    pub system_prompt: &'a str,
    pub mcp_count: u32,
    pub openapi_count: u32,
    pub hook_count: usize,
    pub agent: &'a Agent,
    pub cwd: &'a str,
}

pub fn handle_config(cfg: &ConfigDisplay<'_>) {
    println!("{DIM}  Configuration:");
    println!("    provider:   {}", cfg.provider);
    println!("    model:      {}", cfg.model);
    if let Some(ref url) = cfg.base_url {
        println!("    base_url:   {url}");
    }
    println!("    thinking:   {}", thinking_level_name(cfg.thinking));
    println!(
        "    max_tokens: {}",
        cfg.max_tokens
            .map(|m| m.to_string())
            .unwrap_or_else(|| "default (8192)".to_string())
    );
    println!(
        "    max_turns:  {}",
        cfg.max_turns
            .map(|m| m.to_string())
            .unwrap_or_else(|| "default (200)".to_string())
    );
    println!(
        "    temperature: {}",
        cfg.temperature
            .map(|t| format!("{t:.1}"))
            .unwrap_or_else(|| "default".to_string())
    );
    println!(
        "    skills:     {}",
        if cfg.skills.is_empty() {
            "none".to_string()
        } else {
            format!("{} loaded", cfg.skills.len())
        }
    );
    let system_preview =
        truncate_with_ellipsis(cfg.system_prompt.lines().next().unwrap_or("(empty)"), 60);
    println!("    system:     {system_preview}");
    if cfg.mcp_count > 0 {
        println!("    mcp:        {} server(s)", cfg.mcp_count);
    }
    if cfg.openapi_count > 0 {
        println!("    openapi:    {} spec(s)", cfg.openapi_count);
    }
    if cfg.hook_count > 0 {
        println!("    hooks:      {} active", cfg.hook_count);
    }
    println!(
        "    verbose:    {}",
        if is_verbose() { "on" } else { "off" }
    );
    if let Some(branch) = git_branch() {
        println!("    git:        {branch}");
    }
    println!("    cwd:        {}", cfg.cwd);
    println!(
        "    context:    {} max tokens",
        format_token_count(crate::cli::effective_context_tokens())
    );
    println!(
        "    auto-compact: at {:.0}%",
        AUTO_COMPACT_THRESHOLD * 100.0
    );
    println!("    messages:   {}", cfg.agent.messages().len());
    println!(
        "    session:    auto-save on exit ({})",
        crate::cli::AUTO_SAVE_SESSION_PATH
    );
    println!("{RESET}");
}

// ── /config show ─────────────────────────────────────────────────────────
//
// `/config show` is the runtime config-introspection surface (Day 40,
// Crush-parity work). Unlike `/config` which shows the *agent's live
// runtime state* (model, thinking level, message count, etc.),
// `/config show` answers a different question: "what did my config
// file actually contribute to this session, and which file was it?"
//
// The split matters for debugging: when a user says "why isn't my
// override being picked up?", they need to see (a) which file was
// read and (b) the merged key=value pairs that came out of it —
// not a snapshot of in-memory runtime values that might have been
// further mutated by CLI flags, env vars, or interactive /model
// switches. Keeping the two handlers separate means `/config` stays
// a runtime mirror and `/config show` stays a file-introspection
// tool. They're complementary, not redundant.

use crate::config_secret::is_masked_key;

/// Pure, testable formatter for `/config show` output. Takes the
/// already-loaded config HashMap and an optional path to the file
/// it came from, and returns a stable, human-readable block.
///
/// Secrets and keys yoyo does not read (`is_masked_key`, #1199) are masked with
/// `***` — the raw value must never appear in the output, even in
/// debug builds. This is the whole point of the test below.
///
/// Keys are emitted in sorted order so the output is deterministic
/// and easy to diff across sessions. An empty HashMap with no path
/// is the "no config loaded, running on defaults" case and produces
/// a friendly one-liner rather than an empty block.
#[cfg(test)] // the session reads `format_config_output_for_run` (#1306)
pub fn format_config_output(
    config: &std::collections::HashMap<String, String>,
    path: Option<&std::path::Path>,
) -> String {
    format_config_output_for_run(config, config, path)
}

/// [`format_config_output`] with the run's view of the file (#1306): a key in
/// `config` that `run` dropped is marked ignored, and readings use the
/// provider the run uses. `run == config` is byte-identical to the old output.
fn format_config_output_for_run(
    config: &std::collections::HashMap<String, String>,
    run: &std::collections::HashMap<String, String>,
    path: Option<&std::path::Path>,
) -> String {
    let mut out = String::new();
    match path {
        Some(p) => {
            out.push_str(&format!("Loaded config: {}\n", p.display()));
        }
        None => {
            out.push_str("No config file loaded — using defaults.\n");
            // Still dump whatever was passed in (for completeness),
            // but if the map is also empty we're done.
            if config.is_empty() {
                return out;
            }
        }
    }

    if config.is_empty() {
        // A path was given but the map is empty — file parsed to
        // nothing (all comments / whitespace). Note it explicitly so
        // the user knows the file was read but contributed nothing.
        out.push_str("\n  (no keys parsed from this file)\n");
        return out;
    }

    // Determine column width for pretty alignment. Cap it so a single
    // pathological key doesn't throw off everything else.
    let max_key_len = config.keys().map(|k| k.len()).max().unwrap_or(0).min(24);

    let run_provider = crate::commands_config_get::run_provider(run);
    let mut keys: Vec<&String> = config.keys().collect();
    keys.sort();

    out.push('\n');
    for key in keys {
        let value = config.get(key).map(String::as_str).unwrap_or("");
        let display_value = if is_masked_key(key) {
            "***".to_string()
        } else {
            value.to_string()
        };
        let note = match crate::commands_config_get::ignored_key_note(key, config, run) {
            ignored if !ignored.is_empty() => ignored,
            _ => crate::commands_config_get::unset_reading_note(key, value, &run_provider),
        };
        out.push_str(&format!(
            "  {:<width$}  = {}{}\n",
            key,
            display_value,
            note,
            width = max_key_len
        ));
    }
    out.push_str(&crate::commands_config_get::ignored_keys_footer(
        config, run,
    ));
    out
}

/// The read-side note for `/config show`: name the config files that exist and
/// were **not** read, because a higher rung of the precedence ladder won.
///
/// `None` for an empty slice. That is the whole regression guard: a user with
/// one config file — essentially everyone — sees byte-identical `/config show`
/// output. It is only when a second file exists that there is anything true to
/// say.
///
/// When non-empty, every skipped path is named **verbatim**: a user cannot act
/// on a path they cannot see, and "there is another config somewhere" is the
/// unhelpful half of this message. The reason clause states the mechanism
/// (`first match wins, no merging`) so the note explains *why* the file is
/// inert rather than merely that it is.
///
/// Glyph-free under `plain` (bullets *and* em dashes), mirroring
/// `project_permission_refusal_message`. The caller passes
/// `format::is_plain_output()` so this stays pure.
pub fn skipped_sources_note(
    skipped: &[std::path::PathBuf],
    loaded: &std::path::Path,
    plain: bool,
) -> Option<String> {
    if skipped.is_empty() {
        return None;
    }
    let bullet = if plain { "-" } else { "•" };
    let dash = if plain { "," } else { " —" };
    let mut out = String::from("\n  Also present, not read:\n");
    for path in skipped {
        out.push_str(&format!("    {bullet} {}\n", path.display()));
    }
    out.push_str(&format!(
        "  First match wins and config files are not merged{dash} yoyo reads only {} here, \
so nothing in the file(s) above takes effect.\n",
        loaded.display()
    ));
    Some(out)
}

/// The full `/config show` body: the loaded config, plus the read-side
/// skipped-sources note when a second config file exists.
///
/// This is the **emission point** — the string `handle_config_show` prints —
/// and it is where the tests assert. `format_config_output` is deliberately
/// left byte-identical for its other callers; the ladder question is composed
/// on top of it rather than threaded through it.
#[cfg(test)] // the handler reads `config_show_output_for_run` (#1306)
pub fn config_show_output(
    config: &std::collections::HashMap<String, String>,
    loaded: Option<&std::path::Path>,
    chain: &[std::path::PathBuf],
    plain: bool,
) -> String {
    config_show_output_for_run(config, config, loaded, chain, plain)
}

/// [`config_show_output`] over the run's view (`run`, from
/// `commands_config_get::run_view`): ignored keys are labelled (#1306).
fn config_show_output_for_run(
    config: &std::collections::HashMap<String, String>,
    run: &std::collections::HashMap<String, String>,
    loaded: Option<&std::path::Path>,
    chain: &[std::path::PathBuf],
    plain: bool,
) -> String {
    let mut out = format_config_output_for_run(config, run, loaded);
    if let Some(loaded) = loaded {
        let skipped = skipped_config_sources(chain, Some(loaded));
        if let Some(note) = skipped_sources_note(&skipped, loaded, plain) {
            out.push_str(&note);
        }
    }
    out
}

/// Handler for `/config show`: prints which config file was loaded
/// (if any) and the merged key-value pairs it contributed.
///
/// This is the user-facing surface; all formatting logic lives in
/// `format_config_output` so it can be unit-tested without touching
/// the filesystem. This handler's only jobs are (1) detect the path,
/// (2) read+parse the file via the existing `cli::parse_config_file`
/// helper, and (3) println the result inside the dim block the rest
/// of the `/config` family uses.
/// Returns `false` when the config file exists but cannot be read (#982), so
/// the shell `config show` can exit 1; the REPL ignores the value.
/// `project_trusted` is the caller's trust verdict for this directory (#1306).
pub fn handle_config_show(project_trusted: bool) -> bool {
    // One filesystem scan, one statement of the ladder: the loaded file is the
    // head of the chain by definition (`detect_loaded_config_path` is exactly
    // `existing_config_paths().into_iter().next()`), so taking the head here
    // cannot disagree with a second scan.
    let chain = existing_config_paths();
    let path = chain.first().cloned();
    let mut raw = String::new();
    let config = match path.as_ref() {
        Some(p) => match crate::non_regular_read::read_regular_to_string(p) {
            Ok(content) => {
                raw = content.clone();
                // #1184: a file that is not TOML is refused, not shown as guesses.
                if let Some(msg) =
                    crate::config::toml_parse_error(&p.display().to_string(), &content)
                {
                    eprintln!("{RED}error:{RESET} {msg}");
                    return false;
                }
                crate::config_unknown_keys::warn_unknown_config_keys_once(
                    &p.display().to_string(),
                    &content,
                );
                crate::cli::parse_config_file(&content)
            }
            Err(e) => {
                eprintln!(
                    "{RED}  Failed to read config file {}: {e}{RESET}",
                    p.display()
                );
                return false;
            }
        },
        None => std::collections::HashMap::new(),
    };
    let run = crate::commands_config_get::run_view(&config, &raw, path.as_deref(), project_trusted);
    let output = config_show_output_for_run(
        &config,
        &run,
        path.as_deref(),
        &chain,
        crate::format::is_plain_output(),
    );
    print!("{DIM}{output}{RESET}");
    true
}

// ── /config edit ─────────────────────────────────────────────────────────

/// Resolve which config file to open for editing.
///
/// Resolution follows [`crate::config::load_config_file`]'s precedence, so the
/// file `/config edit` opens is the file yoyo would actually *read*:
/// 1. `./.yoyo.toml` (project-level) — only if it exists
/// 2. `~/.yoyo.toml` (home shorthand) — only if it exists
/// 3. `~/.config/yoyo/config.toml` (XDG user-level) — only if it exists
/// 4. Otherwise `~/.yoyo.toml`, the same path `/config set --global` writes
///
/// Returns the path to open, or `None` when no home directory can be
/// determined (e.g. `$HOME` unset) — never panics.
///
/// This is a pure function (no I/O side effects beyond `exists()` checks)
/// so it can be tested.
pub fn resolve_config_edit_path() -> Option<std::path::PathBuf> {
    resolve_config_edit_path_in(std::path::Path::new("."))
}

/// Like [`resolve_config_edit_path`] but searches for `.yoyo.toml` under an
/// explicit `root` directory instead of the process CWD. This avoids the need
/// for `set_current_dir` in tests (global mutable state that races across
/// parallel threads).
///
/// The thin I/O half: does the `.exists()` checks and delegates the decision to
/// the env-free [`resolve_config_edit_path_from`].
fn resolve_config_edit_path_in(root: &std::path::Path) -> Option<std::path::PathBuf> {
    let project = root.join(".yoyo.toml");
    let home = crate::cli::home_config_path();
    let xdg = crate::cli::user_config_path();

    resolve_config_edit_path_from(
        Some(project.as_path()).filter(|p| p.exists()),
        home.as_deref().filter(|p| p.exists()),
        xdg.as_deref().filter(|p| p.exists()),
        // Where `/config set --global` would write, existing or not.
        home.as_deref(),
    )
}

/// Env-free core of [`resolve_config_edit_path_in`]. Each `Option` is `Some`
/// only when that file *exists*; `home_default` is where `--global` writes
/// (`config::write_config_value`'s non-project branch = `home_config_path()`),
/// existing or not.
///
/// The decision, made explicitly (#733): `/config edit` must open the config
/// file yoyo would actually read — so this mirrors the loader's precedence
/// rather than jumping straight to the XDG path (which the loader consults
/// *last*, and which `--global` never writes). When nothing exists yet, it
/// returns the `--global` destination, so set-then-edit agrees on one file.
fn resolve_config_edit_path_from(
    project: Option<&std::path::Path>,
    home: Option<&std::path::Path>,
    xdg: Option<&std::path::Path>,
    home_default: Option<&std::path::Path>,
) -> Option<std::path::PathBuf> {
    project
        .or(home)
        .or(xdg)
        .or(home_default)
        .map(|p| p.to_path_buf())
}

/// Open the config file in the user's preferred editor.
pub fn handle_config_edit() {
    let config_path = match resolve_config_edit_path() {
        Some(p) => p,
        None => {
            eprintln!("{RED}Could not determine config file path{RESET}");
            return;
        }
    };

    // Ensure parent directory exists for user-level config
    if let Some(parent) = config_path.parent() {
        if !parent.exists() {
            if let Err(e) = std::fs::create_dir_all(parent) {
                eprintln!(
                    "{RED}Failed to create config directory {}: {e}{RESET}",
                    parent.display()
                );
                return;
            }
        }
    }

    // Get editor from $EDITOR, $VISUAL, or fall back to common editors
    let editor = std::env::var("EDITOR")
        .or_else(|_| std::env::var("VISUAL"))
        .unwrap_or_else(|_| {
            if cfg!(target_os = "windows") {
                "notepad".to_string()
            } else {
                "vi".to_string()
            }
        });

    println!(
        "{DIM}  Opening {} in {editor}{RESET}",
        config_path.display()
    );
    let status = std::process::Command::new(&editor)
        .arg(&config_path)
        .status();

    match status {
        Ok(s) if s.success() => {
            println!("{GREEN}  Config saved.{RESET}");
        }
        Ok(_) => {
            eprintln!("  Editor exited with non-zero status");
        }
        Err(e) => {
            eprintln!("{RED}  Failed to open editor '{editor}': {e}{RESET}");
            eprintln!("  Set $EDITOR to your preferred editor");
        }
    }
}

// ── /config set & /config get ──────────────────────────────────────

/// Parse `/config set <key> <value> [--global]` input.
///
/// Returns `(key, value, is_global)` or an error message.
pub fn parse_config_set_args(input: &str) -> Result<(String, String, bool), String> {
    // Strip "/config set " prefix
    let rest = input
        .strip_prefix("/config set ")
        .or_else(|| input.strip_prefix("/config set"))
        .unwrap_or("")
        .trim();

    if rest.is_empty() {
        return Err("usage: /config set <key> <value> [--global]".to_string());
    }

    let parts: Vec<&str> = rest.split_whitespace().collect();
    if parts.len() < 2 {
        return Err("usage: /config set <key> <value> [--global]".to_string());
    }

    let key = parts[0].to_string();
    let is_global = parts.contains(&"--global");

    // Value is everything between key and --global (or all remaining)
    let value_parts: Vec<&&str> = parts[1..].iter().filter(|p| **p != "--global").collect();

    if value_parts.is_empty() {
        return Err("usage: /config set <key> <value> [--global]".to_string());
    }

    let value = value_parts
        .iter()
        .map(|p| **p)
        .collect::<Vec<_>>()
        .join(" ");

    // #732: shell-style quotes arrive attached. Strip exactly one matching
    // layer — never unbalanced, never inner, never recursively. An inner
    // quote survives and is escaped later by `format_toml_value`.
    let value = strip_one_quote_layer(&value);

    Ok((key, value, is_global))
}

/// Remove exactly one layer of matching surrounding `"` or `'`.
///
/// Uses `chars()` rather than byte slicing — `&s[1..s.len() - 1]` panics on a
/// multi-byte first character (CLAUDE.md rule, #250).
fn strip_one_quote_layer(value: &str) -> String {
    let mut chars = value.chars();
    let (Some(first), Some(last)) = (chars.next(), chars.next_back()) else {
        // Fewer than 2 chars: nothing can be a layer.
        return value.to_string();
    };
    if (first == '"' && last == '"') || (first == '\'' && last == '\'') {
        chars.as_str().to_string()
    } else {
        value.to_string()
    }
}

/// Handle `/config set <key> <value> [--global]`.
///
/// Validates the key/value, writes to the config file, and updates the
/// live `AgentConfig` so the change takes effect immediately within the
/// current session.
pub fn handle_config_set(input: &str, agent_config: &mut crate::AgentConfig, agent: &mut Agent) {
    handle_config_set_with(
        input,
        agent_config,
        agent,
        crate::config::write_config_value,
    );
}

/// [`handle_config_set`] with the file write as a parameter, so a test can
/// drive the whole path (parse, validate, write, apply) into a temp file
/// without `set_current_dir` (#780, #1399).
pub(crate) fn handle_config_set_with(
    input: &str,
    agent_config: &mut crate::AgentConfig,
    agent: &mut Agent,
    write: impl FnOnce(&str, &str, bool) -> Result<std::path::PathBuf, String>,
) {
    let (key, value, is_global) = match parse_config_set_args(input) {
        Ok(parsed) => parsed,
        Err(msg) => {
            println!("{YELLOW}  {msg}{RESET}");
            println!("{DIM}  settable keys: {}{RESET}", settable_keys_list());
            return;
        }
    };

    // Validate the value for this key
    let canonical =
        match crate::config::validate_config_value_for(&key, &value, &agent_config.provider) {
            Ok(v) => v,
            Err(msg) => {
                println!("{RED}  {msg}{RESET}");
                return;
            }
        };

    // Write to disk. Capture the precedence chain BEFORE the write: after it,
    // a newly created file is already in the list, which is precisely what
    // blinds the shadow guard to the inverse direction (#735).
    let before_write = existing_config_paths();
    let project_local = !is_global;
    match write(&key, &canonical, project_local) {
        Ok(path) => {
            println!(
                "{GREEN}  ✓ Set {key} = {canonical} in {}{RESET}",
                path.display()
            );
            // The write succeeding is the container, not the payload: yoyo
            // loads exactly one config file (first existing wins, no merge),
            // so a write into a shadowed file is a write nothing will read.
            // Say so instead of letting the green checkmark imply effect.
            let after_write = existing_config_paths();
            if let Some(shadow) = shadowing_config_file(&path, &after_write) {
                println!(
                    "{YELLOW}  {}{RESET}",
                    shadowed_write_warning(&path, &shadow)
                );
            }
            // The other end of the same fact (#735): a write that created a
            // new highest-precedence file takes effect itself while silently
            // demoting whatever config yoyo was reading. Name the file that
            // just went dark.
            if let Some(demoted) = demoted_config_file(&path, &before_write, &after_write) {
                println!(
                    "{YELLOW}  {}{RESET}",
                    demoted_write_warning(&path, &demoted)
                );
            }
        }
        Err(msg) => {
            println!("{RED}  {msg}{RESET}");
            return;
        }
    }

    // Apply to live runtime so it takes effect immediately
    apply_config_to_runtime(&key, &canonical, agent_config, agent);
}

/// Apply a validated config key/value to the live runtime state.
fn apply_config_to_runtime(
    key: &str,
    value: &str,
    agent_config: &mut crate::AgentConfig,
    agent: &mut Agent,
) {
    match key {
        "model" => {
            agent_config.model = value.to_string();
            // yoagent 0.13: Agent::set_model swaps the model id (and re-resolves
            // the provider from the config's protocol when it wasn't set
            // explicitly) WITHOUT touching self.messages — conversation history
            // is preserved by construction. This retires the old
            // save_messages → build_agent → restore_messages dance for a plain
            // model switch (#597 step 2). Build the ModelConfig the same way
            // build_agent does: provider + new model + base_url.
            let cfg = crate::agent_builder::create_model_config(
                &agent_config.provider,
                &agent_config.model,
                agent_config.base_url.as_deref(),
            );
            agent.set_model(cfg);
        }
        "provider" => {
            crate::commands::handle_provider_switch(value, agent_config, agent);
        }
        "thinking" => {
            let level = crate::cli::parse_thinking_level(value);
            agent_config.thinking = level;
            // #1396: `value` passed `validate_config_value` and was written,
            // so it is an ask; a later `/provider openrouter` says "off asked".
            crate::thinking_clamp::record_thinking_asked();
            let saved = match agent.save_messages() {
                Ok(json) => Some(json),
                Err(e) => {
                    eprintln!("{DIM}  ⚠ could not preserve conversation: {e}{RESET}");
                    None
                }
            };
            *agent = agent_config.build_agent();
            if let Some(json) = saved {
                if let Err(e) = agent.restore_messages(&json) {
                    eprintln!("{DIM}  ⚠ could not restore conversation: {e}{RESET}");
                }
            }
            // #1382: same one-line note as startup and /think when the stored
            // level (xhigh/max) is clamped for this model.
            for note in crate::cli::thinking_not_sent_as_asked_notes(
                &agent_config.provider,
                &agent_config.model,
                agent_config.base_url.as_deref(),
                value,
            ) {
                println!("{DIM}  note: {note}{RESET}");
            }
        }
        "temperature" => {
            if let Ok(t) = value.parse::<f32>() {
                agent_config.temperature = Some(t);
            }
        }
        "max_tokens" => {
            if let Ok(n) = value.parse::<u32>() {
                agent_config.max_tokens = Some(n);
            }
        }
        "max_turns" => {
            if let Ok(n) = value.parse::<usize>() {
                agent_config.max_turns = Some(n);
            }
        }
        // #1399: the start-up read is a snapshot, so the live value goes to an
        // override the notifier consults first. Parsed by the file's own
        // `config_flag`; a value it doesn't recognise (both defaults disagree)
        // leaves the session as it was rather than guessing "off".
        "notify_osc" => {
            let map =
                std::collections::HashMap::from([(key.to_string(), value.to_ascii_lowercase())]);
            let on = crate::config::config_flag(&map, key, true);
            if on == crate::config::config_flag(&map, key, false) {
                crate::format::notify_wait::set_notify_osc_override(on);
            }
        }
        _ => {}
    }
}

/// Handle `/config get <key>`.
///
/// Shows the current runtime value for a single config key. REPL caller: the
/// exit code is the shell's business only (#982).
pub fn handle_config_get(input: &str) {
    // The REPL session's own trust decision, the one `parse_args` applied (#1306).
    let trusted = crate::cli::is_trust_project();
    let _ = handle_config_get_status(input, crate::commands_dev::DoctorSurface::Repl, trusted);
}

/// [`handle_config_get`] plus the shell exit code (#982): 2 for a key that is
/// neither settable nor in the file (misuse, like `yoyo model <bad>`), or for
/// no key at all (#1154, like `yoyo skill show`), else 0. `surface` spells
/// the usage line, so the shell never reads `/config get` (#1155).
pub fn handle_config_get_status(
    input: &str,
    surface: crate::commands_dev::DoctorSurface,
    project_trusted: bool,
) -> i32 {
    let key = input
        .strip_prefix("/config get ")
        .or_else(|| input.strip_prefix("/config get"))
        .unwrap_or("")
        .trim();

    if key.is_empty() {
        eprint!("{}", crate::commands_config_get::config_get_usage(surface));
        return 2;
    }

    // Read from the detected config file
    let path = detect_loaded_config_path();
    let mut raw = String::new();
    let config = match path.as_ref() {
        Some(p) => match crate::non_regular_read::read_config_or_warn(p) {
            Some(content) => {
                raw = content.clone();
                // #1184: a file that is not TOML is refused, not read as guesses.
                if let Some(msg) =
                    crate::config::toml_parse_error(&p.display().to_string(), &content)
                {
                    eprintln!("{RED}error:{RESET} {msg}");
                    return crate::config::CONFIG_SYNTAX_REFUSAL_EXIT;
                }
                crate::config_unknown_keys::warn_unknown_config_keys_once(
                    &p.display().to_string(),
                    &content,
                );
                crate::cli::parse_config_file(&content)
            }
            None => std::collections::HashMap::new(),
        },
        None => std::collections::HashMap::new(),
    };
    let source = path
        .as_ref()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|| "defaults".to_string());
    let run = crate::commands_config_get::run_view(&config, &raw, path.as_deref(), project_trusted);
    let (code, text) =
        crate::commands_config_get::config_get_report_for_run(key, &config, &run, &source);
    print!("{text}");
    if code == 0 {
        print!(
            "{}",
            crate::commands_config_get::shadowed_key_note_on_disk(key, &config, path.as_deref())
        );
    }
    code
}

/// Helper: comma-separated list of settable key names.
pub(crate) fn settable_keys_list() -> String {
    crate::config::SETTABLE_KEYS
        .iter()
        .map(|(k, _)| *k)
        .collect::<Vec<_>>()
        .join(", ")
}

// ── /hooks ───────────────────────────────────────────────────────────────

pub fn handle_hooks(hooks: &[crate::hooks::ShellHook]) {
    if hooks.is_empty() {
        println!("{DIM}  No hooks configured.");
        println!();
        println!("  Add hooks to .yoyo.toml:");
        println!();
        // The phase list is DERIVED from `HookPhase::ALL` (see
        // `hooks::hook_phase_teaching_lines`) rather than written here: this
        // block used to hand-write a `pre`/`post` pair, so the one user who
        // needs the teaching text — the user with nothing configured — was told
        // the surface was two phases wide after Day 202 made it three.
        for line in crate::hooks::hook_phase_teaching_lines() {
            println!("{line}");
        }
        println!("{RESET}");
        return;
    }

    println!("{DIM}  Active hooks ({}):", hooks.len());
    println!();
    for hook in hooks {
        let phase = hook.phase.as_str();
        println!(
            "    {BOLD}{}{RESET}{DIM}  ({}, pattern: {})",
            hook.name, phase, hook.tool_pattern
        );
        println!("      command: {}", hook.command);
        if let Some(m) = crate::cd_hooks::hooks_listing_marker(crate::cd_hooks::is_suspended(hook))
        {
            println!("      {m}");
        }
    }
    println!("{RESET}");
}

// ── /permissions ─────────────────────────────────────────────────────────

pub fn handle_permissions(
    auto_approve: bool,
    permissions: &crate::cli::PermissionConfig,
    dir_restrictions: &crate::cli::DirectoryRestrictions,
) {
    // The /cd-applied lists are live policy too (#869): reading only the
    // launch-time config printed "none (full filesystem access)" over a fence.
    let report = crate::commands_permissions::permissions_report(
        auto_approve,
        permissions,
        dir_restrictions,
        &crate::commands_permissions::snapshot(&crate::cd_deny::cd_added_deny_handle()),
        &crate::commands_permissions::snapshot(&crate::cd_config_note::cd_denied_dirs_handle()),
        &crate::commands_permissions::snapshot(&crate::cd_config_note::cd_allowed_dirs_handle()),
        &crate::cd_allow::suspended_snapshot(),
    );
    print!("{report}");
}

/// The complete argument vocabulary of `/teach` — mirrors the `"on"`/`"off"` arms of
/// [`handle_teach`] and nothing else. Read by `dispatch_near_miss` so the multi-token CLI
/// guard refuses `yoyo teach on` for free instead of spending a billed LLM turn (#886).
pub const TEACH_ARGS: &[&str] = &["on", "off"];

/// Toggle teach mode on/off. When active, yoyo explains its reasoning as it works.
pub fn handle_teach(input: &str) {
    let arg = input.strip_prefix("/teach").unwrap_or("").trim();
    match arg {
        "on" => {
            set_teach_mode(true);
            println!("{GREEN}  🎓 Teach mode enabled — yoyo will explain its reasoning as it works{RESET}\n");
        }
        "off" => {
            set_teach_mode(false);
            println!("{DIM}  Teach mode disabled{RESET}\n");
        }
        "" => {
            // Toggle
            let new_state = !is_teach_mode();
            set_teach_mode(new_state);
            if new_state {
                println!("{GREEN}  🎓 Teach mode enabled — yoyo will explain its reasoning as it works{RESET}\n");
            } else {
                println!("{DIM}  Teach mode disabled{RESET}\n");
            }
        }
        _ => {
            println!("{DIM}  usage: /teach [on|off]");
            println!("  Toggle teach mode. When active, yoyo explains its reasoning as it works.{RESET}\n");
        }
    }
}

// ── Effort level command ──

/// Handle the `/effort` REPL command.
pub fn handle_effort(input: &str) {
    use crate::cli_config::{effort_level, set_effort_level, EffortLevel};

    let arg = input.strip_prefix("/effort").unwrap_or("").trim();
    if arg.is_empty() {
        let level = effort_level();
        let icon = match level {
            EffortLevel::Low => "⚡",
            EffortLevel::Medium => "⚖️",
            EffortLevel::High => "🔬",
        };
        println!("{BOLD}  {icon} Effort level: {}{RESET}\n", level.label());
        return;
    }
    match arg {
        "low" | "lo" | "l" => {
            set_effort_level(EffortLevel::Low);
            println!("{GREEN}  ⚡ Effort: low{RESET} — concise answers, skip deep analysis\n");
        }
        "medium" | "med" | "m" | "default" => {
            set_effort_level(EffortLevel::Medium);
            println!("{GREEN}  ⚖️  Effort: medium{RESET} — balanced (default)\n");
        }
        "high" | "hi" | "h" => {
            set_effort_level(EffortLevel::High);
            println!("{GREEN}  🔬 Effort: high{RESET} — thorough analysis, explore alternatives\n");
        }
        _ => {
            println!("{DIM}  usage: /effort [low|medium|high]");
            println!("  Set how much work yoyo puts into each response.");
            println!("    low    — concise, skip deep analysis");
            println!("    medium — balanced (default)");
            println!("    high   — thorough, explore alternatives{RESET}\n");
        }
    }
}

/// Build the `/mcp help` text. Extracted as a pure function so tests can
/// assert on its contents (e.g. to guard against the stale "coming soon"
/// string returning, or server-filesystem sneaking back in as the primary
/// example — it collides with yoyo's read_file/write_file builtins, so it is
/// connected under a prefix (`fs__read_file`, #1041) rather than as written).
pub(crate) fn mcp_help_text() -> String {
    // server-fetch is the primary example because it exposes a single `fetch`
    // tool that does NOT collide with any name in BUILTIN_TOOL_NAMES. Do not
    // replace with server-filesystem — see the Day 39 collision guard.
    let mut s = String::new();
    s.push_str("  MCP (Model Context Protocol) Server Configuration\n");
    s.push('\n');
    s.push_str("  Add MCP servers to .yoyo.toml or ~/.config/yoyo/config.toml:\n");
    s.push('\n');
    s.push_str("  # Structured format (recommended):\n");
    s.push_str("  [mcp_servers.fetch]\n");
    s.push_str("  command = \"npx\"\n");
    s.push_str("  args = [\"-y\", \"@modelcontextprotocol/server-fetch\"]\n");
    s.push('\n');
    s.push_str("  [mcp_servers.postgres]\n");
    s.push_str("  command = \"npx\"\n");
    s.push_str("  args = [\"-y\", \"@modelcontextprotocol/server-postgres\"]\n");
    s.push_str("  env = { DATABASE_URL = \"postgresql://localhost/mydb\" }\n");
    s.push('\n');
    s.push_str("  # Simple format (legacy):\n");
    s.push_str("  mcp = [\"npx -y @modelcontextprotocol/server-fetch\"]\n");
    s.push('\n');
    s.push_str("  Or pass via CLI:\n");
    s.push_str("  yoyo --mcp \"npx -y @modelcontextprotocol/server-fetch\"\n");
    s.push('\n');
    s.push_str("  Note: a server whose tool names collide with yoyo's builtins (e.g.\n");
    s.push_str("  @modelcontextprotocol/server-filesystem: read_file, write_file) is\n");
    s.push_str("  connected under a prefix: [mcp_servers.fs] gives fs__read_file, ...;\n");
    s.push_str("  a --mcp server gives mcp1__read_file, ... It is skipped only if even\n");
    s.push_str("  the prefixed names collide (two servers with the same name).\n");
    s.push('\n');
    s.push_str("  Subcommands:\n");
    s.push_str("    /mcp         List configured MCP servers\n");
    s.push_str("    /mcp list    List configured MCP servers\n");
    s.push_str("    /mcp help    Show this help\n");
    s
}

/// Build the "configured but not connected" status message shown by
/// `/mcp list` when servers are configured but zero managed to connect.
/// Pure function so tests can assert it never contains "coming soon" again.
pub(crate) fn mcp_not_connected_message(total: usize) -> String {
    let mut s = String::new();
    s.push_str(&format!(
        "  {total} server(s) configured but none connected.\n"
    ));
    s.push('\n');
    s.push_str("  Common causes:\n");
    s.push_str("    • Tool name collision that a prefix could not resolve. A server whose\n");
    s.push_str("      names collide with a builtin is connected under a prefix, but two\n");
    s.push_str("      servers with the same name collide even prefixed, and the second is\n");
    s.push_str("      skipped. Check stderr for a \"skipping this server\" warning.\n");
    s.push_str("    • Server failed to spawn (bad command path or args in your config).\n");
    s.push('\n');
    s.push_str("  See CLAUDE.md → \"MCP gotchas\" for the full list of reserved tool names.\n");
    s
}

/// The closed argument vocabulary of `/mcp` — the authority `handle_mcp` itself
/// reads to accept a subcommand and to print its usage line, and the vocabulary
/// `dispatch_near_miss` gates `yoyo mcp <sub>` on (#936 slice 2, Day 215).
/// Order is the usage order: `/mcp [list|help]`.
pub(crate) const MCP_SUBCOMMANDS: &[&str] = &["list", "help"];

/// Handle the `/mcp` command: list configured MCP servers and show help.
pub fn handle_mcp(
    input: &str,
    cli_servers: &[String],
    server_configs: &[crate::cli::McpServerConfig],
    mcp_count: u32,
) {
    let arg = input.strip_prefix("/mcp").unwrap_or("").trim();

    // `MCP_SUBCOMMANDS` is the accept set: anything outside it (and not empty,
    // which means `list`) is refused here, so the arms below cannot drift from
    // the vocabulary the shell-side near-miss guard reads.
    if !arg.is_empty() && !MCP_SUBCOMMANDS.contains(&arg) {
        println!("{DIM}  Unknown /mcp subcommand: {arg}");
        println!("  Usage: /mcp [{}]{RESET}\n", MCP_SUBCOMMANDS.join("|"));
        return;
    }

    match arg {
        "help" => {
            println!("{DIM}{}{RESET}", mcp_help_text());
        }
        "" | "list" => {
            // Non-draining read of a process-global in a display path — the same
            // shape, and the same reason, as `format::is_quiet()`. The
            // model-facing note has its own store precisely so this reader cannot
            // steal it (`agent_builder::external_server_report`).
            let report = crate::agent_builder::external_server_report();
            let text = mcp_list_text(
                cli_servers,
                server_configs,
                mcp_count,
                &report.mcp_failed,
                crate::format::is_plain_output(),
            );
            print!("{DIM}{text}{RESET}");
        }
        // Unreachable for any arg outside `MCP_SUBCOMMANDS` (refused above); a
        // member added to the const without an arm lands here and says so.
        _ => {
            println!("{DIM}  /mcp {arg}: no handler arm yet{RESET}\n");
        }
    }
}

#[cfg(test)]
#[path = "commands_config_tests.rs"]
mod commands_config_tests;
