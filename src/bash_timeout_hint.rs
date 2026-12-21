//! The recovery hint for a bash call killed at its time limit (#1354).
//!
//! Before this, a timed-out call got the generic bash hint ("Check if the
//! command exists, try a simpler version"), which is wrong for a timeout:
//! the command existed and ran, it just needed longer than the cap. On
//! terminal-bench's train-fasttext (2026-12-21) four calls hit the 600 s
//! clamp in a row (`timeout 2400 python exp.py`, `sleep 560`) and nothing told
//! the model to background the job. A user running a long build or test
//! suite hits the same wall.
//!
//! The hint keys on the text `tools::timed_out_message` produces, through the
//! shared [`crate::tools::TIMED_OUT_PREFIX`], never a retyped copy. It tells
//! the model to REDIRECT the background job's output to a file: since yoagent
//! 0.25 a bash call returns when bash exits, and a background job still
//! holding the call's output is left running with that output discarded.

use crate::tools::{BASH_TIMEOUT_MAX_SECS, TIMED_OUT_PREFIX};

/// The limit a timed-out bash error names, or `None` when `err` is not a
/// bash timeout. Accepts the raw message and `ToolError::Failed`'s Display
/// form (identical today; the strip keeps it so if yoagent adds a prefix).
pub(crate) fn timed_out_secs(err: &str) -> Option<u64> {
    let display_prefix = yoagent::types::ToolError::Failed(String::new()).to_string();
    let err = err.trim_start();
    let err = err.strip_prefix(display_prefix.as_str()).unwrap_or(err);
    let rest = err.strip_prefix(TIMED_OUT_PREFIX)?;
    let unit = rest.trim_start_matches(|c: char| c.is_ascii_digit());
    let digits = rest.strip_suffix(unit)?;
    if digits.is_empty() || !unit.starts_with('s') {
        return None;
    }
    digits.parse().ok()
}

/// The hint for a timed-out bash call, or `None` for any other error (which
/// keeps `prompt_retry::tool_recovery_hint`'s generic advice).
pub(crate) fn bash_timeout_hint(err: &str) -> Option<String> {
    let secs = timed_out_secs(err)?;
    let raise = if secs < BASH_TIMEOUT_MAX_SECS {
        format!(" If it needs only a little longer, pass a larger `timeout` (max {BASH_TIMEOUT_MAX_SECS})."
        )
    } else {
        String::new()
    };
    Some(format!(
        "The command did not fail: it was killed at the {secs}s time limit, and running it \
         the same way will time out again.{raise} For a job that needs longer, start it in the \
         background with its output in a file (`nohup CMD > /tmp/job.log 2>&1 & echo $!`; \
         without the redirect its output is lost), then poll with short calls \
         (`tail -n 20 /tmp/job.log`, `kill -0 PID`) instead of sleeping up to the limit."
    ))
}

/// The recovery hint for `tool_name`'s failure `err` at `attempt`: the
/// timeout hint for a timed-out bash call on every attempt (escalating to
/// "try a simpler command" is just as wrong the second time), otherwise
/// `prompt_retry::tool_recovery_hint` unchanged.
pub(crate) fn recovery_hint_for(tool_name: &str, attempt: u32, err: &str) -> String {
    if tool_name == "bash" {
        if let Some(hint) = bash_timeout_hint(err) {
            return hint;
        }
    }
    crate::prompt_retry::tool_recovery_hint(tool_name, attempt).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prompt_retry::tool_recovery_hint;
    use crate::tools::timed_out_message;

    #[test]
    fn timed_out_bash_gets_the_timeout_hint_on_every_attempt() {
        // Built by the real producer, never typed.
        for err in [
            timed_out_message(600, ""),
            timed_out_message(600, "epoch 1/40\nepoch 2/40"),
            yoagent::types::ToolError::Failed(timed_out_message(600, "x")).to_string(),
        ] {
            for attempt in [1, 2, 3] {
                let hint = recovery_hint_for("bash", attempt, &err);
                assert!(hint.contains("killed at the 600s time limit"), "{hint}");
                assert!(hint.contains("> /tmp/job.log 2>&1 &"), "{hint}");
                assert!(hint.contains("kill -0 PID"), "{hint}");
                assert!(!hint.contains("Check if the command exists"), "{hint}");
                assert!(!hint.contains("Try a simpler command"), "{hint}");
                // At the cap, raising `timeout` is no help: don't offer it.
                assert!(!hint.contains("larger `timeout`"), "{hint}");
            }
        }
    }

    #[test]
    fn a_limit_below_the_cap_also_offers_a_larger_timeout() {
        let hint = recovery_hint_for("bash", 1, &timed_out_message(120, ""));
        assert!(hint.contains("killed at the 120s time limit"), "{hint}");
        assert!(hint.contains("pass a larger `timeout` (max 600)"), "{hint}");
    }

    #[test]
    fn ordinary_bash_failures_keep_the_old_hints() {
        // Near-misses: not timeouts, so the old text, byte for byte.
        for err in [
            "bash: frobnicate: command not found",
            "Missing 'command' parameter",
            "Failed to wait: No child processes",
            "the build said: Command timed out after 600s", // not at the start
            "Command timed out after soon",                 // no number
            "Command timed out after 600 seconds",          // no `s` unit right after
        ] {
            assert_eq!(timed_out_secs(err), None, "{err:?}");
            for attempt in [1, 2] {
                assert_eq!(
                    recovery_hint_for("bash", attempt, err),
                    tool_recovery_hint("bash", attempt),
                    "{err:?}"
                );
            }
        }
        assert!(recovery_hint_for("bash", 1, "command not found")
            .starts_with("The shell command failed. Check if the command exists"));
    }

    #[test]
    fn other_tools_never_get_the_timeout_hint() {
        let err = timed_out_message(600, "");
        for tool in ["sub_agent", "read_file", "web_search"] {
            assert_eq!(
                recovery_hint_for(tool, 1, &err),
                tool_recovery_hint(tool, 1)
            );
        }
    }
}

#[cfg(all(test, unix))]
mod emission_tests {
    use crate::tool_wrappers::{with_recovery_hints, ToolFailureTracker};
    use crate::tools::StreamingBashTool;
    use std::time::Duration;

    /// What the model receives: a real timeout through the real wrapper.
    #[tokio::test]
    async fn a_real_timeout_reaches_the_model_with_the_timeout_hint() {
        let tracker = ToolFailureTracker::new();
        let bash = StreamingBashTool {
            timeout: Duration::from_millis(300),
            ..Default::default()
        };
        let tool = with_recovery_hints(Box::new(bash), &tracker);
        let ctx = yoagent::types::ToolContext::new("call-1354", "bash");
        let err = tool
            .execute(serde_json::json!({ "command": "sleep 30" }), ctx)
            .await
            .expect_err("times out")
            .to_string();
        assert!(err.starts_with("Command timed out after 0s"), "{err}");
        assert!(
            err.contains("💡 Recovery hint: The command did not fail"),
            "{err}"
        );
        assert!(!err.contains("Check if the command exists"), "{err}");
    }

    /// Near-miss through the same wrapper: an ordinary failure keeps the old hint.
    #[tokio::test]
    async fn an_ordinary_bash_error_keeps_the_old_hint() {
        let tracker = ToolFailureTracker::new();
        let tool = with_recovery_hints(Box::new(StreamingBashTool::default()), &tracker);
        let ctx = yoagent::types::ToolContext::new("call-1354b", "bash");
        let err = tool
            .execute(serde_json::json!({}), ctx)
            .await
            .expect_err("missing command")
            .to_string();
        assert!(err.contains("Check if the command exists"), "{err}");
        assert!(!err.contains("time limit"), "{err}");
    }
}
