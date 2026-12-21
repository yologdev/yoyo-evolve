//! #1231: one row per population of the policy table, the refusal at the
//! bash tool, and the remedy's round trip through the real parser.

use super::*;
use crate::tools::{child_unattended_refusal, StreamingBashTool};
use serial_test::serial;
use std::collections::HashMap;
use yoagent::types::AgentTool;
use WarnedCommandPolicy::{Ask, Refuse, Run};

/// Warned (recursive chmod 777) and harmless: it only touches a file this
/// test creates inside its own tempdir, so a red run (guard neutered) does
/// nothing outside it.
const WARNED: &str = "touch RAN && chmod -R 777 RAN";

#[test]
fn every_row_of_the_table() {
    // (config_auto_approve, explicit_yes, prompt_on_command_line, tty) -> policy
    type Inputs = (bool, bool, bool, bool);
    let rows: &[(Inputs, WarnedCommandPolicy, &str)] = &[
        ((false, false, false, true), Ask, "REPL, no --yes"),
        ((true, true, false, true), Run, "REPL with --yes"),
        ((true, true, true, true), Run, "--yes -p from a terminal"),
        ((true, true, true, false), Run, "--yes -p, piped"),
        ((false, false, true, true), Refuse, "-p from a terminal"),
        (
            (false, false, true, false),
            Refuse,
            "-p with stdin piped too",
        ),
        (
            (true, false, true, true),
            Refuse,
            "--print -p (print is not --yes)",
        ),
        (
            (false, false, false, false),
            Refuse,
            "piped stdin, no -p: refused as -p is (#1233)",
        ),
        (
            (true, false, false, false),
            Refuse,
            "--print, piped: refused as --print -p is (#1233)",
        ),
        (
            (true, false, false, true),
            Run,
            "--print in a REPL: unchanged",
        ),
    ];
    for &((auto, yes, prompt, tty), want, label) in rows {
        assert_eq!(
            warned_command_policy(auto, yes, prompt, tty),
            want,
            "row: {label}"
        );
    }
}

fn parsed(rest: &[&str]) -> crate::cli_config::Config {
    std::env::set_var("ANTHROPIC_API_KEY", "test-key");
    let mut args = vec!["yoyo".to_string()];
    args.extend(rest.iter().map(|s| s.to_string()));
    crate::cli::parse_args_with_config(&args, HashMap::new(), String::new()).expect("should parse")
}

fn policy_of(rest: &[&str]) -> WarnedCommandPolicy {
    let c = parsed(rest);
    warned_command_policy(c.auto_approve, c.explicit_yes, c.prompt_arg.is_some(), true)
}

/// The remedy names `--yes`; that flag must really parse as an explicit yes
/// beside `-p`, so following the advice moves the run to the Run row.
#[test]
#[serial]
fn the_remedy_flag_round_trips_through_the_parser() {
    assert!(UNATTENDED_REMEDY.contains("rerun with --yes."));
    assert_eq!(policy_of(&["-p", "clean up"]), Refuse);
    assert_eq!(policy_of(&["--yes", "-p", "clean up"]), Run);
    assert_eq!(policy_of(&["-p", "clean up", "--yes"]), Run);
    assert_eq!(policy_of(&["-y", "--prompt", "clean up"]), Run);
    assert_eq!(policy_of(&["--print", "-p", "clean up"]), Refuse);
    assert_eq!(policy_of(&["clean up"]), Refuse, "bare prompt word");
    assert_eq!(policy_of(&[]), Ask, "REPL on a terminal");
    // #1233: piped stdin (tty = false), no prompt flag.
    let piped = |rest: &[&str]| {
        let c = parsed(rest);
        warned_command_policy(
            c.auto_approve,
            c.explicit_yes,
            c.prompt_arg.is_some(),
            false,
        )
    };
    assert_eq!(piped(&[]), Refuse, "piped, no --yes");
    assert_eq!(piped(&["--print"]), Refuse, "piped --print");
    assert_eq!(piped(&["--yes"]), Run, "piped --yes");
    assert_eq!(piped(&["-y"]), Run, "piped -y");
}

fn bash_in(dir: &std::path::Path, refuse: bool) -> StreamingBashTool {
    let mut bash = StreamingBashTool::default().with_cwd(dir.to_string_lossy().to_string());
    bash.refuse_warned = refuse;
    bash
}

async fn run(tool: &StreamingBashTool, cmd: &str) -> Result<String, String> {
    let ctx = yoagent::types::ToolContext::new("call-1231", "bash");
    match tool
        .execute(serde_json::json!({ "command": cmd }), ctx)
        .await
    {
        Ok(r) => Ok(format!("{:?}", r.content)),
        Err(e) => Err(e.to_string()),
    }
}

#[tokio::test]
async fn a_warned_command_is_refused_with_reason_and_remedy_and_never_runs() {
    let dir = tempfile::tempdir().expect("tempdir");
    let bash = bash_in(dir.path(), true);
    let err = run(&bash, WARNED).await.expect_err("must be refused");
    assert_eq!(
        err,
        "Command needs user confirmation that this run cannot obtain: Recursive \
         permission change: 'chmod -R 777' makes everything world-writable Nobody can \
         answer a confirmation prompt in this run (a prompt given on the command line \
         or on piped stdin, without --yes), so it was not run. Do not retry it in \
         another spelling. To let commands like this run without asking, rerun with \
         --yes."
    );
    assert!(!dir.path().join("RAN").exists(), "the refused command ran");
    // Near-miss: an unwarned command still runs under the same tool.
    run(&bash, "touch OK").await.expect("unwarned command runs");
    assert!(dir.path().join("OK").exists());
}

/// Explicit --yes (with -p or piped stdin): the warned command runs.
#[tokio::test]
async fn without_the_refusal_the_same_warned_command_runs() {
    let dir = tempfile::tempdir().expect("tempdir");
    run(&bash_in(dir.path(), false), WARNED)
        .await
        .expect("runs when not refusing");
    assert!(dir.path().join("RAN").exists());
}

/// A sub-agent under a refusing parent says exactly what the parent says.
#[test]
fn a_child_refuses_with_the_parents_text() {
    let warning = crate::safety::analyze_bash_command(WARNED).expect("fixture is warned");
    assert_eq!(
        child_unattended_refusal(true, WARNED, None),
        Some(unattended_refusal(&warning))
    );
    assert_eq!(child_unattended_refusal(false, WARNED, None), None);
    assert_eq!(child_unattended_refusal(true, "touch OK", None), None);
}

/// #1229: the working folder is the one the bash tool runs in (its pinned
/// `with_cwd`, as spawn workers set it), not the process's. If this ever fails
/// the command runs, and what it deletes is a folder inside this temp dir.
#[tokio::test]
async fn the_pinned_working_folder_by_its_absolute_path_is_refused_unattended() {
    let dir = tempfile::tempdir().expect("tempdir");
    let proj = std::fs::canonicalize(dir.path()).unwrap().join("proj");
    std::fs::create_dir(&proj).unwrap();
    let cmd = format!("rm -rf {}", proj.display());
    let err = run(&bash_in(&proj, true), &cmd).await.expect_err("refused");
    assert!(
        err.contains(&format!(
            "recursive delete targeting the working folder '{}'",
            proj.display()
        )),
        "{err}"
    );
    assert!(proj.exists(), "the refused delete ran");
}

// === #1277: a yoyo started from a confirming session's bash tool ===

async fn marker_seen_by(tool: &StreamingBashTool) -> String {
    run(
        tool,
        "printf 'marker=[%s]' \"${YOYO_PARENT_CONFIRMS-unset}\"",
    )
    .await
    .expect("runs")
}

/// A bash that asks a person marks what it spawns; one that does not ask
/// adds nothing (it passes on whatever this process already has, which is the
/// grandchild case and must stay inherited).
#[tokio::test]
async fn the_marker_is_set_only_by_a_bash_that_asks() {
    assert_eq!(PARENT_CONFIRMS_ENV, "YOYO_PARENT_CONFIRMS");
    let asking = StreamingBashTool::default().with_confirm(|_: &str| true);
    let seen = marker_seen_by(&asking).await;
    assert!(seen.contains("marker=[1]"), "{seen}");
    let inherited = std::env::var(PARENT_CONFIRMS_ENV).unwrap_or_else(|_| "unset".into());
    let seen = marker_seen_by(&StreamingBashTool::default()).await;
    assert!(seen.contains(&format!("marker=[{inherited}]")), "{seen}");
}

#[test]
fn the_marker_reads_set_nonempty_and_not_zero() {
    use std::ffi::OsStr;
    assert!(parent_confirms(Some(OsStr::new("1"))));
    assert!(parent_confirms(Some(OsStr::new("true"))));
    assert!(!parent_confirms(Some(OsStr::new("0"))));
    assert!(!parent_confirms(Some(OsStr::new(""))));
    assert!(!parent_confirms(None));
}

/// Every Run row becomes Refuse under the marker; Ask and Refuse are kept.
#[test]
fn under_a_confirming_parent_nothing_in_the_run_approves() {
    assert_eq!(under_parent(Run, true), Refuse);
    assert_eq!(under_parent(Ask, true), Ask);
    assert_eq!(under_parent(Refuse, true), Refuse);
    // Near-miss: no marker, the table is untouched.
    for p in [Ask, Run, Refuse] {
        assert_eq!(under_parent(p, false), p);
    }
}

#[test]
#[serial]
fn yes_is_dropped_only_under_the_marker_and_print_keeps_its_own() {
    let mut c = parsed(&["--yes", "-p", "clean up"]);
    assert!(!drop_yes_under_parent(&mut c, false), "no marker: kept");
    assert!(c.explicit_yes && c.auto_approve);
    assert!(drop_yes_under_parent(&mut c, true));
    assert!(!c.explicit_yes && !c.auto_approve);
    let mut c = parsed(&["--yes", "--print", "-p", "clean up"]);
    assert!(drop_yes_under_parent(&mut c, true));
    assert!(
        !c.explicit_yes && c.auto_approve,
        "--print still implies its own"
    );
    let mut c = parsed(&["-p", "clean up"]);
    assert!(
        !drop_yes_under_parent(&mut c, true),
        "no --yes: nothing to note"
    );
}

/// The nested remedy must not tell the user to do the thing that no longer works.
#[test]
fn the_nested_refusal_names_the_marker_not_rerun_with_yes() {
    let warning = crate::safety::analyze_bash_command(WARNED).expect("fixture is warned");
    let nested = unattended_refusal_with(&warning, true);
    assert!(nested.contains("YOYO_PARENT_CONFIRMS"), "{nested}");
    assert!(!nested.contains("rerun with --yes"), "{nested}");
    assert_eq!(
        unattended_refusal_with(&warning, false),
        unattended_refusal(&warning)
    );
}
