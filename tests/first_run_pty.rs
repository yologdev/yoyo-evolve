//! #1336, row 1 of the census (issuecomment-7838642504): the first thing a new
//! user meets — `yoyo` with no arguments, no key and no config, at a terminal —
//! driven on a real pty. One question drawn once, one answer consumed once,
//! nothing left over for a second prompt.
//!
//! The world is isolated: `HOME` and `XDG_CONFIG_HOME` are a fresh temp dir,
//! the cwd is another with no `.yoyo.toml`, and the environment is cleared
//! (`pty::yoyo_command`), so no `*_API_KEY` or `API_KEY` reaches yoyo and no
//! provider call can happen.
#![cfg(unix)]

#[path = "common/pty.rs"]
mod pty;

use pty::{Pty, STEP_BOUND};

/// The wizard's step-1 header (src/setup.rs, `run_wizard_interactive_in`).
const MENU: &str = "Choose your AI provider:";
/// The step-1 question.
const PROVIDER_Q: &str = "Enter number or name [1]:";
/// The step-2 question.
const KEY_Q: &str = "API key: ";
/// The wizard's refusal when the key is left empty and no env var holds one.
const NO_KEY: &str = "No API key provided.";

fn first_run() -> (Pty, tempfile::TempDir) {
    let tmp = tempfile::tempdir().expect("tempdir");
    let home = tmp.path().join("home");
    let proj = tmp.path().join("proj");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&proj).unwrap();
    let mut cmd = pty::yoyo_command();
    cmd.current_dir(&proj)
        .env("HOME", &home)
        .env("XDG_CONFIG_HOME", home.join(".config"))
        // Not an argument: keeps "yoyo with no args" while keeping the run off
        // the network.
        .env("YOYO_NO_UPDATE_CHECK", "1");
    (Pty::spawn(cmd), tmp)
}

#[test]
fn first_run_asks_each_question_once_and_exits_on_an_empty_key() {
    let (mut t, _tmp) = first_run();

    t.wait_for(PROVIDER_Q, STEP_BOUND);
    assert_eq!(
        t.count(MENU),
        1,
        "provider menu drawn more than once:\n{}",
        t.screen()
    );
    assert_eq!(t.count(PROVIDER_Q), 1);
    // The menu's OpenAI row names the provider, not a model id that goes stale
    // (it said "GPT-4o" long after the default moved on).
    assert_eq!(
        t.count("OpenAI (GPT)\r\n"),
        1,
        "OpenAI row:\n{}",
        t.screen()
    );
    assert_eq!(t.count("GPT-4o"), 0);

    // Bare Enter: the default, provider 1 (Anthropic), then the key question once.
    t.send(b"\r");
    t.wait_for(KEY_Q, STEP_BOUND);
    let after_provider = t.screen();
    assert_eq!(
        t.count("Provider: Anthropic (Claude)"),
        1,
        "{after_provider}"
    );
    assert_eq!(t.count(KEY_Q), 1, "key asked twice:\n{after_provider}");
    assert_eq!(
        t.count(PROVIDER_Q),
        1,
        "provider asked again after one answer:\n{after_provider}"
    );

    // Bare Enter again: no key anywhere, so the wizard gives up and yoyo exits.
    t.send(b"\r");
    let status = t.wait_exit(STEP_BOUND);
    let screen = t.screen();
    assert_eq!(t.count(NO_KEY), 1, "{screen}");
    // What yoyo really does today: prints the static quick-setup text and
    // exits 0 (`run_setup_wizard_if_needed` returns false; main returns).
    assert_eq!(
        status.code(),
        Some(0),
        "{}:\n{screen}",
        pty::describe(status)
    );
    assert_eq!(t.count("Quick setup:"), 1, "{screen}");

    // Nothing after the last answer asks anything again: each question is
    // still on the screen exactly once now that yoyo has exited.
    for q in [MENU, PROVIDER_Q, KEY_Q] {
        assert_eq!(
            t.count(q),
            1,
            "{q:?} drawn again after the last answer:\n{screen}"
        );
    }
}
