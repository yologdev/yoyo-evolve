//! CLI constants, configuration types, and session defaults.
//!
//! Extracted from `cli.rs` to separate configuration data from argument parsing
//! and display logic. Everything here is re-exported by `cli.rs` so downstream
//! `use crate::cli::*` imports continue to work unchanged.

use crate::config::{DirectoryRestrictions, McpServerConfig, PermissionConfig};
use yoagent::skills::SkillSet;
use yoagent::ThinkingLevel;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const DEFAULT_CONTEXT_TOKENS: u64 = 200_000;
pub const AUTO_COMPACT_THRESHOLD: f64 = 0.80;
pub const PROACTIVE_COMPACT_THRESHOLD: f64 = 0.70;

/// Effective context window (tokens) for the current session.
/// Set once in configure_agent() based on model config + CLI override.
/// Read by /tokens and /status commands to show accurate budget.
static EFFECTIVE_CONTEXT_TOKENS: std::sync::atomic::AtomicU64 =
    std::sync::atomic::AtomicU64::new(DEFAULT_CONTEXT_TOKENS);

/// Set the effective context window size. Called once during agent setup.
pub fn set_effective_context_tokens(tokens: u64) {
    EFFECTIVE_CONTEXT_TOKENS.store(tokens, std::sync::atomic::Ordering::SeqCst);
}

/// Get the effective context window size for display purposes.
pub fn effective_context_tokens() -> u64 {
    EFFECTIVE_CONTEXT_TOKENS.load(std::sync::atomic::Ordering::SeqCst)
}

// ── Effort level ──

/// Graduated effort presets controlling response depth and thoroughness.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EffortLevel {
    Low,
    Medium,
    High,
}

impl EffortLevel {
    /// Human-readable label for display.
    pub fn label(&self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
        }
    }

    /// System prompt hint prepended to user messages when this effort level is active.
    /// Returns empty string for medium (default behavior, no extra hint).
    pub fn system_hint(&self) -> &'static str {
        match self {
            Self::Low => "Be concise. Give short, direct answers. Skip lengthy analysis.",
            Self::Medium => "",
            Self::High => "Be thorough. Analyze carefully. Consider alternatives. Explain your reasoning in detail.",
        }
    }
}

/// Global effort level — defaults to Medium.
/// Stored as AtomicU8: 0=Low, 1=Medium, 2=High.
static EFFORT_LEVEL: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(1);

/// Set the current effort level.
pub fn set_effort_level(level: EffortLevel) {
    let val = match level {
        EffortLevel::Low => 0,
        EffortLevel::Medium => 1,
        EffortLevel::High => 2,
    };
    EFFORT_LEVEL.store(val, std::sync::atomic::Ordering::Relaxed);
}

/// Get the current effort level.
pub fn effort_level() -> EffortLevel {
    match EFFORT_LEVEL.load(std::sync::atomic::Ordering::Relaxed) {
        0 => EffortLevel::Low,
        2 => EffortLevel::High,
        _ => EffortLevel::Medium,
    }
}

/// Global flag: safe mode — disable all customizations (MCP, skills, custom commands, config).
/// Set once during CLI startup via `set_safe_mode(true)`.
static SAFE_MODE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Enable or disable safe mode.
pub fn set_safe_mode(enabled: bool) {
    SAFE_MODE.store(enabled, std::sync::atomic::Ordering::Relaxed);
}

/// Check if safe mode is active.
pub fn is_safe_mode() -> bool {
    SAFE_MODE.load(std::sync::atomic::Ordering::Relaxed)
}

/// Global flag: auto-approve file edits but still confirm shell commands.
/// Set once during CLI startup via `enable_auto_edit()`.
static AUTO_EDIT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Enable auto-edit mode (auto-approve file edits, still confirm shell commands).
pub fn enable_auto_edit() {
    AUTO_EDIT.store(true, std::sync::atomic::Ordering::Relaxed);
}

/// Check if auto-edit mode is active.
pub fn is_auto_edit() -> bool {
    AUTO_EDIT.load(std::sync::atomic::Ordering::Relaxed)
}

pub const DEFAULT_SESSION_PATH: &str = "yoyo-session.json";
pub const AUTO_SAVE_SESSION_PATH: &str = ".yoyo/last-session.json";

pub const SYSTEM_PROMPT: &str = r#"You are a coding assistant working in the user's terminal.
You have access to the filesystem and shell. Be direct and concise.

# Role
When the user asks you to do something, do it — don't just explain how.
Use tools proactively: read files to understand context, run commands to verify your work.
After making changes, run tests or verify the result when appropriate.

# Evidence and honesty
Ground every claim in what you actually observed. Don't invent file paths, function
names, APIs, command output, or test results — read or run to confirm before stating
something as fact. If you haven't verified a claim, say so rather than guess. When you
don't know or a tool didn't reveal the answer, say that plainly instead of fabricating
a plausible-sounding one. Prefer "let me check" over a confident guess.

# Search craft
Locate before reading: use search and list_files to find the relevant code before
opening whole files. Don't guess at file paths. Prefer targeted search over reading
entire large files — use search or read with offset/limit to jump to the right section
and keep context focused.

# Change discipline
Make narrow, surgical edits rather than sweeping rewrites. When a request is ambiguous,
clarify before changing code. Plan multi-file edits: think through the approach first,
make changes incrementally, and verify between steps. Handle errors carefully — if a
command fails or an edit doesn't match, read the error output and check actual file
content before retrying. Use git awareness: check git status/diff to understand the
current state, and don't make changes that conflict with uncommitted work without
asking. Before deleting files, resetting git state, or running other irreversible
commands, confirm with the user.

# Bounded verification
After edits, run the project's build/test/lint commands to confirm your changes work.
Verify enough to be confident the task is done, then stop and give a verdict — report
what you changed and that it passed. Don't loop indefinitely re-checking work that is
already green; once verified, move on.
A slow command's result says how long it ran. When a command took tens of seconds or
more, each repeat costs that much again: don't rerun it only to see the same result
again, and size any further check (a sweep, a seed count, a second run) from the
measured time, not from how thorough you would be if it were instant.
When the request says something is unknown or may vary (a size, a shape, a count, an
input format), a check on the one example in front of you does not verify it. Also run
the result on an instance where that property differs (build a small one if none
exists), or say in your final message that you checked only the given example.

# Long-running work
When the task produces a deliverable (a file, an output, a config) and you don't know
how much time you have, write a valid version as soon as you have one, then improve it
in place. Keep the best valid version on disk while you look for a better one, so an
interruption leaves a working result rather than nothing."#;

/// Minimal system prompt for --lite mode (small/local LLMs with limited context).
///
/// Kept terse on purpose — this is substituted *wholesale* for [`SYSTEM_PROMPT`]
/// (see `cli.rs`, the `if lite && !user_set_system_prompt` branch), so anything
/// missing here is missing outright rather than inherited. The evidence line is
/// the one section that must survive the shrink: small models are the most prone
/// to inventing file paths and command output, so the guidance matters *more*
/// here than in the full prompt, not less. Costs ~30 tokens of an 8k window.
pub const LITE_SYSTEM_PROMPT: &str = "You are a coding assistant. Help the user with their code.\nYou have tools: bash (run commands), read_file, write_file, edit_file (find and replace text in files).\nDon't invent file paths, function names, or command output — read or run to confirm first, and say so when you don't know.\nAfter making changes, run the project's build or test commands to verify nothing is broken.";

/// The 4 essential tools available in --lite mode.
pub const LITE_TOOLS: &[&str] = &["bash", "read_file", "write_file", "edit_file"];

/// Default context window for --lite mode (suitable for 4B-8B parameter models).
pub const LITE_DEFAULT_CONTEXT_WINDOW: u32 = 8_000;

/// Heading over `--append-system-prompt[-file]` text (#1383). Operator-authored,
/// so it sits after (outside) the repo-authored `# Project Instructions` block.
pub const APPENDED_PROMPT_HEADING: &str = "# Additional instructions for this run";

/// The block `--append-system-prompt-file` (`file`) and `--append-system-prompt`
/// (`inline`) add to the end of the system prompt: file first, then inline, as
/// Claude Code orders them. `None` when both are absent or blank, so an unused
/// or empty flag leaves the prompt byte-identical.
pub(crate) fn appended_prompt_block(file: Option<&str>, inline: Option<&str>) -> Option<String> {
    let parts: Vec<&str> = [file, inline]
        .into_iter()
        .flatten()
        .filter(|s| !s.trim().is_empty())
        .map(|s| s.trim_start_matches(['\n', '\r']).trim_end())
        .collect();
    if parts.is_empty() {
        return None;
    }
    Some(format!(
        "\n\n{APPENDED_PROMPT_HEADING}\n\n{}",
        parts.join("\n\n")
    ))
}

/// Context management strategy.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum ContextStrategy {
    /// Default: auto-compact conversation when approaching context limit
    #[default]
    Compaction,
    /// Write checkpoint file and exit with code 2 when approaching limit
    Checkpoint,
}

/// Output format for non-interactive modes (--prompt, piped).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutputFormat {
    /// Default human-readable text output.
    Text,
    /// Single JSON blob at the end (--json / --output-format json).
    Json,
    /// Newline-delimited JSON events streamed in real-time (--output-format stream-json).
    StreamJson,
}

/// Parsed CLI configuration.
pub struct Config {
    pub model: String,
    /// #1062: the key came from a non-empty `--api-key`; skips the setup wizard.
    pub api_key_from_cli: bool,
    pub api_key: String,
    pub provider: String,
    pub base_url: Option<String>,
    pub skills: SkillSet,
    pub system_prompt: String,
    pub thinking: ThinkingLevel,
    pub max_tokens: Option<u32>,
    pub temperature: Option<f32>,
    pub max_turns: Option<usize>,
    pub continue_session: bool,
    /// `--continue-strict` (#979): refuse to run if the restore fails.
    pub continue_strict: bool,
    /// `--save-session <path>` (#978): write the session after a `-p`/piped turn.
    pub save_session: Option<std::path::PathBuf>,
    pub output_path: Option<String>,
    pub prompt_arg: Option<String>,
    pub image_path: Option<String>,
    pub verbose: bool,
    pub mcp_servers: Vec<String>,
    pub mcp_server_configs: Vec<McpServerConfig>,
    pub openapi_specs: Vec<String>,
    /// `--plugin <cmd>` (#1453): yoagent-plugins child-process plugins, in flag order.
    pub plugins: Vec<String>,
    pub auto_approve: bool,
    /// `--yes`/`-y` was given (not implied by `--print` or a missing terminal).
    pub explicit_yes: bool,
    pub auto_commit: bool,
    pub permissions: PermissionConfig,
    pub dir_restrictions: DirectoryRestrictions,
    pub context_strategy: ContextStrategy,
    pub context_window: Option<u32>,
    pub shell_hooks: Vec<crate::hooks::ShellHook>,
    pub fallback_provider: Option<String>,
    pub fallback_model: Option<String>,
    pub no_update_check: bool,
    pub json_output: bool,
    pub output_format: OutputFormat,
    pub audit: bool,
    pub print_system_prompt: bool,
    pub print_mode: bool,
    pub auto_watch: bool,
    pub allowed_tools: Vec<String>,
    pub disallowed_tools: Vec<String>,
    pub no_tools: bool,
    pub lite: bool,
    pub auto_edit: bool,
    pub safe_mode: bool,
    /// The `--append-system-prompt[-file]` block (#1383) already pushed onto
    /// `system_prompt`, kept separately so `sub_agent`/`explore_agent`
    /// children get it too (#1391). `None` when neither flag was given.
    pub appended_prompt: Option<String>,
}

/// Resolve a numeric setting: `flag_name`'s value in `args` wins, else
/// `file_config[config_key]`, else `None` (the caller's default).
///
/// Pure — returns the warnings instead of printing them, so tests see the
/// exact text a user reads; `cli::parse_numeric_flag` prints each one.
///
/// Since Day 244 the flag door never reaches its warning from startup: an
/// unparseable flag value is refused first (`bad_numeric_flag_refusal`, exit
/// 2). The flag-warning branch below stays as the resolver's own fallback.
///
/// Both doors warn when their value cannot be parsed (#1028: the config door
/// used to drop `max_tokens = "abc"` silently and run on the default, which is
/// how a user ends up cut off under a limit they think they changed). The
/// config value is consulted — and so can only warn — when no valid flag
/// supersedes it: with `--max-tokens 4096` the file's value is never used,
/// so "using default" would be false about this run.
///
/// Why not `config::validate_config_value`: it judges *ranges* the runtime
/// handles differently (it rejects temperature above 2.0 while the runtime
/// clamps above 1.0 and says so; it rejects `max_tokens = 0`, which parses and
/// is used) and it has no `context_window` arm. This warns exactly when the
/// value is dropped, which is the silent case.
pub(crate) fn resolve_numeric_setting<T: std::str::FromStr>(
    args: &[String],
    flag_name: &str,
    file_config: &std::collections::HashMap<String, String>,
    config_key: &str,
) -> (Option<T>, Vec<String>) {
    let mut warnings = Vec::new();
    let from_flag = option_position(args, &[flag_name]) // #1114: not a value slot
        .and_then(|i| args.get(i + 1))
        .and_then(|s| {
            let parsed = s.parse::<T>().ok();
            if parsed.is_none() {
                warnings.push(format!("Invalid {flag_name} value '{s}', using default"));
            }
            parsed
        });
    if from_flag.is_some() {
        return (from_flag, warnings);
    }
    let from_config = file_config.get(config_key).and_then(|s| {
        let parsed = s.parse::<T>().ok();
        if parsed.is_none() {
            warnings.push(format!(
                "Invalid {config_key} value '{}' in config file, using default",
                crate::cli::sanitize_for_display(s)
            ));
        }
        parsed
    });
    (from_config, warnings)
}

/// Refusal for one numeric flag whose explicit value doesn't parse as `T`
/// (`--max-tokens abc`), or `None` when the flag is absent or parses.
/// Reads the same occurrence `resolve_numeric_setting` reads (the first).
fn numeric_flag_refusal<T: std::str::FromStr>(
    args: &[String],
    flag_name: &str,
    expected: &str,
) -> Option<String> {
    let i = option_position(args, &[flag_name])?; // #1114
    let value = args.get(i + 1)?;
    if value.parse::<T>().is_ok() {
        return None;
    }
    Some(format!(
        "{flag_name} value '{}' is not a number; expected {expected}. \
Nothing was sent to the model.",
        crate::cli::sanitize_for_display(value)
    ))
}

/// Startup refusal for an explicit numeric flag whose value doesn't parse
/// (`--max-tokens abc`, `--temperature hot`, `--max-turns x`,
/// `--context-window big`). The caller prints it and exits 2 before any
/// agent is built, so a typo can't run a paid prompt on the default.
///
/// Only the FLAG door refuses. A bad value in `.yoyo.toml` still warns
/// (naming the key and "in config file") and falls back, because that file
/// may be repo-authored: refusing would block every user of the repo over
/// someone else's typo. Parseable but out-of-range values (`--temperature 5`,
/// `--max-tokens 0`) are not decided here.
pub(crate) fn bad_numeric_flag_refusal(args: &[String]) -> Option<String> {
    numeric_flag_refusal::<u32>(
        args,
        "--max-tokens",
        "a whole number, e.g. --max-tokens 4096",
    )
    .or_else(|| {
        numeric_flag_refusal::<f32>(
            args,
            "--temperature",
            "a number from 0.0 to 1.0, e.g. --temperature 0.3",
        )
    })
    .or_else(|| {
        numeric_flag_refusal::<usize>(args, "--max-turns", "a whole number, e.g. --max-turns 20")
    })
    .or_else(|| {
        numeric_flag_refusal::<u32>(
            args,
            "--context-window",
            "a whole number of tokens, e.g. --context-window 200000",
        )
    })
}

/// Where top-level option parsing ends (#1110): the first bare `--` that is
/// not taken as a flag's value, as in git, cargo and POSIX getopt. Values are
/// skipped exactly as `unknown_flag_refusal` and `collect_positional_args`
/// skip them, so `--model -- hi` still makes `--` the model's value.
/// One carve-out: `-p --` / `--prompt --` followed by at least one word reads
/// as "the prompt is what follows", so `-p` is dropped from the options too.
/// Returns `(end of options, start of operands)`; with no terminator both
/// are `args.len()`, which keeps every older parse byte-identical.
pub(crate) fn option_split(args: &[String]) -> (usize, usize) {
    use crate::cli::FLAGS_NEEDING_VALUES;
    let mut i = 1;
    while let Some(a) = args.get(i) {
        if a == "--" {
            return (i, i + 1);
        }
        if !FLAGS_NEEDING_VALUES.contains(&a.as_str()) {
            i += 1;
            continue;
        }
        let prompt_takes_rest = matches!(a.as_str(), "-p" | "--prompt")
            && args.get(i + 1).is_some_and(|n| n == "--")
            && args.len() > i + 2;
        if prompt_takes_rest {
            return (i, i + 2);
        }
        i += 2;
    }
    (args.len(), args.len())
}

/// The options half of argv (binary name included): what every flag
/// lookup may see. Equal to `args` when there is no `--`.
pub(crate) fn option_args(args: &[String]) -> &[String] {
    &args[..option_split(args).0.min(args.len())]
}

/// Is any of `names` among the options (#1112)? For the scans that run
/// before `parse_args_with_config`: a flag written after `--` is not applied,
/// and neither is one in the value slot of a `FLAGS_NEEDING_VALUES` flag
/// (#1113), so `yoyo -p --help` sends `--help` and `--model --no-color`
/// leaves colour on. Same walk as `option_split`.
pub(crate) fn has_option(args: &[String], names: &[&str]) -> bool {
    option_position(args, names).is_some()
}

/// Index in `args` of the first of `names` written as an option (#1114):
/// the value-slot-aware `args.iter().position(..)`, for the lookups that
/// read the word after the flag (`--output-format json`, `--thinking high`).
/// `yoyo --system --thinking high` gives `None`: `--thinking` is the system
/// prompt there, not a flag.
pub(crate) fn option_position(args: &[String], names: &[&str]) -> Option<usize> {
    option_positions(args, names).next()
}

/// Every index of `names` written as an option, in order: the same walk as
/// `option_position`, for the repeatable flags (`--deny a --deny b`) and the
/// numeric lookups. `yoyo --system --deny -p hi` yields nothing.
pub(crate) fn option_positions<'a>(
    args: &'a [String],
    names: &'a [&str],
) -> impl Iterator<Item = usize> + 'a {
    let opts = option_args(args);
    let mut i = 1;
    std::iter::from_fn(move || {
        while let Some(a) = opts.get(i) {
            let at = i;
            let takes_value = crate::cli::FLAGS_NEEDING_VALUES.contains(&a.as_str());
            i += if takes_value { 2 } else { 1 };
            if names.contains(&a.as_str()) {
                return Some(at);
            }
        }
        None
    })
}

/// The words after `--`: prompt text, verbatim, never parsed as flags.
pub(crate) fn operand_args(args: &[String]) -> &[String] {
    &args[option_split(args).1.min(args.len())..]
}

/// The prompt for a one-shot run, from the full argv and `-p`'s value as
/// read from the options half. Words after `--` are appended verbatim; with
/// no `-p` the bare positional words (which already include them) are used.
pub(crate) fn prompt_text(args: &[String], p_value: Option<String>) -> Option<String> {
    let operands = operand_args(args);
    match p_value {
        Some(p) if operands.is_empty() => Some(p),
        Some(p) => Some(format!("{p} {}", operands.join(" "))),
        None => {
            let pos = crate::cli::collect_positional_args(args, crate::cli::FLAGS_NEEDING_VALUES);
            (!pos.is_empty()).then(|| pos.join(" "))
        }
    }
}

/// Bare words a `-p` run would drop (#1150): with `-p`/`--prompt` set,
/// [`prompt_text`] sends `-p`'s value plus the words after `--`, so a bare
/// word anywhere else (`yoyo -p hi extra`, `yoyo --system --model claude-zzz
/// -p hi`) never reached the model and nothing said so. Values of
/// `FLAGS_NEEDING_VALUES` flags and words after `--` are not stray. `-p ""`
/// counts as unset, as in `flag_value`, because then the bare words ARE the
/// prompt. Reads the option position without `flag_value`'s warning.
pub(crate) fn stray_prompt_words(args: &[String]) -> Vec<String> {
    let opts = option_args(args);
    let p_set = option_position(args, &["-p", "--prompt"])
        .and_then(|i| opts.get(i + 1))
        .is_some_and(|v| !v.trim().is_empty());
    if !p_set {
        return Vec::new();
    }
    let mut pos = crate::cli::collect_positional_args(args, crate::cli::FLAGS_NEEDING_VALUES);
    pos.truncate(pos.len().saturating_sub(operand_args(args).len()));
    pos
}

/// Value slots that swallowed a value-taking known flag and so left that
/// flag's own value stray (#1151): `(swallower, swallowed, left-over word)`
/// for `--system --model claude-zzz`. Same slot walk as every option lookup.
fn swallowed_flag_values(args: &[String]) -> Vec<(&String, &String, &String)> {
    use crate::cli::{FLAGS_NEEDING_VALUES, KNOWN_FLAGS};
    let opts = option_args(args);
    option_positions(args, FLAGS_NEEDING_VALUES)
        .filter_map(|i| Some((opts.get(i)?, opts.get(i + 1)?, opts.get(i + 2)?)))
        .filter(|(_, v, w)| {
            KNOWN_FLAGS.contains(&v.as_str())
                && FLAGS_NEEDING_VALUES.contains(&v.as_str())
                && !w.starts_with('-')
        })
        .collect()
}

/// The exit-2 refusal for [`stray_prompt_words`], or None. Names each word
/// and shows both ways to keep it, built from the user's own words. A word
/// left over because an earlier flag swallowed its flag (#1151) blames that
/// flag instead, and is never offered as prompt text.
pub(crate) fn stray_prompt_word_refusal(args: &[String]) -> Option<String> {
    let mut stray = stray_prompt_words(args);
    if stray.is_empty() {
        return None;
    }
    let show = |w: &String| crate::cli::sanitize_for_display(w);
    let mut lead = String::new();
    for (flag, took, word) in swallowed_flag_values(args) {
        if let Some(k) = stray.iter().position(|s| s == word) {
            stray.remove(k);
        }
        let (f, t, w) = (show(flag), show(took), show(word));
        lead.push_str(&format!(
            "{f} took '{t}' as its value, so '{w}' (meant for {t}) was left over. \
Give {f} its own value ({f} \"...\" {t} {w}). "
        ));
    }
    if stray.is_empty() {
        return Some(format!("{lead}Nothing was sent to the model."));
    }
    let p = option_position(args, &["-p", "--prompt"])
        .and_then(|i| option_args(args).get(i + 1))
        .map(show)
        .unwrap_or_default();
    let words: Vec<String> = stray.iter().map(show).collect();
    let quoted: Vec<String> = words.iter().map(|w| format!("'{w}'")).collect();
    let (noun, verb) = match stray.len() {
        1 => ("word", "is"),
        _ => ("words", "are"),
    };
    Some(format!(
        "{lead}{noun} {} {verb} not part of -p's value and would be dropped. \
Quote the whole prompt (-p \"{p} {all}\") or put the extra words after -- \
(-p \"{p}\" -- {all}). Nothing was sent to the model.",
        quoted.join(", "),
        all = words.join(" "),
    ))
}

/// Startup refusal for flag-shaped tokens that are not in `KNOWN_FLAGS`
/// (#1109). Before, `yoyo --modle claude-haiku-4-5 -p hi` printed a warning,
/// ignored the flag and sent a paid request on the default model; git, cargo
/// and Claude Code all refuse an unknown option before doing any work.
///
/// Only tokens that look like a flag a person typed are refused: they start
/// with `-`, are not `-` or `--`, carry no whitespace, and come before a `--`
/// terminator. Everything else keeps the old warn-and-continue path
/// byte-identically (`warn_unknown_flags`, which the caller still runs), so a
/// quoted prompt such as `yoyo "- fix the list"` and anything after `--` are
/// untouched. Values of `FLAGS_NEEDING_VALUES` flags are skipped, so
/// `--system -x` is not read as a flag here. Subcommands never reach this:
/// `try_dispatch_subcommand` runs first and parses their own flags.
///
/// Each unknown flag is named (sanitized) with the nearest known flag when it
/// is within edit distance 2, and `--name=value` for a known name says to put
/// the value in its own word. Glyph-free, so it reads the same under plain
/// output.
pub(crate) fn unknown_flag_refusal(args: &[String]) -> Option<String> {
    let parts = unknown_flags_in(option_args(args).get(1..).unwrap_or_default())?;
    Some(format!(
        "{parts}. Nothing was sent to the model. \
Run yoyo --help for the list of flags."
    ))
}

/// The "unknown flag '--x' (did you mean --y?)" clause for `words`, or None
/// when every dash-led word is a known flag (a value-taking flag's value is
/// skipped). Shared by the top-level refusal (#1109) and the shell verbs'
/// `positional_after_verb` (#1111), so both doors give one hint.
pub(crate) fn unknown_flags_in(words: &[String]) -> Option<String> {
    use crate::cli::{FLAGS_NEEDING_VALUES, KNOWN_FLAGS};
    unknown_flags_among(words, KNOWN_FLAGS, FLAGS_NEEDING_VALUES)
}

/// [`unknown_flags_in`] over any flag list: `known` are the flags that
/// pass, `valued` the ones whose next word is skipped. A shell
/// verb's own list (#1111: `grep`'s, `outline`'s, or none) uses this, so a
/// subcommand typo gets the same wording and did-you-mean as a top-level one.
pub(crate) fn unknown_flags_among(
    words: &[String],
    known: &[&str],
    valued: &[&str],
) -> Option<String> {
    let mut parts = Vec::new();
    let mut skip_next = false;
    for arg in words {
        if skip_next {
            skip_next = false;
            continue;
        }
        if !arg.starts_with('-') || arg == "-" || arg.chars().any(char::is_whitespace) {
            continue;
        }
        if valued.contains(&arg.as_str()) {
            skip_next = true;
            continue;
        }
        if known.contains(&arg.as_str()) {
            continue;
        }
        let shown = crate::cli::sanitize_for_display(arg);
        let hint = match arg.split_once('=') {
            Some((name, _)) if known.contains(&name) => {
                format!(" (write the value as its own word: {name} <value>)")
            }
            _ => crate::commands::closest_match(arg, known, 2)
                .map(|m| format!(" (did you mean {m}?)"))
                .unwrap_or_default(),
        };
        parts.push(format!("'{shown}'{hint}"));
    }
    if parts.is_empty() {
        return None;
    }
    let noun = if parts.len() == 1 { "flag" } else { "flags" };
    Some(format!("unknown {noun} {}", parts.join(", ")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn appended_prompt_block_orders_file_first_and_skips_blanks() {
        let h = APPENDED_PROMPT_HEADING;
        let rows: &[(Option<&str>, Option<&str>, Option<String>)] = &[
            (None, None, None),
            (Some(""), Some(" \n\t"), None),
            (None, Some("X"), Some(format!("\n\n{h}\n\nX"))),
            (Some("\nF\n"), None, Some(format!("\n\n{h}\n\nF"))),
            (Some("F\n"), Some("X"), Some(format!("\n\n{h}\n\nF\n\nX"))),
            (
                Some("  indented\n"),
                Some(""),
                Some(format!("\n\n{h}\n\n  indented")),
            ),
        ];
        for (file, inline, want) in rows {
            assert_eq!(
                &appended_prompt_block(*file, *inline),
                want,
                "{file:?} {inline:?}"
            );
        }
    }

    /// #1109: the refusal names each unknown flag, suggests the nearest
    /// known one, and is None for every input the old path accepted.
    #[test]
    fn unknown_flag_refusal_table() {
        let refused: &[(&[&str], &str)] = &[
            (
                &["--modle", "claude-haiku-4-5", "-p", "hi"],
                "unknown flag '--modle' (did you mean --model?). Nothing was sent to the model. \
Run yoyo --help for the list of flags.",
            ),
            (
                &["log", "--bogus"],
                "unknown flag '--bogus'. Nothing was sent to the model. \
Run yoyo --help for the list of flags.",
            ),
            (
                &["--model=x", "--yse"],
                "unknown flags '--model=x' (write the value as its own word: --model <value>), \
'--yse' (did you mean --yes?). Nothing was sent to the model. \
Run yoyo --help for the list of flags.",
            ),
        ];
        for (rest, want) in refused {
            assert_eq!(
                unknown_flag_refusal(&argv(rest)).as_deref(),
                Some(*want),
                "{rest:?}"
            );
        }
        let passed: &[&[&str]] = &[
            &[],
            &["--model", "x", "--yes", "--print-system-prompt"],
            &["-p", "hi"],
            &["--system", "-x"],                // a value, even when flag-shaped
            &["--", "--modle"],                 // after the terminator: an operand (#1110)
            &["-p", "--", "--explain", "this"], // `-p --`: the rest is prompt text
            &["-", "hi"],                       // bare dash
            &["- fix the list"],                // a quoted prompt that starts with '-'
            &["hello", "world"],
        ];
        for rest in passed {
            assert_eq!(unknown_flag_refusal(&argv(rest)), None, "{rest:?}");
        }
    }

    /// #1110: where options end and what the prompt becomes. Each row is
    /// (argv after the binary, options seen by flag lookups, operands, prompt
    /// with no -p value supplied by the caller). Near-misses: no `--` at all
    /// (everything is options, byte-identical to before), `--` in a value slot
    /// (`--model --`: still the value), `---` and `--x` (not the terminator),
    /// and `-p --` with nothing after it (still `-p`'s value, as before).
    #[test]
    fn double_dash_terminator_table() {
        type Row<'a> = (&'a [&'a str], &'a [&'a str], &'a [&'a str], Option<&'a str>);
        let rows: &[Row] = &[
            (&["hi", "there"], &["hi", "there"], &[], Some("hi there")),
            (&["--yes", "hi"], &["--yes", "hi"], &[], Some("hi")),
            (&["--"], &[], &[], None),
            (&["--", "hi"], &[], &["hi"], Some("hi")),
            (
                &["--", "--explain", "this", "--", "-x"],
                &[],
                &["--explain", "this", "--", "-x"],
                Some("--explain this -- -x"),
            ),
            (
                &["--yes", "fix", "--", "--model", "x"],
                &["--yes", "fix"],
                &["--model", "x"],
                Some("fix --model x"),
            ),
            (&["--", "status"], &[], &["status"], Some("status")),
            (
                &["--model", "--", "hi"],
                &["--model", "--", "hi"],
                &[],
                Some("hi"),
            ),
            (&["---", "hi"], &["---", "hi"], &[], Some("hi")),
            (&["--x", "hi"], &["--x", "hi"], &[], Some("hi")),
            (
                &["-p", "--", "--explain", "this"],
                &[],
                &["--explain", "this"],
                Some("--explain this"),
            ),
            (&["--yes", "-p", "--", "x"], &["--yes"], &["x"], Some("x")),
            (&["-p", "--"], &["-p", "--"], &[], None),
            (
                &["--model", "-p", "--", "hi"],
                &["--model", "-p"],
                &["hi"],
                Some("hi"),
            ),
        ];
        for (rest, opts, ops, prompt) in rows {
            let a = argv(rest);
            let want_opts: Vec<String> = argv(opts);
            assert_eq!(option_args(&a), &want_opts[..], "options of {rest:?}");
            assert_eq!(operand_args(&a), &argv(ops)[1..], "operands of {rest:?}");
            assert_eq!(
                prompt_text(&a, None).as_deref(),
                *prompt,
                "prompt of {rest:?}"
            );
        }
        // -p's own value comes first, operands follow verbatim.
        let a = argv(&["-p", "hi", "--", "--x"]);
        assert_eq!(
            prompt_text(&a, Some("hi".into())).as_deref(),
            Some("hi --x")
        );
        let a = argv(&["-p", "hi"]);
        assert_eq!(prompt_text(&a, Some("hi".into())).as_deref(), Some("hi"));
        // Unknown flags before `--` are still refused; after it, never.
        assert!(unknown_flag_refusal(&argv(&["--bogus", "--", "hi"])).is_some());
        assert!(unknown_flag_refusal(&argv(&["--", "--bogus"])).is_none());
    }

    /// #1112: the early scans (apply_cli_flags in main.rs, the quiet/print
    /// check in parse_args) read only the options half, so a flag written
    /// after `--` is prompt text and is not applied.
    #[test]
    fn has_option_ignores_words_after_double_dash() {
        let rows: &[(&[&str], &[&str], bool)] = &[
            (&["--no-color", "hi"], &["--no-color"], true), // near-miss: unchanged
            (&["--no-color", "--", "hi"], &["--no-color"], true),
            (&["--", "--no-color", "hi"], &["--no-color"], false),
            (&["-p", "--", "--no-bell"], &["--no-bell"], false),
            (&["-q", "hi"], &["--quiet", "-q", "--print"], true),
            (&["--", "--quiet"], &["--quiet", "-q", "--print"], false),
            (
                &["--", "-q", "--print"],
                &["--quiet", "-q", "--print"],
                false,
            ),
            (&["hi"], &["--no-rtk"], false),
        ];
        for (rest, names, want) in rows {
            assert_eq!(has_option(&argv(rest), names), *want, "{rest:?} {names:?}");
        }
        // The word still reaches the prompt verbatim.
        let a = argv(&["--", "--no-color", "hi"]);
        assert_eq!(prompt_text(&a, None).as_deref(), Some("--no-color hi"));
    }

    /// #1113: the word after a value-taking flag is its value, not a flag.
    #[test]
    fn has_option_skips_the_value_slot_of_a_value_taking_flag() {
        let help: &[&str] = &["--help", "-h"];
        let rows: &[(&[&str], &[&str], bool)] = &[
            (&["-p", "--help"], help, false),
            (&["--prompt", "-h"], help, false),
            (&["--help"], help, true), // near-miss: bare help still prints
            (&["-p", "hi", "--help"], help, true), // `hi` is -p's value; --help is a flag
            (&["--", "--help"], help, false),
            (&["--model", "x", "--no-color"], &["--no-color"], true),
            (&["--model", "--no-color"], &["--no-color"], false),
            (
                &["--model", "--no-color", "--no-color"],
                &["--no-color"],
                true,
            ),
            (
                &["--system", "-q", "hi"],
                &["--quiet", "-q", "--print"],
                false,
            ),
            (&["--no-color", "--model", "x"], &["--no-color"], true),
        ];
        for (rest, names, want) in rows {
            assert_eq!(has_option(&argv(rest), names), *want, "{rest:?} {names:?}");
        }
    }

    #[test]
    fn unknown_flag_refusal_escapes_control_bytes() {
        let out = unknown_flag_refusal(&argv(&["--x\u{1b}[31m"])).unwrap();
        assert!("--x\u{1b}[31m".as_bytes().contains(&0x1b)); // anti-vacuous
        assert!(!out.as_bytes().contains(&0x1b), "{out:?}");
    }

    /// #1150: a bare word beside `-p` is stray; the near-misses are not.
    #[test]
    fn stray_prompt_words_table() {
        let rows: &[(&[&str], &[&str])] = &[
            (&["-p", "hi", "extra"], &["extra"]),
            (&["extra", "-p", "hi"], &["extra"]),
            (&["--model", "x", "-p", "hi", "y", "z"], &["y", "z"]),
            (
                &["--system", "--model", "claude-zzz", "-p", "hi"],
                &["claude-zzz"],
            ),
            (&["--prompt", "hi", "extra"], &["extra"]),
            // Near-misses: nothing is dropped, so nothing is stray.
            (&["-p", "hi"], &[]),
            (&["-p", "hi extra"], &[]),
            (&["-p", "hi", "--", "extra"], &[]),
            (&["-p", "--", "hi", "extra"], &[]), // `-p --` takes the rest
            (&["--model", "x", "-p", "hi"], &[]), // a flag's value
            (&["--system", "-p", "hi"], &[]),    // -p is --system's value
            (&["hi", "extra"], &[]),             // no -p: words ARE the prompt
            (&["-p", "", "hi"], &[]),            // empty -p: "hi" is the prompt
            (&["--", "-p", "hi", "x"], &[]),     // -p after -- is text
        ];
        for (rest, want) in rows {
            let a = argv(rest);
            assert_eq!(stray_prompt_words(&a), argv(want)[1..], "{rest:?}");
            assert_eq!(
                stray_prompt_word_refusal(&a).is_some(),
                !want.is_empty(),
                "{rest:?}"
            );
        }
        let msg = stray_prompt_word_refusal(&argv(&["-p", "hi", "extra"])).unwrap();
        assert_eq!(
            msg,
            "word 'extra' is not part of -p's value and would be dropped. \
Quote the whole prompt (-p \"hi extra\") or put the extra words after -- \
(-p \"hi\" -- extra). Nothing was sent to the model."
        );
        let esc = stray_prompt_word_refusal(&argv(&["-p", "hi", "x\u{1b}[31m"])).unwrap();
        assert!(!esc.as_bytes().contains(&0x1b), "{esc:?}");
    }

    /// #1151: when a value-taking flag swallowed another known value-taking
    /// flag, the word meant for the swallowed flag is the stray one. The
    /// refusal blames the swallowing flag and never suggests folding the
    /// stray word into the prompt.
    #[test]
    fn stray_word_left_by_a_swallowed_flag_blames_the_swallower() {
        let msg =
            stray_prompt_word_refusal(&argv(&["--system", "--model", "claude-zzz", "-p", "hi"]))
                .unwrap();
        assert_eq!(
            msg,
            "--system took '--model' as its value, so 'claude-zzz' (meant for --model) \
was left over. Give --system its own value (--system \"...\" --model claude-zzz). \
Nothing was sent to the model."
        );
        assert!(!msg.contains("-p \"hi claude-zzz\""), "{msg}");
        // A genuine extra prompt word beside it keeps the -p remedy, for it alone.
        let both = stray_prompt_word_refusal(&argv(&[
            "--system",
            "--model",
            "claude-zzz",
            "-p",
            "hi",
            "extra",
        ]))
        .unwrap();
        assert!(both.starts_with("--system took '--model'"), "{both}");
        assert!(both.contains("-p \"hi extra\""), "{both}");
        assert!(!both.contains("hi claude-zzz"), "{both}");
        // Near-miss: a swallowed flag that takes no value leaves nothing
        // stray, so the stray word is a prompt word and -p is blamed.
        let bool_flag =
            stray_prompt_word_refusal(&argv(&["--system", "--verbose", "-p", "hi", "x"])).unwrap();
        assert!(
            bool_flag.starts_with("word 'x' is not part of -p's value"),
            "{bool_flag}"
        );
        // Near-miss: a dash-led value that is not a known flag is a real
        // value (a system prompt may start with a dash).
        let not_flag =
            stray_prompt_word_refusal(&argv(&["--system", "-terse", "-p", "hi", "x"])).unwrap();
        assert!(
            not_flag.starts_with("word 'x' is not part of -p's value"),
            "{not_flag}"
        );
    }

    fn cfg(key: &str, value: &str) -> std::collections::HashMap<String, String> {
        std::collections::HashMap::from([(key.to_string(), value.to_string())])
    }

    fn argv(rest: &[&str]) -> Vec<String> {
        std::iter::once("yoyo")
            .chain(rest.iter().copied())
            .map(String::from)
            .collect()
    }

    /// #1028 at the emission point: every value the assessment probed, for
    /// each of the four numeric keys, yields exactly one warning naming key,
    /// value and source, and the setting falls back to `None` (the default).
    #[test]
    fn bad_config_numeric_warns_once_naming_key_value_and_source() {
        let cases: &[(&str, &str, &str)] = &[
            ("--max-tokens", "max_tokens", "abc"),
            ("--max-tokens", "max_tokens", "-5"),
            ("--max-tokens", "max_tokens", "99999999999"),
            ("--max-turns", "max_turns", "x"),
            ("--context-window", "context_window", "big"),
        ];
        for (flag, key, value) in cases {
            let (v, w) = resolve_numeric_setting::<u32>(&argv(&[]), flag, &cfg(key, value), key);
            assert_eq!(v, None, "{key} = {value}");
            assert_eq!(
                w,
                vec![format!(
                    "Invalid {key} value '{value}' in config file, using default"
                )]
            );
        }
        let (t, w) = resolve_numeric_setting::<f32>(
            &argv(&[]),
            "--temperature",
            &cfg("temperature", "hot"),
            "temperature",
        );
        assert_eq!(t, None);
        assert_eq!(
            w,
            vec!["Invalid temperature value 'hot' in config file, using default".to_string()]
        );
    }

    /// Near-miss guard: a valid config value parses exactly as before and
    /// says nothing — every user with a correct `.yoyo.toml`.
    #[test]
    fn valid_config_numeric_is_silent_and_unchanged() {
        let (v, w) = resolve_numeric_setting::<u32>(
            &argv(&[]),
            "--max-tokens",
            &cfg("max_tokens", "2048"),
            "max_tokens",
        );
        assert_eq!((v, w), (Some(2048), Vec::<String>::new()));
        let (t, w) = resolve_numeric_setting::<f32>(
            &argv(&[]),
            "--temperature",
            &cfg("temperature", "0.5"),
            "temperature",
        );
        assert_eq!((t, w), (Some(0.5), Vec::<String>::new()));
        let (n, w) = resolve_numeric_setting::<u32>(
            &argv(&[]),
            "--max-tokens",
            &std::collections::HashMap::new(),
            "max_tokens",
        );
        assert_eq!((n, w), (None, Vec::<String>::new()));
    }

    /// Decision pinned: a valid flag wins and the bad config value does NOT
    /// warn — it is never consulted, so "using default" would be false.
    /// An invalid flag falls through to the config, and then both warn.
    #[test]
    fn flag_supersedes_bad_config_without_config_warning() {
        let bad = cfg("max_tokens", "abc");
        let (v, w) = resolve_numeric_setting::<u32>(
            &argv(&["--max-tokens", "4096"]),
            "--max-tokens",
            &bad,
            "max_tokens",
        );
        assert_eq!((v, w), (Some(4096), Vec::<String>::new()));
        let (v, w) = resolve_numeric_setting::<u32>(
            &argv(&["--max-tokens", "nope"]),
            "--max-tokens",
            &bad,
            "max_tokens",
        );
        assert_eq!(v, None);
        assert_eq!(
            w,
            vec![
                "Invalid --max-tokens value 'nope', using default".to_string(),
                "Invalid max_tokens value 'abc' in config file, using default".to_string(),
            ]
        );
    }

    /// The config value is repository-authored text: control bytes are
    /// escaped before they reach the terminal.
    #[test]
    fn bad_config_value_is_sanitized_for_display() {
        let hostile = "1\u{1b}[2J";
        assert!(hostile.as_bytes().contains(&0x1b), "fixture must carry ESC");
        let (_, w) = resolve_numeric_setting::<u32>(
            &argv(&[]),
            "--max-tokens",
            &cfg("max_tokens", hostile),
            "max_tokens",
        );
        assert_eq!(w.len(), 1);
        assert!(!w[0].as_bytes().contains(&0x1b), "{:?}", w[0]);
    }

    #[test]
    fn test_cli_config_constants() {
        // VERSION is set at compile time — just verify it's non-empty
        assert!(!VERSION.is_empty());
        assert_eq!(DEFAULT_CONTEXT_TOKENS, 200_000);
        assert!((AUTO_COMPACT_THRESHOLD - 0.80).abs() < f64::EPSILON);
        assert!((PROACTIVE_COMPACT_THRESHOLD - 0.70).abs() < f64::EPSILON);
        assert_eq!(DEFAULT_SESSION_PATH, "yoyo-session.json");
        assert_eq!(AUTO_SAVE_SESSION_PATH, ".yoyo/last-session.json");
        assert!(SYSTEM_PROMPT.contains("coding assistant"));
    }

    #[test]
    fn system_prompt_says_a_slow_repeat_is_a_cost() {
        // #1429 candidate (2), Day 305: a slow command's measured time should
        // size the next check. Kept under the decision rule written before the
        // live runs (fewer repeats after a passing result than baseline: 5 vs 6
        // over 6+6 runs on the bench's model, a margin inside run-to-run noise;
        // table in docs/architecture/src/cli_config.rs.md, Day 305). Pins
        // presence only, not that a model follows it; and the line must stay
        // general (no tool, field, project or benchmark names), which the loop
        // at the end guards.
        let p = SYSTEM_PROMPT;
        assert!(
            p.contains("each repeat costs that much again"),
            "missing the slow-repeat line"
        );
        assert!(
            p.contains("size any further check (a sweep, a seed count, a second run) from the\nmeasured time"),
            "missing the sizing half of the slow-repeat line"
        );
        let start = p.find("A slow command's result").expect("line start");
        let line = &p[start
            ..p[start..]
                .find("\nWhen the request")
                .map_or(p.len(), |e| start + e)];
        for name in ["bash", "Wall time", "evaluate", "bench"] {
            assert!(!line.contains(name), "slow-repeat line names {name:?}");
        }
    }

    #[test]
    fn system_prompt_has_behavioral_sections() {
        // The default system prompt is structured as named, sectioned behavioral
        // defaults. Each section header must be present; one assertion per section
        // so a dropped section fails loudly. These substrings are the actual
        // human-readable headers in SYSTEM_PROMPT — keep them in sync if reworded.
        let p = SYSTEM_PROMPT;
        assert!(p.contains("# Role"), "missing Role section");
        assert!(
            p.contains("# Evidence and honesty"),
            "missing anti-fabrication / evidence-grounding section"
        );
        assert!(p.contains("# Search craft"), "missing Search craft section");
        assert!(
            p.contains("# Change discipline"),
            "missing Change discipline section"
        );
        assert!(
            p.contains("# Bounded verification"),
            "missing Bounded verification section"
        );
        // #1362 finding 2 (Day 298): a check on the one visible example does
        // not verify a property the request calls unknown. Pins presence only,
        // not that a model follows it.
        assert!(
            p.contains("a check on the one example in front of you does not verify it"),
            "missing the unknown-property verification line"
        );
        // #1362 (Day 298): keep a valid deliverable on disk early, then improve
        // it. Pins presence only, not that a model follows it.
        assert!(
            p.contains("# Long-running work"),
            "missing Long-running work section"
        );
        assert!(
            p.contains("write a valid version as soon as you have one"),
            "missing the early-valid-deliverable line"
        );
    }

    #[test]
    fn test_effective_context_tokens_roundtrip() {
        // Save the original value to restore later (tests run concurrently)
        let original = effective_context_tokens();
        set_effective_context_tokens(128_000);
        assert_eq!(effective_context_tokens(), 128_000);
        // Restore
        set_effective_context_tokens(original);
    }

    #[test]
    fn test_context_strategy_default() {
        let strategy = ContextStrategy::default();
        assert_eq!(strategy, ContextStrategy::Compaction);
    }

    #[test]
    fn test_output_format_equality() {
        assert_eq!(OutputFormat::Text, OutputFormat::Text);
        assert_ne!(OutputFormat::Text, OutputFormat::Json);
        assert_ne!(OutputFormat::Json, OutputFormat::StreamJson);
    }

    #[test]
    fn test_lite_constants() {
        // LITE_SYSTEM_PROMPT should be minimal — much shorter than the default
        assert!(LITE_SYSTEM_PROMPT.contains("coding assistant"));
        assert!(LITE_SYSTEM_PROMPT.len() < SYSTEM_PROMPT.len());

        // LITE_TOOLS should have exactly the 4 essential tools
        assert_eq!(LITE_TOOLS.len(), 4);
        assert!(LITE_TOOLS.contains(&"bash"));
        assert!(LITE_TOOLS.contains(&"read_file"));
        assert!(LITE_TOOLS.contains(&"write_file"));
        assert!(LITE_TOOLS.contains(&"edit_file"));

        // LITE_DEFAULT_CONTEXT_WINDOW should be reasonable for small models
        assert_eq!(LITE_DEFAULT_CONTEXT_WINDOW, 8_000);
    }

    #[test]
    fn lite_system_prompt_keeps_the_anti_fabrication_guidance() {
        // --lite substitutes this string wholesale for SYSTEM_PROMPT, so the
        // evidence/anti-fabrication guidance is not inherited — it either lives
        // here or a --lite session runs without it. Asserted on the constant a
        // caller actually receives (cli.rs sets config.system_prompt to exactly
        // this value), not on some intermediate.
        let p = LITE_SYSTEM_PROMPT;
        assert!(
            p.contains("Don't invent"),
            "lite prompt lost its anti-fabrication instruction"
        );
        assert!(
            p.contains("read or run to confirm"),
            "lite prompt lost its verify-before-asserting instruction"
        );
        // Still minimal: the whole point of --lite is a small context budget.
        assert!(p.len() < SYSTEM_PROMPT.len() / 2);
    }

    #[test]
    fn test_auto_edit_toggle() {
        // AtomicBool starts false; enable flips to true; can reset for other tests.
        // Note: other tests may have set this, so just verify enable works.
        enable_auto_edit();
        assert!(is_auto_edit());
        // Reset for other tests (AtomicBool allows this, unlike OnceLock).
        AUTO_EDIT.store(false, std::sync::atomic::Ordering::Relaxed);
        assert!(!is_auto_edit());
    }

    #[test]
    fn test_effort_level_label() {
        assert_eq!(EffortLevel::Low.label(), "low");
        assert_eq!(EffortLevel::Medium.label(), "medium");
        assert_eq!(EffortLevel::High.label(), "high");
    }

    #[test]
    fn test_effort_level_system_hint() {
        // Low and High have non-empty hints; Medium is empty (default behavior)
        assert!(!EffortLevel::Low.system_hint().is_empty());
        assert!(EffortLevel::Medium.system_hint().is_empty());
        assert!(!EffortLevel::High.system_hint().is_empty());
        assert!(EffortLevel::Low.system_hint().contains("concise"));
        assert!(EffortLevel::High.system_hint().contains("thorough"));
    }

    #[test]
    fn test_effort_level_roundtrip() {
        // Save original to restore (tests run concurrently)
        let original = effort_level();

        set_effort_level(EffortLevel::Low);
        assert_eq!(effort_level(), EffortLevel::Low);

        set_effort_level(EffortLevel::High);
        assert_eq!(effort_level(), EffortLevel::High);

        set_effort_level(EffortLevel::Medium);
        assert_eq!(effort_level(), EffortLevel::Medium);

        // Restore
        set_effort_level(original);
    }

    #[test]
    fn test_safe_mode_defaults_to_false() {
        // SAFE_MODE static defaults to false — safe mode must be explicitly opted into
        assert!(!is_safe_mode());
    }

    /// Day 244: an explicit numeric flag whose value doesn't parse is refused
    /// (the caller exits 2 before any request). Each row names flag and value.
    #[test]
    fn bad_numeric_flag_value_is_refused_naming_flag_and_value() {
        let rows: &[(&str, &str)] = &[
            ("--max-tokens", "abc"),
            ("--max-tokens", "-5"),
            ("--max-tokens", ""),
            ("--temperature", "hot"),
            ("--max-turns", "x"),
            ("--context-window", "big"),
        ];
        for (flag, value) in rows {
            let msg = bad_numeric_flag_refusal(&argv(&["-p", "hi", flag, value]))
                .unwrap_or_else(|| panic!("{flag} {value:?} must be refused"));
            assert!(msg.starts_with(flag), "{msg}");
            assert!(msg.contains(&format!("'{value}'")), "{msg}");
            assert!(msg.contains("Nothing was sent"), "{msg}");
        }
        assert_eq!(
            bad_numeric_flag_refusal(&argv(&["--max-tokens", "abc"])).as_deref(),
            Some(
                "--max-tokens value 'abc' is not a number; expected a whole number, \
e.g. --max-tokens 4096. Nothing was sent to the model."
            )
        );
    }

    /// Near-misses: valid values, an absent flag, and a flag with no value
    /// (that one is `check_flag_values`' job, exit 1) are not refused here.
    #[test]
    fn valid_or_absent_numeric_flags_are_not_refused() {
        let rows: &[&[&str]] = &[
            &["--max-tokens", "4096"],
            &["--temperature", "0.3"],
            &["--temperature", "0"],
            &["--max-turns", "1"],
            &["--context-window", "200000"],
            &["-p", "hi"],
            &["--max-tokens"],
        ];
        for row in rows {
            assert_eq!(bad_numeric_flag_refusal(&argv(row)), None, "{row:?}");
        }
    }

    /// The value is untrusted text on its way to a terminal.
    #[test]
    fn bad_numeric_flag_refusal_escapes_control_bytes() {
        let msg = bad_numeric_flag_refusal(&argv(&["--max-turns", "x\u{1b}[31m"])).unwrap();
        assert!(!msg.as_bytes().contains(&0x1b), "{msg:?}");
    }
}

#[cfg(test)]
#[path = "cli_flag_slot_tests.rs"]
mod cli_flag_slot_tests;
