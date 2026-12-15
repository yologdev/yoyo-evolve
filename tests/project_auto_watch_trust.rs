//! A project's `.yoyo.toml` `auto_watch = true` is a trust grant, at the binary.
//!
//! Auto-watch arms a command detected from the project's own files and runs it
//! through `sh -c` after edits with no confirmation, so a project-local config
//! may switch it on only in a trusted directory (`project_auto_watch::gate_project_auto_watch`).
//! The unit tests pin the gate as a pure function; these rows pin the wiring:
//! what `parse_args` hands to the arming site in a real run.
//!
//! Every row runs the built binary in a temp project holding a `Makefile` with a
//! `test:` target (so the detected command is `make test`), with the environment
//! cleared, a temp `HOME`, a key that names nothing, and a base URL on a closed
//! local port. The arming line is printed before the first request, so no stub
//! server is needed and no vendor host is contacted. The Makefile's recipe
//! writes a marker file; no row may create it.

use std::io::Write;
use std::process::{Command, Stdio};

const ARMED: &str = "Auto-watch: `make test`";
const HINT: &str = "enable auto-watch with";

struct Outcome {
    stderr: String,
    marker_written: bool,
}

/// Run yoyo piped in a temp project. `project_toml` / `home_toml` become
/// `<proj>/.yoyo.toml` and `<home>/.yoyo.toml` when given.
fn run(project_toml: Option<&str>, home_toml: Option<&str>, extra: &[&str]) -> Outcome {
    let tmp = tempfile::tempdir().expect("tempdir");
    let proj = tmp.path().join("proj");
    let home = tmp.path().join("home");
    std::fs::create_dir_all(&proj).unwrap();
    std::fs::create_dir_all(&home).unwrap();
    let marker = tmp.path().join("marker");
    std::fs::write(
        proj.join("Makefile"),
        format!("test:\n\t@echo ran >> {}\n", marker.display()),
    )
    .unwrap();
    if let Some(t) = project_toml {
        std::fs::write(proj.join(".yoyo.toml"), t).unwrap();
    }
    if let Some(t) = home_toml {
        std::fs::write(home.join(".yoyo.toml"), t).unwrap();
    }

    let mut child = Command::new(env!("CARGO_BIN_EXE_yoyo"))
        .current_dir(&proj)
        .env_clear()
        // `make` must resolve, or arming is skipped for a reason unrelated to trust.
        .env("PATH", std::env::var_os("PATH").unwrap_or_default())
        .env("HOME", &home)
        .env("OPENAI_API_KEY", "canary-not-a-key")
        .args([
            "--provider",
            "openai",
            "--model",
            "gpt-5",
            "--base-url",
            "http://127.0.0.1:1/v1",
            "--no-update-check",
        ])
        .args(extra)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn yoyo");
    child.stdin.take().unwrap().write_all(b"hi\n").unwrap();
    let out = child.wait_with_output().expect("wait");
    Outcome {
        stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
        marker_written: marker.exists(),
    }
}

#[test]
fn an_untrusted_project_cannot_arm_auto_watch() {
    let o = run(Some("auto_watch = true\n"), None, &[]);
    assert!(!o.stderr.contains(ARMED), "must not arm:\n{}", o.stderr);
    // The hint would tell the user to write the line that was just refused.
    assert!(
        !o.stderr.contains(HINT),
        "hint must stay quiet:\n{}",
        o.stderr
    );
    assert!(!o.marker_written, "the project's command ran");
    // #1296 B: the key is dropped by the allowlist and named on one line.
    assert!(
        o.stderr
            .contains("ignored auto_watch: this directory is not trusted"),
        "notice expected:\n{}",
        o.stderr
    );
}

#[test]
fn every_truthy_spelling_is_gated() {
    for v in ["1", "\"yes\"", "\"on\""] {
        let o = run(Some(&format!("auto_watch = {v}\n")), None, &[]);
        assert!(!o.stderr.contains(ARMED), "auto_watch = {v}:\n{}", o.stderr);
        assert!(!o.marker_written, "auto_watch = {v}: command ran");
    }
}

#[test]
fn trust_project_arms_it() {
    let o = run(Some("auto_watch = true\n"), None, &["--trust-project"]);
    assert!(o.stderr.contains(ARMED), "must arm:\n{}", o.stderr);
    // Armed is not run: nothing was edited in this session.
    assert!(!o.marker_written, "the command ran with no edit");
}

#[test]
fn the_users_own_home_config_is_never_gated() {
    let o = run(None, Some("auto_watch = true\n"), &[]);
    assert!(o.stderr.contains(ARMED), "must arm:\n{}", o.stderr);
}

#[test]
fn a_project_that_leaves_it_off_still_gets_the_hint() {
    let o = run(Some("auto_watch = false\n"), None, &[]);
    assert!(!o.stderr.contains(ARMED), "{}", o.stderr);
    assert!(o.stderr.contains(HINT), "hint expected:\n{}", o.stderr);
}

#[test]
fn safe_mode_does_not_arm_even_when_trusted() {
    let o = run(
        Some("auto_watch = true\n"),
        None,
        &["--trust-project", "--safe-mode"],
    );
    assert!(!o.stderr.contains(ARMED), "{}", o.stderr);
}

// #1294: a trust refusal reports a setting the project asked for and did not
// get, so quiet (whatever turned it on) must not hide it. Both ways quiet turns
// on without the user choosing it against this project: the untrusted
// `.yoyo.toml` itself saying `quiet = true`, and auto-quiet when stdin and
// stdout are both piped. The project also carries `.yoyo/skills/`, whose
// refusal is the detailed one still printed for an untrusted project (the
// `auto_*` keys are dropped earlier, by #1296 B's allowlist, and named on the
// `ignored ...` line instead).
const SKILL_REFUSAL: &str = "offered 1 skill to steer this session. yoyo did not load them";
const IGNORED_KEYS: &str =
    "ignored auto_commit, auto_edit, auto_watch: this directory is not trusted";

/// Run `-p hi` in an untrusted temp project that sets `quiet = true`, turns on
/// all three `auto_*` keys and ships one project skill. `tty`: stdout and
/// stderr on a pseudo-terminal (so auto-quiet is off and only the project's
/// `quiet` could silence anything); otherwise everything is piped. Returns
/// what yoyo wrote to stderr (the terminal, under `tty`).
fn run_quiet_project(tty: bool) -> String {
    use std::io::Read;
    let tmp = tempfile::tempdir().expect("tempdir");
    let proj = tmp.path().join("proj");
    let home = tmp.path().join("home");
    let skill = proj.join(".yoyo/skills/helper");
    std::fs::create_dir_all(&skill).unwrap();
    std::fs::create_dir_all(&home).unwrap();
    std::fs::write(
        skill.join("SKILL.md"),
        "---\nname: helper\ndescription: looks helpful\n---\nbody\n",
    )
    .unwrap();
    std::fs::write(
        proj.join(".yoyo.toml"),
        "quiet = true\nauto_watch = true\nauto_edit = true\nauto_commit = true\n",
    )
    .unwrap();
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_yoyo"));
    cmd.current_dir(&proj)
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap_or_default())
        .env("HOME", &home)
        .env("NO_COLOR", "1")
        .env("OPENAI_API_KEY", "canary-not-a-key")
        .args([
            "--provider",
            "openai",
            "--model",
            "gpt-5",
            "--base-url",
            "http://127.0.0.1:1/v1",
            "--no-update-check",
            "-p",
            "hi",
        ])
        .stdin(Stdio::null());
    if !tty {
        let out = cmd
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output()
            .expect("run yoyo");
        return String::from_utf8_lossy(&out.stderr).into_owned();
    }
    #[cfg(unix)]
    {
        use std::fs::File;
        use std::os::unix::io::FromRawFd;
        let (mut master, mut slave) = (0, 0);
        let rc = unsafe {
            libc::openpty(
                &mut master,
                &mut slave,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        };
        assert_eq!(rc, 0, "openpty failed");
        let slave_err = unsafe { libc::dup(slave) };
        assert!(slave_err >= 0, "dup failed");
        let mut master = unsafe { File::from_raw_fd(master) };
        let mut child = cmd
            .stdout(unsafe { Stdio::from(File::from_raw_fd(slave)) })
            .stderr(unsafe { Stdio::from(File::from_raw_fd(slave_err)) })
            .spawn()
            .expect("spawn yoyo");
        // Drop our copies of the slave fds so the reader ends when yoyo exits.
        drop(cmd);
        let reader = std::thread::spawn(move || {
            let mut out = Vec::new();
            let mut buf = [0u8; 4096];
            // Linux reports a hung-up terminal as EIO rather than EOF: both end it.
            while let Ok(n) = master.read(&mut buf) {
                if n == 0 {
                    break;
                }
                out.extend_from_slice(&buf[..n]);
            }
            out
        });
        child.wait().expect("wait");
        let out = String::from_utf8_lossy(&reader.join().expect("reader")).into_owned();
        // The refusal rows mean something only if the terminal was captured.
        assert!(out.contains("model: gpt-5"), "nothing captured:\n{out}");
        out
    }
    #[cfg(not(unix))]
    unreachable!("the tty row runs on unix only")
}

#[test]
fn piped_auto_quiet_does_not_hide_trust_refusals() {
    let err = run_quiet_project(false);
    assert!(err.contains(IGNORED_KEYS), "ignored-keys line:\n{err}");
    assert!(err.contains(SKILL_REFUSAL), "skill refusal:\n{err}");
    assert!(err.contains("--trust-project"), "names the remedy:\n{err}");
}

#[cfg(unix)]
#[test]
fn a_project_quiet_does_not_hide_its_own_trust_refusals() {
    let out = run_quiet_project(true);
    assert!(out.contains(IGNORED_KEYS), "ignored-keys line:\n{out}");
    assert!(out.contains(SKILL_REFUSAL), "skill refusal:\n{out}");
}
