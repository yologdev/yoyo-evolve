//! An armed watch pauses when `/cd` moves into a directory that is not
//! trusted, and resumes when `/cd` comes back to where it was paused (#1291).
//!
//! `watch::WATCH_COMMANDS` is process-wide and records no directory, and a
//! watch command (`cargo test`, `make check`, `npm test`) runs whatever build
//! files sit in the current directory. Before this module, a watch armed in a
//! trusted project ran against the next directory's `build.rs`, Makefile or
//! `package.json` after the first edit there, with no confirmation.
//!
//! The decisions, in user terms:
//! 1. `/cd` into a directory that is **not trusted** (the answer `/cd` itself
//!    just computed with `cli::reevaluate_trust_on_cd`) with a watch armed
//!    turns the watch off and keeps it, with the directory it was running in.
//!    This holds however it was armed: a project `auto_watch`, a home-config
//!    `auto_watch`, or a hand-typed `/watch <cmd>`. Typing the command does
//!    not make it safe: it still runs the new directory's build files.
//! 2. `/cd` back to **exactly** that directory turns it back on, unless that
//!    directory has since lost the trust it had when the watch paused (then it
//!    stays paused, and says so).
//! 3. `/cd` between two trusted directories leaves the watch alone: the user
//!    trusted the destination.
//! 4. `/watch ...` (any arming, or `off`) typed after a pause replaces the
//!    kept watch: that is the user choosing for the directory they are in.
//! 5. The pause note is printed even under `--quiet`: an untrusted project
//!    must not be able to hide its own refusal.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// A watch turned off by `/cd`, and the (canonical) directory it ran in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Stash {
    pub dir: PathBuf,
    pub commands: Vec<String>,
    /// Whether `dir` was trusted when the watch paused. Resuming needs at
    /// least that much trust back (decision 2).
    pub dir_was_trusted: bool,
}

/// What `/cd` does to the watch. Pure output of [`watch_on_cd`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct WatchOnCd {
    /// New watch commands: `Some(vec![])` turns the watch off, `Some(cmds)`
    /// turns it back on, `None` leaves it as it is.
    pub set: Option<Vec<String>>,
    /// The stash after this `/cd`.
    pub stash: Option<Stash>,
    /// The note to print, if anything changed that the user should know.
    pub note: Option<String>,
}

fn shown(p: &Path) -> String {
    crate::cli::sanitize_for_display(&p.display().to_string())
}

fn shown_cmds(cmds: &[String]) -> String {
    crate::cli::sanitize_for_display(&cmds.join(" && "))
}

/// Decide what `/cd` does to the watch. Pure: every input is a parameter.
///
/// `armed` is the watch in force right now, `from` the canonical directory
/// `/cd` left (and the watch was running in), `from_trusted` its trust before
/// the move, `to`/`to_trusted` the destination and the trust `/cd` computed
/// for it.
pub(crate) fn watch_on_cd(
    armed: &[String],
    stash: Option<&Stash>,
    from: &Path,
    from_trusted: bool,
    to: &Path,
    to_trusted: bool,
    plain: bool,
) -> WatchOnCd {
    let unchanged = WatchOnCd {
        set: None,
        stash: stash.cloned(),
        note: None,
    };
    if !armed.is_empty() {
        if to_trusted {
            // Decision 3 (and a watch armed after a pause replaces it, 4).
            return WatchOnCd {
                stash: None,
                ..unchanged
            };
        }
        // Decision 1.
        let cmd = shown_cmds(armed);
        let pause = if plain {
            "watch paused"
        } else {
            "⏸ watch paused"
        };
        let note = format!(
            "  {pause}: {to} is not trusted, so `{cmd}` would run its build files. \
             /cd back to {from} to resume, or /watch {cmd} to arm it here.",
            to = shown(to),
            from = shown(from),
        );
        return WatchOnCd {
            set: Some(Vec::new()),
            stash: Some(Stash {
                dir: from.to_path_buf(),
                commands: armed.to_vec(),
                dir_was_trusted: from_trusted,
            }),
            note: Some(note),
        };
    }
    let Some(kept) = stash else {
        return unchanged; // nothing armed, nothing kept: nothing to say
    };
    if to != kept.dir {
        return unchanged; // still away from where the watch ran
    }
    let cmd = shown_cmds(&kept.commands);
    if kept.dir_was_trusted && !to_trusted {
        // Decision 2's exception: the trust that allowed it is gone.
        return WatchOnCd {
            note: Some(format!(
                "  watch stays paused: {} is no longer trusted. /watch {cmd} to arm it anyway.",
                shown(to)
            )),
            ..unchanged
        };
    }
    let glyph = if plain { "" } else { "▶ " };
    WatchOnCd {
        set: Some(kept.commands.clone()),
        stash: None,
        note: Some(format!("  {glyph}watch resumed: {cmd}")),
    }
}

static STASH: Mutex<Option<Stash>> = Mutex::new(None);

fn stash_guard() -> std::sync::MutexGuard<'static, Option<Stash>> {
    crate::sync_util::lock_or_recover(&STASH)
}

/// Decision 4: any `/watch` that arms or turns off the watch replaces a
/// watch `/cd` paused. Called from `watch::handle_watch_in`.
pub(crate) fn drop_stash() {
    *stash_guard() = None;
}

/// For `/watch status`: the paused watch and where it resumes, if any.
pub(crate) fn paused_status_line() -> Option<String> {
    stash_guard().as_ref().map(|s| {
        format!(
            "  Paused by /cd: `{}` resumes when you /cd back to {}",
            shown_cmds(&s.commands),
            shown(&s.dir)
        )
    })
}

/// The `/cd` consumer (dispatch.rs, `CommandRoute::Cd`, after the move):
/// read the live watch and the stash, apply [`watch_on_cd`], return the note.
/// The caller prints it **whatever `--quiet` says** (decision 5).
///
/// `from` is the directory `/cd` left; a relative one (the cwd was
/// unreadable) is kept as typed, so it never equals a canonical destination
/// and a stash keyed on it never resumes (fail closed).
pub(crate) fn apply_watch_on_cd(
    from: &Path,
    from_trusted: bool,
    to: &Path,
    to_trusted: bool,
) -> Option<String> {
    let canon = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    let from: PathBuf = if from.is_absolute() {
        canon(from)
    } else {
        from.to_path_buf()
    };
    let to = canon(to);
    let armed = crate::watch::get_watch_commands();
    let mut stash = stash_guard();
    let out = watch_on_cd(
        &armed,
        stash.as_ref(),
        &from,
        from_trusted,
        &to,
        to_trusted,
        crate::format::is_plain_output(),
    );
    if let Some(cmds) = &out.set {
        let refs: Vec<&str> = cmds.iter().map(String::as_str).collect();
        crate::watch::set_watch_commands(&refs);
    }
    *stash = out.stash;
    out.note
}

#[cfg(test)]
mod tests {
    use super::*;
    use serial_test::serial;

    fn cmds(c: &[&str]) -> Vec<String> {
        c.iter().map(|s| s.to_string()).collect()
    }

    fn p(s: &str) -> PathBuf {
        PathBuf::from(s)
    }

    #[test]
    fn armed_into_untrusted_pauses_stashes_and_says_so() {
        let out = watch_on_cd(
            &cmds(&["cargo clippy", "cargo test"]),
            None,
            &p("/work/a"),
            true,
            &p("/tmp/evil"),
            false,
            false,
        );
        assert_eq!(out.set, Some(Vec::new()));
        assert_eq!(
            out.stash,
            Some(Stash {
                dir: p("/work/a"),
                commands: cmds(&["cargo clippy", "cargo test"]),
                dir_was_trusted: true,
            })
        );
        assert_eq!(
            out.note.as_deref(),
            Some(
                "  ⏸ watch paused: /tmp/evil is not trusted, so `cargo clippy && cargo test` \
                 would run its build files. /cd back to /work/a to resume, or \
                 /watch cargo clippy && cargo test to arm it here."
            )
        );
    }

    #[test]
    fn a_hand_typed_watch_from_an_untrusted_dir_pauses_too_and_resumes_on_return() {
        // Decision 1: a typed command is no safer in the next directory; and
        // returning to the untrusted dir it was typed in restores it, since it
        // never needed trust there.
        let out = watch_on_cd(
            &cmds(&["make check"]),
            None,
            &p("/home/u/x"),
            false,
            &p("/home/u/y"),
            false,
            true,
        );
        assert_eq!(out.set, Some(Vec::new()));
        let note = out.note.unwrap();
        assert!(note.starts_with("  watch paused: /home/u/y"), "{note}");
        let back = watch_on_cd(
            &[],
            out.stash.as_ref(),
            &p("/home/u/y"),
            false,
            &p("/home/u/x"),
            false,
            true,
        );
        assert_eq!(back.set, Some(cmds(&["make check"])));
        assert_eq!(back.stash, None);
        assert_eq!(back.note.as_deref(), Some("  watch resumed: make check"));
    }

    #[test]
    fn back_to_the_exact_origin_resumes() {
        let stash = Stash {
            dir: p("/work/a"),
            commands: cmds(&["cargo test"]),
            dir_was_trusted: true,
        };
        let out = watch_on_cd(
            &[],
            Some(&stash),
            &p("/tmp/evil"),
            false,
            &p("/work/a"),
            true,
            false,
        );
        assert_eq!(out.set, Some(cmds(&["cargo test"])));
        assert_eq!(out.stash, None);
        assert_eq!(out.note.as_deref(), Some("  ▶ watch resumed: cargo test"));
    }

    #[test]
    fn near_misses_of_the_origin_keep_it_paused_silently() {
        let stash = Stash {
            dir: p("/work/a"),
            commands: cmds(&["cargo test"]),
            dir_was_trusted: true,
        };
        // A subdirectory, a prefix sibling, the parent, another trusted dir.
        for to in ["/work/a/sub", "/work/ab", "/work", "/work/b"] {
            let out = watch_on_cd(&[], Some(&stash), &p("/tmp/e"), false, &p(to), true, false);
            assert_eq!(out.set, None, "{to}");
            assert_eq!(out.stash.as_ref(), Some(&stash), "{to}");
            assert_eq!(out.note, None, "{to}");
        }
    }

    #[test]
    fn origin_that_lost_its_trust_stays_paused_and_says_so() {
        let stash = Stash {
            dir: p("/work/a"),
            commands: cmds(&["cargo test"]),
            dir_was_trusted: true,
        };
        let out = watch_on_cd(
            &[],
            Some(&stash),
            &p("/tmp/e"),
            false,
            &p("/work/a"),
            false,
            false,
        );
        assert_eq!(out.set, None);
        assert_eq!(out.stash.as_ref(), Some(&stash));
        assert!(out.note.unwrap().contains("watch stays paused"));
    }

    #[test]
    fn trusted_to_trusted_leaves_the_watch_alone() {
        let out = watch_on_cd(
            &cmds(&["cargo test"]),
            None,
            &p("/work/a"),
            true,
            &p("/work/b"),
            true,
            false,
        );
        assert_eq!(
            out,
            WatchOnCd {
                set: None,
                stash: None,
                note: None
            }
        );
    }

    #[test]
    fn nothing_armed_nothing_kept_says_nothing() {
        for to_trusted in [true, false] {
            let out = watch_on_cd(&[], None, &p("/a"), true, &p("/b"), to_trusted, false);
            assert_eq!(
                out,
                WatchOnCd {
                    set: None,
                    stash: None,
                    note: None
                }
            );
        }
    }

    #[test]
    fn the_note_sanitizes_dir_and_command() {
        let out = watch_on_cd(
            &cmds(&["echo \x1b[2Jx"]),
            None,
            &p("/a"),
            true,
            &p("/b\x1b[31m"),
            false,
            false,
        );
        let note = out.note.unwrap();
        assert!(!note.contains('\x1b'), "{note:?}");
    }

    /// Emission point: the live `WATCH_COMMANDS` and the stash, through the
    /// same function `/cd` calls, across a pause and a resume.
    #[test]
    #[serial]
    fn apply_watch_on_cd_pauses_and_resumes_the_live_watch() {
        let trusted = tempfile::tempdir().unwrap();
        let untrusted = tempfile::tempdir().unwrap();
        crate::watch::set_watch_command("echo X");
        drop_stash();

        let note = apply_watch_on_cd(trusted.path(), true, untrusted.path(), false);
        let live_after_pause = crate::watch::get_watch_commands();
        let status = paused_status_line();
        let back = apply_watch_on_cd(untrusted.path(), false, trusted.path(), true);
        let live_after_resume = crate::watch::get_watch_commands();
        crate::watch::clear_watch_command();
        drop_stash();

        assert!(note.unwrap().contains("watch paused"));
        assert!(live_after_pause.is_empty(), "{live_after_pause:?}");
        assert!(status.unwrap().contains("`echo X`"));
        assert!(back.unwrap().contains("watch resumed: echo X"));
        assert_eq!(live_after_resume, cmds(&["echo X"]));
    }

    /// Decision 4: a `/watch` typed after the pause replaces the kept watch.
    #[test]
    #[serial]
    fn a_typed_watch_drops_the_stash() {
        let a = tempfile::tempdir().unwrap();
        let b = tempfile::tempdir().unwrap();
        crate::watch::set_watch_command("echo X");
        drop_stash();
        let _ = apply_watch_on_cd(a.path(), true, b.path(), false);
        crate::watch::handle_watch_in(b.path(), "/watch echo HERE");
        let kept = paused_status_line();
        let back = apply_watch_on_cd(b.path(), false, a.path(), true);
        let live = crate::watch::get_watch_commands();
        crate::watch::clear_watch_command();
        drop_stash();
        assert_eq!(kept, None);
        assert_eq!(back, None);
        assert_eq!(live, cmds(&["echo HERE"]));
    }

    /// The `/cd` arm calls this module and prints its note outside any
    /// `is_quiet()` check (decision 5). The REPL is not reachable from the
    /// built binary without a TTY, so the wiring is pinned at the source.
    #[test]
    fn the_cd_arm_calls_apply_watch_on_cd_unquieted() {
        let src = include_str!("dispatch.rs");
        let arm = src
            .split("CommandRoute::Cd => {")
            .nth(1)
            .expect("the /cd arm")
            .split("CommandRoute::NotACommand")
            .next()
            .unwrap();
        let live: String = arm
            .lines()
            .filter(|l| !l.trim_start().starts_with("//"))
            .collect::<Vec<_>>()
            .join("\n");
        let indent = |needle: &str| {
            let line = live
                .lines()
                .find(|l| l.contains(needle))
                .unwrap_or_else(|| panic!("the /cd arm must call {needle}"));
            line.len() - line.trim_start().len()
        };
        // Same block as the trust re-evaluation, which no `is_quiet()` wraps:
        // nested inside a quiet check, the call would sit deeper.
        let call = indent("crate::cd_watch::apply_watch_on_cd(");
        let trust = indent("crate::cli::reevaluate_trust_on_cd(");
        assert!(
            call == trust,
            "the watch note must print under --quiet (call indent {call}, trust {trust})"
        );
    }
}
