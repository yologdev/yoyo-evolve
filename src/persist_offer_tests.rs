//! #1276: answering "always" to a warned command offered to save the
//! *warning's* first two words (`⚠️ Unanalyzable*`) to the allow list. The
//! offer is now built from the command inside the confirm text, and a command
//! the safety check cannot read gets no offer. Every confirm text here is made
//! by the real producers (`analyze_bash_command` + `warned_confirm_text`), not
//! typed, so a change to the warning wording reaches these tests.

use crate::bash_parse::{pre_prompt_route, tree_allow_verdict, unanalyzable_reason, PrePrompt};
use crate::cli::PermissionConfig;
use crate::tools::{
    persist_offer_pattern, simplify_command_pattern, warned_command, warned_confirm_text,
};

/// The text the bash tool's confirm callback receives for `cmd`.
fn confirm_text_for(cmd: &str) -> String {
    match crate::safety::analyze_bash_command(cmd) {
        Some(warning) => warned_confirm_text(&warning, cmd),
        None => cmd.to_string(),
    }
}

const UNANALYZABLE: &str = "c=rm; $c -rf x";

#[test]
fn persist_offer_is_built_from_the_warned_command_not_its_warning() {
    let text = confirm_text_for("chmod -R 777 x");
    assert!(
        text.starts_with("⚠️"),
        "fixture must be a warned command: {text}"
    );
    let pattern = persist_offer_pattern(&text).expect("a readable warned command gets an offer");
    assert_eq!(pattern, "chmod -R*");
    assert!(!pattern.contains('⚠'), "{pattern}");
}

#[test]
fn unanalyzable_command_gets_no_persist_offer() {
    let text = confirm_text_for(UNANALYZABLE);
    assert!(
        text.contains("Unanalyzable"),
        "fixture must be unanalyzable: {text}"
    );
    assert_eq!(persist_offer_pattern(&text), None);
    // The unwrapped spelling is just as unreadable: still no offer.
    assert_eq!(persist_offer_pattern(UNANALYZABLE), None);
}

#[test]
fn plain_command_persist_offer_is_unchanged() {
    for cmd in ["cargo test --release", "ls", "npm run build"] {
        assert_eq!(
            confirm_text_for(cmd),
            cmd,
            "fixture must be unwarned: {cmd}"
        );
        assert_eq!(
            persist_offer_pattern(cmd),
            Some(simplify_command_pattern(cmd))
        );
    }
}

/// #1276 question 2: what the pattern the visitor saved does. The decision is
/// the bash confirm closure's own pre-prompt chain (`build_bash_tool`): the
/// allow verdict over the confirm text and its command, then the route.
fn route(confirm_text: &str, perms: &PermissionConfig) -> PrePrompt {
    let inner = warned_command(confirm_text);
    let (allow, _) =
        tree_allow_verdict(confirm_text, inner, &|c| perms.check_with_suspended(c, &[]));
    pre_prompt_route(false, allow, unanalyzable_reason(inner).is_some())
}

#[test]
fn saved_warning_text_pattern_approves_nothing() {
    let saved = simplify_command_pattern(&confirm_text_for(UNANALYZABLE));
    assert_eq!(saved, "⚠️ Unanalyzable*", "the pattern the old offer saved");
    let perms = PermissionConfig {
        allow: vec![saved],
        deny: vec![],
    };
    for cmd in [
        UNANALYZABLE,
        "x=chmod; $x -R 777 /",
        "chmod -R 777 x",
        "ls",
        "echo hi",
    ] {
        let text = confirm_text_for(cmd);
        assert_eq!(
            perms.check_with_suspended(&text, &[]),
            None,
            "matched {text:?}"
        );
        assert_eq!(route(&text, &perms), PrePrompt::Ask, "approved {cmd:?}");
    }
    // Why it is dead, three layers deep. (1) The warning has two spaces after
    // the emoji, the saved pattern one, so it does not even glob-match.
    let text = confirm_text_for(UNANALYZABLE);
    assert!(!crate::config::glob_match("⚠️ Unanalyzable*", &text));
    // (2) A hand-fixed spelling glob-matches, but the allow guards refuse a
    // wildcard spanning the wrapped (multi-line, chained) text.
    let exact = PermissionConfig {
        allow: vec!["⚠️  Unanalyzable*".into()],
        deny: vec![],
    };
    assert!(crate::config::glob_match("⚠️  Unanalyzable*", &text));
    assert_eq!(exact.check_with_suspended(&text, &[]), None, "{text:?}");
    // (3) Even an allow check that approved everything would not approve an
    // unanalyzable command: it always asks (`pre_prompt_route`).
    let inner = warned_command(&text);
    let (allow, _) = tree_allow_verdict(&text, inner, &|_| Some(true));
    let unread = unanalyzable_reason(inner).is_some();
    assert_eq!(pre_prompt_route(false, allow, unread), PrePrompt::Ask);
    // The session "always" does not cover it either: it asks again.
    assert_eq!(pre_prompt_route(true, allow, unread), PrePrompt::Ask);
    // Positive control for the route: a pattern that does match approves.
    let ls = PermissionConfig {
        allow: vec!["ls*".into()],
        deny: vec![],
    };
    assert_eq!(route("ls", &ls), PrePrompt::Approve);
}
