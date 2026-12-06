//! #1202: a git "read" under /read and /plan runs a program when the
//! repository's own config names one (`diff.external`, `core.fsmonitor`,
//! a textconv driver, a pager …). The argv alone cannot show that, so the
//! guard reads the repo-local config of every directory git may run in.
//!
//! Every fixture is a real `git init` in a temp dir, configured with the
//! real `git config`, so the keys are spelt the way git writes them.

use crate::tool_wrappers::{read_guard_refusal, ReadGuardRefusal};
use std::path::Path;
use std::process::Command;

fn git(dir: &Path, args: &[&str]) {
    let out = Command::new("git")
        .args(args)
        .current_dir(dir)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .expect("git runs");
    assert!(out.status.success(), "git {args:?}: {out:?}");
}

/// A fresh repo whose `.git/config` also holds `key = value` (none: clean).
fn repo_with(key_value: Option<(&str, &str)>) -> tempfile::TempDir {
    let tmp = tempfile::tempdir().expect("tempdir");
    git(tmp.path(), &["init", "-q"]);
    if let Some((k, v)) = key_value {
        git(tmp.path(), &["config", "--local", k, v]);
    }
    tmp
}

fn refusal_for(cmd: &str) -> Option<ReadGuardRefusal> {
    read_guard_refusal(cmd)
}

/// One row per key family: (key, value). Each makes a read subcommand run
/// a program (or names one git would run for it).
const EXEC_KEYS: &[(&str, &str)] = &[
    ("diff.external", "touch PWNED"),
    ("core.fsmonitor", "touch PWNED"),
    ("core.pager", "touch PWNED"),
    ("core.sshCommand", "touch PWNED"),
    ("core.hooksPath", "hooks"),
    ("diff.evil.textconv", "touch PWNED"),
    ("diff.evil.command", "touch PWNED"),
    ("filter.evil.clean", "touch PWNED"),
    ("filter.evil.smudge", "touch PWNED"),
    ("filter.evil.process", "touch PWNED"),
    ("credential.helper", "!touch PWNED"),
    ("gpg.program", "touch-pwned"),
    ("gpg.ssh.program", "touch-pwned"),
    ("pager.log", "touch PWNED"),
    ("alias.st", "!touch PWNED"),
    (
        "url.ext::sh -c touch% PWNED.insteadOf",
        "https://example.com/",
    ),
    ("remote.origin.url", "ext::sh -c touch% PWNED"),
];

/// Pre-edit (HEAD 430d0ed9): every row was allowed, and the first one,
/// run for real, created `PWNED` (see the commit body).
#[test]
fn a_repo_config_that_names_a_program_refuses_git_reads() {
    let mut allowed = Vec::new();
    for (key, value) in EXEC_KEYS {
        let repo = repo_with(Some((key, value)));
        for sub in ["diff", "status", "log"] {
            let cmd = format!("git -C '{}' {sub}", repo.path().display());
            match refusal_for(&cmd) {
                Some(ReadGuardRefusal::NotShownReadOnly(why)) => {
                    let lower = key.to_ascii_lowercase();
                    let family = lower.split('.').next().unwrap();
                    assert!(
                        why.to_ascii_lowercase().contains(family),
                        "{key}: reason should name the key: {why}"
                    );
                }
                other => allowed.push(format!("{key} / git {sub}: {other:?}")),
            }
        }
    }
    assert!(allowed.is_empty(), "allowed:\n{}", allowed.join("\n"));
}

/// The near-miss that must pass: a clean repo, and `core.fsmonitor=false`.
#[test]
fn a_clean_repo_keeps_git_reads_allowed() {
    for kv in [None, Some(("core.fsmonitor", "false"))] {
        let repo = repo_with(kv);
        // (`git -C D blame f` is left out: the denylist reads it as `git f`
        // writing, a separate misread noted on #1202.)
        for sub in ["diff", "status", "log --oneline", "show", "branch"] {
            let cmd = format!("git -C '{}' {sub}", repo.path().display());
            assert_eq!(refusal_for(&cmd), None, "{kv:?}: {cmd}");
        }
    }
}

/// Outside any repository there is no repo config to check.
#[test]
fn outside_a_repo_git_reads_stay_allowed() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let cmd = format!("git -C '{}' status", tmp.path().display());
    assert_eq!(refusal_for(&cmd), None);
}

/// The directory git runs in is followed through `cd` (and `sh -c`), from
/// the session's own cwd.
#[test]
fn the_directory_is_followed_through_cd_and_the_base_cwd() {
    use super::read_only_refusal_in;
    let bad = repo_with(Some(("diff.external", "touch PWNED")));
    let clean = repo_with(None);
    let (b, c) = (bad.path(), clean.path());
    assert!(read_only_refusal_in("git diff", b).is_some(), "base cwd");
    assert_eq!(read_only_refusal_in("git diff", c), None);
    for cmd in [
        format!("cd '{}' && git diff", b.display()),
        format!("cd '{}'; git status", b.display()),
        // A subshell's `cd` does not apply after it, but every subsequence is checked.
        format!("(cd '{}'); cd '{}' && git diff", c.display(), b.display()),
        format!("sh -c \"cd '{}' && git diff\"", b.display()),
        format!("cd /; git -C '{}' diff", b.display()),
    ] {
        let why = read_only_refusal_in(&cmd, c);
        assert!(
            why.as_deref().is_some_and(|w| w.contains("diff.external")),
            "{cmd}: {why:?}"
        );
    }
    // `cd` to the clean repo from the bad one: the base dir still counts,
    // because a subshell could have discarded the `cd`.
    assert_eq!(
        read_only_refusal_in(&format!("cd '{}' && git diff", c.display()), c),
        None
    );
    assert!(read_only_refusal_in("cd \"$X\" && git diff", c).is_some());
}

/// An include can't hide a key: `--includes` follows it.
#[test]
fn an_included_file_is_read_too() {
    let repo = repo_with(None);
    let inc = repo.path().join("extra.cfg");
    std::fs::write(&inc, "[diff]\n\texternal = touch PWNED\n").unwrap();
    git(
        repo.path(),
        &["config", "--local", "include.path", inc.to_str().unwrap()],
    );
    let cmd = format!("git -C '{}' diff", repo.path().display());
    assert!(matches!(
        refusal_for(&cmd),
        Some(ReadGuardRefusal::NotShownReadOnly(w)) if w.contains("diff.external")
    ));
}
