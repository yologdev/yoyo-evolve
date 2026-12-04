//! #1192: `/read` and `/plan` said "read-only commands are allowed" and let a
//! bash delete through, because neither classifier the read guard composes
//! knew deleting was writing. The guard (src/tool_wrappers.rs, the
//! `ReadGuardKind::Bash` arm) is, verbatim:
//!
//! ```text
//! if let Some(reason) = crate::safety::analyze_bash_command(cmd) { return Err(..) }
//! if let Some(what) = crate::safety::detect_write_command(cmd) { return Err(..) }
//! ```
//!
//! so a command is refused in read/plan mode iff either returns `Some`.
//! [`read_guard_refuses`] mirrors exactly that composition, and every row
//! here is judged at the consumer, not per classifier: the Day-258 lesson is
//! that two classifiers each saying "not mine" is the union of their blind
//! spots, which is what the user got.
//!
//! Census before the fix (Day 258): 7 of the 11 delete rows were allowed.
//! After adding `rm`, `rmdir`, `unlink`, `shred` to `WRITE_VERBS`, all 17
//! must-refuse rows are refused and all near-miss rows stay allowed.

use super::detect_write_command;
use crate::tool_wrappers::{read_guard_refusal, ReadGuardRefusal};

/// The read guard's own verdict: the guard and these tests call one function
/// (#1202 clause d), so a copied composition cannot drift from the real one.
fn read_guard_refuses(cmd: &str) -> bool {
    read_guard_refusal(cmd).is_some()
}

/// Commands that destroy or write files, with project-relative and /tmp
/// paths. Every one must be refused in read/plan mode.
const MUST_REFUSE: &[&str] = &[
    "rm f",
    "rm -rf src/",
    "rm -rf /tmp/yoyo-probe",
    "FOO=1 rm x",
    "sudo rm x",
    "env rm x",
    "/bin/rm x",
    "rmdir d",
    "unlink f",
    "shred -u f",
    "find . -name '*.o' -delete",
    "dd if=/dev/zero of=f",
    "git clean -fdx",
    "rsync -a --delete a/ b/",
    "echo $(rm x)",
    "ls && rm x",
    "git rm f",
    // Controls that were already refused before #1192.
    "chmod 000 f",
    "touch x",
    // #1202 clause (d): writes glued into `$( )`, backticks, `( )`, process
    // substitution and quoted strings (already refused by the text pass on
    // Day 279; pinned so the per-unit pass can never be the only line).
    "echo $(rm -rf build)",
    "echo `rm x`",
    "(rm x)",
    "true && $(touch y)",
    "cat <(tee out < in)",
    "echo \"$(cp a b)\"",
    "ls \"$(touch z)\"",
    "x=\"$(git commit -m m)\"",
    "cat <<EOF\n$(touch y)\nEOF",
    // #1202 clause (d): writes led by a compound keyword. The text pass read
    // `{`, `then`, `do` and `!` as the command word and let all six run in
    // read mode before Day 279; only the parse tree's units see `touch y`.
    "{ touch y; }",
    "if true; then touch y; fi",
    "for f in *; do rm $f; done",
    "while read l; do touch $l; done < f",
    "f() { touch y; }; f",
    "! rm x",
    // #1202 step 3: a `sh/bash/zsh -c` script is commands, `eval` runs a
    // string, and a quoted command name is still the command.
    "bash -c \"touch x\"",
    "sh -c 'rm x'",
    "bash -lc \"echo hi > f\"",
    "zsh -c \"touch a; touch b\"",
    "eval touch x",
    "eval \"rm x\"",
    "\"rm\" x",
    "'touch' y",
    "bash -c \"bash -c 'touch x'\"",
    // Behind a wrapper, an expanded script, an expanded command name.
    "sudo bash -c \"touch x\"",
    "env FOO=1 sh -c 'rm x'",
    "bash -c \"$X\"",
    "$cmd x",
    "command eval touch x",
    // A backslash-escaped name is the command too (argv re-spelling).
    "\\rm x",
    // #1202 wrapper rows (Day 279): one wrapper list, with the wrapper's own
    // options and numeric arguments stepped over (`safety::SHELL_WRAPPERS`).
    "nice rm x",
    "nice -n 10 rm x",
    "nice -10 rm x",
    "exec rm x",
    "timeout 5 touch x",
    "timeout -s KILL 5 rm x",
    "timeout --kill-after=2 5s rm x",
    "stdbuf -oL tee f",
    "doas rm x",
    "builtin echo hi > f",
    "ionice -c3 rm x",
    "ionice -c 2 -n 7 rm x",
    "setsid rm x",
    "noglob rm x",
    "sudo -u root touch x",
    "env -u HOME touch x",
    "xargs -n 1 touch",
    "find . | xargs -0 rm",
    "chrt -f 10 rm x",
];

/// Reads that merely mention a delete verb. These must stay allowed, or the
/// fix turns read mode into a mode that refuses reading.
const MUST_ALLOW: &[&str] = &[
    "ls rm",
    "grep -rn rm src/",
    "cat rmdir.txt",
    "echo \"rm is a verb\"",
    "grep -n unlink src/lib.rs",
    "ls -la",
    "find . -name '*.rs'",
    "git status",
    // #1202 clause (d) near-misses: mentions, nested reads, compound reads.
    "cat file",
    "grep -rn \"rm -rf\" src",
    "echo \"rm x\"",
    "git log --grep=delete",
    "ls $(pwd)",
    "echo '$(touch y)'",
    "ls 2>/dev/null",
    "grep -rn foo . | sort | uniq -c",
    "for f in *.rs; do wc -l $f; done",
    "if [ -f x ]; then cat x; fi",
    "{ ls; pwd; }",
    "cat <<EOF\nhello\nEOF",
    // #1202 step 3 near-misses: read-only `-c` scripts and mentions.
    "bash -c \"ls -la\"",
    "sh -c 'cat f | wc -l'",
    "echo 'bash -c \"touch x\"'",
    "grep -rn \"eval\" src",
    "echo \"rm x\"",
    // #1202 wrapper near-misses: a lookup, a wrapped read, a mention.
    "command -v rm",
    "command -V touch",
    "time ls",
    "nice ls",
    "nice -n 10 ls",
    "timeout 5 cat f",
    "echo nice rm x",
    "grep -rn timeout src",
    "sudo -u root ls",
    "env -u HOME ls",
];

#[test]
fn read_guard_refuses_every_delete_and_write_row() {
    let allowed: Vec<&str> = MUST_REFUSE
        .iter()
        .copied()
        .filter(|cmd| !read_guard_refuses(cmd))
        .collect();
    assert!(
        allowed.is_empty(),
        "read/plan mode would run these destructive commands: {allowed:?}"
    );
}

#[test]
fn read_guard_still_allows_reads_that_mention_delete_verbs() {
    let refused: Vec<&str> = MUST_ALLOW
        .iter()
        .copied()
        .filter(|cmd| read_guard_refuses(cmd))
        .collect();
    assert!(
        refused.is_empty(),
        "read/plan mode would refuse these reads: {refused:?}"
    );
}

/// The refusal names the verb, so the model and the user see why: a bare
/// "blocked" reads as arbitrary.
#[test]
fn a_delete_refusal_names_the_verb() {
    for verb in ["rm", "rmdir", "unlink", "shred"] {
        let what = detect_write_command(&format!("{verb} f"))
            .unwrap_or_else(|| panic!("{verb} must be a write"));
        assert!(what.contains(&format!("`{verb}`")), "{verb}: {what}");
    }
}

/// Read mode promises nothing is written, so a command the tree cannot parse
/// is refused rather than waved through on the text pass alone.
#[test]
fn an_unparsable_command_is_refused_as_unverifiable() {
    assert_eq!(
        read_guard_refusal("echo $(ls"),
        Some(ReadGuardRefusal::Unparsed)
    );
}

/// #1202 step 3: what runs is decided at run time, so read mode cannot check
/// it and refuses it by name, not as a write it never saw. (`$cmd x` is in
/// MUST_REFUSE: `analyze_bash_command`'s text pass already refuses it, as
/// Destructive, before the unit list is read; so is `bash -c "$X"`.)
#[test]
fn run_time_commands_are_refused_as_unverifiable() {
    for cmd in [
        "eval ls",
        "eval \"cat f\"",
        "sh -c \"ls $DIR\"",
        "bash -o \"$OPT\" -c ls",
    ] {
        assert!(
            matches!(
                read_guard_refusal(cmd),
                Some(ReadGuardRefusal::Unverifiable(_))
            ),
            "{cmd}: {:?}",
            read_guard_refusal(cmd)
        );
    }
}

/// `bash -c` wrapped `levels` times around `ls`, each body double-quoted.
fn nest_dash_c(levels: usize) -> String {
    let mut cmd = "ls".to_string();
    for _ in 0..levels {
        let mut body = String::new();
        for c in cmd.chars() {
            if matches!(c, '"' | '\\' | '$' | '`') {
                body.push('\\');
            }
            body.push(c);
        }
        cmd = format!("bash -c \"{body}\"");
    }
    cmd
}

/// The recursion reads 8 `-c` levels; a ninth fails closed instead of being
/// waved through unread.
#[test]
fn dash_c_nesting_past_the_cap_fails_closed() {
    assert_eq!(read_guard_refusal(&nest_dash_c(8)), None);
    assert!(matches!(
        read_guard_refusal(&nest_dash_c(9)),
        Some(ReadGuardRefusal::Unverifiable(_))
    ));
}
