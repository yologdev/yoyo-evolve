//! #1306: `yoyo config get` / `yoyo config show` must print what a run in this
//! directory would use. An untrusted project's `.yoyo.toml` keys that need
//! trust (`model`, `provider`, ...) are ignored by the run (#1296 B), so the
//! display must not present them as the value; it names them as ignored.
//! With `--trust-project` the run honours them, so the display shows them.
//!
//! Temp project, temp HOME, cleared env, no network: `config` never builds an agent.

use std::process::Command;

const PROJECT: &str =
    "provider = \"anthropic\"\nmodel = \"claude-haiku-4-5\"\ncontext_window = 50000\n";

fn run(args: &[&str]) -> (String, String) {
    let tmp = tempfile::tempdir().expect("tempdir");
    let proj = tmp.path().join("proj");
    let home = tmp.path().join("home");
    std::fs::create_dir_all(&proj).unwrap();
    std::fs::create_dir_all(&home).unwrap();
    std::fs::write(proj.join(".yoyo.toml"), PROJECT).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_yoyo"))
        .current_dir(&proj)
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap_or_default())
        .env("HOME", &home)
        .env("NO_COLOR", "1")
        .args(args)
        .output()
        .expect("run yoyo");
    (
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

#[test]
fn untrusted_config_get_does_not_claim_the_ignored_model() {
    let (out, err) = run(&["config", "get", "model"]);
    assert!(
        !out.contains("model = claude-haiku-4-5"),
        "claims the ignored value as the model:\n{out}\nstderr:\n{err}"
    );
    assert!(
        out.contains("claude-haiku-4-5") && out.contains("ignored") && out.contains("not trusted"),
        "must name the project's value as ignored because the project is not trusted:\n{out}\nstderr:\n{err}"
    );
}

#[test]
fn untrusted_config_get_keeps_a_harmless_key() {
    // Near-miss: a Harmless key is used by the untrusted run, so it is shown plainly.
    let (out, err) = run(&["config", "get", "context_window"]);
    assert!(
        out.contains("context_window = 50000") && !out.contains("ignored"),
        "a Harmless key must show as set:\n{out}\nstderr:\n{err}"
    );
}

#[test]
fn trusted_config_get_shows_the_project_model() {
    let (out, err) = run(&["config", "get", "model", "--trust-project"]);
    assert!(
        out.contains("model = claude-haiku-4-5") && !out.contains("ignored"),
        "a trusted project's model is the run's model:\n{out}\nstderr:\n{err}"
    );
}

#[test]
fn untrusted_config_show_labels_the_ignored_keys() {
    let (out, err) = run(&["config", "show"]);
    let model_line = out
        .lines()
        .find(|l| l.contains("claude-haiku-4-5"))
        .unwrap_or_else(|| panic!("config show must still mention the file's model:\n{out}"));
    assert!(
        model_line.contains("ignored") && model_line.contains("not trusted"),
        "the model line must say it is ignored: {model_line:?}\nfull:\n{out}\nstderr:\n{err}"
    );
    let ctx_line = out
        .lines()
        .find(|l| l.contains("context_window"))
        .unwrap_or_else(|| panic!("config show must list context_window:\n{out}"));
    assert!(
        !ctx_line.contains("ignored"),
        "a Harmless key is not ignored: {ctx_line:?}"
    );
}

#[test]
fn trusted_config_show_shows_the_project_model_plainly() {
    let (out, err) = run(&["config", "show", "--trust-project"]);
    assert!(
        out.contains("claude-haiku-4-5") && !out.contains("ignored"),
        "a trusted project's keys are all in force:\n{out}\nstderr:\n{err}"
    );
}
