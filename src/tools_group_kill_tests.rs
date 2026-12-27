//! `StreamingBashTool` kills the command's whole process group on timeout and
//! cancel, not just `bash` (same defect as yologdev/yoagent#277, fixed in
//! yoagent 0.25.2's `BashTool`). Unix-only: off Unix the group guard is a
//! no-op. Each test uses a unique sleep argument so parallel tests cannot see
//! each other's processes. Split out of `src/tools.rs` for the module-size gate.
#![cfg(unix)]

use crate::tools::StreamingBashTool;
use std::time::Duration;
use yoagent::types::AgentTool;

fn ctx() -> yoagent::types::ToolContext {
    yoagent::types::ToolContext::new("call-group-kill", "bash")
}

/// Is any process whose command line contains `needle` still alive?
/// Polls up to ~2s so a group that is dying is not reported as alive.
async fn survivor_alive(needle: &str) -> bool {
    for _ in 0..20 {
        let out = std::process::Command::new("pgrep")
            .arg("-f")
            .arg(needle)
            .output()
            .expect("pgrep runs");
        if out.stdout.is_empty() {
            return false;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    true
}

/// Clean up after a test whose assertion failed, so a red run does not
/// leave a 77-second sleep behind.
fn reap(needle: &str) {
    let _ = std::process::Command::new("pkill")
        .arg("-f")
        .arg(needle)
        .status();
}

#[tokio::test]
async fn test_streaming_bash_timeout_kills_pipeline_stage() {
    // Unique per test so parallel tests cannot see each other's sleeps.
    let needle = "sleep 77.4101";
    let tool = StreamingBashTool::default();
    let params = serde_json::json!({
        "command": format!("{needle} | cat; echo done"),
        "timeout": 1
    });
    let result = tool.execute(params, ctx()).await;
    assert!(
        result
            .as_ref()
            .is_err_and(|e| e.to_string().contains("timed out")),
        "expected a timeout, got {result:?}"
    );
    let alive = survivor_alive(needle).await;
    reap(needle);
    assert!(
        !alive,
        "`{needle}` survived the timeout: only `bash` was killed, not its group"
    );
}

#[tokio::test]
async fn test_streaming_bash_cancel_kills_background_job() {
    let needle = "sleep 77.4102";
    let tool = StreamingBashTool::default();
    let params = serde_json::json!({ "command": format!("{needle} & wait") });
    let ctx = ctx();
    let cancel = ctx.cancel.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(500)).await;
        cancel.cancel();
    });
    let result = tool.execute(params, ctx).await;
    assert!(
        matches!(result, Err(yoagent::types::ToolError::Cancelled)),
        "expected Cancelled, got {result:?}"
    );
    let alive = survivor_alive(needle).await;
    reap(needle);
    assert!(
        !alive,
        "`{needle}` survived the cancel: only `bash` was killed, not its group"
    );
}

/// Near-miss: a command that FINISHES on its own is never group-killed,
/// so a job it deliberately detached keeps running (the same rule as
/// yoagent 0.25.2's `GroupKill::disarm`). Only timeout/cancel kill.
#[tokio::test]
async fn test_streaming_bash_normal_exit_leaves_detached_job_running() {
    let needle = "sleep 77.4103";
    let tool = StreamingBashTool::default();
    let params = serde_json::json!({
        "command": format!("{needle} >/dev/null 2>&1 & echo started")
    });
    let result = tool.execute(params, ctx()).await.unwrap();
    match &result.content[0] {
        yoagent::types::Content::Text { text } => {
            assert_eq!(text, "Exit code: 0\nstarted");
        }
        _ => panic!("Expected text content"),
    }
    let out = std::process::Command::new("pgrep")
        .arg("-f")
        .arg(needle)
        .output()
        .expect("pgrep runs");
    reap(needle);
    assert!(
        !out.stdout.is_empty(),
        "a detached job of a command that exited normally must not be killed"
    );
}

/// In its own process group, `bash` must NOT inherit yoyo's terminal stdin:
/// a background group reading the tty gets SIGTTIN and freezes until the
/// timeout. So stdin is null — a reader sees EOF at once and the command
/// finishes (yoagent 0.25.2 pairs `process_group(0)` with `Stdio::null()`).
#[tokio::test]
async fn test_streaming_bash_stdin_is_null_so_readers_get_eof() {
    let tool = StreamingBashTool::default();
    let params = serde_json::json!({
        "command": "if read -r x; then echo got-input; else echo eof; fi",
        "timeout": 5
    });
    let result = tool.execute(params, ctx()).await.unwrap();
    match &result.content[0] {
        yoagent::types::Content::Text { text } => assert_eq!(text, "Exit code: 0\neof"),
        _ => panic!("Expected text content"),
    }
    #[cfg(target_os = "linux")]
    {
        let params = serde_json::json!({ "command": "readlink /proc/$$/fd/0" });
        let result = tool.execute(params, ctx()).await.unwrap();
        match &result.content[0] {
            yoagent::types::Content::Text { text } => {
                assert_eq!(text, "Exit code: 0\n/dev/null")
            }
            _ => panic!("Expected text content"),
        }
    }
}

// ---------------------------------------------------------------------------
// #1049: a backgrounded grandchild that keeps the output pipe open must not
// keep the tool (or `yoyo -p`) waiting on it once `bash` has exited.
// ---------------------------------------------------------------------------

fn text_of(result: &yoagent::types::ToolResult) -> &str {
    match &result.content[0] {
        yoagent::types::Content::Text { text } => text,
        _ => panic!("Expected text content"),
    }
}

/// The #1049 shape: `(sleep &) ; echo hi`. The tool returns promptly with
/// `hi`, and the deliberately backgrounded job is NOT killed (disarm rule).
#[tokio::test]
async fn test_streaming_bash_pipe_holding_orphan_returns_promptly_and_survives() {
    let needle = "sleep 20.4104";
    let tool = StreamingBashTool::default();
    let params = serde_json::json!({ "command": format!("({needle} &) ; echo hi") });
    let started = std::time::Instant::now();
    let result = tool.execute(params, ctx()).await;
    let elapsed = started.elapsed();
    let alive = std::process::Command::new("pgrep")
        .arg("-f")
        .arg(needle)
        .output()
        .expect("pgrep runs");
    reap(needle);
    let result = result.unwrap();
    assert_eq!(text_of(&result), "Exit code: 0\nhi");
    assert!(
        elapsed < Duration::from_secs(10),
        "tool waited {elapsed:?} on an orphan holding its pipe"
    );
    assert!(
        !alive.stdout.is_empty(),
        "a job the command deliberately backgrounded must not be killed"
    );
}

/// The mechanism #1049 turned on: after the 2s grace, the reader must let go
/// of the pipe rather than be detached and keep reading it for as long as the
/// orphan lives. Probe: the orphan writes AFTER the tool returned. With our
/// read end closed, that write fails (EPIPE/SIGPIPE) and the marker is never
/// touched; with a detached reader still draining, it succeeds.
#[tokio::test]
async fn test_streaming_bash_releases_pipe_after_grace_so_late_writes_fail() {
    let dir = tempfile::tempdir().expect("tempdir");
    let marker = dir.path().join("late-write-succeeded");
    let tool = StreamingBashTool::default();
    let params = serde_json::json!({
        "command": format!(
            "(sleep 4.4105; echo late && touch '{}') & echo hi",
            marker.display()
        )
    });
    let result = tool.execute(params, ctx()).await.unwrap();
    assert_eq!(text_of(&result), "Exit code: 0\nhi");
    // The orphan writes ~4s after start; the tool returned at ~2s.
    tokio::time::sleep(Duration::from_millis(3500)).await;
    reap("sleep 4.4105");
    assert!(
        !marker.exists(),
        "the orphan's write after the tool returned succeeded: a detached \
         reader is still holding the pipe (#1049)"
    );
}

/// Near-miss: an orphan with its output redirected never held the pipe, so
/// it returned promptly before the fix too. Pinned byte-for-byte.
#[tokio::test]
async fn test_streaming_bash_redirected_orphan_returns_promptly() {
    let needle = "sleep 20.4106";
    let tool = StreamingBashTool::default();
    let params = serde_json::json!({
        "command": format!("({needle} >/dev/null 2>&1 &) ; echo hi")
    });
    let started = std::time::Instant::now();
    let result = tool.execute(params, ctx()).await;
    let elapsed = started.elapsed();
    reap(needle);
    assert_eq!(text_of(&result.unwrap()), "Exit code: 0\nhi");
    assert!(elapsed < Duration::from_secs(10), "took {elapsed:?}");
}

/// Near-miss: output that arrives slowly, from a tree that all exits, is
/// never cut — the abort only fires on the post-exit grace timeout.
#[tokio::test]
async fn test_streaming_bash_slow_output_before_exit_is_kept() {
    let tool = StreamingBashTool::default();
    let params = serde_json::json!({ "command": "echo a; sleep 1; echo b" });
    let result = tool.execute(params, ctx()).await.unwrap();
    // This command takes over a second, so since #1429 it carries a wall
    // time line; the output is still whole and still after the header.
    let text = text_of(&result);
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 4, "{text:?}");
    assert_eq!(lines[0], "Exit code: 0", "{text:?}");
    wall_time_secs(lines[1]);
    assert_eq!(&lines[2..], ["a", "b"], "{text:?}");
}

/// The number on a `Wall time: X.Xs` line; panics unless the line has
/// exactly that shape (one decimal, seconds suffix).
fn wall_time_secs(line: &str) -> f64 {
    let num = line
        .strip_prefix("Wall time: ")
        .and_then(|rest| rest.strip_suffix('s'))
        .unwrap_or_else(|| panic!("not a wall time line: {line:?}"));
    let (_, decimals) = num
        .split_once('.')
        .unwrap_or_else(|| panic!("no decimal point: {line:?}"));
    assert_eq!(decimals.len(), 1, "one decimal: {line:?}");
    num.parse()
        .unwrap_or_else(|e| panic!("not a number ({e}): {line:?}"))
}

/// #1429: the model is told how long a command took once it takes a second
/// or more, on the line after the exit code, before the output. Without it
/// the model's only clock was wrapping its own command in `date +%s.%N`.
#[tokio::test]
async fn test_streaming_bash_slow_command_reports_wall_time() {
    let tool = StreamingBashTool::default();
    let params = serde_json::json!({ "command": "sleep 1.2; echo hi" });
    let result = tool.execute(params, ctx()).await.unwrap();
    let text = text_of(&result);
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 3, "{text:?}");
    assert_eq!(lines[0], "Exit code: 0", "{text:?}");
    let secs = wall_time_secs(lines[1]);
    assert!((1.2..30.0).contains(&secs), "{text:?}");
    assert_eq!(lines[2], "hi", "{text:?}");
}

/// #1429: a failing slow command carries it too (the cost of a failed
/// rerun is exactly what the model needs to weigh).
#[tokio::test]
async fn test_streaming_bash_slow_failure_reports_wall_time() {
    let tool = StreamingBashTool::default();
    let params = serde_json::json!({ "command": "sleep 1.1; echo no >&2; exit 3" });
    let result = tool.execute(params, ctx()).await.unwrap();
    let text = text_of(&result);
    assert!(text.starts_with("Exit code: 3\nWall time: "), "{text:?}");
    assert!(text.ends_with("\nno"), "{text:?}");
}

/// Near-miss for #1429: an instant command keeps the header byte-identical
/// to before, so the line is noise-free where the cost is nothing.
#[tokio::test]
async fn test_streaming_bash_instant_command_has_no_wall_time() {
    let tool = StreamingBashTool::default();
    let params = serde_json::json!({ "command": "echo hi" });
    let result = tool.execute(params, ctx()).await.unwrap();
    assert_eq!(text_of(&result), "Exit code: 0\nhi");
}

/// Near-miss: an orphan's output that lands INSIDE the 2s post-exit grace is
/// still read and kept; only what would arrive after the grace is dropped.
#[tokio::test]
async fn test_streaming_bash_orphan_output_within_grace_is_kept() {
    let tool = StreamingBashTool::default();
    let params = serde_json::json!({ "command": "(sleep 0.5; echo late) & echo hi" });
    let result = tool.execute(params, ctx()).await.unwrap();
    assert_eq!(text_of(&result), "Exit code: 0\nhi\nlate");
}
