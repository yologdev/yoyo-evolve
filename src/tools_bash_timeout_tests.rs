//! A timed-out bash call returns what the command printed before the timeout,
//! not only "timed out" — matching yoagent 0.25.15's own bash tool
//! (`"Command timed out after {}s. Output so far:\n{}"`). It stays an error,
//! so the timeout is still loud; a silent command keeps today's exact string.
//! Split out of `src/tools.rs` for the module-size gate.
#![cfg(unix)]

use crate::tools::{
    over_limit_timeout_note, timed_out_error, timed_out_message, StreamingBashTool,
    BASH_TIMEOUT_MAX_SECS,
};
use std::time::Duration;
use yoagent::types::{AgentTool, Content};

fn ctx() -> yoagent::types::ToolContext {
    yoagent::types::ToolContext::new("call-bash-timeout", "bash")
}

fn tool(timeout_ms: u64) -> StreamingBashTool {
    StreamingBashTool {
        timeout: Duration::from_millis(timeout_ms),
        ..Default::default()
    }
}

async fn timeout_error(tool: StreamingBashTool, command: &str) -> String {
    let params = serde_json::json!({ "command": command });
    match tool.execute(params, ctx()).await {
        Err(e) => e.to_string(),
        Ok(r) => panic!("expected a timeout error, got success: {:?}", r.content),
    }
}

#[tokio::test]
async fn timed_out_command_reports_the_output_it_printed_so_far() {
    let err = timeout_error(tool(400), "echo started; sleep 30").await;
    assert!(err.contains("timed out after"), "still a timeout: {err}");
    assert!(err.contains("Output so far:"), "header present: {err}");
    assert!(err.contains("started"), "partial output kept: {err}");
}

#[tokio::test]
async fn silent_timed_out_command_keeps_the_exact_old_string() {
    let err = timeout_error(tool(200), "sleep 30").await;
    // `ToolError::Failed`'s Display prefix, then today's message byte-for-byte:
    // no empty "Output so far:" header when nothing was printed.
    let expected =
        yoagent::types::ToolError::Failed("Command timed out after 0s".into()).to_string();
    assert_eq!(err, expected);
}

#[tokio::test]
async fn finished_command_is_unchanged() {
    let params = serde_json::json!({ "command": "echo hi" });
    let r = tool(10_000)
        .execute(params, ctx())
        .await
        .expect("echo succeeds");
    match &r.content[0] {
        Content::Text { text } => assert_eq!(text, "Exit code: 0\nhi"),
        other => panic!("expected text, got {other:?}"),
    }
}

#[tokio::test]
async fn oversized_partial_output_goes_through_the_shared_cap() {
    let t = StreamingBashTool {
        timeout: Duration::from_millis(600),
        max_output_bytes: 100,
        ..Default::default()
    };
    let err = timeout_error(
        t,
        "for i in $(seq 1 100); do echo \"line number $i of the output\"; done; sleep 30",
    )
    .await;
    assert!(err.contains("Output so far:"), "{err}");
    assert!(
        err.contains("... (output truncated: ") && err.contains(" bytes omitted) ..."),
        "capped by the reader: {err}"
    );
    // Head + tail (#1159): the newest line is kept, the middle is dropped.
    assert!(
        err.contains("line number 100 of the output"),
        "tail kept: {err}"
    );
    assert!(!err.contains("line number 50 "), "middle dropped: {err}");
    assert!(
        err.len() < 400,
        "partial was capped, got {} bytes",
        err.len()
    );
}

#[test]
fn timed_out_message_table() {
    assert_eq!(timed_out_message(5, ""), "Command timed out after 5s");
    assert_eq!(
        timed_out_message(5, "a\nb"),
        "Command timed out after 5s. Output so far:\na\nb"
    );
    // Multi-byte output passes through whole (no byte slicing here; the cap lives in the reader).
    assert_eq!(
        timed_out_message(1, "✓ done"),
        "Command timed out after 1s. Output so far:\n✓ done"
    );
}

// ---- #1428: a timeout above the limit is said, not cut silently ----

async fn result_text(params: serde_json::Value) -> String {
    let r = StreamingBashTool::default()
        .execute(params, ctx())
        .await
        .expect("a fast command succeeds");
    match &r.content[0] {
        Content::Text { text } => text.clone(),
        other => panic!("expected text, got {other:?}"),
    }
}

#[test]
fn over_limit_note_names_the_asked_and_the_applied_value() {
    assert_eq!(
        BASH_TIMEOUT_MAX_SECS, 600,
        "the rows below are written for 600"
    );
    assert_eq!(
        over_limit_timeout_note(1800).as_deref(),
        Some("note: timeout 1800 s was above the 600 s limit; this command ran with 600 s.")
    );
    assert!(over_limit_timeout_note(601).is_some(), "one over is over");
    // At or under the limit: nothing is said, because nothing was cut.
    for asked in [0, 1, 30, 599, 600] {
        assert_eq!(over_limit_timeout_note(asked), None, "asked {asked}");
    }
}

#[tokio::test]
async fn bash_result_says_when_its_timeout_was_cut() {
    let text = result_text(serde_json::json!({"command": "echo ran", "timeout": 1800})).await;
    assert!(
        text.starts_with(
            "note: timeout 1800 s was above the 600 s limit; this command ran with 600 s.\nExit code: 0\n"
        ),
        "{text}"
    );
    assert!(text.contains("ran"), "the command still ran: {text}");
}

/// Under the limit the result is byte-identical to before #1428.
#[tokio::test]
async fn bash_result_under_the_limit_is_unchanged() {
    for params in [
        serde_json::json!({"command": "echo ran", "timeout": 30}),
        serde_json::json!({"command": "echo ran", "timeout": 600}),
        serde_json::json!({"command": "echo ran"}),
    ] {
        let text = result_text(params.clone()).await;
        assert_eq!(text, "Exit code: 0\nran", "{params}");
    }
}

#[test]
fn timed_out_error_names_both_values_and_keeps_the_hint_parseable() {
    let note = over_limit_timeout_note(2400);
    let err = timed_out_error(600, "epoch 3/40", note.as_deref());
    assert_eq!(
        err,
        "Command timed out after 600s. Output so far:\nepoch 3/40\n\
         note: timeout 2400 s was above the 600 s limit; this command ran with 600 s."
    );
    // The recovery hint still recognises it as a timeout at 600s.
    assert_eq!(crate::bash_timeout_hint::timed_out_secs(&err), Some(600));
    // No note: exactly the old message.
    assert_eq!(timed_out_error(5, "", None), timed_out_message(5, ""));
}
