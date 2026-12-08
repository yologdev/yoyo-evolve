//! A project's `.yoyo.toml` `auto_edit = true` is a trust grant, at the binary (#1296).
//!
//! `auto_edit` builds write_file, edit_file and rename_symbol without their
//! confirm wrapper, so a cloned repo that ships it could have file writes land
//! with no prompt. The gate (`config_paths::gate_project_auto_edit`) refuses it
//! for an untrusted project-local config and says so on stderr.
//!
//! The observable is the startup refusal: auto_edit only changes anything in an
//! interactive session (a piped run auto-approves every tool regardless). The
//! gate's `enabled` half is pinned by the table test beside it in
//! `src/config_paths_tests.rs`; this file pins that the gate is actually called
//! at startup with the right provenance and trust inputs.
//!
//! A fully piped run (stdin and stdout both non-terminal) is quiet, and quiet
//! silences every project refusal, so stdout and stderr go to a pseudo-terminal
//! here (`libc::openpty`) while stdin stays piped: not quiet, never interactive,
//! and the trust prompt (which needs a terminal stdin) never fires.
#![cfg(unix)]

use std::fs::File;
use std::io::{Read, Write};
use std::os::fd::FromRawFd;
use std::process::{Command, Stdio};

const REFUSAL: &str = "asked yoyo to write and edit files without asking";
/// #1296 B: an untrusted project's `auto_edit` never reaches the gate above;
/// the allowlist drops it and names it on one line. Superseded, recorded
/// rather than erased: the untrusted rows below asserted `REFUSAL` until then.
const IGNORED: &str = "ignored auto_edit: this directory is not trusted";

/// Run yoyo piped in a temp project. `project_toml` / `home_toml` become
/// `<proj>/.yoyo.toml` and `<home>/.yoyo.toml` when given. Returns what yoyo wrote to the terminal.
fn run(project_toml: Option<&str>, home_toml: Option<&str>, extra: &[&str]) -> String {
    let tmp = tempfile::tempdir().expect("tempdir");
    let proj = tmp.path().join("proj");
    let home = tmp.path().join("home");
    std::fs::create_dir_all(&proj).unwrap();
    std::fs::create_dir_all(&home).unwrap();
    if let Some(t) = project_toml {
        std::fs::write(proj.join(".yoyo.toml"), t).unwrap();
    }
    if let Some(t) = home_toml {
        std::fs::write(home.join(".yoyo.toml"), t).unwrap();
    }

    // Our end of the terminal is `master`; yoyo's stdout and stderr are `slave`.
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

    // The Command (and with it the parent's copies of `slave`) is a temporary
    // dropped at the end of this statement, so the reader sees EOF/EIO once
    // yoyo exits.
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
        .stdin(Stdio::piped())
        .stdout(unsafe { Stdio::from(File::from_raw_fd(slave)) })
        .stderr(unsafe { Stdio::from(File::from_raw_fd(slave_err)) })
        .spawn()
        .expect("spawn yoyo");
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
    child.stdin.take().unwrap().write_all(b"hi\n").unwrap();
    child.wait().expect("wait");
    let out = String::from_utf8_lossy(&reader.join().expect("reader")).into_owned();
    // The "no refusal" rows mean something only if the terminal was captured
    // (the startup line); the refusal rows prove the run is not quiet.
    assert!(out.contains("model: gpt-5"), "nothing captured:\n{out}");
    out
}

#[test]
fn an_untrusted_project_cannot_turn_on_auto_edit() {
    let err = run(Some("auto_edit = true\n"), None, &[]);
    assert!(err.contains(IGNORED), "notice expected:\n{err}");
    assert!(err.contains("--trust-project"), "names the remedy:\n{err}");
}

#[test]
fn every_truthy_spelling_is_gated() {
    for v in ["1", "\"yes\"", "\"on\""] {
        let err = run(Some(&format!("auto_edit = {v}\n")), None, &[]);
        assert!(err.contains(IGNORED), "auto_edit = {v}:\n{err}");
    }
}

#[test]
fn trust_project_allows_it_without_a_refusal() {
    let err = run(Some("auto_edit = true\n"), None, &["--trust-project"]);
    assert!(!err.contains(REFUSAL), "trusted, must not refuse:\n{err}");
    assert!(!err.contains(IGNORED), "trusted, nothing ignored:\n{err}");
}

#[test]
fn the_auto_edit_flag_is_the_users_own_word() {
    let err = run(Some("auto_edit = true\n"), None, &["--auto-edit"]);
    assert!(
        !err.contains(REFUSAL),
        "--auto-edit, must not refuse:\n{err}"
    );
}

#[test]
fn the_users_own_home_config_is_never_gated() {
    let err = run(None, Some("auto_edit = true\n"), &[]);
    assert!(
        !err.contains(REFUSAL),
        "home config, must not refuse:\n{err}"
    );
    assert!(
        !err.contains(IGNORED),
        "home config is never filtered:\n{err}"
    );
}

#[test]
fn a_project_that_leaves_it_off_shows_nothing() {
    let err = run(Some("auto_edit = false\n"), None, &[]);
    assert!(!err.contains(REFUSAL), "{err}");
}
