//! #1202: the one answer to "which leading words run another command".
//!
//! Before Day 279 there were four answers: `COMMAND_WRAPPERS` (sudo, env,
//! command, nohup, time, xargs) for the /read guard's write check,
//! `RM_COMMAND_WRAPPERS` (sudo, doas, env, command, builtin, exec, nohup,
//! time, nice) for the rm checks, a union of the two in `bash_parse.rs`, and
//! `hard_deny.rs`'s private `WRAPPERS`. So `nice rm x`, `exec rm x` and
//! `timeout 5 touch x` passed `/read`. Every reader in `safety`, `bash_parse`
//! and `tools` now reads [`SHELL_WRAPPERS`]; `hard_deny.rs` still keeps its
//! own list (named as the remainder on #1202).
//!
//! Two shapes of reader use it:
//! - argv readers (`detect_write_command`, `detect_git_redirection_escape`,
//!   `tools::benign_exit_note`) call [`wrapped_command_index`], which also
//!   steps over a wrapper's value-taking options (`sudo -u root`, `nice -n 10`,
//!   `timeout -s KILL 5`), and treats `command -v` / `-V` as a lookup.
//! - word-streaming readers (the rm normaliser, the indirect-command check,
//!   `bash_parse`'s `eval` and `sh -c` finders) keep a word in command
//!   position after a wrapper while [`is_wrapper_operand`] holds. They do not
//!   know which options take a value, so `sudo -u root rm` is outside them;
//!   they err toward reading more words as the command, never fewer.
//!
//! Reference: Claude Code's permission docs strip `timeout`, `time`, `nice`,
//! `nohup`, `stdbuf`, `command`, `builtin`, `noglob` and bare `xargs`, and
//! never auto-approve `watch`, `setsid`, `ionice`, `flock`. Here the list is
//! a refusal aid, not an allow list, so the wider set is the safe one.

/// Words that run their argument as a command: the word after them (and after
/// their options, `VAR=value` words and numeric arguments) is still the command.
pub(crate) const SHELL_WRAPPERS: &[&str] = &[
    "sudo", "doas", "env", "command", "builtin", "exec", "nohup", "time", "nice", "xargs",
    "timeout", "stdbuf", "ionice", "setsid", "noglob", "chrt",
];

/// Options of `wrapper` that take the NEXT word as their value (`-u root`).
/// Attached spellings (`-n10`, `--signal=KILL`) are one word and need no entry.
fn option_takes_value(wrapper: &str, opt: &str) -> bool {
    let takes: &[&str] = match wrapper {
        "sudo" => &[
            "-u", "-g", "-p", "-C", "-D", "-r", "-t", "-U", "-T", "-h", "--user", "--group",
            "--prompt", "--chdir",
        ],
        "doas" => &["-u", "-C"],
        "env" => &["-u", "-C", "--unset", "--chdir"],
        "exec" => &["-a"],
        "nice" => &["-n", "--adjustment"],
        "timeout" => &["-s", "-k", "--signal", "--kill-after"],
        "xargs" => &[
            "-I",
            "-n",
            "-L",
            "-P",
            "-s",
            "-d",
            "-E",
            "-a",
            "--max-args",
            "--max-procs",
            "--delimiter",
        ],
        "stdbuf" => &["-i", "-o", "-e"],
        "ionice" => &["-c", "-n", "-p", "-P", "-u", "--class", "--classdata"],
        "chrt" => &["-p", "-T", "-P", "-D"],
        "time" => &["-f", "-o", "--format", "--output"],
        _ => &[],
    };
    takes.contains(&opt)
}

/// A word that, right after a wrapper, belongs to the wrapper rather than
/// being the command: an option (`-n`, `--kill-after=2`), an assignment
/// (`env FOO=1`), or a number/duration (`timeout 5s`, `nice -n 10`,
/// `chrt -f 10`).
pub(crate) fn is_wrapper_operand(word: &str) -> bool {
    word.starts_with('-')
        || (word.contains('=') && !word.starts_with('='))
        || (word.starts_with(|c: char| c.is_ascii_digit())
            && word
                .chars()
                .all(|c| c.is_ascii_digit() || matches!(c, '.' | 's' | 'm' | 'h' | 'd')))
}

/// Basename of a command word: `/usr/bin/sudo` is `sudo`.
fn base(word: &str) -> &str {
    word.rsplit('/').next().unwrap_or(word)
}

/// The index in `words` of the command a simple command actually runs,
/// stepping over leading `VAR=value` assignments, [`SHELL_WRAPPERS`], and each
/// wrapper's options, option values and numeric arguments. `None` when there
/// is no command (only assignments/wrappers) or when it is a lookup:
/// `command -v rm` names `rm` without running it.
pub(crate) fn wrapped_command_index(words: &[&str]) -> Option<usize> {
    let mut wrapper: Option<&str> = None;
    let mut i = 0;
    while let Some(&w) = words.get(i) {
        let b = base(w);
        if SHELL_WRAPPERS.contains(&b) {
            wrapper = Some(b);
            i += 1;
            continue;
        }
        match wrapper {
            // `--` ends the wrapper's options; the next word may be another wrapper.
            Some(_) if w == "--" => {
                wrapper = None;
                i += 1;
                continue;
            }
            Some("command")
                if w.starts_with('-') && !w.starts_with("--") && w.contains(['v', 'V']) =>
            {
                return None;
            }
            Some(wr) if w.starts_with('-') => {
                i += if option_takes_value(wr, w) { 2 } else { 1 };
                continue;
            }
            // Any `=` word (even `=foo`) is stepped over, as the pre-#1202
            // rule did: over-reading errs toward refusing.
            _ if w.contains('=') => {
                i += 1;
                continue;
            }
            Some(_) if is_wrapper_operand(w) => {
                i += 1;
                continue;
            }
            _ => return Some(i),
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cmd(s: &str) -> Option<&str> {
        let words: Vec<&str> = s.split_whitespace().collect();
        wrapped_command_index(&words).map(|i| words[i])
    }

    #[test]
    fn steps_over_wrappers_and_their_arguments() {
        for (line, want) in [
            ("rm x", "rm"),
            ("FOO=1 rm x", "rm"),
            ("sudo rm x", "rm"),
            ("/usr/bin/sudo rm x", "rm"),
            ("nice rm x", "rm"),
            ("nice -n 10 rm x", "rm"),
            ("nice -10 rm x", "rm"),
            ("timeout 5 touch x", "touch"),
            ("timeout -s KILL 5 rm x", "rm"),
            ("timeout --kill-after=2 5s rm x", "rm"),
            ("stdbuf -oL tee f", "tee"),
            ("ionice -c 2 -n 7 rm x", "rm"),
            ("sudo -u root touch x", "touch"),
            ("env -u HOME FOO=1 touch x", "touch"),
            ("xargs -n 1 touch", "touch"),
            ("chrt -f 10 rm x", "rm"),
            ("sudo nice -n 5 timeout 9 rm x", "rm"),
            ("exec -a name rm x", "rm"),
            ("sudo -- rm x", "rm"),
            ("command rm x", "rm"),
        ] {
            assert_eq!(cmd(line), Some(want), "{line}");
        }
    }

    #[test]
    fn a_lookup_or_an_empty_wrapper_runs_nothing() {
        for line in [
            "command -v rm",
            "command -V touch",
            "command -pv rm",
            "sudo",
            "FOO=1",
            "",
        ] {
            assert_eq!(cmd(line), None, "{line}");
        }
    }

    #[test]
    fn a_number_is_only_skipped_after_a_wrapper() {
        // `5 x` is a command named `5`, not a wrapper argument.
        assert_eq!(cmd("5 x"), Some("5"));
        assert_eq!(cmd("echo nice rm x"), Some("echo"));
        assert_eq!(cmd("-n 10 rm"), Some("-n"));
    }
}
