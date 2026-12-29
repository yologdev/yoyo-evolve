//! #1202 step 3, first argv slice: a check family that decides on each
//! simple command's argv instead of scanning the command's text.
//!
//! [`argv_check_command`] walks every simple command in the parse tree
//! (`bash_parse::simple_commands_as_run`: inside `if`/`for`, pipelines,
//! subshells, `$( )` and backticks, mentions blanked, best effort over a
//! tree with parse errors), splits each into the words bash runs
//! (quotes removed, redirections dropped), steps over wrappers with
//! [`unwrap_wrappers`], and judges the program's argv. Reference design:
//! Codex's `parse_shell_lc_literal_commands` plus its wrapper-recursing
//! danger classifier (re-checked at Codex HEAD 4a7cc49a, 2026-12-06).
//!
//! Family ported so far: recursive `rm` ([`rm_reason`]). Day 281: this is
//! the only rm check; the text heuristic `check_rm_destruction` it replaced
//! is deleted (census on #1202: 28 rows only the text caught, 19 ported here,
//! 9 mentions or unrunnable lines that now pass). Superseded claim, recorded
//! rather than erased: "the text check still runs beside it (both nets) and a
//! parse issue makes this check say nothing". Besides argv, it reads quoted
//! arguments as command lines ([`command_line_argument`]) and the words a
//! piped or substituted `echo`/`printf` prints ([`printed_rm`]).
//!
//! The verdict is target-based by design: `rm -rf build/` passes, only a
//! dangerous target asks. Codex's classifier, as #1202's plan reads it, asks
//! for any forced rm.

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
    } else if name == "eval" {
        // `eval WORD…` runs its words joined by spaces as a command line.
        let line: Vec<&str> = args.iter().map(|w| w.text.as_str()).collect();
        (!line.is_empty()).then(|| line.join(" "))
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

/// Why a recursive `rm` or a history- or edit-discarding `git` in `cmd` is
/// destructive, judged on each simple command's argv. A parse error does not
/// make this `None`: the commands the parser recovered are still walked (and
/// `bash_parse::unanalyzable_reason` keeps a parse-error line from an allow
/// rule or a session "always"). A command `split_words` cannot split is
/// skipped here and left to the remaining `SAFETY_CHECKS`.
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
    let home = std::env::var("HOME").ok();
    let redirect = fd_redirect_reason(cmd)
        .or_else(|| redirect_overwrite_reason(cmd, home.as_deref()))
        .or_else(|| redirect_append_reason(cmd, home.as_deref()));
    if let Some(reason) = redirect {
        return Some(Found::Match(reason));
    }
    let commands = crate::bash_parse::simple_commands_as_run(cmd);
    commands
        .iter()
        .find_map(|(src, lone_print)| {
            let words = split_words(src)?;
            match unwrap_wrappers(&words, depth) {
                Unwrapped::Argv(argv) => argv_reason(&argv, pwd_trusted, cmd)
                    .or_else(|| printed_rm(&argv, *lone_print, pwd_trusted, cmd))
                    .or_else(|| nft_stdin_flush(&argv, cmd))
                    .map(Found::Match),
                Unwrapped::Script(script) => check_at(&script, depth + 1, pwd_trusted),
                Unwrapped::Nothing => None,
                Unwrapped::TooDeep => Some(Found::TooDeep),
            }
            .or_else(|| command_line_argument(&words, depth, pwd_trusted))
        })
        .or_else(|| shell_heredoc(cmd, depth, pwd_trusted))
}

/// A heredoc a shell runs (`sh <<EOF`, `cat <<EOF | sh`), checked one level
/// deeper like a `-c` body. Before the eighth slice (Day 292) every argv
/// family missed `sh <<EOF\nrm -rf /\nEOF`; only the redirect text check
/// still read these bodies, so porting it closed the gap for all of them.
fn shell_heredoc(cmd: &str, depth: usize, pwd_trusted: bool) -> Option<Found> {
    if depth >= MAX_DEPTH {
        return None;
    }
    crate::bash_parse::shell_heredoc_bodies(cmd, DASH_C_SHELLS)
        .iter()
        .find_map(|body| match check_at(body, depth + 1, pwd_trusted)? {
            Found::Match(reason) => Some(Found::Match(reason)),
            Found::TooDeep => None,
        })
}

/// An `echo`/`printf` whose output may be run (piped to `sh`, inside an
/// `eval "$(…)"`) and whose words spell a recursive rm from an `rm` on:
/// `eval "$(printf '%s %s %s' rm -rf ~)"`. A lone print command's output
/// goes to the terminal, so `echo rm -rf /` alone is a mention.
fn printed_rm(argv: &[String], lone_print: bool, pwd_trusted: bool, cmd: &str) -> Option<String> {
    if lone_print || !matches!(argv.first().map(|p| base(p)), Some("echo" | "printf")) {
        return None;
    }
    // Every family in `argv_reason` keys on its first word's program name,
    // so trying each suffix finds exactly the printed commands it knows.
    (1..argv.len()).find_map(|k| argv_reason(&argv[k..], pwd_trusted, cmd))
}

/// Every argv family: recursive rm, git's history- and edit-discarding
/// forms, `crontab -r`, a firewall flush or disable, `systemctl mask`, then
/// a world-writable `chmod` or recursive `chown` (`cmd`: the whole command
/// line, read for paths when a runner hands chmod/chown its operands), then
/// a `tee` into a sensitive file, then a `find`
/// that deletes (`-delete`) or runs a destroyer on what it finds.
fn argv_reason(argv: &[String], pwd_trusted: bool, cmd: &str) -> Option<String> {
    rm_reason(argv, pwd_trusted)
        .or_else(|| git_reason(argv))
        .or_else(|| crontab_removes(argv).then(|| CRONTAB_REMOVAL_REASON.to_string()))
        .or_else(|| firewall_reason(argv).map(str::to_string))
        .or_else(|| systemctl_mask_reason(argv).map(str::to_string))
        .or_else(|| permission_reason(argv, cmd))
        .or_else(|| tee_reason(argv, std::env::var("HOME").ok().as_deref()))
        .or_else(|| find_reason(argv))
}

/// The deleted text check's words for `find -delete`, kept so the prompt reads the same.
pub(super) const FIND_DELETE_REASON: &str =
    "Destructive find: 'find -delete' recursively deletes matching files";

/// `find`'s actions that run a command on each match (`-ok`/`-okdir` ask
/// first, but on a pipe or closed stdin there is nobody to answer).
const FIND_EXEC_ACTIONS: &[&str] = &["-exec", "-execdir", "-ok", "-okdir"];

/// Programs that destroy the files `find` hands them. `rmdir` and `unlink`
/// are here because the text check's `-exec rm` prefix caught `rmdir`, and
/// `unlink` is `rm` for one file.
const FIND_DESTROYERS: &[&str] = &["rm", "shred", "truncate", "wipefs", "rmdir", "unlink"];

/// #1202 step 3, thirteenth slice (Day 296): why a `find` argv destroys
/// what it finds — a `-delete` action, or an exec action (`-exec`,
/// `-execdir`, `-ok`, `-okdir`) whose command runs a destroyer, behind
/// wrappers (`sudo rm`) or inside a `sh -c` script. Replaces the text check
/// `check_find_destruction`, which wanted the bytes `-exec rm` and so missed
/// `-execdir rm`, `-exec /bin/rm`, `-exec sudo rm`; and matched `--delete`
/// in a later git command. Names are compared lowercased, as that check did.
fn find_reason(argv: &[String]) -> Option<String> {
    let (prog, args) = argv.split_first()?;
    if base(prog).to_lowercase() != "find" {
        return None;
    }
    let mut i = 0;
    while let Some(arg) = args.get(i) {
        let arg = arg.to_lowercase();
        if arg == "-delete" {
            return Some(FIND_DELETE_REASON.to_string());
        }
        i += 1;
        if FIND_EXEC_ACTIONS.contains(&arg.as_str()) {
            let end = args[i..]
                .iter()
                .position(|a| a == ";" || a == "+")
                .map_or(args.len(), |n| i + n);
            let words: Vec<Word> = args[i..end]
                .iter()
                .map(|t| Word {
                    text: t.clone(),
                    dynamic: false,
                    glob_quoted: false,
                })
                .collect();
            if let Some(destroyer) = runs_destroyer(&words, 0) {
                return Some(format!(
                    "Destructive find: 'find {arg} {destroyer}' can destroy files recursively"
                ));
            }
            i = end;
        }
    }
    None
}

/// The destroyer (`FIND_DESTROYERS`) a command runs, stepping wrappers and
/// reading a `sh -c` script's simple commands, `depth` levels deep.
fn runs_destroyer(words: &[Word], depth: usize) -> Option<&'static str> {
    match unwrap_wrappers(words, depth) {
        Unwrapped::Argv(argv) => {
            let name = base(argv.first()?).to_lowercase();
            FIND_DESTROYERS.iter().copied().find(|d| *d == name)
        }
        Unwrapped::Script(script) => crate::bash_parse::simple_commands_as_run(&script)
            .iter()
            .find_map(|(src, _)| runs_destroyer(&split_words(src)?, depth + 1)),
        Unwrapped::Nothing | Unwrapped::TooDeep => None,
    }
}

/// The deleted text check's words, kept so the prompt reads the same.
pub(super) const SYSTEMCTL_MASK_REASON: &str =
    "Masking system service via systemctl: makes service permanently unstartable";

/// #1202 step 3, sixth slice (Day 285): `systemctl` (any path) whose verb is
/// `mask`. The word `systemctl` is looked for anywhere in the argv, not only
/// as the program, because the deleted text check matched it anywhere and
/// a runner in front of it still masks a unit somewhere: `ssh host
/// systemctl mask x`, `xargs systemctl mask`, `find … -exec systemctl mask
/// {} ;`, `kubectl exec pod -- systemctl mask x`. No other argv family steps
/// into runners; this one keeps the text check's reach instead of opening
/// that gap. An `echo`/`printf` is left to `printed_rm`, which knows whether
/// its output is run.
fn systemctl_mask_reason(argv: &[String]) -> Option<&'static str> {
    if matches!(argv.first().map(|p| base(p)), Some("echo" | "printf")) {
        return None;
    }
    (0..argv.len())
        .any(|k| base(&argv[k]) == "systemctl" && systemctl_masks(&argv[k + 1..]))
        .then_some(SYSTEMCTL_MASK_REASON)
}

/// systemctl's verbs other than `mask` (systemd 256's `systemctl --help`).
const SYSTEMCTL_OTHER_VERBS: &[&str] = &[
    "list-units",
    "list-automounts",
    "list-paths",
    "list-sockets",
    "list-timers",
    "is-active",
    "is-failed",
    "status",
    "show",
    "cat",
    "help",
    "list-dependencies",
    "start",
    "stop",
    "reload",
    "restart",
    "try-restart",
    "reload-or-restart",
    "try-reload-or-restart",
    "isolate",
    "kill",
    "clean",
    "freeze",
    "thaw",
    "set-property",
    "bind",
    "mount-image",
    "service-log-level",
    "service-log-target",
    "reset-failed",
    "whoami",
    "list-unit-files",
    "enable",
    "disable",
    "reenable",
    "preset",
    "preset-all",
    "is-enabled",
    "unmask",
    "link",
    "revert",
    "add-wants",
    "add-requires",
    "edit",
    "get-default",
    "set-default",
    "list-machines",
    "list-jobs",
    "cancel",
    "show-environment",
    "set-environment",
    "unset-environment",
    "import-environment",
    "daemon-reload",
    "daemon-reexec",
    "log-level",
    "log-target",
    "service-watchdogs",
    "is-system-running",
    "default",
    "rescue",
    "emergency",
    "halt",
    "poweroff",
    "reboot",
    "kexec",
    "soft-reboot",
    "exit",
    "switch-root",
    "sleep",
    "suspend",
    "hibernate",
    "hybrid-sleep",
    "suspend-then-hibernate",
];

/// Whether systemctl's arguments (after the program word) name the verb
/// `mask`. systemctl permutes its options, so the verb is the first word that
/// is not an option or an option's value: `--now mask x`, `mask --now x`,
/// `--root /mnt mask x`, `-H host mask x`, `-- mask x`. A positional word that
/// is neither `mask` nor a known verb may be the value of an option this list
/// does not know, so the scan goes on past it (asking is the safe direction);
/// a known verb ends it, so `status mask` (a unit named `mask`) passes. Verbs
/// are case-sensitive, as systemctl's are (`MASK` is an unknown verb).
fn systemctl_masks(args: &[String]) -> bool {
    // Options whose value may be the next word (long form without `=`).
    const LONG_VALUE_OPTS: &[&str] = &[
        "--type",
        "--state",
        "--property",
        "--signal",
        "--host",
        "--machine",
        "--lines",
        "--output",
        "--job-mode",
        "--kill-whom",
        "--kill-value",
        "--what",
        "--root",
        "--image",
        "--image-policy",
        "--preset-mode",
        "--reboot-argument",
        "--timestamp",
        "--check-inhibitors",
        "--boot-loader-entry",
        "--boot-loader-menu",
        "--when",
        "--message",
        "--drop-in",
    ];
    const SHORT_VALUE_LETTERS: &[char] = &['t', 's', 'p', 'P', 'H', 'M', 'n', 'o'];
    let (mut skip_value, mut opts_done) = (false, false);
    for a in args {
        if skip_value {
            skip_value = false;
        } else if !opts_done && a == "--" {
            opts_done = true;
        } else if !opts_done && a.starts_with("--") {
            skip_value = !a.contains('=') && LONG_VALUE_OPTS.contains(&a.as_str());
        } else if !opts_done && a.starts_with('-') && a.len() > 1 {
            // Letters after a value-taking letter are its value (`-tservice`);
            // a value-taking letter last in the cluster takes the next word.
            skip_value = a
                .chars()
                .skip(1)
                .position(|c| SHORT_VALUE_LETTERS.contains(&c))
                .is_some_and(|i| i + 2 == a.chars().count());
        } else if a == "mask" {
            return true;
        } else if SYSTEMCTL_OTHER_VERBS.contains(&a.as_str()) {
            return false;
        }
    }
    false
}

/// The deleted text check's words, kept so the prompt reads the same.
pub(super) const IPTABLES_LONG_REASON: &str = "Firewall flush: 'iptables --flush/--delete-chain' \
     removes firewall rules, leaving the system unprotected";
pub(super) const IPTABLES_SHORT_REASON: &str =
    "Firewall flush: 'iptables -F/-X' removes firewall rules, leaving the system unprotected";
pub(super) const IP6TABLES_LONG_REASON: &str =
    "Firewall flush: 'ip6tables --flush' removes all IPv6 firewall rules";
pub(super) const IP6TABLES_SHORT_REASON: &str =
    "Firewall flush: 'ip6tables -F' removes all IPv6 firewall rules";
pub(super) const NFT_FLUSH_REASON: &str =
    "Firewall flush: 'nft flush ruleset' removes all nftables rules";
pub(super) const UFW_DISABLE_REASON: &str =
    "Firewall disable: 'ufw disable' turns off the firewall entirely";

/// #1202 step 3, fifth slice (Day 285): `iptables`/`ip6tables` (and their `-legacy`
/// and `-nft` builds) flushing rules or deleting chains, `nft flush
/// ruleset`, and `ufw disable`. Same scope as the deleted text check:
/// iptables `-F`/`--flush`/`-X`/`--delete-chain`, ip6tables
/// `-F`/`--flush` only. Short flags are case-sensitive here (`-f` is
/// iptables' fragment match, `-x` its exact-numbers flag) and are found in
/// any cluster (`-vF`); letters after a value-taking letter are its value
/// (`-tF` names a table `F`).
fn firewall_reason(argv: &[String]) -> Option<&'static str> {
    let (prog, args) = argv.split_first()?;
    let family = base(prog)
        .strip_suffix("-legacy")
        .or_else(|| base(prog).strip_suffix("-nft"))
        .unwrap_or(base(prog));
    match family {
        "iptables" | "ip6tables" => {
            let v6 = family == "ip6tables";
            // iptables' short options that take a value, required or optional.
            const VALUE_LETTERS: &[char] = &[
                'A', 'C', 'D', 'R', 'I', 'L', 'S', 'M', 'F', 'Z', 'N', 'X', 'E', 'P', 'o', 'p',
                's', 'd', 'j', 'i', 't', 'm', 'c', 'g', 'w', 'W', 'h',
            ];
            args.iter().find_map(|a| {
                let name = a.split('=').next().unwrap_or(a);
                if name.starts_with("--") {
                    // `--fl` is the shortest unambiguous `--flush`;
                    // `--delete` alone is `-D` (one rule), not a chain.
                    let flush = name.len() >= 4 && "--flush".starts_with(name);
                    let chain =
                        !v6 && name.starts_with("--delete-") && "--delete-chain".starts_with(name);
                    (flush || chain).then_some(if v6 {
                        IP6TABLES_LONG_REASON
                    } else {
                        IPTABLES_LONG_REASON
                    })
                } else if a.starts_with('-') {
                    let flush = short_cluster_has(a, 'F', VALUE_LETTERS);
                    let chain = !v6 && short_cluster_has(a, 'X', VALUE_LETTERS);
                    (flush || chain).then_some(if v6 {
                        IP6TABLES_SHORT_REASON
                    } else {
                        IPTABLES_SHORT_REASON
                    })
                } else {
                    None
                }
            })
        }
        // `nft flush ruleset`, also as one quoted script (`nft 'flush
        // ruleset'`) or after another command (`nft "add …; flush ruleset"`).
        "nft" => names_flush_ruleset(args.iter().map(String::as_str)).then_some(NFT_FLUSH_REASON),
        "ufw" => (args
            .iter()
            .find(|a| !a.starts_with('-'))
            .map(String::as_str)
            == Some("disable"))
        .then_some(UFW_DISABLE_REASON),
        _ => None,
    }
}

/// Whether the words, split again on anything but letters and digits
/// (blanks, `;`, quotes, a printf `\n`), contain `flush ruleset`.
fn names_flush_ruleset<'a>(words: impl Iterator<Item = &'a str>) -> bool {
    let tokens: Vec<&str> = words
        .flat_map(|w| w.split(|c: char| !c.is_alphanumeric()))
        .filter(|t| !t.is_empty())
        .collect();
    tokens.windows(2).any(|w| w == ["flush", "ruleset"])
}

/// `nft -f -` reads its script from stdin (a pipe or a heredoc), which the
/// argv cannot see; the deleted text check asked whenever `nft` and `flush
/// ruleset` were both in the command, so a stdin script that the command's
/// text says flushes the ruleset still asks.
fn nft_stdin_flush(argv: &[String], cmd: &str) -> Option<String> {
    let (prog, args) = argv.split_first()?;
    let stdin = matches!(base(prog), "nft")
        && args.windows(2).any(|w| {
            matches!(w[0].as_str(), "-f" | "--file") && matches!(w[1].as_str(), "-" | "/dev/stdin")
        });
    (stdin && names_flush_ruleset(std::iter::once(cmd))).then(|| NFT_FLUSH_REASON.to_string())
}

/// The deleted text check's words, kept so the prompt reads the same.
pub(super) const CRONTAB_REMOVAL_REASON: &str =
    "Crontab removal: 'crontab -r' deletes all scheduled jobs";

/// #1202 step 3, fourth slice: `crontab` (any path) with `-r` in any short
/// cluster (`-r`, `-ri`, `-ir`, `-lr`), anywhere in its words, since getopt
/// permutes. Letters after `-u` (cronie, busybox: user), `-n` (cronie:
/// host) or `-x` (cronie: debug mask) are that option's value, so `-ur`
/// is a user named `r`. A word after `--` is checked too: an odd spelling
/// keeps asking rather than being parsed finely.
fn crontab_removes(argv: &[String]) -> bool {
    let Some((prog, args)) = argv.split_first() else {
        return false;
    };
    base(prog) == "crontab"
        && args.iter().any(|a| {
            !a.starts_with("--")
                && a.starts_with('-')
                && short_cluster_has(a, 'r', &['u', 'n', 'x'])
        })
}

/// The deleted text check's words, kept so the prompt reads the same.
pub(super) const CHMOD_RECURSIVE_777_REASON: &str =
    "Recursive permission change: 'chmod -R 777' makes everything world-writable";

/// The deleted text check's second warning, word for word.
pub(super) fn chmod_777_system_reason(dir: &str) -> String {
    format!(
        "Dangerous permission change: 'chmod 777' on system path '{dir}' makes it world-writable"
    )
}

/// The deleted text check's third warning, word for word.
pub(super) fn chown_recursive_system_reason(dir: &str) -> String {
    format!("Recursive ownership change on system directory '{dir}'")
}

/// #1202 step 3, seventh slice (Day 292): `check_permission_changes` as an
/// argv check. `chmod` (any path) with a world-writable mode (`777`, `0777`,
/// `1777`, `a+rwx`) asks when it is recursive (`-R` in any short cluster,
/// `--recursive`, before or after the mode), or when a file operand is a
/// system directory; `chown` asks when recursive on a system directory.
/// Like `systemctl`, the program is looked for anywhere in the argv, so a
/// runner in front (`find /etc -exec chmod 777 {} +`, `xargs`, `ssh host`)
/// still asks; behind a runner, or with no operand or a `{}` one (xargs and
/// find supply the files), every word of `cmd` is read for a system path. A non-lone
/// echo/printf is left to [`printed_rm`].
fn permission_reason(argv: &[String], cmd: &str) -> Option<String> {
    if matches!(argv.first().map(|p| base(p)), Some("echo" | "printf")) {
        return None;
    }
    (0..argv.len()).find_map(|k| {
        let chmod = match base(&argv[k]) {
            "chmod" => true,
            "chown" => false,
            _ => return None,
        };
        let args = OwnerArgs::parse(chmod, &argv[k + 1..]);
        // No operand, or `{}`: xargs or find supplies the files (the runner
        // may already be stepped over, as `xargs` is), so read the line too.
        let from_line = k > 0 || args.files.is_empty() || args.files.contains(&"{}");
        let line = || -> Vec<&str> {
            cmd.split(|c: char| c.is_whitespace() || ";|&()<>'\"`".contains(c))
                .filter(|w| !w.is_empty())
                .collect()
        };
        // Tenth slice: an operand expanded at run time (`for f in /etc/passwd;
        // do chmod 000 $f`) may be a critical file named elsewhere on the line.
        let critical = match from_line || args.files.iter().any(|f| f.contains('$')) {
            true => critical_file_among(&line()),
            false => critical_file_among(&args.files),
        };
        let paths: Vec<&str> = match from_line {
            false => args.files,
            true => line(),
        };
        match chmod {
            true if critical.is_some() => critical.map(|f| critical_file_reason("chmod", f)),
            false if !args.recursive && critical.is_some() => {
                critical.map(|f| critical_file_reason("chown", f))
            }
            true if !args.first.is_some_and(world_writable_mode) => None,
            true if args.recursive => Some(CHMOD_RECURSIVE_777_REASON.to_string()),
            true => system_dir_among(&paths).map(chmod_777_system_reason),
            false if args.recursive => system_dir_among(&paths)
                .map(chown_recursive_system_reason)
                .or_else(|| critical.map(|f| critical_file_reason("chown", f))),
            false => None,
        }
    })
}

/// The deleted `check_critical_file_permissions`' files, in its order (the
/// first one named is the one the warning reports).
const CRITICAL_FILES: &[&str] = &[
    "/etc/passwd",
    "/etc/shadow",
    "/etc/sudoers",
    "/etc/ssh/",
    "/etc/ssl/",
];

/// The deleted text check's two warnings, word for word.
fn critical_file_reason(program: &str, file: &str) -> String {
    let change = match program {
        "chmod" => "Permission",
        _ => "Ownership",
    };
    format!(
        "{change} change on critical file: '{program}' targeting '{file}' \
         can break system authentication or security"
    )
}

/// #1202 step 3, tenth slice (Day 294): the deleted
/// `check_critical_file_permissions`, which asked when the line held both
/// `chmod`/`chown` and a critical file anywhere. Now a file operand (or, as
/// for [`permission_reason`]'s runners, a word of the line) must name one:
/// `//`, `/./` and quotes are read as the kernel and the shell read them,
/// and `/etc/ssh`, `/etc/ssl` with no trailing slash count as their folder.
/// Kept from the text check: a name anywhere in the path (`/etc/passwd-`,
/// `../../etc/shadow`), since a backup or a relative climb is the same file.
fn critical_file_among(paths: &[&str]) -> Option<&'static str> {
    let normal: Vec<String> = paths
        .iter()
        .map(|p| {
            let mut t = collapse_slashes(p);
            while t.contains("/./") {
                t = t.replace("/./", "/");
            }
            t
        })
        .collect();
    CRITICAL_FILES.iter().copied().find(|cf| {
        normal
            .iter()
            .any(|t| t.contains(cf) || (cf.ends_with('/') && t.ends_with(cf.trim_end_matches('/'))))
    })
}

/// chmod's or chown's arguments as GNU getopt reads them: options anywhere
/// before `--`, `first` is the MODE (chmod) or OWNER (chown) unless
/// `--reference` stands in for it, `files` are the remaining operands.
struct OwnerArgs<'a> {
    recursive: bool,
    first: Option<&'a str>,
    files: Vec<&'a str>,
}

impl<'a> OwnerArgs<'a> {
    fn parse(chmod: bool, args: &'a [String]) -> Self {
        let (mut recursive, mut reference, mut dash_mode) = (false, false, false);
        let (mut opts_done, mut skip_value) = (false, false);
        let mut positional: Vec<&str> = Vec::new();
        for a in args {
            let name = a.split('=').next().unwrap_or(a);
            if skip_value {
                skip_value = false;
            } else if opts_done || a == "-" || !a.starts_with('-') {
                positional.push(a);
            } else if a == "--" {
                opts_done = true;
            } else if a.starts_with("--") {
                recursive |= long_flag(name, "--recursive");
                let takes_value =
                    long_flag(name, "--reference") || (!chmod && long_flag(name, "--from"));
                reference |= long_flag(name, "--reference");
                skip_value = takes_value && !a.contains('=');
            } else if chmod && !a.chars().skip(1).all(|c| "cfvR".contains(c)) {
                // GNU chmod reads `-w`, `-rwx`, `-777` as the MODE itself.
                dash_mode = true;
            } else {
                recursive |= short_cluster_has(a, 'R', &[]);
            }
        }
        let mut operands = positional.into_iter();
        let first = match reference || dash_mode {
            true => None,
            false => operands.next(),
        };
        OwnerArgs {
            recursive,
            first,
            files: operands.collect(),
        }
    }
}

/// A chmod MODE that grants everyone read, write and execute: octal ending
/// in `777` (`777`, `0777`, `1777`), or a symbolic clause for all (`a`, or
/// `u`, `g` and `o`) that adds or sets `rwx` (`a+rwx`, `ugo=rwX`).
fn world_writable_mode(mode: &str) -> bool {
    if mode.len() >= 3 && mode.chars().all(|c| ('0'..='7').contains(&c)) {
        return mode.ends_with("777");
    }
    mode.split(',').any(|clause| {
        let Some(op) = clause.find(['+', '=']) else {
            return false;
        };
        let (who, perms) = (&clause[..op], &clause[op + 1..]);
        let all = who.contains('a') || ['u', 'g', 'o'].iter().all(|c| who.contains(*c));
        who.chars().all(|c| "ugoa".contains(c))
            && all
            && perms.chars().all(|c| "rwxXst".contains(c))
            && perms.contains('r')
            && perms.contains('w')
            && perms.contains(['x', 'X'])
    })
}

/// The first of [`CRITICAL_SYSTEM_DIRS`] (in its order, as the text check
/// reported) that one of `paths` names.
fn system_dir_among(paths: &[&str]) -> Option<&'static str> {
    CRITICAL_SYSTEM_DIRS
        .iter()
        .copied()
        .find(|dir| paths.iter().any(|p| names_system_dir(p, dir)))
}

/// Whether `path` is `dir` or under it. A plain absolute path is read from
/// its root (`/usrdata`, `/home/me/lib/x` are not `/usr`, `/lib`); one with a
/// `..`, a `$` or no leading `/` keeps the text check's reading: `dir`
/// anywhere, ending at a path boundary (`../../etc`, `$ROOT/etc`, `./usr`).
fn names_system_dir(path: &str, dir: &str) -> bool {
    let t = collapse_slashes(path);
    let plain_absolute = t.starts_with('/') && !t.contains('$') && !t.split('/').any(|c| c == "..");
    if plain_absolute {
        return t == dir
            || t.strip_prefix(dir)
                .is_some_and(|rest| rest.starts_with('/'));
    }
    t.match_indices(dir)
        .any(|(i, _)| matches!(t.as_bytes().get(i + dir.len()), None | Some(b'/')))
}

/// #1202 step 3, second slice: a forced `git push` (`--force`, `-f` in any
/// short cluster, or a `+refspec`; a lease flag alone is not forced, and a
/// plain `--force` beside it wins), `git reset --hard`, and `git clean` with
/// `-f`/`--force`. Judged on the words after git's global options, so a
/// mention (`echo "git push --force"`, `git log --grep reset --hard-wrap`)
/// passes and `git -C repo push -f` does not.
fn git_reason(argv: &[String]) -> Option<String> {
    let (prog, args) = argv.split_first()?;
    if base(prog) != "git" {
        return None;
    }
    let mut i = 0;
    while i < args.len() && args[i].starts_with('-') {
        // `-C dir`, `-c k=v`, `--git-dir dir`: the value is the next word.
        // Attached forms (`--git-dir=x`, `-Cdir`) are one word.
        if super::GIT_GLOBAL_VALUE_OPTS.contains(&args[i].as_str()) {
            i += 1;
        }
        i += 1;
    }
    let (sub, rest) = args.get(i..)?.split_first()?;
    // Options end at `--`; everything after it is an operand.
    let end = rest.iter().position(|a| a == "--").unwrap_or(rest.len());
    let (opts, after) = rest.split_at(end);
    match sub.as_str() {
        "push" => git_push_forced(opts, after).then(|| {
            "Force push detected: 'git push --force' can overwrite remote history".to_string()
        }),
        "reset" => opts
            .iter()
            .any(|a| a.starts_with("--") && long_flag(a, "--hard"))
            .then(|| {
                "Hard reset detected: 'git reset --hard' discards uncommitted changes".to_string()
            }),
        "clean" => opts
            .iter()
            .any(|a| {
                if a.starts_with("--") {
                    long_flag(a, "--force")
                } else {
                    // `-e PATTERN` takes a value: letters after `e` are it.
                    a.starts_with('-') && short_cluster_has(a, 'f', &['e'])
                }
            })
            .then(|| {
                "git clean with force: removes untracked files that cannot be recovered".to_string()
            }),
        "checkout" => git_checkout_reason(opts, after).map(str::to_string),
        "restore" => git_restore_discards(opts, after).then(|| RESTORE_DISCARD_REASON.to_string()),
        _ => None,
    }
}

pub(super) const CHECKOUT_DISCARD_REASON: &str = "Discard detected: 'git checkout -- .' \
     overwrites uncommitted changes in every file under the path, and git keeps no copy";
pub(super) const CHECKOUT_FORCE_REASON: &str = "Discard detected: 'git checkout --force' \
     throws away uncommitted changes to switch branches, and git keeps no copy";
pub(super) const RESTORE_DISCARD_REASON: &str = "Discard detected: 'git restore .' \
     overwrites uncommitted changes in every file under the path, and git keeps no copy";

/// #1202 step 3, third slice: a pathspec that covers the whole working
/// folder or more, so a discard through it loses every uncommitted edit:
/// `.`, `./`, `..`, `/` (only `.`/`..` parts), the glob `*` (git matches it
/// itself when quoted), and the repo-root magic `:/` or `:(top)` before any
/// of those. A named file or folder (`src/`, `a.rs`) is a scoped revert and
/// passes; an unknown spelling keeps passing, as before this slice.
fn whole_tree_pathspec(word: &str) -> bool {
    let w = match word
        .strip_prefix(":/")
        .or_else(|| word.strip_prefix(":(top)"))
    {
        Some("") => ".",
        Some(rest) => rest,
        None => word,
    };
    w == "*" || (!w.is_empty() && w.split('/').all(|c| matches!(c, "" | "." | "..")))
}

/// The operands of a subcommand: words before `--` that are not options,
/// then every word after it.
fn operands<'a>(opts: &'a [String], after: &'a [String]) -> impl Iterator<Item = &'a String> {
    let after = after.get(1..).unwrap_or(&[]);
    opts.iter().filter(|a| !a.starts_with('-')).chain(after)
}

/// `git checkout` that overwrites the working tree: a whole-tree pathspec
/// (`git checkout -- .`, `git checkout .`, `git checkout main -- .`; `.` can
/// never be a branch name), or `-f`/`--force`, which drops local edits to
/// switch. Switching branches and reverting one named path pass.
fn git_checkout_reason(opts: &[String], after: &[String]) -> Option<&'static str> {
    if operands(opts, after).any(|a| whole_tree_pathspec(a)) {
        return Some(CHECKOUT_DISCARD_REASON);
    }
    opts.iter()
        .any(|a| {
            if a.starts_with("--") {
                long_flag(a, "--force")
            } else {
                // `-b NAME`/`-B NAME`: letters after them are the name.
                a.starts_with('-') && short_cluster_has(a, 'f', &['b', 'B'])
            }
        })
        .then_some(CHECKOUT_FORCE_REASON)
}

/// `git restore` over a whole-tree pathspec that touches the working tree:
/// the default, or `--worktree`/`-W`. `--staged`/`-S` alone only unstages
/// (the edits stay in the files), so `git restore --staged .` passes.
fn git_restore_discards(opts: &[String], after: &[String]) -> bool {
    // `-s TREE` takes a value: letters after `s` are it.
    let has = |long: &str, short: char| {
        opts.iter().any(|a| {
            if a.starts_with("--") {
                long_flag(a, long)
            } else {
                a.starts_with('-') && short_cluster_has(a, short, &['s'])
            }
        })
    };
    let worktree = has("--worktree", 'W') || !has("--staged", 'S');
    worktree && operands(opts, after).any(|a| whole_tree_pathspec(a))
}

/// `-ufq` contains `f` as a flag; letters after a value-taking letter in
/// `takes_value` are that option's value, not flags.
fn short_cluster_has(arg: &str, flag: char, takes_value: &[char]) -> bool {
    for c in arg.chars().skip(1) {
        if c == flag {
            return true;
        }
        if takes_value.contains(&c) {
            return false;
        }
    }
    false
}

/// Whether `git push`'s options (`opts`, before any `--`) and operands
/// force an update. `--no-force` cancels an earlier `--force`, as in git.
fn git_push_forced(opts: &[String], after: &[String]) -> bool {
    // Options of `git push` whose value is the next word.
    const VALUE_OPTS: &[&str] = &["--repo", "--receive-pack", "--exec", "--push-option"];
    let (mut force, mut plus_refspec, mut skip_value) = (false, false, false);
    for a in opts {
        if skip_value {
            skip_value = false;
        } else if a == "--force" {
            force = true;
        } else if a == "--no-force" {
            force = false;
        } else if a.starts_with("--") {
            skip_value = VALUE_OPTS.contains(&a.as_str());
        } else if a.starts_with('-') && a.len() > 1 {
            // `-o OPTION` takes a value (attached or the next word).
            force |= short_cluster_has(a, 'f', &['o']);
            skip_value = a.find('o') == Some(a.len() - 1);
        } else {
            plus_refspec |= a.starts_with('+');
        }
    }
    force || plus_refspec || after.iter().any(|a| a.starts_with('+'))
}

/// A quoted argument that reads as a command line is judged as one: many
/// programs run such an argument (a man pager given with `-P`, `ssh host
/// '…'`, `su -c '…'`, `watch '…'`, a `sh -c` body with a `$(…)` in it), and
/// the check cannot know them all, so it errs toward asking. The cost, kept
/// from the text check this replaced: a `grep` for a quoted recursive rm
/// asks too. A mention (a lone `echo`, a commit message) never gets here:
/// its quoted text is blanked before the words are split.
fn command_line_argument(words: &[Word], depth: usize, pwd_trusted: bool) -> Option<Found> {
    if depth >= MAX_DEPTH {
        return None;
    }
    words.iter().skip(1).find_map(|w| {
        if !w.text.contains([' ', '\t', '\n']) {
            return None;
        }
        // `--pager=…`, `-f body=…`: the value after `=` may be the command
        // line (read whole, `body=rm` would be a variable assignment). An
        // interpreter body hands its own quoted strings to a shell
        // (`python3 -c "os.system('…')"`), so each of those is read too.
        let value = w.text.split_once('=').map(|(_, v)| v);
        [Some(w.text.as_str()), value]
            .into_iter()
            .flatten()
            .chain(quoted_segments(&w.text))
            .find_map(|line| match check_at(line, depth + 1, pwd_trusted)? {
                Found::Match(reason) => Some(Found::Match(reason)),
                Found::TooDeep => None,
            })
    })
}

/// One `rm` operand as [`rm_operands`] reads it (#1435).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RmOperand {
    /// The word as written, quotes removed, nothing expanded.
    pub(crate) text: String,
    /// The word is a pathname pattern bash expands: it holds an unquoted
    /// `*`, `?` or `[` and no `$`/`$(…)`/backtick part.
    pub(crate) glob: bool,
    /// Its `rm` has `-r`/`-R` (in any short cluster) or `--recursive`
    /// (or a GNU abbreviation of it), read as [`rm_reason`] reads them.
    pub(crate) recursive: bool,
}

/// #1435: the operands of every `rm` `cmd` runs, read as [`rm_reason`] reads
/// argv (wrappers stepped over, `sh -c`/`eval`/`trap` scripts followed),
/// so the own-output guard in `src/tools/own_output_guard.rs` sees the same
/// commands the safety check does. Words are returned as written (quotes
/// removed): a `$VAR` or a `~` is not expanded, so the caller's existence
/// check lets it through; a glob is marked ([`RmOperand::glob`]) for the
/// caller to expand. Heredoc bodies are not read.
pub(crate) fn rm_operands(cmd: &str) -> Vec<RmOperand> {
    fn collect(cmd: &str, depth: usize, out: &mut Vec<RmOperand>) {
        for (src, _) in crate::bash_parse::simple_commands_as_run(cmd) {
            let Some(words) = split_words(&src) else {
                continue;
            };
            match unwrap_wrappers(&words, depth) {
                Unwrapped::Argv(argv) if argv.first().is_some_and(|p| base(p) == "rm") => {
                    // `Argv` is the tail of `words` (`texts[i..]`), so the
                    // same offset finds each argument's quoting.
                    let at = &words[words.len() - argv.len()..];
                    let (mut recursive, mut opts_done) = (false, false);
                    let mut ops: Vec<RmOperand> = Vec::new();
                    for (a, w) in argv[1..].iter().zip(&at[1..]) {
                        if opts_done || a == "-" || !a.starts_with('-') {
                            let glob = !w.dynamic
                                && !w.glob_quoted
                                && a.chars().any(super::read_only_programs::is_glob_char);
                            ops.push(RmOperand {
                                text: a.clone(),
                                glob,
                                recursive: false,
                            });
                        } else if a == "--" {
                            opts_done = true;
                        } else if a.starts_with("--") {
                            recursive |= long_flag(a, "--recursive");
                        } else {
                            recursive |= a.contains(['r', 'R']);
                        }
                    }
                    out.extend(ops.into_iter().map(|o| RmOperand { recursive, ..o }));
                }
                Unwrapped::Script(script) => collect(&script, depth + 1, out),
                _ => {}
            }
        }
    }
    let mut out = Vec::new();
    collect(cmd, 0, &mut out);
    out
}

/// `--name` or a GNU-accepted abbreviation of it (`--rec`), at least `--x`.
fn long_flag(arg: &str, name: &str) -> bool {
    arg.len() >= 3 && name.starts_with(arg)
}

/// The recursive-rm predicate over one program's argv: `rm` (any path) with a
/// recursive flag in any spelling (`-r`, `-R`, `-rf`, `-fr`, `-r -f`,
/// `--recursive`) and a dangerous operand. Targets, their order and the reason
/// text are those of the deleted `scan_rm_destruction`: a fixed root/home/cwd list and the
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
        // `//`, `/etc//`: the kernel reads a run of slashes as one.
        let c = collapse_slashes(t);
        if ROOT_HOME_CWD.contains(&c.as_str()) {
            return Some(format!(
                "Destructive command: {severity}recursive delete targeting '{t}'"
            ));
        }
        let c = c.as_str();
        let system = CRITICAL_SYSTEM_DIRS.iter().any(|dir| {
            c == *dir
                || c.strip_suffix('/').is_some_and(|s| s == *dir)
                || c.strip_suffix("/*").is_some_and(|s| s == *dir)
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

/// The text between each pair of matching `'` or `"` in `text`, read left
/// to right with no escapes (a program's own string syntax is not bash's).
fn quoted_segments(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(open) = rest.find(['\'', '"']) {
        let quote = &rest[open..open + 1];
        let body = &rest[open + 1..];
        let Some(close) = body.find(quote) else {
            break;
        };
        out.push(&body[..close]);
        rest = &body[close + 1..];
    }
    out
}

/// The deleted text check's warning, word for word.
pub(super) fn file_overwrite_reason(path: &str) -> String {
    format!("File overwrite: redirecting output to '{path}'")
}

/// Redirect operators that truncate their destination. `>>` and `&>>`
/// append (`APPEND_OPS`, read by `redirect_append_reason`); `<`, `<&` and
/// `<>` do not truncate.
const OVERWRITE_OPS: &[&str] = &[">", ">|", "&>", ">&"];

/// #1202 step 3, eighth slice (Day 292): the deleted `check_file_overwrites`
/// as a check on the parse tree's redirect destinations. It matched the text
/// `> {path}` with exactly one space, so `>/etc/passwd`, `>|`, `2>/etc/…`, a
/// quoted destination and `${HOME}/.bashrc` ran unasked. Each truncating
/// redirect's first destination word is dequoted; a leading `~`, `$HOME`,
/// `${HOME}`, `${HOME:?…}` or the absolute `home` folder is read as home, and
/// `//` and `/./` as `/`. A destination with any other expansion (`> "$X"`)
/// is not resolved and keeps its old verdict (pass). Prefix match on
/// `SENSITIVE_PATHS`, as the text check did (`/etc/passwd.bak` asks).
fn redirect_overwrite_reason(cmd: &str, home: Option<&str>) -> Option<String> {
    crate::bash_parse::redirect_destinations(cmd)
        .iter()
        .filter(|(_, op, _)| OVERWRITE_OPS.contains(&op.as_str()))
        .find_map(|(_, _, dest)| {
            destination_spellings(dest, home)?.iter().find_map(|p| {
                super::SENSITIVE_PATHS
                    .iter()
                    .find(|s| p.starts_with(**s))
                    .map(|s| file_overwrite_reason(s))
            })
        })
}

/// Redirect operators that append to their destination (`2>>` and `1>>` are
/// `>>` with a descriptor).
const APPEND_OPS: &[&str] = &[">>", "&>>"];

/// #1202 step 3, eleventh slice (Day 295): the deleted
/// `check_append_to_critical_files`' `>>` half, read off the parse tree. The
/// text check matched the literal `>> <path>` with one space, so `>>/etc/passwd`,
/// `2>>`, quoted or `${HOME}` destinations and every `sh -c` / subshell form
/// whose script glued the operator ran unasked, while `echo ">> /etc/passwd"`
/// and a comment asked. Prefix match (`/etc/sudoers.d/x` asks), same home
/// handling as the overwrite check, the old warning word for word. Since
/// #1350 (Day 298) it reads `SENSITIVE_PATHS`, the list `>` and `tee -a`
/// read, instead of the deleted narrower `CRITICAL_APPEND_PATHS`, so
/// `>> ~/.bashrc` and `>> /etc/hosts` ask as `tee -a` to them already did.
/// Its `tee -a` half moved into
/// `check_tee_to_sensitive_paths`, still on text, for the tee slice; since
/// the twelfth slice it is [`tee_reason`] on argv.
fn redirect_append_reason(cmd: &str, home: Option<&str>) -> Option<String> {
    crate::bash_parse::redirect_destinations(cmd)
        .iter()
        .filter(|(_, op, _)| APPEND_OPS.contains(&op.as_str()))
        .find_map(|(_, _, dest)| {
            destination_spellings(dest, home)?.iter().find_map(|p| {
                super::SENSITIVE_PATHS
                    .iter()
                    .find(|s| p.starts_with(**s))
                    .map(|s| format!("Privilege escalation risk: appending to critical file '{s}'"))
            })
        })
}

/// Operators that write through their destination (`<>` opens it read-write).
const FD_WRITE_OPS: &[&str] = &[">", ">>", ">|", "&>", "&>>", ">&", "<>"];

/// #1202 step 3, ninth slice (Day 294): the deleted `check_fd_redirect`,
/// read from the parse tree's redirects, warnings word for word. The text
/// check needed `exec ` plus a space, `>` right before the fd path and the
/// `N>&M` glued, so a tab, `>|`, `>&`, a quoted or `//` path, `3>& 4` and a
/// `<>` on any command but `exec` ran unasked; a data heredoc's body asked.
/// Three shapes: a write into `/dev/fd/N` or `/proc/self/fd/N` (N not 0-2,
/// or not a plain number); any `<>` (a read-write descriptor whose later
/// writes never name the file); `N>&M` other than `2>&1`/`1>&2` when the
/// command text holds `$(` or a backtick (raw text, as before: a quoted
/// `'$(x)'` handed to `sh -c` still runs).
fn fd_redirect_reason(cmd: &str) -> Option<String> {
    let substitution = cmd.contains("$(") || cmd.contains('`');
    let redirects = crate::bash_parse::redirect_destinations(cmd);
    let into_fd_path = redirects.iter().find_map(|(_, op, dest)| {
        if !FD_WRITE_OPS.contains(&op.as_str()) {
            return None;
        }
        let path: String = dest.chars().filter(|c| !matches!(c, '\'' | '"' | '\\')).collect();
        let path = collapse_slashes(&path);
        let path = path.split('/').filter(|s| *s != ".").collect::<Vec<_>>().join("/");
        ["/dev/fd/", "/proc/self/fd/"].into_iter().find_map(|prefix| {
            let fd = path.strip_prefix(prefix)?;
            (!matches!(fd, "0" | "1" | "2")).then(|| format!(
                "File-descriptor manipulation: redirect into '{prefix}…' writes through a descriptor whose real target is hidden from analysis"
            ))
        })
    });
    let read_write = || {
        redirects.iter().any(|(_, op, _)| op == "<>").then(|| {
            "File-descriptor manipulation: 'exec N<>file' opens a read-write descriptor that hides later writes from analysis".to_string()
        })
    };
    let duplication = || {
        redirects.iter().filter(|_| substitution).find_map(|(fd, op, dest)| {
            let src = fd.as_deref().unwrap_or("1");
            // The leading digits, as the text check read them: `4-` (the
            // move form `3>&4-`, dup then close) is still a dup of fd 4.
            // `4x` too: the text check flagged a digit-prefixed junk target,
            // and this slice keeps its verdicts (#1342's five recovered rows).
            let digits = dest.bytes().take_while(u8::is_ascii_digit).count();
            let dest = &dest[..digits]; // ASCII digits: always a char boundary
            let standard = matches!((src, dest), ("2", "1") | ("1", "2"));
            (op == ">&" && digits > 0 && !standard).then(|| format!(
                "File-descriptor manipulation: '{src}>&{dest}' with command substitution can route writes through a hidden descriptor"
            ))
        })
    };
    into_fd_path.or_else(read_write).or_else(duplication)
}

/// The spellings of a destination `SENSITIVE_PATHS` may list it under: as
/// typed first (so the warning names what was typed), then `~/…` and
/// `$HOME/…` for a path under home. `None`: not resolvable.
fn destination_spellings(dest: &str, home: Option<&str>) -> Option<Vec<String>> {
    let (typed_home, path) = dequote_destination(dest)?;
    Some(home_spellings(typed_home, path, home))
}

/// The spellings of a path already split into its typed home prefix (`~`,
/// `$HOME`, or none) and the rest: shared by the redirect checks (raw
/// source, [`dequote_destination`]) and `tee` (an argv word, [`argv_home_split`]).
fn home_spellings(
    typed_home: Option<&'static str>,
    path: String,
    home: Option<&str>,
) -> Vec<String> {
    let tidy = |p: &str| {
        let p = collapse_slashes(p);
        p.split('/')
            .filter(|s| *s != ".")
            .collect::<Vec<_>>()
            .join("/")
    };
    let path = tidy(&path);
    let home = home.map(tidy).filter(|h| h.len() > 1 && h.starts_with('/'));
    let home = home.map(|h| h.trim_end_matches('/').to_string());
    let (typed, rest) = match typed_home {
        Some(t) => (format!("{t}{path}"), path),
        None => match home.and_then(|h| path.strip_prefix(&h).map(str::to_string)) {
            Some(rest) if rest.is_empty() || rest.starts_with('/') => (path, rest),
            // A literal `~` or `$` (quoted) names a file in the folder.
            _ => {
                return vec![path]
                    .into_iter()
                    .filter(|p| p.starts_with('/'))
                    .collect()
            }
        },
    };
    vec![typed, format!("~{rest}"), format!("$HOME{rest}")]
}

/// An argv word (quotes already removed by `split_words`) split like
/// [`dequote_destination`] splits a raw one: a leading `~` or `~/`, or
/// `$HOME`, `${HOME}` or `${HOME:?…}`, is home. Quote removal has already
/// happened, so a quoted `'~/.bashrc'` reads as home too: it asks where
/// bash would write a folder named `~`, the safe direction.
fn argv_home_split(word: &str) -> (Option<&'static str>, String) {
    if word == "~" || word.starts_with("~/") {
        return (Some("~"), word[1..].to_string()); // `~` is one byte
    }
    let c: Vec<char> = word.chars().collect();
    match home_var_len(&c) {
        Some(n) => (Some("$HOME"), c[n..].iter().collect()),
        None => (None, word.to_string()),
    }
}

/// #1202 step 3, twelfth slice (Day 295): the deleted
/// `check_tee_to_sensitive_paths`, read off the argv. The text check found
/// `tee ` with one space and split the rest on whitespace, so a tab, a
/// quoted or `${HOME}` operand, `//` or `/./`, `tee --app` and an option
/// after the file ran unasked, while `grep tee /etc/hosts`, `tee out < FILE`
/// and `tee -a log; cat /etc/group` asked. Every non-option operand of a
/// `tee` (`--` ends options; options may follow files, as GNU permutes) is
/// a written file. Prefix match as the redirect checks: any operand under
/// `SENSITIVE_PATHS` asks in any mode (warning names the operand as typed).
/// Until #1350 (Day 298) a second branch asked for `-a`/`--append` to the
/// append-only `CRITICAL_APPEND_PATHS`; its one member missing from
/// `SENSITIVE_PATHS` (`/etc/group`) moved in and the list was deleted, which
/// left that branch unreachable, so it went too, and `-a` no longer matters.
fn tee_reason(argv: &[String], home: Option<&str>) -> Option<String> {
    if argv.first().map(|p| base(p)) != Some("tee") {
        return None;
    }
    let (mut files, mut options_end) = (Vec::new(), false);
    for a in &argv[1..] {
        if options_end || a == "-" || !a.starts_with('-') {
            files.push(a.as_str());
        } else if a == "--" {
            options_end = true;
        }
    }
    files.iter().find_map(|f| {
        let (typed_home, path) = argv_home_split(f);
        let ps = home_spellings(typed_home, path, home);
        let typed = ps.first()?;
        super::SENSITIVE_PATHS
            .iter()
            .any(|s| ps.iter().any(|p| p.starts_with(s)))
            .then(|| format!("File write via tee: writing to sensitive path '{typed}'"))
    })
}

/// Quote removal over one redirect destination, with a leading home
/// spelling split off (`"~"` or `"$HOME"`). `None` for anything bash
/// expands at run time other than that home prefix, or a broken quote.
fn dequote_destination(src: &str) -> Option<(Option<&'static str>, String)> {
    let c: Vec<char> = src.chars().collect();
    let (mut out, mut home, mut dq, mut i) = (String::new(), None, false, 0);
    if c.first() == Some(&'~') && matches!(c.get(1), None | Some('/')) {
        (home, i) = (Some("~"), 1);
    }
    while i < c.len() {
        match c[i] {
            '\'' if !dq => {
                let end = c[i + 1..].iter().position(|&x| x == '\'')?;
                out.extend(&c[i + 1..i + 1 + end]);
                i += end + 2;
            }
            '"' => (dq, i) = (!dq, i + 1),
            '\\' => {
                let next = *c.get(i + 1)?;
                if dq && !matches!(next, '$' | '`' | '"' | '\\' | '\n') {
                    out.push('\\');
                }
                if next != '\n' {
                    out.push(next);
                }
                i += 2;
            }
            '$' if out.is_empty() && home.is_none() => {
                (home, i) = (Some("$HOME"), i + home_var_len(&c[i..])?);
            }
            '$' | '`' => return None,
            x => {
                out.push(x);
                i += 1;
            }
        }
    }
    (!dq).then_some((home, out))
}

/// Length of a leading `$HOME`, `${HOME}` or `${HOME:?…}` in `c`.
fn home_var_len(c: &[char]) -> Option<usize> {
    let s: String = c.iter().take(64).collect();
    if let Some(r) = s.strip_prefix("$HOME") {
        let word = |x: char| x.is_ascii_alphanumeric() || x == '_';
        return (!r.starts_with(word)).then_some(5);
    }
    let r = s.strip_prefix("${HOME")?;
    match r.strip_prefix(":?") {
        None => r.starts_with('}').then_some(7),
        Some(msg) => {
            let close = msg.find(['}', '$', '`'])?;
            msg[close..]
                .starts_with('}')
                .then(|| 9 + msg[..close].chars().count())
        }
    }
}

/// `t` with each run of `/` read as one `/`, as the kernel reads a path.
fn collapse_slashes(t: &str) -> String {
    let mut out = String::with_capacity(t.len());
    for c in t.chars() {
        if !(c == '/' && out.ends_with('/')) {
            out.push(c);
        }
    }
    out
}

#[cfg(test)]
#[path = "argv_checks_tests.rs"]
mod argv_checks_tests;
#[cfg(test)]
#[path = "find_census_tests.rs"]
mod find_census_tests;
