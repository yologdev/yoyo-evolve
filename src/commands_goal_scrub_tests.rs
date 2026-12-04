//! Spawn-level tests for the `/goal` verify command's opt-in credential
//! scrub (#1064). Kept beside `commands_goal.rs` so that file stays under
//! the module size cap.

use super::run_verify_command_with;

/// #1064: the `/goal` verify command honours the scrub list the way
/// `/run` and the model's bash do. The canary is set on the child only
/// (no `set_var`), so the only thing that can make it vanish is the
/// scrub at the spawn site.
fn verify_scrub_canary(scrub: &[&str]) -> String {
    let env = [
        ("ANTHROPIC_API_KEY", "sk-verify-canary"),
        ("YOYO_TEST_PLAIN_VAR", "plain-value"),
    ];
    let (code, output) = run_verify_command_with(
        "echo \"${ANTHROPIC_API_KEY:-absent} ${YOYO_TEST_PLAIN_VAR:-absent}\"",
        &env,
        scrub,
    );
    assert_eq!(code, 0, "{output}");
    output.trim().to_string()
}

#[test]
fn verify_child_loses_the_provider_key_when_scrub_lists_it() {
    let names = crate::subprocess_env::credential_vars();
    assert!(names.contains(&"ANTHROPIC_API_KEY"), "{names:?}");
    assert_eq!(verify_scrub_canary(&names), "absent plain-value");
}

#[test]
fn verify_child_keeps_the_provider_key_with_an_empty_scrub_list() {
    assert_eq!(verify_scrub_canary(&[]), "sk-verify-canary plain-value");
}
