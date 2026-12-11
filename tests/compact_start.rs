//! `--compact-start` (#1311 step 2), at the binary on a pseudo-terminal.
//!
//! The compact start prints name + version + one introduction line, and keeps
//! the important notices (here: project-authored instructions loaded). The
//! default start must be unchanged: it still shows the `/help` hint and the
//! model/cwd block. (`--` then the flag is prompt mode at the binary, so that
//! row is a unit test of `compact_start_from` in src/cli.rs.) Same openpty harness as `project_auto_edit_trust.rs`:
//! stdin, stdout and stderr are the terminal, and the run ends on `/quit`.
#![cfg(unix)]

use std::fs::File;
use std::io::{Read, Write};
use std::os::fd::FromRawFd;
use std::process::{Command, Stdio};

const INTRO: &str = " — a coding agent growing up in public";
const HELP_HINT: &str = "Type /help for commands";
const INSTRUCTIONS: &str = "project-authored instructions loaded";

/// Run yoyo at a terminal in a temp project; `yoyo_md` becomes `<proj>/YOYO.md`.
fn run(yoyo_md: Option<&str>, extra: &[&str]) -> String {
    run_with(yoyo_md, None, extra)
}

/// As `run`, and `yoyo_toml` becomes `<proj>/.yoyo.toml`.
fn run_with(yoyo_md: Option<&str>, yoyo_toml: Option<&str>, extra: &[&str]) -> String {
    let tmp = tempfile::tempdir().expect("tempdir");
    let proj = tmp.path().join("proj");
    let home = tmp.path().join("home");
    std::fs::create_dir_all(&proj).unwrap();
    std::fs::create_dir_all(&home).unwrap();
    if let Some(t) = yoyo_md {
        std::fs::write(proj.join("YOYO.md"), t).unwrap();
    }
    if let Some(t) = yoyo_toml {
        std::fs::write(proj.join(".yoyo.toml"), t).unwrap();
    }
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
    let slave_in = unsafe { libc::dup(slave) };
    assert!(slave_err >= 0 && slave_in >= 0, "dup failed");
    let mut master = unsafe { File::from_raw_fd(master) };
    let mut writer = master.try_clone().expect("clone master");
    let mut child = Command::new(env!("CARGO_BIN_EXE_yoyo"))
        .current_dir(&proj)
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
        ])
        .args(extra)
        .stdin(unsafe { Stdio::from(File::from_raw_fd(slave_in)) })
        .stdout(unsafe { Stdio::from(File::from_raw_fd(slave)) })
        .stderr(unsafe { Stdio::from(File::from_raw_fd(slave_err)) })
        .spawn()
        .expect("spawn yoyo");
    let reader = std::thread::spawn(move || {
        let mut out = Vec::new();
        let mut buf = [0u8; 4096];
        while let Ok(n) = master.read(&mut buf) {
            if n == 0 {
                break;
            }
            out.extend_from_slice(&buf[..n]);
        }
        out
    });
    // A terminal stdin, so this is the REPL and not piped mode; `\r` is the
    // Enter key in the raw mode the line editor puts the terminal in.
    writer.write_all(b"/quit\r").unwrap();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
    while child.try_wait().expect("wait").is_none() {
        if std::time::Instant::now() > deadline {
            let _ = child.kill();
            panic!("yoyo did not exit on /quit");
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    drop(writer);
    let out = String::from_utf8_lossy(&reader.join().expect("reader")).into_owned();
    // Every row below means something only if the start was captured.
    assert!(out.contains(INTRO), "no banner captured:\n{out}");
    out
}

#[test]
fn default_start_is_unchanged() {
    let out = run(None, &[]);
    assert!(out.contains(HELP_HINT), "{out}");
    assert!(out.contains("model: gpt-5"), "{out}");
    assert!(out.contains("cwd:"), "{out}");
}

#[test]
fn compact_start_drops_the_informational_block() {
    let out = run(None, &["--compact-start"]);
    let version = env!("CARGO_PKG_VERSION");
    assert!(
        out.contains(&format!("yoyo v{version}{INTRO}")),
        "name, version and introduction on one line:\n{out}"
    );
    assert!(!out.contains(HELP_HINT), "{out}");
    assert!(!out.contains("model: gpt-5"), "{out}");
    assert!(!out.contains("cwd:"), "{out}");
}

#[test]
fn compact_start_keeps_the_project_instructions_notice() {
    let out = run(Some("be terse\n"), &["--compact-start"]);
    assert!(out.contains(INSTRUCTIONS), "{out}");
    assert!(!out.contains(HELP_HINT), "{out}");
    // Near-miss: the default start shows it too, so the row above is not
    // satisfied by something only the compact path prints.
    assert!(run(Some("be terse\n"), &[]).contains(INSTRUCTIONS));
}

/// Retires the docs sentence "Some lines printed before the banner, such as
/// `context: …` … still show for now" (#1311 step 3): with a `YOYO.md` and a
/// `.yoyo.toml` in the project, the compact start prints neither the
/// `context:` nor the `config:` line, while the default start prints both.
/// `/context` and `/config show` still name what was loaded.
#[test]
fn compact_start_no_longer_shows_context_and_config_lines() {
    let toml = Some("# compact-start test\n");
    let default = run_with(Some("be terse\n"), toml, &[]);
    // Near-miss first: the default start shows both lines, so the absence
    // below is the flag's doing and not a fixture that loads nothing.
    assert!(default.contains("context: YOYO.md"), "{default}");
    assert!(default.contains("config: .yoyo.toml"), "{default}");
    let compact = run_with(Some("be terse\n"), toml, &["--compact-start"]);
    assert!(!compact.contains("context:"), "{compact}");
    assert!(!compact.contains("config:"), "{compact}");
    // The security-relevant notice is not informational chatter: it stays.
    assert!(compact.contains(INSTRUCTIONS), "{compact}");
}
