//! #1277 Q2: the parent's bash confirm asks before a command that starts yoyo
//! with `--yes`, and no allow rule, wildcard allow or session "always" can
//! pre-approve it. The child-side marker (`YOYO_PARENT_CONFIRMS`, Q1) can be
//! stripped by the same command line (`env -u …`); this check runs in the
//! parent, so it cannot. These rows drive `bash_parse::confirm_plan`, the
//! decision the confirm closure in `tools::build_bash_tool` acts on, because
//! the built binary has no live confirm to drive (piped stdin auto-approves).

use crate::bash_parse::{
    confirm_answer, confirm_plan, starts_auto_approving_yoyo, ConfirmPlan, PrePrompt,
};
use crate::cli::PermissionConfig;

fn plan(cmd: &str, always: bool, allow: &[&str]) -> ConfirmPlan {
    let perms = PermissionConfig {
        allow: allow.iter().map(|s| s.to_string()).collect(),
        deny: Vec::new(),
    };
    confirm_plan(cmd, cmd, always, &|c| perms.check(c), None)
}

const ALLOW_RULES: &[&[&str]] = &[&[], &["yoyo *"], &["*"]];

#[test]
fn yoyo_with_yes_is_asked_even_after_always_or_an_allow_rule() {
    // (a): plain `yoyo --yes`, and the short form `-y` (cli::KNOWN_FLAGS).
    for cmd in ["yoyo --yes -p x", "yoyo -y -p x", "yoyo -p x --yes"] {
        for allow in ALLOW_RULES {
            for always in [false, true] {
                let p = plan(cmd, always, allow);
                assert_eq!(
                    p.route,
                    PrePrompt::Ask,
                    "{cmd} allow={allow:?} always={always}"
                );
                let why = p.nested_yes.expect(cmd);
                assert!(why.contains("starts yoyo with --yes"), "{why}");
                assert!(why.contains("approve its own commands"), "{why}");
            }
        }
    }
}

#[test]
fn stripping_the_marker_behind_wrappers_is_still_asked() {
    // (b): the marker strip and the wrappers do not hide the yoyo.
    let cmd = "env -u YOYO_PARENT_CONFIRMS timeout 60 /path/to/yoyo -p x --yes";
    for allow in ALLOW_RULES {
        for always in [false, true] {
            let p = plan(cmd, always, allow);
            assert_eq!(p.route, PrePrompt::Ask, "allow={allow:?} always={always}");
            assert!(p.nested_yes.is_some());
        }
    }
}

#[test]
fn a_yoyo_with_yes_inside_substitutions_and_dash_c_is_found() {
    for cmd in [
        "echo $(yoyo --yes -p x)",
        "ls && (nohup ./target/debug/yoyo -y -p hi)",
        "sh -c 'yoyo --yes -p x'",
        "bash -lc \"exec 'yoyo' --yes -p x\"",
        "FOO=1 yoyo --yes -p x",
    ] {
        assert!(
            starts_auto_approving_yoyo(cmd, None).is_some(),
            "missed: {cmd}"
        );
        assert_eq!(plan(cmd, true, &["*"]).route, PrePrompt::Ask, "{cmd}");
    }
}

#[test]
fn a_yoyo_behind_a_dynamic_word_is_asked_as_unreadable() {
    // Not this detector's catch: `unanalyzable_reason` already asks about it.
    let p = plan("$Y --yes -p x", true, &["*"]);
    assert_eq!(p.route, PrePrompt::Ask);
    assert!(p.unreadable.is_some());
}

#[test]
fn a_yoyo_without_yes_keeps_its_route() {
    // (c): the child inherits the marker and confirms on its own.
    let cmd = "yoyo -p x";
    assert_eq!(plan(cmd, false, &["yoyo *"]).route, PrePrompt::Approve);
    assert_eq!(plan(cmd, true, &[]).route, PrePrompt::Approve);
    assert_eq!(plan(cmd, false, &[]).route, PrePrompt::Ask);
    assert!(plan(cmd, true, &[]).nested_yes.is_none());
    // `-p --yes` is a prompt reading "--yes", the way yoyo itself parses it,
    // and after `--` it is a word, not a flag.
    for cmd in ["yoyo -p --yes", "yoyo -- --yes"] {
        assert!(starts_auto_approving_yoyo(cmd, None).is_none(), "{cmd}");
    }
}

#[test]
fn yoyo_as_an_argument_is_not_a_yoyo_command() {
    // (d): `echo yoyo --yes` prints; yoyo is an argument, not a command.
    for cmd in [
        "echo yoyo --yes",
        "grep -r 'yoyo --yes' .",
        "yoyo-other --yes",
    ] {
        let p = plan(cmd, true, &[]);
        assert!(p.nested_yes.is_none(), "{cmd}");
        assert_eq!(p.route, PrePrompt::Approve, "{cmd}");
    }
}

#[test]
fn a_deny_rule_still_wins() {
    let perms = PermissionConfig {
        allow: Vec::new(),
        deny: vec!["yoyo *".into()],
    };
    let cmd = "yoyo --yes -p x";
    let p = confirm_plan(cmd, cmd, true, &|c| perms.check(c), None);
    assert_eq!(p.route, PrePrompt::Refuse);
}

#[test]
fn this_binary_under_another_name_is_a_yoyo() {
    let dir = tempfile::tempdir().unwrap();
    let exe = dir.path().join("my-agent");
    std::fs::write(&exe, b"").unwrap();
    let other = dir.path().join("other-tool");
    std::fs::write(&other, b"").unwrap();
    let cmd = format!("{} --yes -p x", exe.display());
    assert!(starts_auto_approving_yoyo(&cmd, Some(&exe)).is_some());
    let cmd = format!("{} --yes -p x", other.display());
    assert!(starts_auto_approving_yoyo(&cmd, Some(&exe)).is_none());
}

#[test]
fn the_prompt_without_always_approves_once_and_never_sets_always() {
    // "always" is not offered for a nested --yes; typing it anyway approves
    // this command once and does not set the session flag (nor persist).
    assert_eq!(confirm_answer("a\n", false), (true, false));
    assert_eq!(confirm_answer("always", false), (true, false));
    assert_eq!(confirm_answer("y", false), (true, false));
    assert_eq!(confirm_answer("n", false), (false, false));
    assert_eq!(confirm_answer("", false), (false, false));
    // Where "always" is offered it behaves as before.
    assert_eq!(confirm_answer(" A \n", true), (true, true));
    assert_eq!(confirm_answer("yes", true), (true, false));
}

#[test]
fn a_sub_agent_of_a_confirming_parent_refuses_a_nested_yes() {
    use crate::tools::child_confirm_refusal;
    let refusal = child_confirm_refusal(true, "env -u YOYO_PARENT_CONFIRMS yoyo --yes -p x", None)
        .expect("a confirming parent's child refuses");
    assert!(refusal.contains("starts yoyo with --yes"), "{refusal}");
    assert_eq!(child_confirm_refusal(false, "yoyo --yes -p x", None), None);
    assert_eq!(child_confirm_refusal(true, "yoyo -p x", None), None);
}
