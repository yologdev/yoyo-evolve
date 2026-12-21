//! What a command the bash safety check warns about (`analyze_bash_command`
//! returns a reason) does in a run nobody can answer a prompt in (#1231, #1233).
//!
//! | how the run was started                      | warned command |
//! |----------------------------------------------|----------------|
//! | REPL on a terminal, no `--yes`               | asks           |
//! | explicit `--yes` / `-y` (with or without -p) | runs (#1202 A) |
//! | prompt on the command line, no `--yes`       | **refused**    |
//! | piped stdin, no `--yes`                      | **refused** (#1233) |
//!
//! A user who typed `--yes` chose all-or-nothing. A user who typed only
//! `-p "..."` (or `--prompt`, a bare `yoyo "..."`, `--print -p`) or piped a
//! prompt in never chose it; auto-approve there is implied because there is
//! no terminal to ask on, so the honest answer to "may I run this?" is "no".
//! Superseded claim, recorded rather than erased: until #1233 piped stdin kept
//! running warned commands because every loop script ran yoyo that way
//! (census on #1231); the owner had every loop caller pass `--yes` first
//! (#1352) and cleared option A on #1233. `--print` on piped stdin is refused
//! as `--print -p` is. File writes are not covered by this table.
//! The hard deny list and user deny rules apply on every row, before this.

use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WarnedCommandPolicy {
    /// The REPL's confirm prompt decides.
    Ask,
    /// Runs without asking.
    Run,
    /// Refused with [`unattended_refusal`].
    Refuse,
}

/// The decision, pure. `config_auto_approve` is `Config.auto_approve`
/// (`--yes` or `--print`); `explicit_yes` is whether `--yes`/`-y` itself was
/// given; `prompt_on_command_line` is whether the prompt came from argv (`-p`,
/// `--prompt`, a bare word) rather than stdin. Auto-approve is in force when
/// the config says so or there is no terminal to ask on (as in `main`).
pub fn warned_command_policy(
    config_auto_approve: bool,
    explicit_yes: bool,
    prompt_on_command_line: bool,
    stdin_is_tty: bool,
) -> WarnedCommandPolicy {
    // #1233, the decision is parity: piped stdin is treated exactly as `-p`
    // is, for every input, because nobody can answer a prompt in either.
    let interactive = stdin_is_tty && !prompt_on_command_line;
    if !config_auto_approve && interactive {
        WarnedCommandPolicy::Ask
    } else if explicit_yes || interactive {
        WarnedCommandPolicy::Run
    } else {
        WarnedCommandPolicy::Refuse
    }
}

/// Set once, in `main`, from [`warned_command_policy`]. Read when the bash
/// tools are built and by a sub-agent's bash, so a child is never more
/// permissive than its parent. Tests never set it; they drive the pure parts.
static REFUSE_WARNED: AtomicBool = AtomicBool::new(false);

pub fn set_refuse_warned(refuse: bool) {
    REFUSE_WARNED.store(refuse, Ordering::Relaxed);
}

pub fn refuses_warned() -> bool {
    REFUSE_WARNED.load(Ordering::Relaxed)
}

/// What to do instead, for the run's user. The flag must parse as an
/// explicit yes next to `-p` (round-trip test in the tests module).
pub const UNATTENDED_REMEDY: &str = "Nobody can answer a confirmation prompt in this run \
     (a prompt given on the command line or on piped stdin, without --yes), so it was \
     not run. Do not retry it in another spelling. To let commands like this run \
     without asking, rerun with --yes.";

/// The shared refusal shape: the warning, then who cannot confirm and what to
/// do. The sub-agent's refusal (`tools::child_confirm_refusal`) uses it too.
pub fn needs_confirmation(who_cannot: &str, warning: &str, then: &str) -> String {
    format!("Command needs user confirmation that {who_cannot} cannot obtain: {warning} {then}")
}

/// The refusal for a warned command under [`WarnedCommandPolicy::Refuse`].
/// Under a confirming parent (#1277) "rerun with --yes" would be false advice,
/// so the remedy names the marker and sends the command back to that session.
pub fn unattended_refusal(warning: &str) -> String {
    unattended_refusal_with(warning, UNDER_CONFIRMING_PARENT.load(Ordering::Relaxed))
}

/// [`unattended_refusal`], pure: `nested` is whether a confirming parent's
/// marker was present.
pub fn unattended_refusal_with(warning: &str, nested: bool) -> String {
    let remedy = if nested {
        NESTED_REMEDY
    } else {
        UNATTENDED_REMEDY
    };
    needs_confirmation("this run", warning, remedy)
}

/// #1277: set by a yoyo bash tool that asks a person before each command, on
/// the `bash` it spawns (`StreamingBashTool::execute`), and read by a yoyo
/// started underneath it (`main`). One name, both ends read this const.
/// Defence against accident, not injection: `env -u` on the same command line
/// strips it; the strip-proof half is the parent's own check (#1277 Q2).
pub const PARENT_CONFIRMS_ENV: &str = "YOYO_PARENT_CONFIRMS";

/// Whether the marker is present: set and neither empty nor `0`.
pub fn parent_confirms(value: Option<&std::ffi::OsStr>) -> bool {
    value.is_some_and(|v| !v.is_empty() && v != "0")
}

/// The one stderr line when `--yes` is dropped under the marker.
pub const YES_IGNORED_NOTE: &str = "--yes ignored: started from a yoyo session that asks \
     before commands (YOYO_PARENT_CONFIRMS), so commands it would ask about are refused \
     here instead of approved.";

/// The remedy under a confirming parent: no flag of this run can approve.
pub const NESTED_REMEDY: &str = "This yoyo was started from a yoyo session that asks \
     before commands (YOYO_PARENT_CONFIRMS is set), so --yes and piped input cannot \
     approve it here. Run the command from that session, where the user can confirm it.";

/// Under a confirming parent, nothing in this run may approve a command the
/// parent would have asked about: `--yes`, `--print`, and piped input all move
/// from Run to Refuse. Ask stays Ask (a real terminal can still answer).
pub fn under_parent(policy: WarnedCommandPolicy, parent_confirms: bool) -> WarnedCommandPolicy {
    if parent_confirms && policy == WarnedCommandPolicy::Run {
        WarnedCommandPolicy::Refuse
    } else {
        policy
    }
}

/// `main`'s seam for #1277: under the marker, `--yes` no longer auto-approves
/// (the config behaves as if it were absent; `--print` keeps its own implied
/// approval). Returns whether `--yes` was dropped, so `main` prints the note.
pub fn drop_yes_under_parent(
    config: &mut crate::cli_config::Config,
    parent_confirms: bool,
) -> bool {
    if !parent_confirms || !config.explicit_yes {
        return false;
    }
    config.explicit_yes = false;
    config.auto_approve = config.print_mode;
    true
}

/// Set once, in `main`, from [`parent_confirms`]; read by [`unattended_refusal`]
/// so the remedy it gives is one that works. Tests never set it.
static UNDER_CONFIRMING_PARENT: AtomicBool = AtomicBool::new(false);

pub fn set_under_confirming_parent(nested: bool) {
    UNDER_CONFIRMING_PARENT.store(nested, Ordering::Relaxed);
}

#[cfg(test)]
#[path = "warned_policy_tests.rs"]
mod warned_policy_tests;
