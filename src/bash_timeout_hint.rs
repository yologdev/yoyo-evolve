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
///
/// `background_available` says the model can start the job with bash's
/// `run_in_background` and ask about it with `bash_job` (#1428): the hint then
/// names that route. Without it (sub-agents, `--lite`, `bash_job` disallowed)
/// the hint keeps the shell route, `nohup` with the output in a file.
pub(crate) fn bash_timeout_hint(err: &str, background_available: bool) -> Option<String> {
    let secs = timed_out_secs(err)?;
    let raise = if secs < BASH_TIMEOUT_MAX_SECS {
        format!(" If it needs only a little longer, pass a larger `timeout` (max {BASH_TIMEOUT_MAX_SECS})."
        )
    } else {
        String::new()
    };
    if background_available {
        return Some(format!(
            "The command did not fail: it was killed at the {secs}s time limit, and running it \
             the same way will time out again.{raise} For a job that needs longer, run the same \
             command with bash's `run_in_background: true`: it returns at once with a job id, no \
             time limit applies, and its output is kept. Then call `bash_job` with \
             `{{\"action\":\"wait\",\"id\":N,\"timeout_secs\":S}}` (returns as soon as the job \
             ends, or after S seconds) or `status` to look without waiting, and `kill` to stop \
             it; when the job ends the report gives its exit code or the signal that killed it."
        ));
    }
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
pub(crate) fn recovery_hint_for(
    tool_name: &str,
    attempt: u32,
    err: &str,
    background_available: bool,
) -> String {
    if tool_name == "bash" {
        if let Some(hint) = bash_timeout_hint(err, background_available) {
            return hint;
        }
    }
    crate::prompt_retry::tool_recovery_hint(tool_name, attempt).to_string()
}

/// Whether a bash tool's schema, as the model is shown it, offers
/// `run_in_background`. `StreamingBashTool` adds it only when it has a job
/// tracker, and `tools::build_tools_with_jobs` registers `bash_job` from that
/// same tracker, so this is the hint's test for "the model can call it".
pub(crate) fn schema_offers_background(schema: &serde_json::Value) -> bool {
    schema
        .get("properties")
        .and_then(|p| p.get("run_in_background"))
        .is_some()
}

/// Whether the main agent's tools include background jobs, recorded where
/// `AgentConfig::configure_agent` builds them. Read only by the retry
/// prompts (`prompt_retry::build_auto_retry_prompt`, `/retry`), which serve
/// the main agent and have no tool to look at; the tool-result hint reads
/// the tool's own schema instead, so a sub-agent's bash never reads this.
static MAIN_AGENT_BACKGROUND: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

pub(crate) fn record_main_agent_background(available: bool) {
    MAIN_AGENT_BACKGROUND.store(available, std::sync::atomic::Ordering::Relaxed);
}

pub(crate) fn main_agent_background() -> bool {
    MAIN_AGENT_BACKGROUND.load(std::sync::atomic::Ordering::Relaxed)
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
                for background in [false, true] {
                    let hint = recovery_hint_for("bash", attempt, &err, background);
                    assert!(hint.contains("killed at the 600s time limit"), "{hint}");
                    assert!(!hint.contains("Check if the command exists"), "{hint}");
                    assert!(!hint.contains("Try a simpler command"), "{hint}");
                    // At the cap, raising `timeout` is no help: don't offer it.
                    assert!(!hint.contains("larger `timeout`"), "{hint}");
                }
            }
        }
    }

    #[test]
    fn with_background_jobs_the_hint_names_run_in_background_and_bash_job_not_nohup() {
        for secs in [600, 120] {
            let hint = recovery_hint_for("bash", 1, &timed_out_message(secs, ""), true);
            assert!(hint.contains("`run_in_background: true`"), "{hint}");
            assert!(hint.contains("`bash_job`"), "{hint}");
            assert!(
                hint.contains(r#"{"action":"wait","id":N,"timeout_secs":S}"#),
                "{hint}"
            );
            assert!(hint.contains("`status`"), "{hint}");
            assert!(hint.contains("exit code or the signal"), "{hint}");
            assert!(!hint.contains("nohup"), "{hint}");
            assert!(!hint.contains("/tmp/job.log"), "{hint}");
            assert!(!hint.contains("kill -0"), "{hint}");
        }
    }

    #[test]
    fn without_background_jobs_the_hint_keeps_the_nohup_route_byte_for_byte() {
        // The Day-296 text, unchanged: the route for a bash with no tracker.
        let hint = recovery_hint_for("bash", 1, &timed_out_message(600, ""), false);
        assert_eq!(
            hint,
            "The command did not fail: it was killed at the 600s time limit, and running it \
             the same way will time out again. For a job that needs longer, start it in the \
             background with its output in a file (`nohup CMD > /tmp/job.log 2>&1 & echo $!`; \
             without the redirect its output is lost), then poll with short calls \
             (`tail -n 20 /tmp/job.log`, `kill -0 PID`) instead of sleeping up to the limit."
        );
        assert!(!hint.contains("bash_job"), "{hint}");
        assert!(!hint.contains("run_in_background"), "{hint}");
    }

    #[test]
    fn a_limit_below_the_cap_also_offers_a_larger_timeout() {
        for background in [false, true] {
            let hint = recovery_hint_for("bash", 1, &timed_out_message(120, ""), background);
            assert!(hint.contains("killed at the 120s time limit"), "{hint}");
            assert!(hint.contains("pass a larger `timeout` (max 600)"), "{hint}");
        }
    }

    #[test]
    fn the_schema_test_keys_on_the_run_in_background_property() {
        use yoagent::types::AgentTool;
        let plain = crate::tools::StreamingBashTool::default();
        assert!(!schema_offers_background(&plain.parameters_schema()));
        let with_jobs = crate::tools::StreamingBashTool {
            bg_jobs: Some(crate::commands_bg::BackgroundJobTracker::new()),
            ..Default::default()
        };
        assert!(schema_offers_background(&with_jobs.parameters_schema()));
        // Near-miss: the word elsewhere in the schema is not the property.
        let near = serde_json::json!({
            "properties": { "command": { "description": "run_in_background" } }
        });
        assert!(!schema_offers_background(&near));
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
                for background in [false, true] {
                    assert_eq!(
                        recovery_hint_for("bash", attempt, err, background),
                        tool_recovery_hint("bash", attempt),
                        "{err:?}"
                    );
                }
            }
        }
        assert!(recovery_hint_for("bash", 1, "command not found", true)
            .starts_with("The shell command failed. Check if the command exists"));
    }

    #[test]
    fn other_tools_never_get_the_timeout_hint() {
        let err = timed_out_message(600, "");
        for tool in ["sub_agent", "read_file", "web_search"] {
            assert_eq!(
                recovery_hint_for(tool, 1, &err, true),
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

    /// #1428, the whole door: the tool set the main agent gets (with a job
    /// tracker) and the one a sub-agent gets (without). A real 1 s timeout
    /// through each set's own bash, with every wrapper the build applies.
    #[tokio::test]
    async fn a_real_timeout_names_bash_job_only_where_bash_job_is_registered() {
        use std::sync::Arc;
        let perms = crate::cli::PermissionConfig::default();
        let dirs = crate::cli::DirectoryRestrictions::default();
        let hooks = Arc::new(crate::hooks::HookRegistry::new());
        let with_jobs = crate::tools::build_tools_with_jobs(
            true,
            &perms,
            &dirs,
            10_000,
            &hooks,
            None,
            Some(crate::commands_bg::BackgroundJobTracker::new()),
        );
        let without =
            crate::tools::build_tools_with_hooks(true, &perms, &dirs, 10_000, &hooks, None);
        for (tools, available) in [(with_jobs, true), (without, false)] {
            let registered = tools
                .iter()
                .any(|t| t.name() == crate::tools::BASH_JOB_TOOL_NAME);
            assert_eq!(registered, available, "bash_job registered");
            let bash = tools.iter().find(|t| t.name() == "bash").expect("bash");
            let ctx = yoagent::types::ToolContext::new("call-1428", "bash");
            // `sleep 29`, not 30: with a tracker a blind `sleep` of 30 s or
            // more is refused before it runs (#1429, tools/blind_sleep.rs).
            let err = bash
                .execute(
                    serde_json::json!({ "command": "sleep 29", "timeout": 1 }),
                    ctx,
                )
                .await
                .expect_err("times out")
                .to_string();
            assert!(err.contains("killed at the 1s time limit"), "{err}");
            assert_eq!(err.contains("bash_job"), available, "{err}");
            assert_eq!(err.contains("run_in_background"), available, "{err}");
            assert_eq!(err.contains("nohup"), !available, "{err}");
        }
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
