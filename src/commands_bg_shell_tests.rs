//! #1457 row 1: a background job on the model's door (`spawn.bash`) on a
//! machine with no `bash` runs under `sh` and says so, like the foreground
//! bash tool (#1456); with no shell at all its output names both
//! interpreters instead of a bare `os error 2`. PATH reaches the job through
//! `extra_env` and the last-resort sh through `sh_fallback`, so nothing
//! here touches the process environment.

#![cfg(unix)]

use super::*;
use std::os::unix::fs::symlink;
use std::path::Path;

async fn run_bash_job(
    path: &Path,
    sh_fallback: &'static str,
    command: &str,
) -> (String, Option<i32>) {
    let tracker = BackgroundJobTracker::new();
    let id = tracker.launch_spawn(BgSpawn {
        command: command.to_string(),
        extra_env: vec![("PATH".to_string(), path.display().to_string())],
        scrub: Vec::new(),
        cwd: None,
        bash: true,
        sh_fallback,
    });
    let deadline = Instant::now() + std::time::Duration::from_secs(10);
    while !tracker.is_finished(id) && Instant::now() < deadline {
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    assert!(tracker.is_finished(id), "job never finished");
    let snap = tracker.snapshot(id).unwrap();
    (tracker.get_output(id).await.unwrap(), snap.exit_code)
}

#[tokio::test]
async fn without_bash_a_background_job_runs_under_sh_and_says_so() {
    let dir = tempfile::tempdir().unwrap();
    symlink("/bin/sh", dir.path().join("sh")).unwrap();
    let (out, code) = run_bash_job(dir.path(), "/nonexistent/sh", "echo ran-under-sh").await;
    assert!(out.contains("ran-under-sh"), "{out}");
    let note = crate::shell_resolve::sh_note(&dir.path().join("sh"));
    assert!(out.starts_with(&note), "the note leads the output: {out}");
    assert!(!out.contains("Failed to spawn"), "{out}");
    assert_eq!(code, Some(0));
}

#[tokio::test]
async fn without_bash_a_failing_pipeline_still_fails_when_sh_has_pipefail() {
    let dir = tempfile::tempdir().unwrap();
    symlink("/bin/sh", dir.path().join("sh")).unwrap();
    let sh = dir.path().join("sh");
    // `false | cat`: 1 under pipefail, 0 without it. Which one is right
    // depends on whether this sh takes the flag, so ask the same probe.
    let want = if crate::shell_resolve::sh_accepts_pipefail(&sh) {
        1
    } else {
        0
    };
    // `cat` must be found on the dressed PATH, so link it too.
    let cat = ["/bin/cat", "/usr/bin/cat"]
        .into_iter()
        .find(|p| Path::new(p).exists());
    symlink(cat.expect("cat"), dir.path().join("cat")).unwrap();
    let (_out, code) = run_bash_job(dir.path(), "/nonexistent/sh", "false | cat").await;
    assert_eq!(code, Some(want));
}

#[tokio::test]
async fn with_no_shell_the_job_output_names_both_interpreters() {
    let dir = tempfile::tempdir().unwrap();
    let (out, code) = run_bash_job(dir.path(), "/nonexistent/sh", "echo never").await;
    assert!(
        out.starts_with(crate::shell_resolve::NO_SHELL_STEM),
        "{out}"
    );
    assert!(out.contains("bash") && out.contains(" sh"), "{out}");
    assert!(
        out.contains(&format!("PATH={}", dir.path().display())),
        "the job's own PATH is the one named: {out}"
    );
    assert!(!out.contains("os error 2"), "{out}");
    assert_eq!(code, Some(crate::tools::EXIT_CODE_UNDETERMINED));
}
