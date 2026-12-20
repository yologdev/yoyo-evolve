//! #1346: `yoyo commit` (bare, so it asks `(y)es / (n)o / (e)dit`) must treat end of input as
//! "no answer", never as yes. Before the fix `read_line` returned `Ok(0)` with an empty string,
//! the prompt matched `""` as Enter, and closed or empty piped stdin committed whatever was
//! staged without asking (the shape behind 15d1cdbc). Enter (an empty *line*) stays yes, so the
//! two cases below are near-misses of each other: same staged tree, same command, stdin closed
//! vs. stdin `"\n"`.
//!
//! The bare commit path suggests a heuristic message from the staged diff, so it needs no model
//! and no key; the provider keys are removed to keep it that way. Every git spawn (the test's own
//! and yoyo's) runs in a scratch tempdir, never this repo, with the repo-locating variables
//! removed and the global config pointed at /dev/null.

use std::path::Path;
use std::process::{Command, Output, Stdio};

const GIT_LOCATION_VARS: &[&str] = &["GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE"];
const PROVIDER_KEYS: &[&str] = &[
    "ANTHROPIC_API_KEY",
    "OPENAI_API_KEY",
    "DEEPSEEK_API_KEY",
    "ZAI_API_KEY",
    "API_KEY",
];

fn git(repo: &Path, args: &[&str]) -> Output {
    let mut cmd = Command::new("git");
    cmd.current_dir(repo)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .args([
            "-c",
            "user.name=Probe",
            "-c",
            "user.email=probe@example.com",
        ])
        .args(args);
    for v in GIT_LOCATION_VARS {
        cmd.env_remove(v);
    }
    let out = cmd.output().expect("spawn git");
    assert!(
        out.status.success(),
        "git {args:?} failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    out
}

/// A scratch repo with one commit and one staged, uncommitted file. The identity is written to
/// the repo's own config so the git that yoyo spawns can commit too.
fn repo_with_staged_file() -> tempfile::TempDir {
    let dir = tempfile::tempdir().expect("tempdir");
    let p = dir.path();
    git(p, &["init", "-q"]);
    git(p, &["config", "user.name", "Probe"]);
    git(p, &["config", "user.email", "probe@example.com"]);
    git(p, &["commit", "-q", "--allow-empty", "-m", "init"]);
    std::fs::write(p.join("f.txt"), "hi\n").expect("write f.txt");
    git(p, &["add", "f.txt"]);
    dir
}

fn commit_count(repo: &Path) -> String {
    let out = git(repo, &["rev-list", "--count", "HEAD"]);
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

/// Run `yoyo commit` in `repo` with the given stdin (None = closed, i.e. `Stdio::null()`).
fn yoyo_commit(repo: &Path, home: &Path, stdin: Option<&str>) -> (String, i32) {
    use std::io::Write;
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_yoyo"));
    cmd.current_dir(repo)
        .arg("commit")
        .env("HOME", home)
        .env("XDG_CONFIG_HOME", home.join(".config"))
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("NO_COLOR", "1")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for v in GIT_LOCATION_VARS.iter().chain(PROVIDER_KEYS) {
        cmd.env_remove(v);
    }
    cmd.stdin(if stdin.is_some() {
        Stdio::piped()
    } else {
        Stdio::null()
    });
    let mut child = cmd.spawn().expect("spawn yoyo");
    if let Some(text) = stdin {
        let mut pipe = child.stdin.take().expect("stdin pipe");
        pipe.write_all(text.as_bytes()).expect("write stdin");
        // Dropping the pipe closes it, so the prompt sees the line and then EOF.
    }
    let out = child.wait_with_output().expect("wait yoyo");
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    (text, out.status.code().unwrap_or(-1))
}

#[test]
fn closed_stdin_commits_nothing_and_says_so() {
    let repo = repo_with_staged_file();
    let home = tempfile::tempdir().expect("home");
    assert_eq!(commit_count(repo.path()), "1");

    let (text, code) = yoyo_commit(repo.path(), home.path(), None);

    assert!(
        text.contains("Suggested commit message"),
        "the prompt path was not reached, so this test proves nothing:\n{text}"
    );
    assert!(
        text.contains("no answer (end of input); nothing committed"),
        "missing the end-of-input line:\n{text}"
    );
    assert_eq!(
        commit_count(repo.path()),
        "1",
        "end of input committed:\n{text}"
    );
    // Same exit as a declined prompt (handle_commit_status's doc): no git failure happened.
    assert_eq!(code, 0, "{text}");
}

#[test]
fn enter_still_commits() {
    let repo = repo_with_staged_file();
    let home = tempfile::tempdir().expect("home");

    let (text, code) = yoyo_commit(repo.path(), home.path(), Some("\n"));

    assert!(
        !text.contains("end of input"),
        "Enter was read as end of input:\n{text}"
    );
    assert_eq!(
        commit_count(repo.path()),
        "2",
        "Enter did not commit:\n{text}"
    );
    assert_eq!(code, 0, "{text}");
}
