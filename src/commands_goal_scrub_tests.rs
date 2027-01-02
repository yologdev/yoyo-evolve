//! Spawn-level tests for the `/goal` verify command's opt-in credential
//! scrub (#1064) and its missing-`sh` error (#1457 row 5). Kept beside `commands_goal.rs` so that file stays under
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

/// #1457 row 5: with no `sh` on the child's PATH (set on the `Command`
/// only, never `set_var`), the verify command names `sh` and the PATH
/// searched instead of "No such file or directory".
#[test]
fn verify_without_sh_on_path_names_sh_and_the_path() {
    let empty = tempfile::tempdir().unwrap();
    let path = empty.path().to_str().unwrap();
    let (code, output) = run_verify_command_with("true", &[("PATH", path)], &[]);
    assert_eq!(code, -1, "{output}");
    assert!(
        output.starts_with("Failed to run verify command: cannot run this command"),
        "{output}"
    );
    assert!(output.contains("`sh` was not found on PATH"), "{output}");
    assert!(output.contains(&format!("PATH={path}")), "{output}");
    assert!(!output.contains("No such file or directory"), "{output}");
}

/// The near-miss: an ordinary failing verify command keeps its exit code
/// and its own output.
#[test]
fn verify_an_ordinary_failure_keeps_its_old_output() {
    let (code, output) = run_verify_command_with("echo nope >&2; exit 3", &[], &[]);
    assert_eq!(code, 3);
    assert_eq!(output.trim(), "nope");
}
