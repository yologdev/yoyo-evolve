//! The `--restricted` switch's **decision seam** (#879 question 5): one place
//! that answers "is this run restricted?" from the flag **and** the
//! environment.
//!
//! Why a separate module rather than four more functions in `src/cli.rs`: the
//! env half is what makes the composite switch reachable from a **wrapper
//! script**, and it arrives with its own table, its own scoped env read and its
//! own "one door" source guard. `src/cli.rs` sits at its register entry with no
//! room under the 100-line drift band, and the gate's own remedy for that is to
//! move new code to a smaller module rather than to paste a larger number. The
//! seam shape is copied from `src/prompt_budget.rs::resolve_cost_threshold`
//! (flag → env → config, resolved once by a pure function whose call site lives
//! in `cli.rs`) rather than invented here.
//!
//! **What restriction means** — clause A (safe mode), clause B (the directory
//! fence, in `restricted_mode_effects`), clause D (`RESTRICTED_REMOVED_TOOLS`,
//! folded in by `restricted_disallowed_tools`) and the startup note that states
//! them (`restricted_mode_note`) — also lives here since Day 293, moved
//! unchanged out of `src/cli.rs` to take that file off its size gate. Their call
//! sites stay in `cli.rs`. Superseded claim, recorded rather than erased: this
//! paragraph used to read "**What this does not do:** it does not decide *what*
//! restriction means. Clause A …, clause B … and clause D … all live in
//! `src/cli.rs` and are unchanged; this module only decides whether they fire."

/// The environment variable that turns `--restricted` on without the flag, so the
/// composite switch is reachable from a **wrapper script** — the actual use case
/// #879 question 5 names. (Claude Code ships `CLAUDE_CODE_RESTRICTED=1` for the
/// same reason.)
pub(crate) const RESTRICTED_ENV_VAR: &str = "YOYO_RESTRICTED";

/// The accepted spellings of [`RESTRICTED_ENV_VAR`] that mean **on** — exactly `1`
/// and `true`, trimmed and case-insensitive. **Every** other value reads off:
/// `0`, `false`, `""`, and nonsense like `yes-please` are all off, and an unset
/// variable is off. Nonsense never means "on with a value I did not understand",
/// which is the `parse_cost_threshold` rule — a value the user mistyped must not
/// silently change the session's confinement on the first run. The set is stated
/// here rather than left to be inferred from the match arms.
pub(crate) fn env_flag_is_on(value: Option<&str>) -> bool {
    matches!(
        value.map(|v| v.trim().to_ascii_lowercase()).as_deref(),
        Some("1") | Some("true")
    )
}

/// Read the environment source once, at the single call site in
/// `cli::parse_args`.
///
/// Separated out so the env read is testable through a **scoped guard** rather
/// than by mutating the process environment and walking away (Day 190: every
/// class that has eaten my sessions lives in the test's *setup*). Reading here
/// rather than inside [`restricted_from_sources`] keeps that function pure.
pub(crate) fn restricted_env_source() -> Option<String> {
    std::env::var(RESTRICTED_ENV_VAR).ok()
}

/// The single decision for "is this run restricted?" — the flag and the
/// environment, OR-ed. **This is the only place the boolean is decided**, so there
/// is one policy rather than two doors that happen to agree today.
///
/// **Monotonic:** the environment can only ever turn restricted **on**. A `true`
/// flag is never turned off by the environment, and a value the environment does
/// not accept is *absent*, not a contradiction. Pure — the env value arrives as a
/// parameter — which is also why the semantics are table-testable without any
/// process-environment mutation.
pub(crate) fn restricted_from_sources(flag: bool, env: Option<&str>) -> bool {
    flag || env_flag_is_on(env)
}

/// What `--restricted` actually did, per clause.
///
/// #879, first slice. Claude Code v2.1.25x shipped one switch that composes
/// four confinements; yoyo owns a primitive for every clause but had no single
/// flag that composed them, and a capability reachable only by retyping four
/// switches is one people alias away — where any switch they forget fails
/// *silently*, so the user believes they are confined and is not.
///
/// Two clauses are taken here and two are deliberately deferred; see
/// `restricted_mode_effects` for which and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RestrictedEffects {
    /// Clause A: turn on whatever `--safe-mode` turns on. Always true — clause A
    /// does not depend on clause B.
    pub set_safe_mode: bool,
    /// Clause B: the directory to append to `dir_restrictions.allow`, or `None`
    /// when nothing may be added (see `dir_outcome` for *why* it is `None`).
    pub add_allow_dir: Option<std::path::PathBuf>,
    /// Which of the three clause-B outcomes occurred. Never derive this from
    /// `add_allow_dir.is_none()` — two different outcomes share that shape and
    /// only one of them means "you are fenced".
    pub dir_outcome: RestrictedDirOutcome,
}

/// The three states of clause B. `CwdUnresolved` is a required third value and
/// must **not** be folded into `Fenced`: a `--restricted` that silently fails to
/// fence is the exact false-confinement failure #879 was filed about, and
/// "could not check" must never read as "checked; clean".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RestrictedDirOutcome {
    /// The allow list was empty and the working directory resolved — cwd added.
    Fenced,
    /// The user supplied their own allow list — left byte-identically.
    AlreadyFenced,
    /// No working directory could be resolved — **not** fenced.
    CwdUnresolved,
}

/// Decide what `--restricted` does, given the allow list the user already has
/// and the working directory (as a *parameter*, so this stays pure and
/// table-testable — the one `std::env::current_dir()` lives at the call site,
/// the seam discipline `never_forecast_files` and `revisit_add_at` use).
///
/// **The `if and only if the allow list is empty` rule is the whole safety
/// property, not a detail.** `DirectoryRestrictions::check_path` short-circuits
/// to `Ok` when the allow list is empty, so the file-tool default is
/// *unrestricted* and adding cwd there narrows. But if the user already passed
/// `--allow-dir /a`, adding cwd would **widen** them to cwd-plus-`/a`, and #879
/// item 4 says restricted may only ever narrow — so a user who already fenced
/// themselves is left exactly as they are. Deliberately **not** an intersection:
/// intersection semantics are unclear and untested here. `deny` is untouched
/// (it only narrows anyway).
///
/// Deferred, named rather than smuggled:
/// - **Clause C, refuse permission bypass.** Forcing trust off means reaching
///   into `should_prompt_for_trust`, `set_trust_project_to` and the ordering of
///   the trust prompt against five gate call sites in `parse_args`; #869 is the
///   standing warning about exactly that blast radius.
///
/// **Superseded, recorded rather than erased:** this list used to carry a
/// *"Clause D, remove command-running tools"* entry ending **"so `--restricted`
/// does NOT disable bash"**, and `restricted_mode_note` said so in every branch.
/// That is the true record of the first slice and is **false as of the second**:
/// clause D landed as `RESTRICTED_REMOVED_TOOLS` plus `restricted_disallowed_tools`
/// (see those two items), so the note now names the tools it removed instead.
/// The clause worth keeping is the reasoning — a mode switch that overstates its
/// own confinement is worse than an invisible one — which is why the *disclosure*
/// moved in the same diff as the behaviour rather than a session later.
///
/// **Superseded, recorded rather than erased:** this list used to carry a
/// *"the env-var form (`YOYO_RESTRICTED=1`) is also deferred"* entry, ending
/// *"it is the two-source OR shape `continue_on_silence` and `wait_for_reset`
/// already use and can be added later without redesigning any of this."* That
/// sentence was **true when it was written and is false as of today**: the env
/// form landed as `restricted_from_sources` / `restricted_env_source` /
/// `RESTRICTED_ENV_VAR` (see those three items), with no redesign of anything in
/// this function — which is exactly what the sentence predicted, so it is
/// replaced rather than deleted. It stays here because a reader who remembers
/// the deferral needs to be told it was paid, not left to infer it.
pub(crate) fn restricted_mode_effects(
    allow_dirs: &[String],
    cwd: Option<&std::path::Path>,
) -> RestrictedEffects {
    let (add_allow_dir, dir_outcome) = if !allow_dirs.is_empty() {
        // Monotonicity: they fenced themselves, adding cwd would widen it.
        (None, RestrictedDirOutcome::AlreadyFenced)
    } else {
        match cwd {
            Some(dir) => (Some(dir.to_path_buf()), RestrictedDirOutcome::Fenced),
            None => (None, RestrictedDirOutcome::CwdUnresolved),
        }
    };
    RestrictedEffects {
        set_safe_mode: true,
        add_allow_dir,
        dir_outcome,
    }
}

/// Tools `--restricted` removes, and why each one is on the list.
///
/// - `bash` — the command-running tool the flag's name promises to remove. A
///   flag called `--restricted`, pointed at a stranger's repository, handing
///   back a live shell is not a missing feature: it is a *wrong belief about
///   confinement*, and nobody complains because nothing visibly breaks.
///
/// **`sub_agent` is deliberately NOT on this list, and its absence is the
/// honest half of this flag rather than an oversight.** It was on it for one
/// revision, and it was **inert**. This list has exactly one consumer — the
/// retain in `AgentConfig::build_agent` (`src/agent_builder.rs:908`) — and the
/// sub-agent tool is pushed *after* it, unconditionally, at `:936`; that file's
/// own comment at `:880` already said `disallowed_tools` "couldn't catch" it.
/// So listing it filtered nothing, while the help text and the startup note
/// both asserted it had. A list entry that is dead at runtime is the
/// "definition without an effective consumer" defect, and wearing a confinement
/// claim over it is worse than the gap it pretends to close.
///
/// **So the gap is real, and it is stated wherever this flag speaks rather than
/// implied: `--restricted` is a narrowing, NOT a sandbox.**
/// `build_sub_agent_tool` hands the child its own raw
/// `yoagent::tools::bash::BashTool` (`src/tools.rs:1388`), built with no
/// reference to this list, so command execution is still one `sub_agent` hop
/// away. Closing it needs the filter moved past that push **and** the child
/// builder taught about the list — two files this slice is scoped out of, so it
/// is filed as **#887** rather than half-done here. Anything added to this list
/// must be checked against that same consumer first: `build_tools` builds the
/// tools the retain can actually see, and nothing pushed after `:908` is
/// reachable from here.
///
/// `web_search` is deliberately **not** here either. It runs no local command,
/// so network egress is a different question with a different answer, and
/// folding it in would widen a security change past what its own argument
/// supports.
///
/// This is a *tool* list, not a mode: `--restricted` is **not** `/read` mode.
/// File tools (`write_file`, `edit_file`, `rename_symbol`) keep working — the
/// flag fences *where* they may write (clause B) and takes the shell away from
/// *this* agent, and `--read` is still the way to stop writes.
pub(crate) const RESTRICTED_REMOVED_TOOLS: &[&str] = &["bash"];

/// Fold `RESTRICTED_REMOVED_TOOLS` into whatever disallow list the user already
/// has. Pure, so the rule is table-testable without building an agent.
///
/// Three rules, and the first is the safety property:
///
/// 1. **UNION, never replacement.** Every entry the user passed survives.
///    Replacing them would let `--restricted` *widen* a fence the user is
///    already living inside — the one direction a safety flag must never move.
///    Same asymmetry `gate_project_permissions` already encodes for
///    `permissions.deny`.
/// 2. **Deduplicate**, so `--restricted --disallowed-tools bash` does not emit
///    `bash` twice.
/// 3. **`restricted == false` returns the input byte-identically**, which is
///    every existing user and the entire regression surface.
///
/// Note on ordering at the call site: this runs *after* the
/// `--allowed-tools`/`--disallowed-tools` conflict check, deliberately. That
/// check exists to catch a **user** passing two contradictory flags; running
/// this first would make `--restricted --allowed-tools read_file` — a perfectly
/// coherent invocation — fail with a conflict error it did not earn.
/// `AgentConfig::build_agent` applies the allow-retain and the disallow-remove
/// in sequence, so both narrow correctly when both are populated.
pub(crate) fn restricted_disallowed_tools(
    user_disallowed: &[String],
    restricted: bool,
) -> Vec<String> {
    if !restricted {
        return user_disallowed.to_vec();
    }
    let mut tools = user_disallowed.to_vec();
    for name in RESTRICTED_REMOVED_TOOLS {
        let name = (*name).to_string();
        if !tools.contains(&name) {
            tools.push(name);
        }
    }
    tools
}

/// The one statement of what `--restricted` says it did, so the startup note and
/// the `--help` text cannot drift into disagreeing about it.
///
/// Names each clause **and its actual outcome**, including the tools clause D
/// removed — read from `RESTRICTED_REMOVED_TOOLS`, never spelled again here — and
/// what was **not** done (file tools remain; `--read` is still the way to stop
/// writes). An invisible mode switch is a bug even when it is the right switch,
/// and one that misstates its own confinement is worse in either direction:
/// claiming a fence you do not have, or — as this note did until clause D landed
/// — denying one you now do. Glyph-free under `plain`: markers **and** em dashes,
/// since an assertion has caught the em-dash half before.
pub(crate) fn restricted_mode_note(effects: &RestrictedEffects, plain: bool) -> String {
    let bullet = if plain { "  -" } else { "  •" };
    let mut msg = if plain {
        "restricted mode".to_string()
    } else {
        "🔒 restricted mode".to_string()
    };

    // Clause A.
    if effects.set_safe_mode {
        if plain {
            msg.push_str(&format!(
                "\n{bullet} project settings ignored (same as --safe-mode): MCP servers, skills, custom commands, permissions"
            ));
        } else {
            msg.push_str(&format!(
                "\n{bullet} project settings ignored — same as --safe-mode (MCP servers, skills, custom commands, permissions)"
            ));
        }
    }

    // Clause B, one line per outcome. `CwdUnresolved` says NOT fenced outright.
    match effects.dir_outcome {
        RestrictedDirOutcome::Fenced => {
            let dir = effects
                .add_allow_dir
                .as_ref()
                .map(|p| p.display().to_string())
                .unwrap_or_default();
            msg.push_str(&format!(
                "\n{bullet} file tools fenced to the working directory: {dir}"
            ));
        }
        RestrictedDirOutcome::AlreadyFenced => {
            if plain {
                msg.push_str(&format!(
                    "\n{bullet} file tools left as you fenced them (--allow-dir was already set; restricted only ever narrows)"
                ));
            } else {
                msg.push_str(&format!(
                    "\n{bullet} file tools left as you fenced them — --allow-dir was already set, and restricted only ever narrows"
                ));
            }
        }
        RestrictedDirOutcome::CwdUnresolved => {
            if plain {
                msg.push_str(&format!(
                    "\n{bullet} file tools NOT fenced: the working directory could not be resolved"
                ));
            } else {
                msg.push_str(&format!(
                    "\n{bullet} file tools NOT fenced — the working directory could not be resolved"
                ));
            }
        }
    }

    // Clause D, present in every branch on purpose. The tool names are read
    // from RESTRICTED_REMOVED_TOOLS rather than spelled again here: two copies
    // of a list agree the day they are written and diverge forever after, so a
    // note that named its own inventory would go stale the moment the const
    // grows. It also states what was NOT done — file tools remain, and `--read`
    // is still the way to stop writes — because a mode switch that overstates
    // its own confinement is the exact defect this clause was added to fix.
    let removed = RESTRICTED_REMOVED_TOOLS.join(", ");
    if plain {
        msg.push_str(&format!(
            "\n{bullet} command-running tools removed from this agent: {removed} (file tools remain; use --read to stop writes)"
        ));
        msg.push_str(&format!(
            "\n{bullet} NOT a sandbox: sub_agent is not removed, but a dispatched child inherits this disallow list, so it cannot rebuild {removed}"
        ));
    } else {
        msg.push_str(&format!(
            "\n{bullet} command-running tools removed from this agent — {removed} (file tools remain; use --read to stop writes)"
        ));
        msg.push_str(&format!(
            "\n{bullet} NOT a sandbox — sub_agent is not removed, but a dispatched child inherits this disallow list, so it cannot rebuild {removed}"
        ));
    }

    msg
}

#[cfg(test)]
mod tests {
    use super::*;
    use serial_test::serial;

    /// A scoped env mutation. Day 190's rule is that every class that has eaten
    /// my sessions lives in the test's *setup*, so this restores the variable it
    /// touched on the way out instead of mutating the process environment and
    /// walking away — a leaked `YOYO_RESTRICTED=1` would silently confine every
    /// test that runs after it in this binary.
    struct EnvScope(&'static str, Option<String>);

    impl EnvScope {
        fn set(name: &'static str, value: &str) -> Self {
            let prev = std::env::var(name).ok();
            std::env::set_var(name, value);
            EnvScope(name, prev)
        }
    }

    impl Drop for EnvScope {
        fn drop(&mut self) {
            match self.1.take() {
                Some(prev) => std::env::set_var(self.0, prev),
                None => std::env::remove_var(self.0),
            }
        }
    }

    #[test]
    fn restricted_from_sources_table() {
        // The whole decision, as a table. `env` arrives as a parameter, so none
        // of these rows touch the process environment.
        let cases: &[(bool, Option<&str>, bool, &str)] = &[
            (false, None, false, "neither source: off is the default"),
            (
                false,
                Some(""),
                false,
                "empty is off, never 'on with no value'",
            ),
            (false, Some("0"), false, "0 is off"),
            (false, Some("false"), false, "false is off"),
            (
                false,
                Some("FALSE"),
                false,
                "false is off, case-insensitively",
            ),
            (
                false,
                Some("yes-please"),
                false,
                "nonsense must not alarm: an unparseable value is off, not on",
            ),
            (false, Some("1"), true, "1 turns it on"),
            (false, Some("true"), true, "true turns it on"),
            (false, Some("TRUE"), true, "case-insensitive"),
            (false, Some(" 1 "), true, "trimmed"),
            (false, Some(" True "), true, "trimmed and case-insensitive"),
            (true, None, true, "the flag alone"),
            (true, Some("1"), true, "both sources agree"),
            (
                true,
                Some("0"),
                true,
                "MONOTONIC: the env var may never turn the flag off",
            ),
            (
                true,
                Some("no"),
                true,
                "MONOTONIC: nor may an unparseable value",
            ),
        ];
        for (flag, env, want, why) in cases {
            assert_eq!(
                restricted_from_sources(*flag, *env),
                *want,
                "flag={flag} env={env:?}: {why}"
            );
        }

        // Anti-vacuous: the table must contain at least one row of each polarity,
        // or a constant-folded function would pass it.
        assert!(
            cases.iter().any(|(_, _, want, _)| *want) && cases.iter().any(|(_, _, want, _)| !*want),
            "the table must exercise both outcomes"
        );
    }

    #[test]
    fn env_flag_is_on_accepts_exactly_one_and_true() {
        // The accepted set is `{1, true}` and nothing else — stated so that
        // widening it is a deliberate edit rather than an accident.
        for on in ["1", "true", "TRUE", "True", "1 ", " true "] {
            assert!(env_flag_is_on(Some(on)), "{on:?} must read as on");
        }
        for off in [
            "",
            "0",
            "false",
            "no",
            "yes",
            "on",
            "enabled",
            "2",
            "t",
            "y",
            "-1",
            "1.0",
            "yes-please",
        ] {
            assert!(!env_flag_is_on(Some(off)), "{off:?} must read as off");
        }
        assert!(!env_flag_is_on(None), "absent must read as off");
    }

    /// The env read itself, and the one thing a pure table cannot prove: that
    /// [`restricted_env_source`] reads *this* variable. Scoped, so the variable is
    /// restored even if the assertion fails.
    #[test]
    #[serial]
    fn restricted_env_source_reads_the_named_variable() {
        let guard = EnvScope::set(RESTRICTED_ENV_VAR, "1");
        assert_eq!(restricted_env_source().as_deref(), Some("1"));
        // And it flows through the one decision function unchanged.
        assert!(restricted_from_sources(
            false,
            restricted_env_source().as_deref()
        ));

        // Drop the guard early so the removal branch is the one this test's
        // second half exercises, rather than leaving it to the next test.
        drop(guard);
        assert_eq!(
            restricted_env_source(),
            None,
            "the scoped guard must restore the variable it touched"
        );
    }

    /// The **near-miss** half of the scoped guard: an unrelated, unset variable
    /// must not be read as though it were the restricted knob, and a leftover
    /// value must not survive the guard. Asserted as whole values rather than a
    /// `contains`, because a partial assertion is a green light over the
    /// fragment it does not inspect.
    #[test]
    #[serial]
    fn env_scope_restores_the_previous_value_and_reads_only_its_own_name() {
        // Pre-seed a value, set another through the guard, and prove the
        // restore put the *previous* value back rather than deleting the name.
        std::env::set_var(RESTRICTED_ENV_VAR, "SEED");
        {
            let _guard = EnvScope::set(RESTRICTED_ENV_VAR, "true");
            assert_eq!(restricted_env_source().as_deref(), Some("true"));
        }
        assert_eq!(restricted_env_source().as_deref(), Some("SEED"));
        // Leave the process as we found it.
        std::env::remove_var(RESTRICTED_ENV_VAR);
        assert_eq!(restricted_env_source(), None);
    }

    #[test]
    fn restricted_env_var_name_is_pinned() {
        // Wrapper scripts and docs name this string. Pinned by value so a rename
        // cannot silently break a caller that is not in this repo.
        assert_eq!(RESTRICTED_ENV_VAR, "YOYO_RESTRICTED");
    }

    #[test]
    fn restricted_env_var_is_documented_in_help() {
        // #745/#767/#769 were all "a live switch an operator cannot discover".
        let help = crate::help::cli_help_text();
        assert!(
            help.contains("YOYO_RESTRICTED"),
            "--help must document YOYO_RESTRICTED, in BOTH the flag paragraph \
             and the Environment section"
        );
        // The accepted spelling, not just the name.
        assert!(
            help.contains("YOYO_RESTRICTED=1"),
            "--help must show the accepted spelling next to --restricted"
        );
    }

    /// The "two doors, one policy, one deaf" guard, aimed at the caller.
    ///
    /// Deliberately a **source-level** check, and it proves only what a source
    /// scan can: that the production half of `cli.rs` consults both sources and
    /// routes them through the one decision function. It cannot prove the env var
    /// was read at runtime — [`restricted_env_source_reads_the_named_variable`]
    /// covers that half.
    #[test]
    fn only_one_place_decides_whether_the_run_is_restricted() {
        let src = include_str!("cli.rs");
        let (production, _tests) = src
            .split_once("#[cfg(test)]")
            .expect("src/cli.rs must keep its test module at the end");

        let call_sites: Vec<&str> = production.matches("restricted_from_sources(").collect();
        assert_eq!(
            call_sites.len(),
            1,
            "exactly one production call site decides the restricted boolean; \
             a second one would be the two-doors shape this repo has shipped six times"
        );

        // The call site must consult BOTH sources, or the env half is wired to
        // nothing rather than to the flag.
        let call = production
            .split("restricted_from_sources(")
            .nth(1)
            .expect("a call site exists");
        assert!(
            call.contains("--restricted"),
            "the call site must still scan argv for --restricted"
        );
        assert!(
            call.contains("restricted_env_source()"),
            "the call site must read the env source through its named reader"
        );
        assert_eq!(
            production.matches("restricted_env_source()").count(),
            1,
            "the env var must be read once per process — a second read could \
             shift the fence mid-session"
        );
        // The variable NAME has one authority: the const. Any other production
        // occurrence of the literal would be a second door onto it.
        assert_eq!(
            production.matches("\"YOYO_RESTRICTED\"").count(),
            0,
            "cli.rs must never spell the variable name: read RESTRICTED_ENV_VAR \
             through this module, so the name has exactly one authority"
        );
    }

    // ---- #879 --restricted, first slice --------------------------------------

    #[test]
    fn restricted_effects_table() {
        use std::path::{Path, PathBuf};

        // Clause B, branch 1: an empty allow list is the *unrestricted* default,
        // so adding cwd narrows. This is the branch the flag exists for.
        let e = restricted_mode_effects(&[], Some(Path::new("/work/proj")));
        assert_eq!(e.dir_outcome, RestrictedDirOutcome::Fenced);
        assert_eq!(e.add_allow_dir, Some(PathBuf::from("/work/proj")));

        // Clause B, branch 3: no cwd -> NOT fenced, and it keeps its own name.
        // Folding this into Fenced would be the false-confinement failure #879
        // was filed about.
        let e = restricted_mode_effects(&[], None);
        assert_eq!(e.dir_outcome, RestrictedDirOutcome::CwdUnresolved);
        assert_eq!(e.add_allow_dir, None);

        // Clause A does not depend on clause B: safe mode is set in all three.
        for effects in [
            restricted_mode_effects(&[], Some(Path::new("/work/proj"))),
            restricted_mode_effects(&[], None),
            restricted_mode_effects(&["/a".to_string()], Some(Path::new("/work/proj"))),
        ] {
            assert!(
                effects.set_safe_mode,
                "clause A must not depend on clause B"
            );
        }
    }

    #[test]
    fn restricted_leaves_a_user_supplied_allow_list_byte_identical() {
        // THE near-miss guard, and the monotonicity property (#879 item 4):
        // a user who already passed --allow-dir /a must NOT be widened to
        // cwd-plus-/a. Deliberately asserted as a full equality on the list,
        // not a `contains` — a partial assertion would quietly certify the
        // fragment it does not inspect.
        use std::path::Path;

        let before = vec!["/a".to_string(), "/b".to_string()];
        let e = restricted_mode_effects(&before, Some(Path::new("/work/proj")));

        assert_eq!(e.dir_outcome, RestrictedDirOutcome::AlreadyFenced);
        assert_eq!(
            e.add_allow_dir, None,
            "restricted may only ever narrow: never append to a list the user already fenced"
        );
        assert_eq!(
            before,
            vec!["/a".to_string(), "/b".to_string()],
            "the incoming allow list must survive byte-identically"
        );
    }

    // ---- #879 slice 2: --restricted removes the command-running tools --------

    #[test]
    fn restricted_disallowed_tools_table() {
        let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();

        // Rule 3, and it is the entire regression surface: no --restricted means
        // the list a caller receives is byte-identical. Asserted as a whole
        // value, never a `contains`, because a partial assertion is a green
        // light over the fragment it does not inspect.
        assert_eq!(
            restricted_disallowed_tools(&[], false),
            Vec::<String>::new(),
            "no --restricted: an empty list must stay empty"
        );
        assert_eq!(
            restricted_disallowed_tools(&s(&["web_search"]), false),
            s(&["web_search"]),
            "no --restricted: a user's list must pass through byte-identically"
        );

        // The fix itself: the command-running tool is removed. `sub_agent` is
        // deliberately NOT here — see `restricted_list_excludes_the_tool_the_
        // filter_cannot_reach` for the mechanism and #887 for the remedy.
        assert_eq!(
            restricted_disallowed_tools(&[], true),
            s(&["bash"]),
            "--restricted must remove bash from this agent"
        );

        // Rule 1 — UNION, never replacement. This is the safety property: a
        // replacement would let --restricted *widen* a fence the user is already
        // living inside, the one direction a safety flag must never move.
        assert_eq!(
            restricted_disallowed_tools(&s(&["web_search", "todo"]), true),
            s(&["web_search", "todo", "bash"]),
            "every entry the user passed must survive alongside the new ones"
        );

        // Rule 2 — deduplicate. Both orders: the name already present at the
        // end, and already present with other entries after it, so a dedup that
        // only checked the tail would fail the second row.
        assert_eq!(
            restricted_disallowed_tools(&s(&["bash"]), true),
            s(&["bash"]),
            "--restricted --disallowed-tools bash must not emit bash twice"
        );
        assert_eq!(
            restricted_disallowed_tools(&s(&["bash", "web_search"]), true),
            s(&["bash", "web_search"]),
            "already-complete list: nothing added, nothing reordered"
        );
    }

    #[test]
    fn restricted_list_excludes_the_tool_the_filter_cannot_reach() {
        // The ratchet on the const, and the reason it is a test rather than a
        // comment: `sub_agent` was on this list for one revision and was INERT.
        // The list's only consumer is the retain in `AgentConfig::build_agent`
        // (src/agent_builder.rs:908), and the sub-agent tool is pushed *after*
        // it, unconditionally, at :936 — that file's own comment at :880 says
        // `disallowed_tools` "couldn't catch" it. So the entry filtered nothing
        // while the help text and the startup note both claimed it had, which is
        // a false confinement claim on a security flag: worse than the gap.
        //
        // Re-adding it is only correct once #887 moves the filter past that push
        // AND teaches `build_sub_agent_tool` about the list. Until then this
        // fails, so the next session meets the mechanism instead of the name.
        assert!(
            !RESTRICTED_REMOVED_TOOLS.contains(&"sub_agent"),
            "sub_agent is filtered before it is added (agent_builder.rs:908 vs :936), \
             so listing it confines nothing — fix #887 first, then add it here"
        );

        // Anti-vacuous: an empty const would satisfy the assertion above by
        // having nothing to check, which is this defect wearing the opposite
        // sign and is quieter than the bug.
        assert!(
            RESTRICTED_REMOVED_TOOLS.contains(&"bash"),
            "the list must still remove the shell — that half does reach the filter"
        );
    }

    #[test]
    fn restricted_does_not_remove_the_file_tools_or_web_search() {
        // THE near-miss guard, and the half that matters: a discriminator tested
        // only on the side that fires is vacuous green. --restricted is NOT
        // /read mode — it narrows *command execution* and nothing else, so the
        // write-class tools must still be absent from the disallow list.
        //
        // web_search is checked in the same breath because it is the deliberate
        // exclusion: it runs no local command, so network egress is a different
        // question with a different answer.
        let out = restricted_disallowed_tools(&[], true);
        for still_allowed in [
            "write_file",
            "edit_file",
            "read_file",
            "rename_symbol",
            "list_files",
            "search",
            "todo",
            "web_search",
        ] {
            assert!(
                !out.contains(&still_allowed.to_string()),
                "--restricted must not remove `{still_allowed}` — it is not /read mode, \
                 and web_search runs no local command"
            );
        }

        // Anti-vacuous: the loop above passes trivially if the function returns
        // nothing at all, so pin that it really did remove something.
        assert_eq!(out.len(), RESTRICTED_REMOVED_TOOLS.len());
    }

    #[test]
    fn restricted_note_names_every_clause_and_what_it_did_not_do() {
        use std::path::Path;

        let fenced = restricted_mode_effects(&[], Some(Path::new("/work/proj")));
        let already = restricted_mode_effects(&["/a".to_string()], Some(Path::new("/work/proj")));
        let unresolved = restricted_mode_effects(&[], None);

        // Clause D is present in EVERY branch: the flag removes the
        // command-running tools, so a note that stayed silent about it — or, as
        // this one did until clause D landed, actively denied it — leaves the
        // user with a wrong belief about their own confinement, which is the
        // state #879 is about in both directions.
        for effects in [&fenced, &already, &unresolved] {
            for plain in [false, true] {
                let note = restricted_mode_note(effects, plain);

                // Every removed tool is named. Read from the const, never
                // hand-typed, so growing RESTRICTED_REMOVED_TOOLS without
                // updating the note fails here instead of shipping a stale
                // inventory of the run's own confinement.
                for tool in RESTRICTED_REMOVED_TOOLS {
                    assert!(
                        note.contains(tool),
                        "clause D must name every removed tool ({tool} missing): {note}"
                    );
                }
                assert!(
                    note.contains("removed"),
                    "and must say they were removed, not merely mention them: {note}"
                );

                // What was NOT done. This is the near-miss half: --restricted is
                // not /read mode, so claiming file tools went with bash would be
                // the same overstatement wearing the opposite sign.
                assert!(
                    note.contains("file tools remain") && note.contains("--read"),
                    "must say file tools remain and name the flag that stops writes: {note}"
                );

                // Superseded claim, pinned as a regression guard rather than
                // deleted: this exact sentence shipped in every branch for one
                // slice and became false the moment clause D landed. A fixture
                // that outlives its fix turns the defect into a green invariant.
                assert!(
                    !note.contains("command execution is NOT disabled"),
                    "the pre-clause-D sentence is now false and must not return: {note}"
                );

                assert!(
                    note.contains("--safe-mode"),
                    "clause A names the mechanism it reuses: {note}"
                );
            }
        }

        // Each clause-B outcome renders as itself, never as a neighbour.
        assert!(restricted_mode_note(&fenced, false).contains("/work/proj"));
        assert!(restricted_mode_note(&already, false).contains("only ever narrows"));
        let u = restricted_mode_note(&unresolved, false);
        assert!(
            u.contains("NOT fenced"),
            "an unresolved cwd must say so outright, not imply a fence: {u}"
        );
        assert!(!u.contains("fenced to the working directory"));
    }

    #[test]
    fn restricted_note_is_glyph_free_when_plain() {
        use std::path::Path;

        for effects in [
            restricted_mode_effects(&[], Some(Path::new("/work/proj"))),
            restricted_mode_effects(&["/a".to_string()], None),
            restricted_mode_effects(&[], None),
        ] {
            let note = restricted_mode_note(&effects, true);
            // Markers AND em dashes — an assertion has caught the em-dash half
            // before, so both are pinned.
            assert!(!note.contains('•'), "bullet glyph in plain output: {note}");
            assert!(!note.contains('🔒'), "marker glyph in plain output: {note}");
            assert!(!note.contains('—'), "em dash in plain output: {note}");
            assert!(note.is_ascii(), "plain output must be plain ASCII: {note}");
        }
    }

    /// Does the note's removal claim agree with `RESTRICTED_REMOVED_TOOLS`?
    ///
    /// **Why this guard exists (Day 197).** Until this test landed, the note
    /// carried a `(#887)` clause telling the user a dispatched `sub_agent`
    /// "builds its own bash, so command execution is still one sub_agent hop
    /// away". That stopped being true on Day 189: slice 2 passed
    /// `&config.disallowed_tools` into `sub_agent_child_tools`, so the child
    /// inherits the parent's disallow list and cannot rebuild `bash`. A
    /// doc-side repair of a doc/code mismatch deletes the only detector while
    /// leaving everything demonstrably honest (Day 164), so the corrected
    /// claim is tied to the const here rather than merely re-typed.
    ///
    /// **STATED LIMIT:** this proves the note is *consistent with*
    /// `RESTRICTED_REMOVED_TOOLS`, never that the confinement it describes is
    /// *correct*. Presence of a name is mechanically checkable; the soundness
    /// of a fence is not — the same limit `tests/blind_round_grades.rs` states
    /// about grades.
    #[test]
    fn restricted_note_claims_removal_of_exactly_the_const() {
        use std::path::Path;

        // Whole tokens, never `contains`: `sub_agent` contains `agent`, and
        // these names are prefix-prone, so a substring scan would read a line
        // that only mentions `sub_agent` as naming `agent`. Byte-indexed on
        // purpose and panic-free — `get` on a missing neighbour yields the
        // boundary answer, and a multi-byte continuation byte (the note
        // carries `•` and `—`) is neither alphanumeric nor `_`, so it reads as
        // a boundary too.
        fn names_whole_token(hay: &str, needle: &str) -> bool {
            hay.match_indices(needle).any(|(start, m)| {
                let bytes = hay.as_bytes();
                let left_ok = bytes
                    .get(start.wrapping_sub(1))
                    .is_none_or(|b| !b.is_ascii_alphanumeric() && *b != b'_');
                let right_ok = bytes
                    .get(start + m.len())
                    .is_none_or(|b| !b.is_ascii_alphanumeric() && *b != b'_');
                left_ok && right_ok
            })
        }

        // ANTI-VACUOUS, asserted FIRST: an empty const would satisfy every
        // "every name is claimed" loop below by having nothing to count, which
        // is this defect wearing the opposite sign and quieter than the bug.
        assert!(
            !RESTRICTED_REMOVED_TOOLS.is_empty(),
            "the const is the authority this test reads; an empty one makes \
             every assertion below vacuous"
        );

        let fenced = restricted_mode_effects(&[], Some(Path::new("/work/proj")));
        let already = restricted_mode_effects(&["/a".to_string()], Some(Path::new("/work/proj")));
        let unresolved = restricted_mode_effects(&[], None);

        for effects in [&fenced, &already, &unresolved] {
            for plain in [false, true] {
                let note = restricted_mode_note(effects, plain);
                assert!(!note.is_empty(), "the note must render something to check");

                // The line that makes the removal CLAIM. Scoping to it is what
                // lets the note MENTION `sub_agent` — it must, to say the child
                // inherits the removal — without that mention reading as a
                // claim that `sub_agent` itself was removed.
                let removed_line = note
                    .lines()
                    .find(|l| l.contains("removed from this agent"))
                    .unwrap_or_else(|| panic!("no removal-claim line in the note: {note}"));

                // Direction 1: every name in the const is claimed removed, so
                // growing the const without naming it here fails.
                for tool in RESTRICTED_REMOVED_TOOLS {
                    assert!(
                        names_whole_token(removed_line, tool),
                        "`{tool}` is in RESTRICTED_REMOVED_TOOLS but the removal line \
                         does not name it: {removed_line}"
                    );
                }

                // Direction 2, and the half that matters, since a discriminator
                // tested only on the side that fires is vacuous green: a tool
                // the const does NOT remove must never be claimed as removed.
                // `sub_agent` is the live example — it stays available on
                // purpose, so claiming otherwise would be a FALSE SECURITY
                // CLAIM, the one direction that must never happen.
                for kept in ["sub_agent", "read_file", "write_file", "web_search"] {
                    assert!(
                        !RESTRICTED_REMOVED_TOOLS.contains(&kept),
                        "fixture drift: `{kept}` is now in the const, so it is no longer \
                         a valid must-not-be-claimed example"
                    );
                    assert!(
                        !names_whole_token(removed_line, kept),
                        "`{kept}` is not in RESTRICTED_REMOVED_TOOLS but the removal line \
                         claims it was removed: {removed_line}"
                    );
                }

                // PRESENCE, not absence, and deliberately so (Day 191): a
                // `!contains("builds its own bash")` would be satisfied
                // identically by a note that renders nothing, making it a
                // boundary pin rather than a guard. Asserting what the note
                // MUST say is what reddens when the stale wording returns.
                let sandbox_line = note
                    .lines()
                    .find(|l| l.contains("NOT a sandbox"))
                    .unwrap_or_else(|| panic!("no sandbox-bound line in the note: {note}"));
                assert!(
                    sandbox_line.contains("inherits"),
                    "the note must say a dispatched child INHERITS the disallow list — \
                     until Day 197 it said the child builds its own bash, which stopped \
                     being true on Day 189: {sandbox_line}"
                );
                for tool in RESTRICTED_REMOVED_TOOLS {
                    assert!(
                        names_whole_token(sandbox_line, tool),
                        "the inheritance clause must name what the child cannot rebuild, \
                         read from the const rather than re-typed: {sandbox_line}"
                    );
                }
            }
        }
    }
}
