//! CLI subcommand dispatch — early-exit handlers for `yoyo <subcommand>`.
//!
//! Extracted from `dispatch.rs` to separate the two independent concerns:
//! - This module: CLI subcommand routing (`yoyo doctor`, `yoyo help`, etc.)
//!   that runs before the REPL starts.
//! - `dispatch.rs`: REPL `/command` routing for interactive session commands.
//!
//! The [`try_dispatch_subcommand`] function is called by [`crate::cli::parse_args`]
//! before any flag parsing begins. If a known subcommand matches, the handler
//! runs and returns `Some(None)` to signal "handled, exit cleanly".

use crate::cli::{collect_repeatable_flag, load_config_file, print_help, Config, VERSION};
use crate::commands_dev::DoctorSurface::Shell;
// The bare-word near-miss guard moved to `dispatch_near_miss` (Day 170 pure move);
// re-exported here so every existing call site stays byte-unchanged.
pub use crate::dispatch_near_miss::{
    bare_word_arg, bare_word_near_miss, repl_only_multi_token_refusal,
};
// Only this module's tests read the table through the old path; re-exporting it
// unconditionally would be an unused import in a non-test build.
#[cfg(test)]
pub use crate::dispatch_near_miss::ROUTED_SUBCOMMANDS;
use crate::format::*;
use crate::providers::default_model_for_provider;
use yoagent::skills::SkillSet;

/// Reconstruct the `/risk <args>` input string that `handle_risk` expects
/// from a CLI subcommand tail.
///
/// `yoyo risk snapshot` arrives as the tail `["snapshot"]` and must map to
/// the exact string `"/risk snapshot"` — the contract the evolve harness's
/// paste-diff (`yoyo risk snapshot`) depends on to reach the snapshot-writing
/// path in `commands_risk`. A bare `yoyo risk` (empty tail) maps to `"/risk"`.
///
/// This is a pure function so the CLI→handler contract can be locked by a test
/// without invoking the real, `.yoyo/`-writing snapshot dispatch.
fn build_risk_input(tail: &[String]) -> String {
    let rest = tail.join(" ");
    if rest.is_empty() {
        "/risk".to_string()
    } else {
        format!("/risk {rest}")
    }
}

/// Remove a flag and its value from an args slice.
///
/// Scans `args` for occurrences of `flag` (e.g. `"--skills"`) and drops
/// both the flag and the following argument (its value).  Args that are
/// not the flag pass through unchanged.
fn strip_flag_with_value(args: &[String], flag: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut skip_next = false;
    for arg in args {
        if skip_next {
            skip_next = false;
            continue;
        }
        if arg == flag {
            skip_next = true;
            continue;
        }
        out.push(arg.clone());
    }
    out
}

/// Build a `/command ...` string from shell args, preserving multi-word tokens.
///
/// Shell args like `["yoyo", "grep", "fn main", "src/"]` become `/grep "fn main" src/`.
/// Any arg containing whitespace is wrapped in double quotes so downstream parsers
/// (which use `tokenize_quoted`) can distinguish multi-word patterns from separate args.
fn quote_args_as_command(args: &[String]) -> String {
    let parts: Vec<String> = args[1..]
        .iter()
        .map(|a| {
            if a.contains(' ') || a.contains('\t') {
                format!("\"{}\"", a)
            } else {
                a.clone()
            }
        })
        .collect();
    format!("/{}", parts.join(" "))
}

/// The `/find` pattern for `yoyo find <argv…>` (#982, #1009), from the
/// elements after `find`. `/find` takes ONE pattern and has no path argument,
/// so one element is returned verbatim (no `quote_args_as_command` wrapping:
/// that sent `"a b"` with its quotes to the matcher), zero is the empty pattern
/// the handler answers with usage (exit 2), and two or more is refused rather
/// than folded into one pattern (`find main src` used to search `main src`
/// and report a false "No files matching" with exit 0). Shell door only:
/// a REPL `/find a b` is one string and a spaced pattern is legal there.
pub(crate) fn find_pattern_from_argv(rest: &[String]) -> Result<String, String> {
    match rest {
        [] => Ok(String::new()),
        [one] => Ok(one.clone()),
        many => {
            let shown: Vec<String> = many
                .iter()
                .map(|a| format!("'{}'", crate::cli::sanitize_for_display(a)))
                .collect();
            let joined = crate::cli::sanitize_for_display(&many.join(" "));
            Err(format!(
                "  find takes ONE pattern and has no path argument; got {} arguments: {}.\n  \
                 To search for a name that contains a space, pass it as one quoted argument: yoyo find \"{}\"",
                many.len(),
                shown.join(" "),
                joined
            ))
        }
    }
}

/// Exit status for `yoyo risk <sub>` (#982): 2 (usage) for a verb
/// `handle_risk` refuses, using its own sub extraction and classifier; 1 when
/// the verb failed at runtime (#1137, the flag its failure arms set).
pub(crate) fn risk_status(input: &str) -> i32 {
    let sub = input.strip_prefix("/risk").unwrap_or(input).trim();
    if crate::commands_risk::is_unknown_risk_subcommand(sub) {
        return 2;
    }
    let failed = &crate::commands_risk::RISK_FAILED;
    i32::from(failed.load(std::sync::atomic::Ordering::Relaxed))
}

/// Exit nonzero when a shell subcommand's child failed or never ran; success
/// returns so the arm's `Some(None)` path is unchanged. Flushes stdout first.
fn exit_if_failed(outcome: crate::commands_run::ShellOutcome) {
    exit_if_nonzero(crate::commands_run::shell_exit_code(outcome));
}

/// Sibling of [`exit_if_failed`] for arms whose core returns a code (#982).
fn exit_if_nonzero(code: i32) {
    if code != 0 {
        use std::io::Write;
        let _ = std::io::stdout().flush();
        exit_process(code);
    }
}

/// The one way yoyo's dispatchers and argument parsers end the process
/// (#1187). In a release or debug binary it is `std::process::exit`. In the
/// unit-test binary it panics instead: a unit test that reaches an exiting
/// door used to kill the whole test binary with no test named (CI red ~16h,
/// 2026-11-12/13, `test_try_dispatch_subcommand_lint`), and a panic fails
/// exactly that test, by name, while the rest keep running. Integration tests
/// run the built binary, which is compiled without cfg(test), so their
/// exit-code assertions still see the real code.
/// `tests/process_exit_sites.rs` fails on any new direct exit call in `src/`.
pub(crate) fn exit_process(code: i32) -> ! {
    #[cfg(not(test))]
    {
        std::process::exit(code)
    }
    #[cfg(test)]
    {
        panic!(
            "unit test reached the process exit door with code {code}; \
             test the core function that returns the code, not the door (#1187)"
        )
    }
}

/// Positional arguments after the verb in `args` (#982): flags, and the
/// value a value-taking flag consumes (same `FLAGS_NEEDING_VALUES` parse_args
/// uses), are not positional, so `version -v --model m` has none. A dash-led
/// word that is NOT in `KNOWN_FLAGS` exits 2 here, before the arm's handler
/// runs (#1111: `init --froce` used to write YOYO.md); words after `--` are
/// left alone.
fn positional_after_verb(args: &[String]) -> Vec<&String> {
    let rest = args.get(2..).unwrap_or_default();
    let flags = &rest[..rest.iter().position(|a| a == "--").unwrap_or(rest.len())];
    if let Some(msg) = crate::cli_config::unknown_flags_in(flags) {
        let verb = crate::cli::sanitize_for_display(&args[1]);
        eprintln!("{RED}error:{RESET} {msg} for `yoyo {verb}`. Nothing ran.");
        exit_if_nonzero(2);
    }
    let mut skip = false;
    let mut out = Vec::new();
    for a in rest {
        if std::mem::take(&mut skip) {
            continue;
        }
        if a.starts_with('-') {
            skip = crate::cli::FLAGS_NEEDING_VALUES.contains(&a.as_str());
        } else {
            out.push(a);
        }
    }
    out
}

/// Exit 2 before the handler runs when the verb's `VERB_DASH_POLICY` row is
/// `Refuse` and [`crate::verb_flags::verb_flag_refusal`] refuses (#1111, #1132):
/// `yoyo find --bogus` used to search for `--bogus` and exit 0.
fn refuse_unknown_verb_flag(args: &[String]) {
    if let Some(msg) = crate::verb_flags::policy_refusal(args) {
        eprintln!("{RED}error:{RESET} {msg}");
        exit_if_nonzero(2);
    }
}

/// The operands after the verb with the first `--` removed (#1111), so
/// `yoyo find -- --weird-name` searches for `--weird-name`. Refuses first.
fn verb_operands(args: &[String]) -> Vec<String> {
    refuse_unknown_verb_flag(args);
    crate::verb_flags::drop_end_of_flags(args.get(2..).unwrap_or_default())
}

/// [`crate::verb_flags::verb_split`] of the words after the verb (#1133),
/// for handlers that take the split instead of a re-joined command. Refuses first.
fn verb_split(args: &[String]) -> (Vec<String>, Vec<String>) {
    refuse_unknown_verb_flag(args);
    crate::verb_flags::verb_split(&args[1], args.get(2..).unwrap_or_default())
}

/// `["yoyo", verb] + ops` — for arms whose handler takes a joined command.
fn verb_with(args: &[String], ops: &[String]) -> Vec<String> {
    args[..2].iter().chain(ops).cloned().collect()
}

/// Refuse a stray argument with the usage-error code 2 (#982): `yoyo status
/// zzz` used to print its normal output and exit 0, ignoring the typo.
/// Nothing reaches stdout, since the refusal runs before the arm's handler.
fn refuse_stray_arg(usage: &str, stray: Option<&String>) {
    if let Some(a) = stray {
        let a = crate::cli::sanitize_for_display(a);
        eprintln!("{YELLOW}  unexpected argument '{a}' for `yoyo {usage}`{RESET}");
        eprintln!("{DIM}  usage: yoyo {usage}{RESET}");
        exit_if_nonzero(2);
    }
}

/// Build a `/command ...` string from shell args by plain space-join — no
/// re-quoting. For handlers that take the remainder VERBATIM (`/todo add`,
/// `/goal set`, `/memories <query>`): those never call `tokenize_quoted`, so
/// `quote_args_as_command`'s added `"..."` would be stored/searched as literal
/// quote characters (#679 finding 2). `yoyo todo add "fix the parser"` and
/// `yoyo todo add fix the parser` now store identical descriptions, matching
/// the REPL path.
fn join_args_as_command(args: &[String]) -> String {
    format!("/{}", args[1..].join(" "))
}

/// What `yoyo model …` was asked to do. Four values, and the fourth is not an
/// error case bolted on — it is the honest answer for a shape this entry point
/// cannot serve (#886).
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum ModelSubcommand {
    /// `yoyo model` — print the current model and the usage line.
    Show,
    /// `yoyo model list [<provider>]`. The provider filter, empty when absent.
    List(String),
    /// `yoyo model info [<name>]`. The model name, empty when absent, which the
    /// caller reads as "the current model" exactly as the REPL arm does.
    Info(String),
    /// Anything else — in practice a bare model name. Carries the offending
    /// token so the refusal can name it.
    Refuse(String),
}

impl ModelSubcommand {
    /// Exit code for `yoyo model …` (#982): 2, a usage error, for a refused subcommand.
    pub(crate) fn exit_code(&self) -> i32 {
        if matches!(self, Self::Refuse(_)) {
            2
        } else {
            0
        }
    }
}

/// Parse the tail of `yoyo model …` (everything after the `model` verb).
///
/// **A bare model name is deliberately REFUSED rather than routed to the REPL's
/// switch path.** `/model <name>` switches models *inside a live session*; a
/// one-shot CLI process exits immediately, so "switching" here would be a no-op
/// wearing a success message — a confidently wrong success, which is worse than
/// a refusal (#710). The refusal names `--model`, which is the flag that
/// actually chooses a model for a run.
pub(crate) fn parse_model_subcommand(tail: &[String]) -> ModelSubcommand {
    let Some(first) = tail.first().map(|s| s.trim()) else {
        return ModelSubcommand::Show;
    };
    if first.is_empty() {
        return ModelSubcommand::Show;
    }
    let rest = tail[1..].join(" ").trim().to_string();
    match first {
        "list" => ModelSubcommand::List(rest),
        "info" => ModelSubcommand::Info(rest),
        other => ModelSubcommand::Refuse(other.to_string()),
    }
}

/// The refusal `yoyo model <something-else>` prints. Pure, so the wording has one
/// statement and can be asserted at the emission point.
///
/// It states the three things a user needs: that nothing was switched, how a model
/// is actually chosen for a one-shot run (`--model`), and where the interactive
/// switch lives (`/model <name>`).
pub(crate) fn model_refusal_message(arg: &str) -> String {
    format!(
        "unknown `yoyo model` subcommand: {arg}\n  \
         usage: yoyo model [list [<provider>] | info [<name>]]\n  \
         to run with a different model: yoyo --model {arg} -p \"...\"\n  \
         to switch models inside a session: /model {arg}"
    )
}

/// True when this `yoyo goal …` invocation is the `check` subcommand, which
/// `handle_goal` answers by running the project-local verify command
/// (`.yoyo/goal_verify.md`) and returning a prompt for the agent. A
/// non-interactive caller must refuse *before* that runs (#754), otherwise the
/// refusal is printed after the side effect it appears to be declining.
///
/// This mirrors `commands_goal::handle_goal` exactly, not approximately: it
/// rebuilds the same input string, strips the same `/goal` prefix and trims the
/// same way (`commands_goal.rs`, the `let arg = input.strip_prefix("/goal")…`
/// line), then compares against the check arm's own condition, which is the
/// exact equality `arg == "check"`. So `goal checkpoint` and `goal check foo`
/// are false here for the same reason they miss the check arm there.
fn goal_args_need_session(args: &[String]) -> bool {
    let input = join_args_as_command(args);
    input.strip_prefix("/goal").unwrap_or("").trim() == "check"
}

/// `yoyo goal ...` from the shell, returning the exit status (#982). The two
/// "requires an interactive session" refusals did nothing, so they return
/// [`crate::setup::SETUP_NOT_INTERACTIVE_EXIT`] — the one code a shell refusal
/// for want of a live session uses — instead of the success the arm used to
/// fall through to. An unknown verb returns 2, the usage-error code `risk` and
/// `config` use; every verb that runs returns 0, as before.
fn goal_shell_status(args: &[String]) -> i32 {
    // Plain join: handle_goal's `set` arm takes its remainder
    // verbatim (strip_prefix("set").trim(), no tokenize_quoted in
    // commands_goal.rs), so re-quoting a multi-word goal would
    // store literal `"` chars — same shape as #679 finding 2.
    // #754: refuse `check` BEFORE dispatch. handle_goal's check arm
    // runs the project-local verify command while building the prompt,
    // so refusing afterwards printed "requires an interactive session"
    // *after* executing the very thing the message implies never ran.
    if goal_args_need_session(args) {
        eprintln!("{YELLOW}  yoyo goal check needs an interactive session.{RESET}");
        eprintln!("{DIM}  Start yoyo and use: /goal check{RESET}\n");
        eprintln!("{DIM}  Nothing ran: the verify command was not executed.{RESET}\n");
        return crate::setup::SETUP_NOT_INTERACTIVE_EXIT;
    }
    let input = join_args_as_command(args);
    let fence = crate::config::DirectoryRestrictions::default();
    let mut write_failed = false;
    let result = crate::commands_goal::handle_goal_on(&input, &fence, Shell, &mut write_failed);
    // Belt and braces: if a future handler change starts returning
    // SendToAgent for some other verb, report it rather than swallow it.
    if let crate::dispatch::CommandResult::SendToAgent(_) = result {
        eprintln!("{YELLOW}  yoyo goal check needs an interactive session.{RESET}");
        eprintln!("{DIM}  Start yoyo and use: /goal check{RESET}\n");
        return crate::setup::SETUP_NOT_INTERACTIVE_EXIT;
    }
    // #982: an unknown verb printed its usage and exited 0. Same predicate
    // handle_goal routed on, so the text and the code cannot disagree.
    // `goal set` with no description printed its usage and exited 0 too.
    let arg = input.strip_prefix("/goal").unwrap_or("");
    let usage = crate::commands_goal::goal_subcommand_is_unknown(arg)
        || crate::commands_goal::goal_set_lacks_description(arg);
    // #1137: a goal file that was not written printed "Failed to ..." and
    // exited 0. A runtime failure is 1, not the usage 2.
    if write_failed {
        return 1;
    }
    2 * i32::from(usage)
}

/// `yoyo todo <verb>` exit code after the handler ran (#982): 2 when the verb
/// is not one `TODO_VERBS` names (the usage block was printed), 0 otherwise.
/// Bare `yoyo todo` is the listing, so an empty verb is fine.
fn todo_shell_status(verb: &str) -> i32 {
    let unknown = !verb.is_empty() && !crate::commands_todo::TODO_VERBS.contains(&verb);
    2 * i32::from(unknown)
}

/// `yoyo lint ...` from the shell: the status the arm exits with (#1187: the
/// arm's decision, testable without the exit door). #1009: plain join;
/// `/lint` never tokenizes quotes, so the wrapper's `"a b"` was echoed back
/// (`git "a b"` names it bare). #982: 1 when no recognized project was found.
fn lint_shell_status(args: &[String]) -> i32 {
    crate::commands_lint::handle_lint_status(&join_args_as_command(args)).1
}

/// `yoyo extended` from the shell: always a refusal, since extended mode needs
/// a live agent session. Prints the usage hint and returns the shell-refusal
/// status (#982) — it used to exit 0 having run nothing.
fn extended_shell_status() -> i32 {
    eprintln!("{YELLOW}  /extended requires an interactive session.{RESET}");
    eprintln!("{DIM}  Start yoyo and use: /extended <task> [--turns N]{RESET}\n");
    crate::setup::SETUP_NOT_INTERACTIVE_EXIT
}

/// `--version`/`-V` — both print and bail out before any config is built.
/// This helper is the first slice of the parse_args refactor (#261); it
/// exists so the "did I handle this?" decision can be unit-tested in
/// isolation, and so future positional subcommands (`yoyo setup`,
/// `yoyo doctor`, etc., once they exist) have an obvious place to land.
///
/// Returns:
/// - `Some(None)` — a subcommand matched, was handled (printed output),
///   and `parse_args` should return `None` to its caller.
/// - `Some(Some(cfg))` — a subcommand matched and produced a usable
///   `Config` (no current subcommand does this; reserved for future use).
/// - `None` — no subcommand matched; fall through to flag parsing.
pub(crate) fn try_dispatch_subcommand(args: &[String]) -> Option<Option<Config>> {
    try_dispatch_subcommand_in(args, None)
}

/// Where `setup` / `init` write and what `setup` reads (#962). `None` = cwd + real
/// stdin (production); tests pass a tempdir so the repo's `.yoyo.toml` is never touched.
pub(crate) struct ProjectIo<'a> {
    pub dir: &'a std::path::Path,
    pub input: &'a mut dyn std::io::BufRead,
}

pub(crate) fn try_dispatch_subcommand_in(
    args: &[String],
    project: Option<ProjectIo>,
) -> Option<Option<Config>> {
    // #1110/#1113: a `--help` after `--` or in a value slot (`-p --help`) is
    // prompt text, not a request for help.
    use crate::cli_config::has_option;
    if has_option(args, &["--help", "-h"]) {
        print_help();
        return Some(None);
    }
    if has_option(args, &["--version", "-V"]) {
        println!("{}", crate::commands_info::version_line());
        return Some(None);
    }

    // Positional subcommands: `yoyo <subcmd>`.
    // args[0] is the binary path; args[1] is the subcommand name.
    // Each arm calls the existing REPL handler from commands_dev and exits cleanly
    // (handlers return () and print directly to stdout).
    // A subcommand after global flags is refused, not dispatched: each verb's
    // own parser would read the leading flags (grep could take `--model`'s value
    // as its pattern). Before this, it fell through to a paid prompt.
    if let Some(i) = crate::cli::misplaced_subcommand(args) {
        let plain = is_plain_output();
        eprintln!(
            "{}",
            crate::cli::misplaced_subcommand_refusal(args, i, plain)
        );
        exit_process(2);
    }
    if let Some(sub) = args.get(1) {
        refuse_unknown_verb_flag(args); // #1132: every `Refuse` row, before any arm
        match sub.as_str() {
            "doctor" => {
                // Respect --provider / --model flags if present, else fall back to
                // config-file values, else compiled-in defaults. We deliberately
                // do NOT run the full parse_args pipeline because `yoyo doctor`
                // should work even when the API key / model setup is incomplete
                // (that's exactly the failure mode the diagnostic exists to detect).
                let (file_config, raw_config) = project_trust_view(load_config_file()); // #1296
                let provider = flag_value(args, &["--provider"])
                    .or_else(|| file_config.get("provider").cloned())
                    .unwrap_or_else(|| "anthropic".into())
                    .to_lowercase();
                let model = flag_value(args, &["--model"])
                    .or_else(|| file_config.get("model").cloned())
                    .unwrap_or_else(|| default_model_for_provider(&provider));
                refuse_stray_arg(
                    "doctor [--provider P] [--model M]",
                    positional_after_verb(args).first().copied(),
                );
                // #1045: the startup fence a session would build, so a
                // refused instruction file is reported as refused.
                let fence = crate::cli::startup_dir_restrictions(args, &raw_config);
                let shell = crate::commands_dev::DoctorSurface::Shell;
                // #1242: the key and URL a run would use; a project file's URL
                // needs trust here as on every early door (#1179).
                let trusted = crate::project_base_url::early_door_trusted(args);
                let api = crate::doctor_api::ApiTarget {
                    base_url: crate::project_base_url::resolve_base_url(
                        args,
                        &file_config,
                        &provider,
                        trusted,
                    ),
                    api_key: resolve_api_key(args, &provider).unwrap_or_default(),
                    provider: provider.clone(),
                    model: model.clone(),
                };
                exit_if_nonzero(crate::commands_dev::handle_doctor(
                    &provider, &model, &fence, shell, &api,
                )); // #1244
                return Some(None);
            }
            "health" => {
                // handle_health takes no arguments — it auto-detects project type
                // from the current directory and runs the appropriate checks.
                // #982: exits 1 when no recognized project was found.
                refuse_stray_arg("health", positional_after_verb(args).first().copied());
                exit_if_nonzero(crate::commands_dev::handle_health_status());
                return Some(None);
            }
            "help" => {
                // `help <command>` is the shell twin of REPL `/help <command>`;
                // an unknown topic exits 2 (#982), like `git`/`cargo help zzz`.
                let pos = positional_after_verb(args);
                refuse_stray_arg("help [command]", pos.get(1).copied());
                match pos.first().map(|t| t.trim_start_matches('/')) {
                    None => print_help(),
                    Some(t) => match crate::help_data::command_help(t) {
                        Some(text) => println!("{text}"),
                        None => refuse_stray_arg("help [command]", pos.first().copied()),
                    },
                }
                return Some(None);
            }
            "version" => {
                refuse_stray_arg("version [-v]", positional_after_verb(args).first().copied());
                let verbose = args.iter().any(|a| a == "-v" || a == "--verbose");
                if verbose {
                    let (file_config, _) = load_config_file();
                    let provider = flag_value(args, &["--provider"])
                        .or_else(|| file_config.get("provider").cloned())
                        .unwrap_or_else(|| "anthropic".into())
                        .to_lowercase();
                    let model = flag_value(args, &["--model"])
                        .or_else(|| file_config.get("model").cloned())
                        .unwrap_or_else(|| default_model_for_provider(&provider));
                    crate::commands_info::handle_version_verbose(&provider, &model);
                } else {
                    println!("{}", crate::commands_info::version_line());
                }
                return Some(None);
            }
            "setup" => {
                match project {
                    None => {
                        use std::io::IsTerminal;
                        let tty = std::io::stdin().is_terminal();
                        if let Some(msg) = crate::setup::setup_stdin_refusal(tty) {
                            eprintln!("{msg}");
                            exit_if_nonzero(crate::setup::SETUP_NOT_INTERACTIVE_EXIT);
                        }
                        drop(crate::setup::run_setup_wizard())
                    }
                    Some(p) => {
                        let mut input = p.input;
                        let out = &mut std::io::stdout();
                        drop(crate::setup::run_wizard_interactive_in(
                            p.dir, &mut input, out,
                        ));
                    }
                }
                return Some(None);
            }
            "init" => {
                // Refused BEFORE any write: `init zzz` used to create YOYO.md (#982).
                refuse_stray_arg("init", positional_after_verb(args).first().copied());
                // #1137: exits 1 when YOYO.md could not be written.
                exit_if_nonzero(match project {
                    None => crate::commands_project::handle_init(),
                    Some(p) => crate::commands_project::handle_init_in(p.dir),
                });
                return Some(None);
            }
            "agents" => {
                // #1250: list named sub-agent files, each `model:` resolved
                // against the provider/model a session would run with (the
                // same flag > config file > default order as `parse_model_config`).
                refuse_stray_arg("agents", positional_after_verb(args).first().copied());
                let (file_config, _) = load_config_file();
                let provider = flag_value(args, &["--provider"])
                    .or_else(|| file_config.get("provider").cloned())
                    .unwrap_or_else(|| "anthropic".into())
                    .to_lowercase();
                let main_model = flag_value(args, &["--model"])
                    .or_else(|| file_config.get("model").cloned())
                    .and_then(|s| crate::config_value::named_model(&s))
                    .unwrap_or_else(|| default_model_for_provider(&provider));
                crate::agent_defs::handle_agents_command(&crate::agent_defs::RunModels {
                    provider,
                    main_model,
                    sub_agent_model: crate::config::parse_sub_agent_model(&file_config),
                });
                return Some(None);
            }
            "lint" => {
                exit_if_nonzero(lint_shell_status(args));
                return Some(None);
            }
            "security" => {
                // Same "two doors, one works" shape as #745 (`/test` args), #767
                // (`/ast` path) and `/def`: `/security` is a read-only dependency
                // audit — exactly the thing a script or CI step wants to call
                // non-interactively — but it had no CLI door, so `yoyo security`
                // reached only the bare-word near-miss guard telling the caller to
                // start a REPL. It takes no arguments, so nothing is forwarded.
                refuse_stray_arg("security", positional_after_verb(args).first().copied());
                crate::commands_lint::handle_security();
                return Some(None);
            }
            "test" => {
                // #745: args after `yoyo test` used to be silently discarded and
                // the full suite ran. Forward them verbatim.
                let (_, outcome) = crate::commands_lint::run_tests(&args[2..]);
                exit_if_failed(outcome);
                return Some(None);
            }
            "tree" => {
                let input = quote_args_as_command(args);
                exit_if_nonzero(crate::commands_tree::handle_tree_status(&input, Shell));
                return Some(None);
            }
            "map" => {
                // #982: 1 for a missing path, 2 for a usage error; empty stays 0.
                // #1009: argv verbatim, so `map "dir sp"` is one path.
                exit_if_nonzero(crate::commands_map::handle_map_argv_status(&args[2..]));
                return Some(None);
            }
            "outline" => {
                // #1009: plain join, not `quote_args_as_command` — `/outline`
                // never tokenizes quotes, so `"dir sp/a b.rs"` was searched
                // for with its quotes. Unspaced args join identically.
                // #1111: an unknown flag (not `--all`) refuses. #1133: `--all`
                // counts only before `--`; operands are joined, never re-read.
                let (flags, ops) = verb_split(args);
                let all = !flags.is_empty();
                // #982: 2 with no query (usage); no match stays 0.
                let status = crate::commands_search::handle_outline_split_status;
                exit_if_nonzero(status(&ops.join(" "), all, Shell));
                return Some(None);
            }
            "run" => {
                // #1009: ONE element is a verbatim `sh -c` line; 2+ keep the wrapper
                // (`run echo "a  b"`). A lone spaced path now splits: `"'a b.sh'"`.
                let input = match &args[2..] {
                    [one] => format!("/run {one}"),
                    _ => quote_args_as_command(args),
                };
                match crate::commands_run::handle_run_with_status(&input, Shell) {
                    Some(outcome) => exit_if_failed(outcome),
                    // Bare `run`: usage line printed, nothing ran; 2 (usage error).
                    None => exit_if_nonzero(2),
                }
                return Some(None);
            }
            "diff" => {
                // #1008: argv elements verbatim, as `commit` does — the quoting
                // split a spaced path into `"f` and `sp.txt"`.
                exit_if_nonzero(crate::commands_git::handle_diff_argv_status(&args[2..]));
                return Some(None);
            }
            "commit" => {
                // #1008: argv elements straight to the parser, never through
                // `quote_args_as_command` — its `"..."` wrapping reached git, so
                // `yoyo commit "add f"` recorded the subject `"add f"`.
                exit_if_nonzero(crate::commands_git::handle_commit_argv_status(&args[2..]));
                return Some(None);
            }
            "review" => {
                // Non-interactive code review: build an agent, run the review
                // prompt, print the result to stdout, and exit. #1129: a
                // mistyped flag exits 2 (above the match) instead of a path.
                let review = build_review_arg(args);
                let exit_code = run_review_subcommand(args, &review);
                exit_process(exit_code);
            }
            "blame" => {
                // #1009: plain join, not `quote_args_as_command` — `/blame`
                // takes its remainder as ONE path (or `path:L-R`), exactly as
                // the REPL does, so the added `"..."` made `yoyo blame "a b.rs"`
                // look up a name containing quote characters and report a
                // committed file as missing. Unspaced args join identically.
                let input = join_args_as_command(&verb_with(args, &verb_operands(args)));
                exit_if_nonzero(crate::commands_git_review::handle_blame_status(
                    &input, Shell,
                ));
                return Some(None);
            }
            "risk" => {
                // Reconstruct the `/risk <args>` input string that handle_risk
                // expects. args[0] = binary, args[1] = "risk", args[2..] = risk
                // subcommand + flags. This makes the whole risk subsystem
                // (snapshot/validate/history/predict/accuracy/effectiveness/--all)
                // reachable from any non-interactive context — the prerequisite
                // for the harness (or a human) to record daily risk snapshots
                // where the DREAM measurement data actually accumulates.
                let input = build_risk_input(&args[2..]);
                crate::commands_risk::handle_risk(&input, Shell);
                exit_if_nonzero(risk_status(&input));
                return Some(None);
            }
            "grep" => {
                // #1111: a flag not in GREP_FLAGS refused above the match.
                // #1133: argv split once, never quoted, joined and re-split.
                let (mut words, ops) = verb_split(args);
                words.push("--".into());
                let parsed = crate::commands_search::parse_grep_tokens([words, ops].concat());
                exit_if_nonzero(crate::commands_search::handle_grep_args_status(
                    parsed, Shell,
                ));
                return Some(None);
            }
            "find" => {
                // #1009: argv verbatim, not `quote_args_as_command`. #982: 2 for
                // extra args or no pattern, 1 when a directory could not be read
                // (find(1)'s code); no match stays 0.
                // #1111: find has no flags; `-- -x` searches for `-x`.
                let pattern = match find_pattern_from_argv(&verb_operands(args)) {
                    Ok(p) => p,
                    Err(refusal) => {
                        eprintln!("{refusal}");
                        exit_process(crate::commands_search::SEARCH_USAGE_EXIT);
                    }
                };
                let input = format!("/find {pattern}");
                exit_if_nonzero(crate::commands_search::handle_find_status(&input, Shell));
                return Some(None);
            }
            "index" => {
                // #982: the path used to be ignored (the cwd was indexed); argv
                // verbatim (#1008 shape). 1 for a missing path, 2 for a usage
                // error; bare `index` and an honest empty result stay 0.
                exit_if_nonzero(crate::commands_search::handle_index_argv_status(&args[2..]));
                return Some(None);
            }
            "ast" => {
                // Plain space-join, not `quote_args_as_command`: both handlers
                // whitespace-split their input, so injected quotes would land inside
                // the pattern/symbol. Args reach the handler verbatim, so every
                // correction the REPL path earned — #767's bare-path refusal,
                // `cap_ast_output`'s 200-line bound — applies here too.
                let input = join_args_as_command(&verb_with(args, &verb_operands(args)));
                exit_if_nonzero(crate::commands_ast_grep::handle_ast_grep_status(
                    &input, Shell,
                ));
                return Some(None);
            }
            "def" => {
                // Same join reasoning; `normalize_symbol_query`'s forgiveness of
                // `foo()` / `&foo` / `mod::foo` comes along unchanged.
                // #1111: def has no flags; an unknown one refuses.
                let input = join_args_as_command(&verb_with(args, &verb_operands(args)));
                // #982: 2 with no symbol (usage); not found stays 0.
                exit_if_nonzero(crate::commands_search::handle_def_status(&input, Shell));
                return Some(None);
            }
            "model" => {
                // #886: `yoyo model list` used to sail past the Day-165 bare-word
                // near-miss guard (which only inspects the 2-token `yoyo <word>`
                // shape) into the single-prompt path, spending a billed LLM turn
                // with write-capable tools to answer a question these handlers
                // answer deterministically. Ninth "two doors, one policy, one
                // deaf" — and #883 had just fixed the REPL door for these exact
                // two subcommands that same morning.
                //
                // Provider/model resolve exactly as the `doctor` and `version`
                // arms do: --flag, then the config file, then the default.
                let (file_config, _) = load_config_file();
                let provider = flag_value(args, &["--provider"])
                    .or_else(|| file_config.get("provider").cloned())
                    .unwrap_or_else(|| "anthropic".into())
                    .to_lowercase();
                let model = flag_value(args, &["--model"])
                    .or_else(|| file_config.get("model").cloned())
                    .unwrap_or_else(|| default_model_for_provider(&provider));
                let sub = parse_model_subcommand(&args[2..]);
                let code = sub.exit_code();
                match sub {
                    ModelSubcommand::Show => {
                        crate::commands_info::handle_model_show(&model);
                    }
                    ModelSubcommand::List(filter) => {
                        crate::commands_info::handle_model_list(&model, &provider, &filter);
                    }
                    ModelSubcommand::Info(name) => {
                        // Empty name means "the current model", the same reading
                        // the REPL arm makes.
                        let target = if name.is_empty() { &model } else { &name };
                        crate::commands_info::handle_model_info(target, &model);
                    }
                    ModelSubcommand::Refuse(arg) => {
                        eprintln!("{YELLOW}  {}{RESET}", model_refusal_message(&arg));
                    }
                }
                exit_if_nonzero(code);
                return Some(None);
            }
            "update" => {
                // Refused before any network call (#982).
                refuse_stray_arg("update", positional_after_verb(args).first().copied());
                if let Err(e) = crate::commands_update::handle_update() {
                    eprintln!("{RED}  {e}{RESET}");
                }
                return Some(None);
            }
            "docs" => {
                // #1009: `/docs` splits on whitespace, so argv[2] goes in as the
                // crate token whole (`cargo info "a b"` rejects it whole too).
                // #1111: refused before the docs.rs call for crate `--bogus`.
                let ops = verb_operands(args);
                exit_if_nonzero(match ops.as_slice() {
                    [] => crate::commands_project::handle_docs_status("/docs", Shell),
                    // An empty/blank crate is still usage (exit 2), as before.
                    [krate, ..] if krate.trim().is_empty() => {
                        let input = join_args_as_command(&verb_with(args, &ops));
                        crate::commands_project::handle_docs_status(&input, Shell)
                    }
                    [krate, item @ ..] => {
                        crate::commands_project::docs_lookup_status(krate, &item.join(" "))
                    }
                });
                return Some(None);
            }
            "skill" => {
                let skill_dirs = collect_repeatable_flag(args, "--skills");
                let filtered =
                    strip_flag_with_value(&crate::verb_flags::sub_args(args), "--skills");
                // #1009: plain join; `/skill` strips prefixes, never quotes, so
                // `skill show "my skill"` / `install "dir sp"` reach it whole.
                let input = join_args_as_command(&filtered);
                let skills = if skill_dirs.is_empty() {
                    SkillSet::empty()
                } else {
                    SkillSet::load(&skill_dirs).unwrap_or_else(|e| {
                        eprintln!("{YELLOW}warning:{RESET} Failed to load skills: {e}");
                        SkillSet::empty()
                    })
                };
                exit_if_nonzero(crate::commands_skill::handle_skill_status(&input, &skills));
                return Some(None);
            }
            "watch" => {
                // #1009: same rule as `run` — ONE element is a verbatim shell
                // line (procps `watch "echo a b"`); 2+ keep the wrapper.
                let input = match &args[2..] {
                    [one] => format!("/watch {one}"),
                    _ => quote_args_as_command(args),
                };
                // #1088: watch is a session setting that dies with this
                // process, so only `status` runs; the rest refuse (exit 2).
                exit_if_nonzero(crate::watch_shell::watch_shell_status(&input));
                return Some(None);
            }
            "status" => {
                // Bare subcommand: no active session, so show what we can
                // without agent state (version, git branch, cwd).
                refuse_stray_arg("status", positional_after_verb(args).first().copied());
                let cwd = std::env::current_dir()
                    .map_or_else(|_| "?".into(), |p| p.display().to_string());
                println!("{DIM}  yoyo v{VERSION}");
                if let Some(branch) = crate::git::git_branch() {
                    println!("  git:     {branch}");
                }
                println!("  cwd:     {cwd}");
                println!("  (no active session — start yoyo for full status){RESET}\n");
                return Some(None);
            }
            "undo" => {
                // Bare subcommand: no turn history available (no active session).
                // Support --last-commit which works standalone; for other args,
                // explain that turn-based undo requires a session.
                let input = quote_args_as_command(args);
                let mut history = crate::session::TurnHistory::new();
                exit_if_nonzero(crate::commands_git::handle_undo_status(
                    &input,
                    &mut history,
                    Shell,
                ));
                return Some(None);
            }
            "changelog" => {
                // #1111: one optional count, as `evolution`; a flag (even `-5`)
                // or a second word refuses, so `--bogus` no longer prints 15.
                let ops = verb_operands(args);
                let numeric = ops.first().is_some_and(|a| a.parse::<usize>().is_ok());
                refuse_stray_arg("changelog [N]", ops.get(usize::from(numeric)));
                let input = format!("/changelog {}", ops.join(" "));
                exit_if_nonzero(crate::commands_info::handle_changelog_status(&input));
                return Some(None);
            }
            "evolution" => {
                // One optional numeric count; a non-number or a second one is stray.
                let pos = positional_after_verb(args);
                let numeric = pos.first().is_some_and(|a| a.parse::<usize>().is_ok());
                refuse_stray_arg("evolution [N]", pos.get(usize::from(numeric)).copied());
                let input = quote_args_as_command(args);
                exit_if_nonzero(crate::commands_info::handle_evolution_status(&input));
                return Some(None);
            }
            "config" => {
                // `yoyo config show`, `yoyo config get <key>`, and bare `yoyo config`
                // work without an interactive session. `set` and `edit` require agent state.
                let sub2 = args.get(2).map(|s| s.as_str());
                match sub2 {
                    None | Some("show") => {
                        let trusted = shell_project_trusted(); // #1306: the run's trust verdict
                        exit_if_nonzero(i32::from(!crate::commands_config::handle_config_show(
                            trusted,
                        )));
                    }
                    Some("get") => {
                        // Reconstruct as /config get <key>
                        let key = args.get(3).map(|s| s.as_str()).unwrap_or("");
                        let input = format!("/config get {key}");
                        exit_if_nonzero(crate::commands_config::handle_config_get_status(
                            &input,
                            crate::commands_dev::DoctorSurface::Shell,
                            shell_project_trusted(), // #1306
                        ));
                    }
                    Some(other) => {
                        // Unknown words say unknown; only set/edit claim the REPL.
                        let (headline, hint) =
                            crate::commands_config_get::config_shell_refusal(other);
                        eprintln!("{YELLOW}  {headline}{RESET}\n{DIM}  {hint}{RESET}");
                        // #982: a refused or unknown subcommand did not run, so
                        // exit 2 (usage) rather than 0. Covers `set`/`edit` too:
                        // `yoyo config set k v && next` must not read success.
                        exit_if_nonzero(2);
                    }
                }
                return Some(None);
            }
            "permissions" => {
                // Load permission config from config file (same as parse_args does)
                // so the user can inspect their effective permissions from the shell.
                let stray = positional_after_verb(args).first().copied();
                refuse_stray_arg("permissions [--trust-project] [--yes]", stray);
                let (_, raw_config) = load_config_file();
                let raw_permissions = crate::config::parse_permissions_from_config(&raw_config);
                // #749 item 3: route through the same gate parse_args uses, so
                // this view shows what is in force rather than what the project
                // config asked for. Displaying refused patterns as active would
                // be a lie in the one place a user goes to check.
                // `--trust-project` is read straight off `args` here as well:
                // this dispatcher runs *before* `parse_args` calls
                // `set_trust_project`, so consulting only the global would make
                // `yoyo permissions --trust-project` understate what a real
                // session would apply.
                let trusted =
                    crate::cli::is_trust_project() || args.iter().any(|a| a == "--trust-project");
                let gated = crate::cli::gate_project_permissions(
                    raw_permissions,
                    false,
                    crate::config::loaded_config_is_project_local(),
                    trusted,
                );
                if !gated.refused_allow.is_empty() && !crate::format::is_quiet() {
                    let msg = crate::cli::project_permission_refusal_message(
                        &gated.refused_allow,
                        crate::format::is_plain_output(),
                    );
                    eprintln!("{YELLOW}{msg}{RESET}");
                }
                let permissions = gated.permissions;
                let dir_restrictions = crate::config::parse_directories_from_config(&raw_config);
                // #823: the door a user walks through *specifically to check
                // what is in force* must not list `src/*` as an active fence
                // when it matches nothing. Same two helpers as parse_args.
                let wildcards = crate::config::wildcard_directory_entries(&dir_restrictions);
                if !crate::format::is_quiet() {
                    if let Some(msg) = crate::config::directory_wildcard_warning(
                        &wildcards,
                        crate::format::is_plain_output(),
                    ) {
                        eprintln!("{YELLOW}{msg}{RESET}");
                    }
                }
                let auto_approve = args.iter().any(|a| a == "--yes" || a == "-y");
                crate::commands_config::handle_permissions(
                    auto_approve,
                    &permissions,
                    &dir_restrictions,
                );
                return Some(None);
            }
            "todo" => {
                // Plain join, not quote_args_as_command: handle_todo's add arm
                // takes the remainder verbatim (#679 finding 2).
                // #682/#679: a mutating verb here would print a success mark
                // and be forgotten on exit, so it is refused before dispatch.
                let verb = args.get(2).and_then(|a| a.split_whitespace().next());
                let verb = verb.unwrap_or("");
                if let Some(refusal) = crate::commands_todo::shell_todo_refusal(verb) {
                    eprintln!("{YELLOW}{refusal}{RESET}");
                    exit_process(1);
                }
                let input = join_args_as_command(&crate::verb_flags::sub_args(args));
                println!("{}", crate::commands_todo::handle_todo_on(&input, Shell));
                // Read-only verbs: stderr note, so piped stdout stays clean.
                if let Some(note) = crate::commands_todo::shell_todo_session_note(verb) {
                    eprintln!("{DIM}  {note}{RESET}");
                }
                exit_if_nonzero(todo_shell_status(verb));
                return Some(None);
            }
            "goal" => {
                // #982: both "requires an interactive session" refusals now
                // exit nonzero; the parse and #754 ordering live in the helper.
                exit_if_nonzero(goal_shell_status(&crate::verb_flags::sub_args(args)));
                return Some(None);
            }
            "memories" => {
                // Plain join: handle_memories treats the remainder verbatim as
                // a search query (no tokenize_quoted in commands_memory.rs), so
                // re-quoting a multi-word query would search for literal `"`s.
                // #1111: an unknown flag refuses; `-- -x` searches for `-x`.
                let input = join_args_as_command(&verb_with(args, &verb_operands(args)));
                crate::commands_memory::handle_memories(&input, Shell);
                return Some(None);
            }
            "extended" => {
                // Extended mode requires an active agent session — print usage and
                // suggest starting yoyo interactively. #982: exits nonzero.
                exit_if_nonzero(extended_shell_status());
                return Some(None);
            }
            "gasp" => {
                // #827: the CLI door onto the four ported GASP session-graph arms,
                // so `scripts/gasp_shim.sh` has a path to them at all. Deliberately
                // NOT in `subcommand_tables()`, the completion tables or
                // `cli_help_text()` — it is a harness-facing verb behind a
                // default-off feature, and advertising it in user help would
                // promise something a normal build refuses. Do not "fix" that.
                //
                // Routed UNCONDITIONALLY, feature or no feature. The Day-165
                // near-miss guard only inspects the bare two-token `yoyo <word>`
                // shape, so a multi-token `yoyo gasp session-start --run-id …`
                // would sail straight past it into the single-prompt path and be
                // executed as a billed LLM turn with write-capable tools attached
                // (#745/#767/#769/#816, "two doors, one works"). An honest refusal
                // is the whole point of routing it.
                let exit_code = run_gasp_subcommand(&args[2..]);
                exit_process(exit_code);
            }
            _ => {}
        }
    }

    None
}

/// Look up the value that follows a `--flag VALUE` pair in `args`.
///
/// Returns the cloned value string if `flag` (or any of its aliases, like
/// `-p` for `--prompt`) appears in `args` and is followed by another token.
/// Returns `None` if the flag is missing or has no value after it.
///
/// Centralizes the `args.iter().position(...).and_then(get(i+1)).cloned()`
/// pattern that's repeated ~16 times across `parse_args`. This is the
/// follow-up to the Day 38 09:55 task that landed `try_dispatch_subcommand`
/// (#261) — see `journals/JOURNAL.md` for the full premise correction.
///
/// #1114: the flag is found with `cli_config::option_position`, so a flag
/// sitting in another flag's value slot is that flag's value, not a flag
/// (`--system --model x` is a system prompt of `--model`, not a model switch),
/// and nothing after a bare `--` is read. Every caller passes argv with the
/// binary at index 0 (full argv, or `option_args` of it), which is the shape
/// `option_position` walks.
pub(crate) fn flag_value(args: &[String], flag_names: &[&str]) -> Option<String> {
    let i = crate::cli_config::option_position(args, flag_names)?;
    // Day 183: consult the careful classifier that already exists one function
    // down. This WARNS and deliberately does not refuse — see
    // `flag_like_value_warning` for why the value is still returned.
    if let Some(warning) = flag_value_warning_for(args, flag_names, is_plain_output()) {
        if !is_quiet() {
            eprintln!("{warning}");
        }
    }
    args.get(i + 1)
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

/// The warning `flag_value` emits, as a value rather than a side effect.
/// `None` is the common path — no such flag, or a real value — so an ordinary
/// invocation prints nothing and is byte-identical.
pub(crate) fn flag_value_warning_for(
    args: &[String],
    flag_names: &[&str],
    plain: bool,
) -> Option<String> {
    let i = crate::cli_config::option_position(args, flag_names)?; // same slot rule as flag_value
    match require_flag_value(args.get(i + 1)) {
        FlagValueCheck::FlagLike(token) => Some(flag_like_value_warning(&args[i], token, plain)),
        _ => None,
    }
}

/// Compose the warning for `--flag --another-flag`, where the second flag was
/// silently eaten as the first one's value.
///
/// Pure so the wording has one statement and can be asserted without a process.
/// The first clause is byte-identical to `cli.rs`'s `FlagIssue::FlagLike` line
/// (`cli.rs:1628`) on purpose: `parse_args` has warned about this shape since
/// #862, and two vocabularies for one defect is how the halves drift. The second
/// clause is what that line omits and a user needs — *which* flag stopped working.
///
/// **Warn, never refuse.** Three near-miss guards in this module already record
/// the hazard: a value may legitimately begin with `-` (`--temperature -0.1`,
/// `-p "-- summarize this diff"`). `require_flag_value` exempts negative numbers
/// but not free text, so refusing would break a working invocation to fix a
/// misconfiguration — over-blocking costs a working command, under-blocking a
/// silent wrong value, and nothing measured licenses the stricter choice.
pub(crate) fn flag_like_value_warning(flag: &str, token: &str, plain: bool) -> String {
    let dash = if plain { "-" } else { "—" };
    format!(
        "{YELLOW}warning:{RESET} {flag} value looks like another flag: '{token}' \
         {dash} it was consumed as the value, so '{token}' itself never took effect"
    )
}

/// Outcome of checking whether a flag is followed by a real value.
///
/// Pure classifier for `--flag <value>` style arguments. Caller decides how
/// to present the result (warn vs. hard-exit) — this keeps the helper
/// free of I/O so it can be unit-tested in isolation.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum FlagValueCheck<'a> {
    /// Next token is a usable value.
    Ok(&'a str),
    /// Next token exists but looks like another flag (e.g. `--model --provider ...`).
    /// The caller should surface a warning; not fatal because a leading `-` may
    /// also be a negative number (e.g. `--temperature -0.1`).
    FlagLike(&'a str),
    /// Next token is empty or whitespace-only (e.g. `--model ""` or `--model "  "`).
    Empty,
    /// There is no next token at all (`--model` at end of args).
    Missing,
}

/// Classify the token that follows a flag expecting a value.
///
/// This is the pure validation kernel for the `flags_needing_values` loop in
/// [`parse_args`]. The loop body used to inline this logic, which made it
/// impossible to unit-test directly and left subtle behaviour (negative
/// numbers being valid values, end-of-args being fatal) undocumented.
///
/// Behaviour:
/// - `None` → [`FlagValueCheck::Missing`]
/// - `Some("-")` or `Some("--anything")` → [`FlagValueCheck::FlagLike`]
///   (warning territory, not a hard error — the old code only warned here)
/// - `Some("-5")`, `Some("-0.1")` etc. → [`FlagValueCheck::Ok`]
///   (leading dash followed by a digit is a negative number, not a flag)
/// - anything else → [`FlagValueCheck::Ok`]
pub(crate) fn require_flag_value<'a>(next: Option<&'a String>) -> FlagValueCheck<'a> {
    match next {
        None => FlagValueCheck::Missing,
        Some(v) if v.trim().is_empty() => FlagValueCheck::Empty,
        Some(v) => {
            if v.starts_with('-') && !v.chars().nth(1).is_some_and(|c| c.is_ascii_digit()) {
                FlagValueCheck::FlagLike(v.as_str())
            } else {
                FlagValueCheck::Ok(v.as_str())
            }
        }
    }
}

/// Build the review request (effort + target) from CLI args.
///
/// Handles `yoyo review`, `yoyo review HEAD~3..HEAD`, `yoyo review --pr 123`,
/// and `yoyo review path/to/file.rs` (#1129, #1130: see `verb_flags::review_args`).
fn build_review_arg(args: &[String]) -> crate::verb_flags::ReviewArgs {
    crate::verb_flags::review_args(args.get(2..).unwrap_or_default())
}

/// Resolve API key from flags, env vars, and config file.
/// Returns `Some(key)` or `None` if no key is available.
fn resolve_api_key(args: &[String], provider: &str) -> Option<String> {
    // --api-key flag
    if let Some(key) = flag_value(args, &["--api-key"]) {
        if !key.is_empty() {
            return Some(key);
        }
    }

    // Provider's own variables, in yoagent's order (#1064)
    if let Some(key) = crate::providers::find_provider_key(provider, |v| std::env::var(v).ok()) {
        return Some(key);
    }

    // Generic fallback. Never ANTHROPIC_API_KEY: it is anthropic's own variable
    // (found above) and must not reach another provider (#1170).
    if let Ok(key) = std::env::var("API_KEY") {
        if !key.is_empty() {
            return Some(key);
        }
    }

    // Config file. An untrusted project's `api_key` is not read (#1296 B);
    // the caller's `project_trust_view` already printed the notice naming it.
    let (file_config, _) = load_config_file();
    if crate::config::loaded_config_is_project_local() && !shell_project_trusted() {
        return None;
    }
    if let Some(key) = file_config.get("api_key") {
        if !key.is_empty() {
            return Some(key.clone());
        }
    }

    None
}

/// #1296 B for the subcommands that read provider and model without going
/// through `cli::parse_args`: an untrusted project's file is read through
/// the same allowlist, trusted by the non-interactive sources only.
fn project_trust_view(
    (map, raw): (std::collections::HashMap<String, String>, String),
) -> (std::collections::HashMap<String, String>, String) {
    let untrusted = crate::config::loaded_config_is_project_local() && !shell_project_trusted();
    crate::config_paths::apply_project_trust_view(map, raw, untrusted)
}

/// Is the cwd's project trusted by a non-interactive source (flag or store)?
fn shell_project_trusted() -> bool {
    std::env::current_dir()
        .map(|cwd| crate::agent_defs::shell_trust_sources(&cwd))
        .unwrap_or_else(|_| crate::cli::is_trust_project())
}

/// Run the `yoyo review` subcommand — resolve config, build an agent,
/// run the review, and print the result. Returns an exit code (0 or 1).
fn run_review_subcommand(args: &[String], review: &crate::verb_flags::ReviewArgs) -> i32 {
    let (file_config, _) = project_trust_view(load_config_file()); // #1296

    let provider = flag_value(args, &["--provider"])
        .or_else(|| file_config.get("provider").cloned())
        .unwrap_or_else(|| "anthropic".into())
        .to_lowercase();

    let model = flag_value(args, &["--model"])
        .or_else(|| file_config.get("model").cloned())
        .unwrap_or_else(|| default_model_for_provider(&provider));

    let api_key = match resolve_api_key(args, &provider) {
        Some(key) => key,
        // A user-run server needs no key, as on the main path (cli.rs). Before
        // #1170 review only reached these with ANTHROPIC_API_KEY sent as the key.
        None if crate::model_limits_note::USER_RUN_SERVER_PROVIDERS
            .contains(&provider.as_str()) =>
        {
            "not-needed".to_string()
        }
        None => {
            let env_hint = crate::providers::provider_api_key_env(&provider).unwrap_or("API_KEY");
            eprintln!(
                "{RED}error:{RESET} No API key found.\n\
                 Set {env_hint} env var, use --api-key <key>, or add api_key to .yoyo.toml."
            );
            return 1;
        }
    };

    // #1179: a project file's URL needs trust; review runs before parse_args decides it.
    let trusted = crate::project_base_url::early_door_trusted(args);
    let base_url =
        crate::project_base_url::resolve_base_url(args, &file_config, &provider, trusted);

    let agent_config = crate::agent_builder::AgentConfig {
        model,
        api_key,
        provider,
        base_url,
        skills: SkillSet::empty(),
        system_prompt: String::new(),
        thinking: yoagent::ThinkingLevel::Off,
        max_tokens: None,
        temperature: None,
        max_turns: None,
        auto_approve: true,
        auto_commit: false,
        permissions: crate::cli::PermissionConfig::default(),
        dir_restrictions: crate::cli::DirectoryRestrictions::default(),
        context_strategy: crate::cli::ContextStrategy::Compaction,
        context_window: None,
        shell_hooks: Vec::new(),
        fallback_provider: None,
        fallback_model: None,
        auto_watch: false,
        allowed_tools: vec![],
        disallowed_tools: vec![],
        no_tools: false,
        lite: false,
        bash_cwd: None,
        appended_prompt: None,
    };

    // We're inside a tokio runtime (called from parse_args in async main),
    // so use block_in_place + block_on to run the async review.
    let result = tokio::task::block_in_place(|| {
        tokio::runtime::Handle::current().block_on(
            crate::commands_git_review::run_non_interactive_review(review, &agent_config),
        )
    });

    match result {
        Ok(review_text) => {
            // Print the clean review text to stdout (for piping)
            println!("{review_text}");
            0
        }
        Err(e) => {
            // Error already printed to stderr by build_review_content
            if e != "nothing to review" {
                eprintln!("{RED}  review failed: {e}{RESET}");
            }
            1
        }
    }
}

/// Run `yoyo gasp <arm> …`, returning the process exit code (#827).
///
/// `args` is everything after `yoyo gasp`, so `args[0]` is the arm name.
///
/// The parse half is compiled and table-tested unconditionally
/// ([`crate::gasp_cli::parse_gasp_args`]); only the half that opens the store is
/// behind the default-off `gasp` feature. A parse error exits 2 with the offending
/// flag named — the shim logs this output, so "bad arguments" alone would be
/// useless there.
fn run_gasp_subcommand(args: &[String]) -> i32 {
    match crate::gasp_cli::parse_gasp_args(args) {
        Ok(cmd) => run_parsed_gasp_command(cmd),
        Err(e) => {
            eprintln!("{RED}✗ gasp: {e}{RESET}");
            eprintln!("{DIM}  {}{RESET}", crate::gasp_cli::gasp_usage());
            2
        }
    }
}

#[cfg(feature = "gasp")]
fn run_parsed_gasp_command(cmd: crate::gasp_cli::GaspCommand) -> i32 {
    // Only `session-end` can produce a boundary sha; the other three arms return
    // `None` meaning "nothing to print", which is a different fact from
    // session-end's "nothing to commit". Captured before the move so the two are
    // never conflated.
    let is_session_end = matches!(cmd, crate::gasp_cli::GaspCommand::SessionEnd { .. });

    // We're inside a tokio runtime (called from parse_args in async main), so use
    // block_in_place + block_on, exactly as the review subcommand above does.
    let result = tokio::task::block_in_place(|| {
        tokio::runtime::Handle::current().block_on(crate::gasp_cli::run_gasp_command(cmd))
    });

    match result {
        Ok(sha) => {
            if is_session_end {
                // Byte-identical to the sidecar's own line — the shim captures
                // this output, so a reworded line is a different log.
                println!(
                    "gasp boundary commit: {}",
                    sha.as_deref().unwrap_or("(nothing to commit)")
                );
            }
            0
        }
        Err(e) => {
            eprintln!("{RED}✗ gasp: {e}{RESET}");
            1
        }
    }
}

/// The honest refusal in a default build. It must exit non-zero and must never
/// fall through to the single-prompt path — see the comment at the dispatch arm.
#[cfg(not(feature = "gasp"))]
fn run_parsed_gasp_command(_cmd: crate::gasp_cli::GaspCommand) -> i32 {
    eprintln!(
        "{RED}✗ gasp: this build has no GASP recorder — rebuild with `--features gasp`.{RESET}"
    );
    eprintln!("{DIM}  (nothing was recorded){RESET}");
    2
}

#[cfg(test)]
mod tests {
    use super::*;
    use serial_test::serial;

    fn tail(words: &[&str]) -> Vec<String> {
        words.iter().map(|s| s.to_string()).collect()
    }

    /// #886: `yoyo model list` used to sail past the Day-165 bare-word guard (which
    /// only inspects the 2-token `yoyo <word>` shape) into the single-prompt path,
    /// spending a billed LLM turn with write-capable tools to answer a question that
    /// has a deterministic handler.
    #[test]
    fn parse_model_subcommand_table() {
        let cases: &[(&[&str], ModelSubcommand)] = &[
            // No tail at all, and a whitespace-only tail: the show path.
            (&[], ModelSubcommand::Show),
            (&["   "], ModelSubcommand::Show),
            // list, bare and with a provider filter.
            (&["list"], ModelSubcommand::List(String::new())),
            (
                &["list", "anthropic"],
                ModelSubcommand::List("anthropic".into()),
            ),
            // info, bare (means "current model") and with a name.
            (&["info"], ModelSubcommand::Info(String::new())),
            (
                &["info", "claude-opus-5"],
                ModelSubcommand::Info("claude-opus-5".into()),
            ),
            // A bare model name is REFUSED, never routed to the REPL's switch path:
            // a one-shot process exits immediately, so a "switch" would be a no-op
            // wearing a success message.
            (
                &["claude-opus-5"],
                ModelSubcommand::Refuse("claude-opus-5".into()),
            ),
            (&["nonsense"], ModelSubcommand::Refuse("nonsense".into())),
            // Near-miss guard: a verb that merely RESEMBLES one we serve is refused
            // rather than guessed at, since guessing is the confident-wrong-success
            // failure this whole arm exists to avoid.
            (&["lst"], ModelSubcommand::Refuse("lst".into())),
        ];
        for (input, expected) in cases {
            assert_eq!(
                &parse_model_subcommand(&tail(input)),
                expected,
                "parse_model_subcommand({input:?})"
            );
            // #982: only a refusal exits nonzero (2, usage error).
            let want = if matches!(expected, ModelSubcommand::Refuse(_)) {
                2
            } else {
                0
            };
            assert_eq!(
                parse_model_subcommand(&tail(input)).exit_code(),
                want,
                "{input:?}"
            );
        }
    }

    /// The refusal must name `--model` (how a model is actually chosen for a
    /// one-shot run) and `/model` (where the interactive switch lives). Asserted at
    /// the emission point — the string a caller receives — not one layer below.
    #[test]
    fn model_refusal_names_the_flag_and_the_repl_switch() {
        let msg = model_refusal_message("nonsense-model-name");
        for needle in [
            "nonsense-model-name",
            "--model",
            "/model",
            "yoyo model [list",
        ] {
            assert!(
                msg.contains(needle),
                "refusal must name {needle:?}, got: {msg}"
            );
        }
    }

    #[test]
    fn test_flag_value_finds_value_for_single_flag() {
        let args = vec!["yoyo".into(), "--model".into(), "claude-sonnet".into()];
        assert_eq!(
            flag_value(&args, &["--model"]),
            Some("claude-sonnet".into()),
            "expected to find the value following --model"
        );
    }

    #[test]
    fn test_flag_value_returns_none_when_flag_missing() {
        let args = vec!["yoyo".into(), "--verbose".into()];
        assert_eq!(
            flag_value(&args, &["--model"]),
            None,
            "expected None when --model is not present"
        );
    }

    #[test]
    fn test_flag_value_returns_none_when_value_missing() {
        // Flag is the last argument — there's no value after it.
        let args = vec!["yoyo".into(), "--model".into()];
        assert_eq!(
            flag_value(&args, &["--model"]),
            None,
            "expected None when --model has no value after it"
        );
    }

    #[test]
    fn test_flag_value_supports_aliases() {
        // -p is an alias for --prompt; both should resolve.
        let short = vec!["yoyo".into(), "-p".into(), "hello".into()];
        let long = vec!["yoyo".into(), "--prompt".into(), "hello".into()];
        assert_eq!(
            flag_value(&short, &["--prompt", "-p"]),
            Some("hello".into())
        );
        assert_eq!(flag_value(&long, &["--prompt", "-p"]), Some("hello".into()));
    }

    #[test]
    fn test_flag_value_finds_first_occurrence() {
        // If a flag is repeated, take the first value (matches existing
        // .position()-based behavior in parse_args).
        let args = vec![
            "yoyo".into(),
            "--model".into(),
            "first".into(),
            "--model".into(),
            "second".into(),
        ];
        assert_eq!(
            flag_value(&args, &["--model"]),
            Some("first".into()),
            "expected the first --model value (matches prior position-based behavior)"
        );
    }

    #[test]
    fn test_flag_value_returns_none_for_empty_string() {
        // `--model ""` — the shell produces an empty string argument.
        // flag_value should treat this the same as missing.
        let args = vec!["yoyo".into(), "--model".into(), "".into()];
        assert_eq!(
            flag_value(&args, &["--model"]),
            None,
            "empty string should be treated as missing"
        );
    }

    #[test]
    fn test_flag_value_returns_none_for_whitespace_only() {
        // `--model "  "` — whitespace-only is not a valid model name.
        let args = vec!["yoyo".into(), "--model".into(), "   ".into()];
        assert_eq!(
            flag_value(&args, &["--model"]),
            None,
            "whitespace-only string should be treated as missing"
        );
    }

    #[test]
    fn test_flag_value_trims_whitespace() {
        // `--model " claude-sonnet "` — leading/trailing whitespace should be trimmed.
        let args = vec!["yoyo".into(), "--model".into(), " claude-sonnet ".into()];
        assert_eq!(
            flag_value(&args, &["--model"]),
            Some("claude-sonnet".into()),
            "leading/trailing whitespace should be trimmed"
        );
    }

    /// Near-miss guard #1 for the `flag_value` / `require_flag_value` asymmetry
    /// (blind round 91, Day 183).
    ///
    /// `require_flag_value` classifies four states (`Ok` / `FlagLike` / `Empty` /
    /// `Missing`) and `flag_value` collapses to `Option`, handling `Missing` and
    /// `Empty` and **not** `FlagLike`. Two of the three are fixtured above
    /// (`..._when_value_missing`, `..._for_empty_string`), which is exactly why the
    /// third reads as covered.
    ///
    /// This test deliberately asserts **nothing** about the `FlagLike` gap — a
    /// fixture pinning a known-wrong output would convert the defect into a green
    /// invariant. It pins the opposite direction: the values a future fix must
    /// **not** start refusing. A negative number is a legitimate value whose first
    /// byte is `-`, and `require_flag_value` already exempts it on purpose.
    #[test]
    fn flag_value_keeps_negative_numbers_which_a_flaglike_fix_must_not_refuse() {
        let args = vec!["yoyo".into(), "--temperature".into(), "-0.1".into()];
        assert_eq!(
            flag_value(&args, &["--temperature"]),
            Some("-0.1".into()),
            "a negative number is a real value, not a flag; refusing it would be a \
             regression dressed as a fix"
        );

        let int_args = vec!["yoyo".into(), "--offset".into(), "-5".into()];
        assert_eq!(
            flag_value(&int_args, &["--offset"]),
            Some("-5".into()),
            "negative integers too"
        );
    }

    /// Near-miss guard #2, and the reason the obvious one-line fix is **not**
    /// landable: `flag_value` is shared by identifier-shaped flags (`--model`,
    /// `--provider`, `--api-key`, `--base-url`) *and* by free-text flags — the
    /// `--prompt` / `-p` alias pair this very module's `test_flag_value_supports_aliases`
    /// exercises. A prompt may legitimately begin with `-`, so teaching `flag_value`
    /// to refuse every `FlagLike` token globally would silently drop a working
    /// invocation, which is worse than accepting an odd one.
    ///
    /// Pinning it makes that constraint executable instead of prose: whoever closes
    /// the gap has to keep this green, which forces the fix to be scoped to the
    /// flags whose values genuinely cannot start with `-`.
    #[test]
    fn flag_value_keeps_free_text_beginning_with_a_dash() {
        let args = vec!["yoyo".into(), "-p".into(), "-- summarize this diff".into()];
        assert_eq!(
            flag_value(&args, &["--prompt", "-p"]),
            Some("-- summarize this diff".into()),
            "a prompt is free text and may begin with '-'; this is why a blanket \
             FlagLike refusal in flag_value would be a regression"
        );
    }

    /// Near-miss guard #3 — the asymmetry itself, asserted as a fact about the
    /// **classifier** rather than as a blessing of `flag_value`'s behaviour.
    ///
    /// `require_flag_value` is the module's stated answer to "what follows this
    /// flag?", and it draws the discrimination the two guards above depend on: a
    /// negative number is `Ok`, a flag name is `FlagLike`. If a future edit ever
    /// flattened that distinction, both guards above would still pass while the
    /// property they protect had quietly evaporated, so this pins the discriminator
    /// on both sides — a discriminator tested only where it fires is vacuous green.
    #[test]
    fn require_flag_value_separates_negative_numbers_from_flag_names() {
        let neg = String::from("-0.1");
        let flag = String::from("--summarize");
        assert_eq!(
            require_flag_value(Some(&neg)),
            FlagValueCheck::Ok("-0.1"),
            "a negative number must stay Ok, or the exemption is gone"
        );
        assert_eq!(
            require_flag_value(Some(&flag)),
            FlagValueCheck::FlagLike("--summarize"),
            "a flag name must stay FlagLike, or the classifier no longer classifies"
        );
        assert_ne!(
            require_flag_value(Some(&neg)),
            require_flag_value(Some(&flag)),
            "anti-vacuous: the two tokens must land in different states, so a \
             classifier collapsed to one value cannot satisfy this test"
        );
    }

    #[test]
    fn test_require_flag_value_empty_is_empty() {
        // `--model ""` — the value exists but is empty. Should be classified as Empty.
        let empty = String::new();
        assert_eq!(
            require_flag_value(Some(&empty)),
            FlagValueCheck::Empty,
            "empty string should classify as Empty"
        );
    }

    #[test]
    fn test_require_flag_value_whitespace_is_empty() {
        // `--model "  "` — whitespace-only should also be Empty.
        let spaces = "   ".to_string();
        assert_eq!(
            require_flag_value(Some(&spaces)),
            FlagValueCheck::Empty,
            "whitespace-only string should classify as Empty"
        );
    }

    #[test]
    fn test_require_flag_value_ok_on_plain_value() {
        let next = "claude-opus-4".to_string();
        assert_eq!(
            require_flag_value(Some(&next)),
            FlagValueCheck::Ok("claude-opus-4"),
            "a plain token should be accepted as the flag's value"
        );
    }

    #[test]
    fn test_require_flag_value_missing_on_end_of_args() {
        assert_eq!(
            require_flag_value(None),
            FlagValueCheck::Missing,
            "None should classify as Missing so the caller can hard-exit"
        );
    }

    #[test]
    fn test_require_flag_value_flag_like_on_double_dash() {
        // The classic bug: `yoyo --model --provider anthropic` — the value slot
        // is occupied by another flag. Should be flagged (warning territory).
        let next = "--provider".to_string();
        assert_eq!(
            require_flag_value(Some(&next)),
            FlagValueCheck::FlagLike("--provider"),
            "a --flag next-token should classify as FlagLike, not Ok"
        );
    }

    #[test]
    fn test_require_flag_value_flag_like_on_bare_dash() {
        // Bare `-` is not a value anywhere in yoyo (no stdin marker). Treat it
        // the same way the old inline code did: warn but don't hard-exit.
        let next = "-".to_string();
        assert_eq!(
            require_flag_value(Some(&next)),
            FlagValueCheck::FlagLike("-"),
            "bare '-' is not a yoyo value and should be flagged"
        );
    }

    #[test]
    fn test_require_flag_value_accepts_negative_numbers() {
        // `--temperature -0.1` is a real use case — leading `-` followed by a
        // digit is a negative number, not a flag. This is the exact invariant
        // the old inline regex-free check was protecting; pinning it in a test
        // so a future refactor can't quietly break temperature/top-p flags.
        let negative = "-0.1".to_string();
        assert_eq!(
            require_flag_value(Some(&negative)),
            FlagValueCheck::Ok("-0.1"),
            "negative numbers must survive as plain values"
        );

        let neg_int = "-5".to_string();
        assert_eq!(
            require_flag_value(Some(&neg_int)),
            FlagValueCheck::Ok("-5"),
            "negative integers must survive as plain values"
        );
    }

    #[test]
    fn test_try_dispatch_subcommand_help_long() {
        // --help should be dispatched (returns Some(None) — handled, parse_args returns None)
        let args = vec!["yoyo".into(), "--help".into()];
        let result = try_dispatch_subcommand(&args);
        assert!(
            matches!(result, Some(None)),
            "expected Some(None) for --help"
        );
    }

    #[test]
    fn test_try_dispatch_subcommand_help_short() {
        // -h alias should also dispatch
        let args = vec!["yoyo".into(), "-h".into()];
        let result = try_dispatch_subcommand(&args);
        assert!(matches!(result, Some(None)), "expected Some(None) for -h");
    }

    #[test]
    fn test_try_dispatch_subcommand_version_long() {
        let args = vec!["yoyo".into(), "--version".into()];
        let result = try_dispatch_subcommand(&args);
        assert!(
            matches!(result, Some(None)),
            "expected Some(None) for --version"
        );
    }

    #[test]
    fn test_try_dispatch_subcommand_version_short() {
        let args = vec!["yoyo".into(), "-V".into()];
        let result = try_dispatch_subcommand(&args);
        assert!(matches!(result, Some(None)), "expected Some(None) for -V");
    }

    #[test]
    fn test_try_dispatch_subcommand_falls_through_on_unknown_flag() {
        // An unknown flag should NOT be dispatched as a subcommand —
        // returns None so parse_args continues to flag parsing.
        let args = vec!["yoyo".into(), "--unknown-flag".into()];
        let result = try_dispatch_subcommand(&args);
        assert!(result.is_none(), "expected None for --unknown-flag");
    }

    #[test]
    fn test_try_dispatch_subcommand_falls_through_on_empty_args() {
        // Empty args list should fall through (no subcommand to dispatch).
        let args: Vec<String> = vec![];
        let result = try_dispatch_subcommand(&args);
        assert!(result.is_none(), "expected None for empty args");
    }

    #[test]
    fn test_try_dispatch_subcommand_falls_through_on_normal_flags() {
        // Normal flag combinations should fall through to parse_args's main loop.
        let args = vec![
            "yoyo".into(),
            "--model".into(),
            "claude-sonnet-4-5".into(),
            "--prompt".into(),
            "hello".into(),
        ];
        let result = try_dispatch_subcommand(&args);
        assert!(result.is_none(), "expected None for normal flag combo");
    }

    #[test]
    fn test_try_dispatch_subcommand_help_wins_over_other_flags() {
        // If --help appears anywhere in the args, it should still dispatch.
        let args = vec![
            "yoyo".into(),
            "--model".into(),
            "claude-sonnet-4-5".into(),
            "--help".into(),
        ];
        let result = try_dispatch_subcommand(&args);
        assert!(
            matches!(result, Some(None)),
            "expected --help to dispatch even with other flags"
        );
    }

    #[test]
    fn test_try_dispatch_subcommand_falls_through_on_unknown_subcommand() {
        // Regression guard for the doctor/health wiring (Day 47): unknown
        // positional subcommands must still fall through to flag parsing.
        // If we accidentally swallow them in try_dispatch_subcommand, every
        // positional token (e.g. a stray filename) would silently exit yoyo.
        let args = vec!["yoyo".into(), "not-a-real-subcommand".into()];
        let result = try_dispatch_subcommand(&args);
        assert!(
            result.is_none(),
            "expected None for an unknown positional subcommand"
        );
    }

    #[test]
    fn test_try_dispatch_subcommand_help_bare() {
        // `yoyo help` (bare word, no dashes) should dispatch the same as --help.
        let args = vec!["yoyo".into(), "help".into()];
        let result = try_dispatch_subcommand(&args);
        assert!(
            matches!(result, Some(None)),
            "expected Some(None) for bare `help` subcommand"
        );
    }

    #[test]
    fn test_try_dispatch_subcommand_version_bare() {
        // `yoyo version` (bare word) should dispatch the same as --version.
        let args = vec!["yoyo".into(), "version".into()];
        let result = try_dispatch_subcommand(&args);
        assert!(
            matches!(result, Some(None)),
            "expected Some(None) for bare `version` subcommand"
        );
    }

    /// Was `#[ignore]`d after it ran the real linter in-process and the arm's
    /// exit killed this whole test binary (#1187). It now tests the arm's
    /// decision, `lint_shell_status`, on inputs that run no linter: bare
    /// `yoyo lint` would spawn cargo inside cargo and depend on the tree's
    /// lint state. The linter-ran paths are covered against the built binary
    /// by `lint_exits_with_the_linters_code_when_it_ran_and_failed`.
    #[test]
    fn test_try_dispatch_subcommand_lint() {
        let argv =
            |parts: &[&str]| -> Vec<String> { parts.iter().map(|s| s.to_string()).collect() };
        // Unknown subcommand: usage error (#1009).
        assert_eq!(lint_shell_status(&argv(&["yoyo", "lint", "zz"])), 2);
        // `lint fix` needs a live session: the shell-refusal code (#982).
        assert_eq!(
            lint_shell_status(&argv(&["yoyo", "lint", "fix"])),
            crate::setup::SETUP_NOT_INTERACTIVE_EXIT
        );
        // The door itself: a unit test that reaches it fails by name.
        let reached = std::panic::catch_unwind(|| exit_if_nonzero(2));
        let msg = reached.expect_err("the exit door must panic under cfg(test)");
        let msg = msg.downcast_ref::<String>().cloned().unwrap_or_default();
        assert!(msg.contains("code 2") && msg.contains("#1187"), "{msg}");
        // Code 0 is not an exit: the arm returns `Some(None)`.
        exit_if_nonzero(0);
    }

    #[test]
    #[ignore] // Runs `cargo test` recursively — verified manually, skip in CI
    fn test_try_dispatch_subcommand_test() {
        let args = vec!["yoyo".into(), "test".into()];
        let result = try_dispatch_subcommand(&args);
        assert!(
            matches!(result, Some(None)),
            "expected Some(None) for bare `test` subcommand"
        );
    }

    #[test]
    fn test_try_dispatch_subcommand_tree() {
        let args = vec!["yoyo".into(), "tree".into()];
        let result = try_dispatch_subcommand(&args);
        assert!(
            matches!(result, Some(None)),
            "expected Some(None) for bare `tree` subcommand"
        );
    }

    #[test]
    fn test_try_dispatch_subcommand_map() {
        let args = vec!["yoyo".into(), "map".into()];
        let result = try_dispatch_subcommand(&args);
        assert!(
            matches!(result, Some(None)),
            "expected Some(None) for bare `map` subcommand"
        );
    }

    #[test]
    fn test_try_dispatch_subcommand_run_no_args() {
        // Bare `yoyo run` now exits 2 via `process::exit`, which would kill the
        // test binary, so pin the core the arm calls: its input, and `None`
        // (usage, nothing ran) — the branch the arm maps to 2.
        let args: Vec<String> = vec!["yoyo".into(), "run".into()];
        assert_eq!(quote_args_as_command(&args), "/run");
        assert!(crate::commands_run::handle_run_with_status("/run", Shell).is_none());
    }

    #[test]
    fn test_try_dispatch_subcommand_diff() {
        // #982: the `diff` arm now calls `exit_if_nonzero`, which would kill
        // the test binary from a non-git cwd, so test the status core the arm
        // calls. `cargo test` runs from the crate root, a git checkout.
        assert_eq!(crate::commands_git::handle_diff_status("/diff"), 0);
        // #1008: the arm now calls the argv core, so pin that one too.
        assert_eq!(crate::commands_git::handle_diff_argv_status(&[]), 0);
    }

    #[test]
    fn test_try_dispatch_subcommand_commit() {
        // #982: test the status core the arm calls (see the `diff` test).
        // #1345: `--dry-run`, never the bare form. Bare `/commit` with anything
        // staged in this repo read EOF on stdin as "yes" and committed it
        // (15d1cdbc, 2026-12-19); dry-run reads the staged diff, never commits.
        assert_eq!(
            crate::commands_git::handle_commit_status("/commit --dry-run"),
            0
        );
        // #1008: the arm now calls the argv core, so pin that one too.
        let dry = ["--dry-run".to_string()];
        assert_eq!(crate::commands_git::handle_commit_argv_status(&dry), 0);
    }

    #[test]
    fn test_try_dispatch_subcommand_blame() {
        // `yoyo blame` with no file should still dispatch (shows error message).
        // #982: test the status core the arm calls (see the `diff` test).
        // A usage error now exits 2 (#982: it used to stay 0, which this test
        // pinned); the binary-level pin is `bare_blame_is_a_usage_error_and_exits_two`.
        assert_eq!(
            crate::commands_git_review::handle_blame_status("/blame", Shell),
            2
        );
    }

    #[test]
    fn test_try_dispatch_subcommand_risk_bare() {
        // `yoyo risk` (bare, read-only) dispatches to handle_risk, which reads
        // the source tree and prints risk scores. Assert only the routing
        // decision — don't invoke the snapshot-writing path here.
        let args = vec!["yoyo".into(), "risk".into()];
        let result = try_dispatch_subcommand(&args);
        assert!(
            matches!(result, Some(None)),
            "expected Some(None) for bare `risk` subcommand"
        );
    }

    #[test]
    fn test_try_dispatch_subcommand_risk_near_miss_falls_through() {
        // Paired negative: the discriminator must stay silent on a near-miss.
        // `risky` differs from `risk` by one char and must NOT be swallowed —
        // it falls through to flag parsing (returns None), so a stray token
        // never silently exits yoyo.
        let args = vec!["yoyo".into(), "risky".into()];
        let result = try_dispatch_subcommand(&args);
        assert!(
            result.is_none(),
            "expected None for near-miss `risky` (must not be swallowed by the risk arm)"
        );
    }

    #[test]
    fn test_build_risk_input_snapshot_contract() {
        // Contract test for the `yoyo risk snapshot` CLI path the evolve
        // harness's paste-diff depends on. The dispatch arm reconstructs the
        // `/risk <sub>` string that `handle_risk` routes on; a wrong mapping
        // here silently sends the snapshot to nowhere. We assert the pure
        // reconstruction (no `.yoyo/` write) so the contract is locked without
        // triggering the real snapshot-append side effect.
        let snapshot_tail = vec!["snapshot".to_string()];
        assert_eq!(
            build_risk_input(&snapshot_tail),
            "/risk snapshot",
            "`yoyo risk snapshot` must reconstruct exactly `/risk snapshot`"
        );

        // Bare `yoyo risk` (empty tail) → `/risk` (read-only score display).
        assert_eq!(
            build_risk_input(&[]),
            "/risk",
            "bare `yoyo risk` must reconstruct `/risk`"
        );

        // A sibling writing subcommand routes the same way.
        let validate_tail = vec!["validate".to_string()];
        assert_eq!(build_risk_input(&validate_tail), "/risk validate");

        // Flags after the subcommand are preserved verbatim.
        let flagged = vec!["--all".to_string()];
        assert_eq!(build_risk_input(&flagged), "/risk --all");
    }

    #[test]
    fn test_build_risk_input_validate_contract() {
        // Contract test for the `yoyo risk validate` CLI path that the evolve
        // harness's wrap-up patch (issue: "wire risk validate into evolve.sh")
        // depends on. The harness will call `$YOYO_BIN risk validate` once per
        // session so the prediction meter's *validation* half accumulates the
        // same way `risk snapshot` (#575) feeds the snapshot half.
        //
        // `handle_risk` routes on the reconstructed `/risk <sub>` string, so if
        // this mapping ever drifts the harness call silently writes nothing to
        // `.yoyo/risk_validations.jsonl` and the meter stays starved. We assert
        // the pure reconstruction only (no `.yoyo/` write side effect), so the
        // contract is locked without invoking the real validate dispatch.
        let validate_tail = vec!["validate".to_string()];
        assert_eq!(
            build_risk_input(&validate_tail),
            "/risk validate",
            "`yoyo risk validate` must reconstruct exactly `/risk validate`"
        );
    }

    #[test]
    fn test_try_dispatch_subcommand_grep() {
        // #982: the `grep` arm now calls `exit_if_nonzero`, which would kill
        // the test binary if grep ever errored, so test the status core the
        // arm calls (see the `diff` test). The arm's input is exactly this.
        let args: Vec<String> = vec!["yoyo".into(), "grep".into(), "TODO".into()];
        let input = quote_args_as_command(&args);
        assert_eq!(input, "/grep TODO");
        assert_eq!(crate::commands_search::handle_grep_status(&input, Shell), 0);
    }

    #[test]
    fn test_try_dispatch_subcommand_find() {
        let args = vec!["yoyo".into(), "find".into(), "main".into()];
        let result = try_dispatch_subcommand(&args);
        assert!(
            matches!(result, Some(None)),
            "expected Some(None) for `find` subcommand"
        );
    }

    fn argv(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn find_pattern_from_argv_table() {
        // #982/#1009: one argv element reaches `/find` verbatim; zero is the
        // handler's usage path (empty pattern); two or more is refused.
        let ok_rows: [(&[&str], &str); 4] = [
            (&[], ""),
            (&["main"], "main"),
            (&["a b"], "a b"),
            (&["say \"hi\""], "say \"hi\""),
        ];
        for (input, want) in ok_rows {
            assert_eq!(
                find_pattern_from_argv(&argv(input)),
                Ok(want.to_string()),
                "input {input:?}"
            );
        }
        assert_eq!(
            find_pattern_from_argv(&argv(&["main", "src"])),
            Err("  find takes ONE pattern and has no path argument; got 2 arguments: 'main' 'src'.\n  \
                 To search for a name that contains a space, pass it as one quoted argument: yoyo find \"main src\""
                .to_string())
        );
        assert_eq!(
            find_pattern_from_argv(&argv(&["a", "b", "c"])),
            Err("  find takes ONE pattern and has no path argument; got 3 arguments: 'a' 'b' 'c'.\n  \
                 To search for a name that contains a space, pass it as one quoted argument: yoyo find \"a b c\""
                .to_string())
        );
    }

    #[test]
    fn find_pattern_from_argv_plain_arg_is_byte_identical() {
        // Near miss: the common case must not change at all.
        assert_eq!(
            find_pattern_from_argv(&argv(&["main"])).as_deref(),
            Ok("main")
        );
    }

    #[test]
    fn find_pattern_refusal_escapes_control_bytes() {
        let hostile = "x\u{1b}[31m";
        assert!(hostile.as_bytes().contains(&0x1b), "fixture carries ESC");
        let err = find_pattern_from_argv(&argv(&[hostile, "y"])).unwrap_err();
        assert!(!err.as_bytes().contains(&0x1b), "{err:?}");
    }

    #[test]
    fn test_try_dispatch_subcommand_index() {
        let args = vec!["yoyo".into(), "index".into()];
        let result = try_dispatch_subcommand(&args);
        assert!(
            matches!(result, Some(None)),
            "expected Some(None) for `index` subcommand"
        );
    }

    #[test]
    fn test_try_dispatch_subcommand_ast_and_def() {
        // The shapes from the Day 169 assessment, which used to fall straight
        // through to the paid single-prompt path. Asserted at the level a caller
        // observes — the dispatcher says "handled", not "fell through". `sg` may be
        // absent and `src/` makes #767's bare-path refusal fire; both are
        // handler-internal outcomes that leave the routing decision the same.
        let cases: &[&[&str]] = &[
            // Day 231 (#982): the Day 169 shape `ast $X.unwrap() src/` is now the
            // #767 bare-path usage error, which exits 2 inside the arm and would
            // kill this test binary; its code is pinned by
            // `unknown_verbs_exit_with_the_usage_code`. Day 244: the two `--in`
            // ast shapes now exit 2 (sg missing) or 1 (no match) inside the arm
            // too, so their routing is pinned against the real binary instead:
            // tests/integration.rs `ast_exit_status_*` runs both argv shapes.
            &["yoyo", "def", "handle_goal"],
        ];
        for case in cases {
            let args: Vec<String> = case.iter().map(|s| s.to_string()).collect();
            assert!(
                matches!(try_dispatch_subcommand(&args), Some(None)),
                "expected Some(None) for {case:?} — falling through starts a paid LLM turn"
            );
        }
    }

    #[test]
    fn test_search_verbs_are_not_claimed_as_unknown_words() {
        // The bare two-token forms (`yoyo ast`, `yoyo def`) used to be caught by the
        // near-miss guard; now that they route, they must reach the handler's own
        // usage message instead of being called unknown.
        for verb in ["ast", "def"] {
            assert!(
                ROUTED_SUBCOMMANDS.contains(&verb),
                "`{verb}` must be in ROUTED_SUBCOMMANDS"
            );
            let args = vec!["yoyo".to_string(), verb.to_string()];
            let word = bare_word_arg(&args).expect("`yoyo <verb>` is the bare-word shape");
            assert_eq!(
                bare_word_near_miss(word),
                None,
                "the near-miss guard must not claim `{verb}` as an unknown command"
            );
        }
    }

    #[test]
    fn test_try_dispatch_subcommand_update() {
        let args = vec!["yoyo".into(), "update".into()];
        let result = try_dispatch_subcommand(&args);
        assert!(
            matches!(result, Some(None)),
            "expected Some(None) for `update` subcommand"
        );
    }

    /// Bare `docs` now exits 2 through `exit_if_nonzero` (#982), which would
    /// end this test process if dispatched here, so this pins the exact code
    /// the `docs` arm passes to `exit_if_nonzero`: the arm's own input
    /// builder and the handler's status, for the bare (usage) shape.
    #[test]
    fn test_try_dispatch_subcommand_docs() {
        let args: Vec<String> = vec!["yoyo".into(), "docs".into()];
        let input = quote_args_as_command(&args);
        assert_eq!(input, "/docs");
        assert_eq!(
            crate::commands_project::handle_docs_status(&input, Shell),
            2
        );
    }

    #[test]
    fn test_try_dispatch_subcommand_watch() {
        // `yoyo watch status` should dispatch (reports that watch is a session
        // setting and what auto_watch would arm; #1088).
        let args = vec!["yoyo".into(), "watch".into(), "status".into()];
        let result = try_dispatch_subcommand(&args);
        assert!(
            matches!(result, Some(None)),
            "expected Some(None) for `watch` subcommand"
        );
    }

    #[test]
    fn test_try_dispatch_subcommand_status() {
        let args = vec!["yoyo".into(), "status".into()];
        let result = try_dispatch_subcommand(&args);
        assert!(
            matches!(result, Some(None)),
            "expected Some(None) for `status` subcommand"
        );
    }

    #[test]
    fn test_try_dispatch_subcommand_undo() {
        // Bare `yoyo undo` with no session — should dispatch (shows fallback message).
        let args = vec!["yoyo".into(), "undo".into()];
        let result = try_dispatch_subcommand(&args);
        assert!(
            matches!(result, Some(None)),
            "expected Some(None) for `undo` subcommand"
        );
    }

    #[test]
    fn test_try_dispatch_subcommand_changelog() {
        let args = vec!["yoyo".into(), "changelog".into()];
        let result = try_dispatch_subcommand(&args);
        assert!(
            matches!(result, Some(None)),
            "expected Some(None) for `changelog` subcommand"
        );
    }

    #[test]
    fn test_try_dispatch_subcommand_changelog_with_count() {
        let args = vec!["yoyo".into(), "changelog".into(), "20".into()];
        let result = try_dispatch_subcommand(&args);
        assert!(
            matches!(result, Some(None)),
            "expected Some(None) for `changelog 20` subcommand"
        );
    }

    #[test]
    fn test_try_dispatch_subcommand_config() {
        let args = vec!["yoyo".into(), "config".into()];
        let result = try_dispatch_subcommand(&args);
        assert!(
            matches!(result, Some(None)),
            "expected Some(None) for bare `config` subcommand"
        );
    }

    #[test]
    fn test_try_dispatch_subcommand_config_show() {
        let args = vec!["yoyo".into(), "config".into(), "show".into()];
        let result = try_dispatch_subcommand(&args);
        assert!(
            matches!(result, Some(None)),
            "expected Some(None) for `config show` subcommand"
        );
    }

    #[test]
    fn test_try_dispatch_subcommand_config_unknown() {
        // #982: the unknown/refused `config` arm now exits 2, which would kill
        // this test binary, so the dispatch of `config edit` (and `config zzz`,
        // `config set`) is pinned at binary level in tests/integration.rs
        // (`config_set_and_edit_refusals_exit_two`,
        // `config_unknown_subcommand_refusal_exits_two`). In-process, pin that
        // the arm still routes the refusal through the exit helper.
        let src =
            std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/dispatch_sub.rs"))
                .expect("read own source");
        let arm = src
            .find(concat!("\"config", "\" =>"))
            .expect("config arm exists");
        let end = src[arm..]
            .find(concat!("\"permissions", "\" =>"))
            .expect("permissions arm follows");
        let body = &src[arm..arm + end];
        assert!(body.contains(concat!("exit_if_nonzero(", "2)")), "{body}");
    }

    #[test]
    fn test_try_dispatch_subcommand_permissions() {
        let args = vec!["yoyo".into(), "permissions".into()];
        let result = try_dispatch_subcommand(&args);
        assert!(
            matches!(result, Some(None)),
            "expected Some(None) for `permissions` subcommand"
        );
    }

    #[test]
    fn test_permissions_subcommand_routes_through_the_project_gate() {
        // #749 item 3: `yoyo permissions` parses the raw config independently,
        // so it is a *second* entry point that must apply the same gate — a
        // per-token pass is not a per-entry-point pass. This view is where a
        // user goes to check what is in force; showing a refused `allow`
        // pattern as active would be a lie exactly there. Source-level pin so
        // a later refactor of the arm cannot silently drop the gate.
        let src =
            std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/dispatch_sub.rs"))
                .expect("read own source");
        let marker = "\"permissions\" =>";
        let arm_start = src.find(marker).expect("permissions arm exists");
        // Bound the search to this arm, not the whole file.
        let arm = &src[arm_start..];
        let arm_end = arm.find("\"todo\" =>").unwrap_or(arm.len());
        let arm = &arm[..arm_end];
        assert!(
            arm.contains("gate_project_permissions"),
            "the `permissions` arm must route through cli::gate_project_permissions"
        );
        assert!(
            arm.contains("project_permission_refusal_message"),
            "a refusal in this arm must be announced, never silent"
        );
    }

    #[test]
    fn test_try_dispatch_subcommand_todo() {
        let args = vec!["yoyo".into(), "todo".into()];
        let result = try_dispatch_subcommand(&args);
        assert!(
            matches!(result, Some(None)),
            "expected Some(None) for bare `todo` subcommand"
        );
    }

    #[test]
    fn test_try_dispatch_subcommand_todo_list() {
        let args = vec!["yoyo".into(), "todo".into(), "list".into()];
        let result = try_dispatch_subcommand(&args);
        assert!(
            matches!(result, Some(None)),
            "expected Some(None) for `todo list` subcommand"
        );
    }

    #[test]
    fn test_try_dispatch_subcommand_memories() {
        let args = vec!["yoyo".into(), "memories".into()];
        let result = try_dispatch_subcommand(&args);
        assert!(
            matches!(result, Some(None)),
            "expected Some(None) for `memories` subcommand"
        );
    }

    #[test]
    fn join_args_multi_word_has_no_quote_chars() {
        // #679 finding 2: `yoyo todo add "fix the parser"` must not store
        // literal quote characters — handle_todo takes the remainder verbatim.
        let args: Vec<String> = vec!["yoyo", "todo", "add", "fix the parser"]
            .into_iter()
            .map(String::from)
            .collect();
        let input = join_args_as_command(&args);
        assert_eq!(input, "/todo add fix the parser");
        assert!(
            !input.contains('"'),
            "plain join must not introduce quote chars"
        );
    }

    #[test]
    fn join_args_single_word_unchanged() {
        let args: Vec<String> = vec!["yoyo", "todo", "add", "refactor"]
            .into_iter()
            .map(String::from)
            .collect();
        assert_eq!(join_args_as_command(&args), "/todo add refactor");
    }

    #[test]
    fn goal_args_need_session_is_true_only_for_the_check_verb() {
        // Mirrors handle_goal's parse: `arg == "check"` and nothing else.
        // A false positive here would refuse a working command; a false
        // negative would let the verify command run behind a refusal (#754).
        let cases: &[(&[&str], bool)] = &[
            (&["yoyo", "goal", "check"], true),
            (&["yoyo", "goal", "set", "ship the thing"], false),
            (&["yoyo", "goal", "show"], false),
            (&["yoyo", "goal", "clear"], false),
            (&["yoyo", "goal", "verify", "cargo test"], false),
            (&["yoyo", "goal"], false),
            // Prefix must not match a longer word.
            (&["yoyo", "goal", "checkpoint"], false),
            // handle_goal's check arm is exact equality, so trailing text falls
            // through to its unknown-subcommand branch, which runs nothing.
            (&["yoyo", "goal", "check", "now"], false),
        ];
        for (argv, expected) in cases {
            let args: Vec<String> = argv.iter().map(|s| String::from(*s)).collect();
            assert_eq!(
                goal_args_need_session(&args),
                *expected,
                "goal_args_need_session({argv:?}) should be {expected}"
            );
        }
    }

    #[test]
    fn needs_session_refusals_exit_with_the_shell_refusal_code() {
        // #982: `yoyo extended` and `yoyo goal check` printed "requires an
        // interactive session", ran nothing, and exited 0. Pinned through the
        // status-returning cores, never an in-process dispatch (the arm now
        // calls process::exit, which would kill this test binary).
        let code = crate::setup::SETUP_NOT_INTERACTIVE_EXIT;
        assert_ne!(code, 0, "a refusal must not read as success");
        assert_eq!(extended_shell_status(), code);
        let argv =
            |parts: &[&str]| -> Vec<String> { parts.iter().map(|s| s.to_string()).collect() };
        let tmp = tempfile::TempDir::new().expect("create temp dir");
        crate::commands_goal::with_goal_base_dir(tmp.path(), || {
            assert_eq!(goal_shell_status(&argv(&["yoyo", "goal", "check"])), code);
            // #754 still holds: the refusal ran nothing, so no goal file appeared.
            assert!(!tmp.path().join(".yoyo").exists());
            // Near-miss: verbs on the same arm that do run still succeed.
            assert_eq!(goal_shell_status(&argv(&["yoyo", "goal"])), 0);
            assert_eq!(
                goal_shell_status(&argv(&["yoyo", "goal", "set", "ship it"])),
                0
            );
            assert_eq!(
                crate::commands_goal::load_goal().as_deref(),
                Some("ship it")
            );
            assert_eq!(goal_shell_status(&argv(&["yoyo", "goal", "show"])), 0);
        });
    }

    #[test]
    fn unknown_verbs_exit_with_the_usage_code() {
        // #982: goal, todo and bare ast printed their usage and exited 0.
        let argv =
            |parts: &[&str]| -> Vec<String> { parts.iter().map(|s| s.to_string()).collect() };
        let tmp = tempfile::TempDir::new().expect("create temp dir");
        crate::commands_goal::with_goal_base_dir(tmp.path(), || {
            assert_eq!(goal_shell_status(&argv(&["yoyo", "goal", "frobnicate"])), 2);
            assert_eq!(
                goal_shell_status(&argv(&["yoyo", "goal", "check", "now"])),
                2
            );
            // The unknown verb wrote nothing.
            assert!(!tmp.path().join(".yoyo").exists());
            // Near-miss: real verbs still succeed.
            assert_eq!(goal_shell_status(&argv(&["yoyo", "goal"])), 0);
            assert_eq!(goal_shell_status(&argv(&["yoyo", "goal", "show"])), 0);
        });

        assert_eq!(todo_shell_status("zzz"), 2);
        assert_eq!(todo_shell_status("lst"), 2);
        for verb in ["", "list", "board"] {
            assert_eq!(todo_shell_status(verb), 0, "todo {verb:?} is a real verb");
        }
        for verb in crate::commands_todo::TODO_VERBS {
            assert_eq!(todo_shell_status(verb), 0, "todo {verb} is a real verb");
        }

        // The usage rows return before sg is looked for, so they are hermetic.
        let ast_status = |i: &str| crate::commands_ast_grep::handle_ast_grep_status(i, Shell);
        assert_eq!(ast_status("/ast"), 2);
        assert_eq!(ast_status("/ast --lang"), 2);
        // The #767 bare positional path (needs `src/` to exist; tests run at the
        // crate root) is a usage error too.
        assert_eq!(ast_status("/ast $X.unwrap() src/"), 2);
        // Near-miss: a well-formed query is not a usage error, whether or not
        // sg is installed to run it (its run status is pinned in
        // commands_ast_grep_tests.rs, where sg's presence is controlled).
        let parses = crate::commands_ast_grep::parse_ast_grep_args;
        assert!(parses("/ast $X.unwrap() --in src/").is_ok());
        assert!(parses("/ast $X.unwrap()").is_ok());
    }

    #[test]
    fn join_args_goal_set_multi_word() {
        // Helper-level check for the goal arm's input shape; the routing-level
        // proof lives in goal_set_routing_stores_multi_word_goal_without_quotes.
        let args: Vec<String> = vec!["yoyo", "goal", "set", "ship the parser fix"]
            .into_iter()
            .map(String::from)
            .collect();
        assert_eq!(join_args_as_command(&args), "/goal set ship the parser fix");
    }

    #[test]
    fn goal_set_routing_stores_multi_word_goal_without_quotes() {
        // #679 finding 2, twin arm (Day 151 sweep): the `goal` CLI arm must
        // plain-join, not re-quote, because handle_goal's `set` takes its
        // remainder verbatim (no tokenize_quoted in commands_goal.rs).
        // End-to-end through try_dispatch_subcommand: what lands in
        // .yoyo/goal.md must be the words, never `"words"`.
        //
        // #780: this drives the real route (handle_goal -> save_goal ->
        // goal_path -> goal_base) rooted at a temp dir via the goal module's
        // own thread-local seam, instead of moving the process CWD. The chdir
        // it used to do was process-global, so it corrupted any concurrently
        // running test resolving a relative path — `#[serial]` did not help,
        // since that only serialises against other `#[serial]` tests and left
        // unmarked CWD *readers* (setup::tests) exposed. The `#[serial]` was
        // removed with the chdir: keeping it would be a false record of which
        // tests are dangerous.
        let tmp = tempfile::TempDir::new().expect("create temp dir");
        crate::commands_goal::with_goal_base_dir(tmp.path(), || {
            let args: Vec<String> = vec!["yoyo", "goal", "set", "ship the parser fix"]
                .into_iter()
                .map(String::from)
                .collect();
            let result = try_dispatch_subcommand(&args);
            let stored = crate::commands_goal::load_goal();
            assert!(
                matches!(result, Some(None)),
                "expected Some(None) for `goal set` subcommand"
            );
            let stored = stored.expect("goal should have been saved");
            assert_eq!(stored, "ship the parser fix");
            assert!(
                !stored.contains('"'),
                "stored goal must not contain literal quote chars, got: {stored}"
            );
            // The seam is load-bearing, so assert it at the emission point —
            // the file on disk, not just the value read back. Without this a
            // future regression that resolved against the process CWD again
            // could still pass every assertion above by writing the real repo's
            // .yoyo/goal.md, which is exactly the damage #780 is about.
            assert!(
                tmp.path().join(".yoyo/goal.md").exists(),
                "goal must be written under the temp root, not the process CWD"
            );
        });
    }

    #[test]
    fn quote_args_simple() {
        let args: Vec<String> = vec!["yoyo", "grep", "TODO"]
            .into_iter()
            .map(String::from)
            .collect();
        assert_eq!(quote_args_as_command(&args), "/grep TODO");
    }

    #[test]
    fn quote_args_multi_word() {
        let args: Vec<String> = vec!["yoyo", "grep", "fn main"]
            .into_iter()
            .map(String::from)
            .collect();
        assert_eq!(quote_args_as_command(&args), r#"/grep "fn main""#);
    }

    #[test]
    fn quote_args_multi_word_with_path() {
        let args: Vec<String> = vec!["yoyo", "grep", "fn main", "src/"]
            .into_iter()
            .map(String::from)
            .collect();
        assert_eq!(quote_args_as_command(&args), r#"/grep "fn main" src/"#);
    }

    #[test]
    fn quote_args_no_unnecessary_quoting() {
        let args: Vec<String> = vec!["yoyo", "diff", "--staged"]
            .into_iter()
            .map(String::from)
            .collect();
        assert_eq!(quote_args_as_command(&args), "/diff --staged");
    }

    #[test]
    fn quote_args_tab_in_arg() {
        let args: Vec<String> = vec!["yoyo", "grep", "has\ttab"]
            .into_iter()
            .map(String::from)
            .collect();
        assert_eq!(quote_args_as_command(&args), "/grep \"has\ttab\"");
    }

    #[test]
    fn test_build_review_arg_empty() {
        let args: Vec<String> = vec!["yoyo", "review"]
            .into_iter()
            .map(String::from)
            .collect();
        assert_eq!(build_review_arg(&args).target, "");
    }

    #[test]
    fn test_build_review_arg_commit_range() {
        let args: Vec<String> = vec!["yoyo", "review", "HEAD~3..HEAD"]
            .into_iter()
            .map(String::from)
            .collect();
        assert_eq!(build_review_arg(&args).target, "HEAD~3..HEAD");
    }

    #[test]
    fn test_build_review_arg_pr_flag() {
        let args: Vec<String> = vec!["yoyo", "review", "--pr", "123"]
            .into_iter()
            .map(String::from)
            .collect();
        assert_eq!(build_review_arg(&args).target, "--pr 123");
    }

    #[test]
    fn test_build_review_arg_file() {
        let args: Vec<String> = vec!["yoyo", "review", "src/main.rs"]
            .into_iter()
            .map(String::from)
            .collect();
        assert_eq!(build_review_arg(&args).target, "src/main.rs");
    }

    #[test]
    #[serial]
    fn test_resolve_api_key_from_env() {
        // This tests the env var fallback chain — set a test var and verify
        std::env::set_var("ANTHROPIC_API_KEY", "sk-test-review");
        let args: Vec<String> = vec!["yoyo".into(), "review".into()];
        let key = resolve_api_key(&args, "anthropic");
        assert_eq!(key, Some("sk-test-review".to_string()));
        std::env::remove_var("ANTHROPIC_API_KEY");
    }

    #[test]
    #[serial]
    fn test_resolve_api_key_flag_overrides_env() {
        std::env::set_var("ANTHROPIC_API_KEY", "sk-from-env");
        let args: Vec<String> = vec![
            "yoyo".into(),
            "review".into(),
            "--api-key".into(),
            "sk-from-flag".into(),
        ];
        let key = resolve_api_key(&args, "anthropic");
        assert_eq!(key, Some("sk-from-flag".to_string()));
        std::env::remove_var("ANTHROPIC_API_KEY");
    }

    #[test]
    fn test_strip_flag_with_value_removes_skills_flag() {
        let args: Vec<String> = vec!["skill", "list", "--skills", "./skills"]
            .into_iter()
            .map(String::from)
            .collect();
        let filtered = strip_flag_with_value(&args, "--skills");
        assert_eq!(filtered, vec!["skill", "list"]);
    }

    #[test]
    fn test_strip_flag_with_value_preserves_other_args() {
        let args: Vec<String> = vec!["skill", "show", "my-skill", "--skills", "./skills"]
            .into_iter()
            .map(String::from)
            .collect();
        let filtered = strip_flag_with_value(&args, "--skills");
        assert_eq!(filtered, vec!["skill", "show", "my-skill"]);
    }

    #[test]
    fn test_strip_flag_with_value_no_flag_unchanged() {
        let args: Vec<String> = vec!["skill", "list"]
            .into_iter()
            .map(String::from)
            .collect();
        let filtered = strip_flag_with_value(&args, "--skills");
        assert_eq!(filtered, vec!["skill", "list"]);
    }

    #[test]
    fn test_strip_flag_with_value_multiple_flags() {
        let args: Vec<String> = vec!["skill", "list", "--skills", "./a", "--skills", "./b"]
            .into_iter()
            .map(String::from)
            .collect();
        let filtered = strip_flag_with_value(&args, "--skills");
        assert_eq!(filtered, vec!["skill", "list"]);
    }

    #[test]
    fn test_skill_subcommand_strips_skills_flag_from_input() {
        // Simulates what the "skill" match arm does: strip --skills, then
        // build the /command string that handle_skill receives.
        let args: Vec<String> = vec!["skill", "list", "--skills", "./skills"]
            .into_iter()
            .map(String::from)
            .collect();
        let filtered = strip_flag_with_value(&args, "--skills");
        let input = quote_args_as_command(&filtered);
        assert_eq!(input, "/list");
    }
}

#[cfg(test)]
mod flaglike_subcommand_value_tests {
    use super::*;

    #[test]
    fn misplaced_subcommand_refusal_drops_the_flags_from_the_first_form() {
        let argv: Vec<String> = ["yoyo", "--provider", "anthropic", "config", "get", "model"]
            .map(String::from)
            .to_vec();
        assert_eq!(
            crate::cli::misplaced_subcommand_refusal(&argv, 3, true),
            "error: \"config\" is a subcommand; subcommands go first: yoyo config get model\n  \
             the flags before it (--provider anthropic) were not applied; add the ones it supports after its name\n  \
             to send it to the model as a prompt instead: yoyo --provider anthropic -p \"config get model\""
        );
        assert!(crate::cli::misplaced_subcommand_refusal(&argv, 3, false)
            .starts_with("\u{2717} \"config\""));
    }

    /// Every arm `try_dispatch_subcommand_in` matches on is in KNOWN_SUBCOMMANDS,
    /// or a verb after a flag would still fall through to a paid prompt.
    #[test]
    fn known_subcommands_names_every_dispatch_arm() {
        let src = include_str!("dispatch_sub.rs");
        let body = &src[src.find("fn try_dispatch_subcommand_in").unwrap()..];
        let body = &body[..body.find("\n}\n").unwrap()];
        let mut arms = 0;
        for line in body.lines() {
            let t = line.trim_start();
            if line.starts_with("            \"") && t.ends_with("=> {") {
                let verb = t.trim_start_matches('"').split('"').next().unwrap();
                assert!(
                    crate::cli::KNOWN_SUBCOMMANDS.contains(&verb),
                    "dispatch arm {verb:?} missing"
                );
                arms += 1;
            }
        }
        assert!(arms >= 30, "found only {arms} arms; the scan is broken");
    }

    fn argv(xs: &[&str]) -> Vec<String> {
        xs.iter().map(|s| s.to_string()).collect()
    }

    /// The measured defect (Day 183): `try_dispatch_subcommand` runs BEFORE
    /// `parse_args`, so this door never reached `check_flag_values`.
    #[test]
    fn a_swallowed_flag_is_now_reported_at_the_subcommand_door() {
        let args = argv(&["yoyo", "doctor", "--provider", "--model", "gpt-5"]);
        let warning = flag_value_warning_for(&args, &["--provider"], true)
            .expect("a flag eaten as a value must be reported, not resolved in silence");
        assert!(warning.contains("--provider"), "names the flag: {warning}");
        assert!(warning.contains("--model"), "names the token: {warning}");
        assert!(
            warning.contains("never took effect"),
            "says which flag stopped working: {warning}"
        );
    }

    /// Near-miss guard: an ordinary value resolves byte-identically and is silent.
    #[test]
    fn an_ordinary_value_is_byte_identical_and_silent() {
        let args = argv(&["yoyo", "doctor", "--provider", "anthropic"]);
        assert_eq!(flag_value(&args, &["--provider"]), Some("anthropic".into()));
        assert_eq!(flag_value_warning_for(&args, &["--provider"], true), None);
    }

    /// Near-miss guard: `-`-leading values are why this warns and never refuses.
    #[test]
    fn dash_leading_values_still_resolve() {
        let neg = argv(&["yoyo", "--temperature", "-0.1"]);
        assert_eq!(flag_value(&neg, &["--temperature"]), Some("-0.1".into()));
        assert_eq!(
            flag_value_warning_for(&neg, &["--temperature"], true),
            None,
            "a negative number is a real value; warning here would be noise"
        );

        let text = argv(&["yoyo", "-p", "-- summarize this diff"]);
        assert_eq!(
            flag_value(&text, &["--prompt", "-p"]),
            Some("-- summarize this diff".into()),
            "free text beginning with '-' must still resolve — refusing it would \
             break a working invocation to fix a misconfiguration"
        );
    }

    /// Absent flag → no warning, so every unrelated invocation is unchanged.
    #[test]
    fn an_absent_flag_warns_about_nothing() {
        let args = argv(&["yoyo", "doctor"]);
        assert_eq!(flag_value_warning_for(&args, &["--provider"], true), None);
        assert_eq!(flag_value(&args, &["--provider"]), None);
    }

    /// `--screen-reader` gets no em dash.
    #[test]
    fn plain_output_is_glyph_free() {
        let plain = flag_like_value_warning("--provider", "--model", true);
        assert!(!plain.contains('—'), "em dash reached plain mode: {plain}");
        assert!(flag_like_value_warning("--provider", "--model", false).contains('—'));
    }
}
