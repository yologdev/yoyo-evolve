//! Spawn-level tests for a hook whose `sh` is missing (#1457 row 2).
//!
//! PATH is set on the hook's `Command` only (through `run_command`'s env
//! pairs), never with `set_var`: tests run in parallel.

use super::{HookPhase, ShellHook};

fn hook(command: &str) -> ShellHook {
    ShellHook {
        name: "no-sh".to_string(),
        phase: HookPhase::Pre,
        tool_pattern: "*".to_string(),
        command: command.to_string(),
    }
}

#[test]
fn a_hook_without_sh_on_path_names_sh_and_the_path() {
    let empty = tempfile::tempdir().unwrap();
    let path = empty.path().to_str().unwrap();
    let err = hook("true")
        .run_command(&[("PATH", path)], "", &[])
        .expect_err("no sh on this PATH");
    assert!(
        err.starts_with("Failed to spawn hook command: cannot run this command"),
        "{err}"
    );
    assert!(err.contains("`sh` was not found on PATH"), "{err}");
    assert!(err.contains(&format!("PATH={path}")), "{err}");
    assert!(!err.contains("No such file or directory"), "{err}");
}

#[test]
fn an_ordinary_failing_hook_keeps_its_exit_code_and_stderr() {
    let (code, stderr) = hook("echo nope >&2; exit 3")
        .run_command(&[], "", &[])
        .expect("sh spawns");
    assert_eq!(code, 3);
    assert_eq!(stderr.trim(), "nope");
}
