//! #1202 step 3, first argv slice: a check family that decides on each
//! simple command's argv instead of scanning the command's text.
//!
//! [`argv_check_command`] walks every simple command in the parse tree
//! (`bash_parse::extract_simple_commands`: inside `if`/`for`, pipelines,
//! subshells, `$( )` and backticks), splits each into the words bash runs
//! (quotes removed, redirections dropped), steps over wrappers with
//! [`unwrap_wrappers`], and judges the program's argv. Reference design:
//! Codex's `parse_shell_lc_literal_commands` plus its wrapper-recursing
//! danger classifier (re-checked at Codex HEAD 4a7cc49a, 2026-12-06).
//!
//! Family ported so far: recursive `rm` ([`rm_reason`]), with the same target
//! semantics and reason text as `safety.rs`'s text check `scan_rm_destruction`,
//! which still runs beside it (both nets). A parse issue makes this check say
//! nothing, so it can only add refusals, never remove one.

use super::read_only_programs::{dash_c_script, split_words, Word, DASH_C_SHELLS, MAX_DEPTH};
use super::{wrapped_command_index, CRITICAL_SYSTEM_DIRS};

/// What a simple command runs once its wrappers are stepped over.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Unwrapped {
    /// The program's argv (`sudo env -i rm -rf /` → `rm -rf /`).
    Argv(Vec<String>),
    /// A literal script the command runs as a command line: `sh -c SCRIPT`,
    /// `trap ACTION SIG`. The caller re-parses it one level deeper.
    Script(String),
    /// Nothing visible runs: a lookup (`command -v rm`), a bare wrapper, a
    /// program or script chosen at run time (the tree pass judges those).
    Nothing,
    /// A script past [`MAX_DEPTH`] levels of nesting: the check cannot see
    /// what runs, so the caller fails closed (asks).
    TooDeep,
}

/// Basename of a program word: `/bin/rm` is `rm`.
fn base(word: &str) -> &str {
    word.rsplit('/').next().unwrap_or(word)
}

/// Step `words` (one simple command, already split) through the shared
/// wrapper list (`shell_wrappers::SHELL_WRAPPERS`: `sudo`, `env -i -u X
/// NAME=val`, `timeout 5`, `nice -n 5`, …) to the program it runs. A shell's
/// literal `-c` script and `trap`'s action come back as [`Unwrapped::Script`],
/// or [`Unwrapped::TooDeep`] when `depth` is already at the cap.
pub(crate) fn unwrap_wrappers(words: &[Word], depth: usize) -> Unwrapped {
    let texts: Vec<&str> = words.iter().map(|w| w.text.as_str()).collect();
    let Some(i) = wrapped_command_index(&texts) else {
        return Unwrapped::Nothing;
    };
    if words[i].dynamic {
        return Unwrapped::Nothing;
    }
    let name = base(&words[i].text);
    let args = &words[i + 1..];
    let script = if DASH_C_SHELLS.contains(&name) {
        dash_c_script(args)
    } else if name == "trap" {
        // `trap [--] ACTION SIG…`; `trap -p`, `trap -l` and `trap - SIG` run nothing.
        let action = args.iter().find(|w| w.text != "--");
        action
            .filter(|w| !w.dynamic && !w.text.starts_with('-'))
            .map(|w| w.text.clone())
    } else {
        return Unwrapped::Argv(texts[i..].iter().map(|s| s.to_string()).collect());
    };
    match script {
        Some(_) if depth >= MAX_DEPTH => Unwrapped::TooDeep,
        Some(s) => Unwrapped::Script(s),
        None => Unwrapped::Nothing,
    }
}

/// Why a recursive `rm` in `cmd` is destructive, judged on each simple
/// command's argv. `None` also when `cmd` cannot be parsed: the text check,
/// which still runs, decides those.
///
/// Past the depth cap it fails closed with a reason naming the cap, unless
/// `bash_parse::unanalyzable_reason` already asks about `cmd` (it reads `sh -c`
/// nesting with the same cap, and `/read` reports that as unverifiable rather
/// than destructive); `trap` nesting is seen only here.
pub(crate) fn argv_check_command(cmd: &str) -> Option<String> {
    // #1230: `$PWD/<child>` is trusted unless the command changes PWD.
    let pwd_trusted = !super::names_pwd_to_change_it(cmd);
    match check_at(cmd, 0, pwd_trusted)? {
        Found::Match(reason) => Some(reason),
        Found::TooDeep => crate::bash_parse::unanalyzable_reason(cmd)
            .is_none()
            .then(|| {
                format!(
                    "Unanalyzable command: a command script (`sh -c`, `trap`) nested more \
                     than {MAX_DEPTH} deep, so the safety check cannot see what runs"
                )
            }),
    }
}

enum Found {
    Match(String),
    TooDeep,
}

fn check_at(cmd: &str, depth: usize, pwd_trusted: bool) -> Option<Found> {
    let commands = crate::bash_parse::extract_simple_commands(cmd).ok()?;
    commands.iter().find_map(|src| {
        let words = split_words(src)?;
        match unwrap_wrappers(&words, depth) {
            Unwrapped::Argv(argv) => rm_reason(&argv, pwd_trusted).map(Found::Match),
            Unwrapped::Script(script) => check_at(&script, depth + 1, pwd_trusted),
            Unwrapped::Nothing => None,
            Unwrapped::TooDeep => Some(Found::TooDeep),
        }
    })
}

/// `--name` or a GNU-accepted abbreviation of it (`--rec`), at least `--x`.
fn long_flag(arg: &str, name: &str) -> bool {
    arg.len() >= 3 && name.starts_with(arg)
}

/// The recursive-rm predicate over one program's argv: `rm` (any path) with a
/// recursive flag in any spelling (`-r`, `-R`, `-rf`, `-fr`, `-r -f`,
/// `--recursive`) and a dangerous operand. Targets, their order and the reason
/// text are `scan_rm_destruction`'s: a fixed root/home/cwd list and the
/// critical system dirs, then `rm_wide_target`, then (with force) an
/// unguarded variable.
fn rm_reason(argv: &[String], pwd_trusted: bool) -> Option<String> {
    let (prog, args) = argv.split_first()?;
    if base(prog) != "rm" {
        return None;
    }
    let (mut recursive, mut force, mut opts_done) = (false, false, false);
    let mut operands: Vec<&str> = Vec::new();
    for a in args {
        if opts_done || a == "-" || !a.starts_with('-') {
            operands.push(a);
        } else if a == "--" {
            opts_done = true;
        } else if a.starts_with("--") {
            recursive |= long_flag(a, "--recursive");
            force |= long_flag(a, "--force");
        } else {
            recursive |= a.contains(['r', 'R']);
            force |= a.contains('f');
        }
    }
    if !recursive {
        return None;
    }
    let severity = if force { "force-" } else { "" };
    const ROOT_HOME_CWD: &[&str] = &[
        "/",
        "/*",
        "~",
        "~/",
        "~/*",
        "$HOME",
        "$HOME/",
        "$HOME/*",
        "${HOME}",
        "${HOME}/",
        "${HOME}/*",
        ".",
    ];
    for t in &operands {
        if ROOT_HOME_CWD.contains(t) {
            return Some(format!(
                "Destructive command: {severity}recursive delete targeting '{t}'"
            ));
        }
        let system = CRITICAL_SYSTEM_DIRS.iter().any(|dir| {
            t == dir
                || t.strip_suffix('/').is_some_and(|s| s == *dir)
                || t.strip_suffix("/*").is_some_and(|s| s == *dir)
        });
        if system {
            return Some(format!(
                "Destructive command: {severity}recursive delete targeting system directory '{t}'"
            ));
        }
    }
    for t in &operands {
        if let Some(what) = super::rm_wide_target(t) {
            return Some(format!(
                "Destructive command: {severity}recursive delete targeting {what} '{t}'"
            ));
        }
    }
    if force {
        for t in &operands {
            if let Some(var) = super::find_unguarded_variable(t, pwd_trusted) {
                return Some(format!(
                    "Destructive command: rm -rf target contains unresolved variable {var} — an empty expansion would delete from cwd or /"
                ));
            }
        }
    }
    None
}

#[cfg(test)]
#[path = "argv_checks_tests.rs"]
mod argv_checks_tests;
