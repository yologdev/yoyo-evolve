//! The model's background jobs (#1428). `bash` with `run_in_background: true`
//! starts a command on the session's `BackgroundJobTracker` (the same one
//! `/bg` uses) and returns at once with a job id; `bash_job` asks about,
//! waits for, or stops a job. Starting stays on `bash` on purpose: every
//! safety, permission, deny and hook wrapper keys on the tool name `bash`, so
//! a background command is judged exactly like a foreground one. `bash_job`
//! runs no command of its own and reaches only jobs this tracker started.
//! Design and limits: docs/architecture/src/tools/bg_job_tool.rs.md.

use std::time::{Duration, Instant};

use yoagent::types::{AgentTool, Content, ToolContext, ToolError, ToolResult};

use super::StreamingBashTool;
use crate::commands_bg::{job_end_text, tail_lines, BackgroundJobTracker, JobSnapshot};

/// The tool's name; also listed in `agent_builder::BUILTIN_TOOL_NAMES`.
pub(crate) const BASH_JOB_TOOL_NAME: &str = "bash_job";
/// How much output `status`/`wait`/`kill` show: the last lines, then a byte cap.
const TAIL_LINE_COUNT: usize = 50;
const TAIL_BYTES: usize = 4096;
/// `wait` with no `timeout_secs`.
const DEFAULT_WAIT_SECS: u64 = 30;
/// How often `wait` looks at the job; it returns at the first look after it ends.
const WAIT_POLL: Duration = Duration::from_millis(200);

/// The refusal when this bash has no tracker (sub-agents, `--lite`, or
/// `bash_job` disabled): the parameter is not even in its schema there.
pub(crate) const NO_BACKGROUND_REFUSAL: &str = "Background jobs are not available here: only the main agent and sub_agent children have them, and not when the bash_job tool is disabled (--lite, --disallowed-tools). Run the command in the foreground, with a timeout of at most 600 seconds.";

/// What a `sub_agent` child is told about its jobs (#1431). Children told
/// "you will be notified" stop early and orphan their jobs, so it promises
/// nothing: the child waits, and its jobs end when it returns.
pub(crate) const CHILD_JOB_RULE: &str =
    "You are not notified when a job ends: call `bash_job` with action `wait` before your final answer; jobs are stopped when you return.";

/// bash's description in a `sub_agent` child that has a tracker (#1431).
pub(super) const CHILD_BASH_DESCRIPTION: &str = "Execute a bash command and return stdout/stderr. Use for running scripts, installing packages, checking system state, etc. Supports an optional timeout parameter (in seconds) for long-running commands. A command is killed at its timeout, so start a longer job with `run_in_background: true` and check on it with the bash_job tool: `wait` with `timeout_secs` returns as soon as the job ends, `status` looks without waiting, and both show its exit code or killing signal and the end of its output. If the job already finished or failed, stop waiting and act on that. You are not notified when a job ends: call `bash_job` with action `wait` before your final answer; jobs are stopped when you return. Watch for failure as well as success.";

/// The `run_in_background` entry of bash's schema, present only with a tracker.
pub(super) fn run_in_background_schema(child: bool) -> serde_json::Value {
    let end = match child {
        true => CHILD_JOB_RULE,
        false => "Every job still running is stopped when the session ends.",
    };
    serde_json::json!({
        "type": "boolean",
        "description": format!("Start the command as a background job and return at once with its job id; no timeout applies. Use the bash_job tool to check on it, wait for it to end, or stop it. {end}")
    })
}

/// bash's `run_in_background` branch, called after every check a foreground
/// command passes (deny lists, safety analysis, confirmation).
pub(super) fn start_in_background(
    bash: &StreamingBashTool,
    command: &str,
    params: &serde_json::Value,
) -> Result<ToolResult, ToolError> {
    let Some(tracker) = &bash.bg_jobs else {
        return Err(ToolError::Failed(NO_BACKGROUND_REFUSAL.into()));
    };
    let mut extra_env = Vec::new();
    // Same mark the foreground run sets (#1277): this bash asks a person.
    if bash.confirm_fn.is_some() {
        extra_env.push((
            crate::warned_policy::PARENT_CONFIRMS_ENV.to_string(),
            "1".to_string(),
        ));
    }
    let id = tracker.launch_bash(
        command,
        bash.cwd.clone(),
        extra_env,
        bash.scrub_vars.clone(),
    );
    let ends = match bash.bg_child {
        true => "when you return your final answer",
        false => "when the session ends",
    };
    let mut text = format!(
        "Started background job {id}: {command}\n\
         It keeps running after this call and is stopped {ends}. \
         Use bash_job with {{\"action\":\"wait\",\"id\":{id}}} to wait for it (returns as soon as it ends), \
         \"status\" to look without waiting, or \"kill\" to stop it."
    );
    if params.get("timeout").is_some() {
        text.push_str(
            "\nnote: timeout does not apply to a background job; use bash_job wait with timeout_secs, or kill.",
        );
    }
    Ok(ToolResult {
        content: vec![Content::Text { text }],
        details: serde_json::json!({ "job_id": id }),
    })
}

/// The state words for a job: `running`, or how it finished.
fn state_text(snap: &JobSnapshot) -> String {
    if !snap.finished {
        return "running".to_string();
    }
    match snap.exit_code {
        Some(0) => "finished: exit 0".to_string(),
        // yoyo stopped it before its shell reported a status, or it never started.
        Some(crate::tools::EXIT_CODE_UNDETERMINED) | None => {
            "finished: no exit status recorded".to_string()
        }
        code => format!("finished: {}", job_end_text(code)),
    }
}

fn runtime_text(d: Duration) -> String {
    let secs = d.as_secs();
    if secs < 60 {
        format!("{:.1}s", d.as_secs_f64())
    } else {
        format!("{}m{}s", secs / 60, secs % 60)
    }
}

/// The last [`TAIL_LINE_COUNT`] lines, then at most [`TAIL_BYTES`] from the
/// end, cut on a char boundary (never a byte index inside a character).
fn output_tail(out: &str) -> String {
    let lines = tail_lines(out, TAIL_LINE_COUNT);
    let mut start = lines.len().saturating_sub(TAIL_BYTES);
    while start < lines.len() && !lines.is_char_boundary(start) {
        start += 1;
    }
    let kept = &lines[start..];
    if kept.len() < out.len() {
        format!("[earlier output omitted]\n{kept}")
    } else {
        kept.to_string()
    }
}

/// `status`, `wait` and `kill` all answer with this.
async fn report(tracker: &BackgroundJobTracker, id: u32, header: Option<String>) -> ToolResult {
    let snap = tracker.snapshot(id);
    let output = tracker.get_output(id).await.unwrap_or_default();
    let mut text = header.map(|h| format!("{h}\n")).unwrap_or_default();
    // #1429: the command and its own runtime, for the repeat ledger.
    let command = snap.as_ref().map(|s| s.command.clone());
    let runtime_secs = snap
        .as_ref()
        .and_then(|s| s.finished.then_some(s.runtime).flatten())
        .map(|d| d.as_secs_f64());
    let (finished, code) = match &snap {
        Some(s) => {
            let runtime = if s.finished && s.runtime.is_none() {
                "unknown".to_string()
            } else {
                runtime_text(s.elapsed)
            };
            let so_far = if s.finished { "" } else { " so far" };
            text.push_str(&format!(
                "Job {id}: {}\nCommand: {}\nRuntime: {runtime}{so_far}\n",
                state_text(s),
                s.command
            ));
            (s.finished, s.exit_code)
        }
        None => (false, None),
    };
    if output.trim().is_empty() {
        text.push_str("Output: (none)");
    } else {
        text.push_str(&format!(
            "Output (last {TAIL_LINE_COUNT} lines at most):\n{}",
            output_tail(&output)
        ));
    }
    let signal = code.and_then(crate::tools::signal_of);
    ToolResult {
        content: vec![Content::Text { text }],
        details: serde_json::json!({
            "job_id": id, "finished": finished, "exit_code": code, "signal": signal,
            "command": command, "runtime_secs": runtime_secs
        }),
    }
}

/// `bash_job`: status / wait / kill / list over the session's jobs.
pub(crate) struct BashJobTool {
    tracker: BackgroundJobTracker,
    /// A `sub_agent` child's tool (#1431): its description says the jobs end
    /// when the child returns, and asks it to wait before answering.
    child: bool,
}

impl BashJobTool {
    pub(crate) fn new(tracker: BackgroundJobTracker) -> Self {
        Self {
            tracker,
            child: false,
        }
    }

    pub(crate) fn for_child(tracker: BackgroundJobTracker) -> Self {
        Self {
            tracker,
            child: true,
        }
    }

    fn list_text(&self) -> String {
        let jobs = self.tracker.list();
        if jobs.is_empty() {
            return "No background jobs in this session.".to_string();
        }
        jobs.iter()
            .map(|j| format!("Job {}: {} — {}", j.id, state_text(j), j.command))
            .collect::<Vec<_>>()
            .join("\n")
    }
}

#[async_trait::async_trait]
impl AgentTool for BashJobTool {
    fn name(&self) -> &str {
        BASH_JOB_TOOL_NAME
    }

    fn label(&self) -> &str {
        "Background Job"
    }

    fn description(&self) -> &str {
        if self.child {
            return "Check on, wait for, or stop a background job started by bash with run_in_background. Actions: status (state, exit code or killing signal, runtime, last output), wait (like status, but first waits up to timeout_secs and returns as soon as the job ends), kill (stop it: SIGTERM to its process group, SIGKILL after 10 s), list (all your jobs). Runs no commands of its own. You are not notified when a job ends: call `bash_job` with action `wait` before your final answer; jobs are stopped when you return.";
        }
        "Check on, wait for, or stop a background job started by bash with run_in_background. Actions: status (state, exit code or killing signal, runtime, last output), wait (like status, but first waits up to timeout_secs and returns as soon as the job ends), kill (stop it: SIGTERM to its process group, SIGKILL after 10 s), list (all jobs this session). Runs no commands of its own."
    }

    fn parameters_schema(&self) -> serde_json::Value {
        serde_json::json!({
            "type": "object",
            "properties": {
                "action": {
                    "type": "string",
                    "enum": ["status", "wait", "kill", "list"],
                    "description": "What to do"
                },
                "id": {
                    "type": "integer",
                    "description": "The job id bash returned (not needed for list)"
                },
                "timeout_secs": {
                    "type": "integer",
                    "description": "For wait: the most seconds to wait (default: 30, max: 600)"
                }
            },
            "required": ["action"]
        })
    }

    async fn execute(
        &self,
        params: serde_json::Value,
        ctx: ToolContext,
    ) -> Result<ToolResult, ToolError> {
        let action = params["action"]
            .as_str()
            .ok_or_else(|| ToolError::InvalidArgs("missing 'action' parameter".into()))?;
        if action == "list" {
            return Ok(ToolResult {
                content: vec![Content::Text {
                    text: self.list_text(),
                }],
                details: serde_json::json!({}),
            });
        }
        if !matches!(action, "status" | "wait" | "kill") {
            return Err(ToolError::InvalidArgs(format!(
                "unknown action '{action}': use status, wait, kill or list"
            )));
        }
        let id = params["id"]
            .as_u64()
            .and_then(|n| u32::try_from(n).ok())
            .ok_or_else(|| ToolError::InvalidArgs(format!("'{action}' needs a job 'id'")))?;
        if !self.tracker.exists(id) {
            return Err(ToolError::Failed(format!(
                "No background job {id} in this session.\n{}",
                self.list_text()
            )));
        }
        let header = match action {
            "wait" => {
                let secs = params["timeout_secs"]
                    .as_u64()
                    .unwrap_or(DEFAULT_WAIT_SECS)
                    .clamp(1, crate::tools::BASH_TIMEOUT_MAX_SECS);
                let deadline = Instant::now() + Duration::from_secs(secs);
                while !self.tracker.is_finished(id) && Instant::now() < deadline {
                    tokio::select! {
                        _ = ctx.cancel.cancelled() => return Err(ToolError::Cancelled),
                        _ = tokio::time::sleep(WAIT_POLL) => {}
                    }
                }
                (!self.tracker.is_finished(id))
                    .then(|| format!("Still running after waiting {secs} s."))
            }
            "kill" if self.tracker.is_finished(id) => {
                Some(format!("Job {id} had already finished; nothing to stop."))
            }
            "kill" => {
                self.tracker.kill(id).await;
                Some(format!("Stopped job {id}."))
            }
            _ => None,
        };
        Ok(report(&self.tracker, id, header).await)
    }
}

/// A `sub_agent` child's own tracker (#1431), or `None` where the main
/// agent's gate (`AgentConfig::background_jobs`) would give none: bash or
/// `bash_job` disallowed, or an `--allowed-tools` list without both.
pub(crate) fn child_tracker(
    disallowed: &[String],
    allowed: &[String],
) -> Option<BackgroundJobTracker> {
    let disabled = crate::agent_builder::effective_disallowed_tools(disallowed);
    let usable = |name: &str| {
        !crate::agent_builder::tool_name_disallowed(name, &disabled)
            && (allowed.is_empty() || allowed.iter().any(|t| t == name))
    };
    (usable("bash") && usable(BASH_JOB_TOOL_NAME)).then(BackgroundJobTracker::new)
}

/// The line the parent reads when a child left jobs running (#1431).
pub(crate) fn stopped_jobs_note(n: usize) -> String {
    format!(
        "[yoyo] note: the sub-agent returned with {n} background job(s) still running; they were stopped."
    )
}

/// The child's jobs must not outlive the dispatch (#1431). The child's tools,
/// and so its tracker, are built once per `sub_agent` tool and live across
/// dispatches, so the stop is here, at the end of each call. Two dispatches
/// of the same tool can run at once and share the tracker, so only the last
/// one to return stops the jobs (`in_flight`); an earlier one's jobs live
/// until then. A call dropped mid-flight (the parent's turn cancelled) stops
/// them from `Drop`, on the runtime, since it cannot await.
struct StopChildJobsTool {
    inner: Box<dyn AgentTool>,
    tracker: BackgroundJobTracker,
    in_flight: std::sync::Arc<std::sync::atomic::AtomicUsize>,
}

/// Leaves the in-flight count on every exit; stops the jobs from `Drop` only
/// when the call never reached its normal end (`armed`).
struct InFlight<'a> {
    tool: &'a StopChildJobsTool,
    armed: bool,
}

impl InFlight<'_> {
    /// Leave; `true` when this was the last dispatch in flight.
    fn leave(&mut self) -> bool {
        self.armed = false;
        self.tool
            .in_flight
            .fetch_sub(1, std::sync::atomic::Ordering::SeqCst)
            == 1
    }
}

impl Drop for InFlight<'_> {
    fn drop(&mut self) {
        if self.armed && self.leave() {
            let tracker = self.tool.tracker.clone();
            if let Ok(rt) = tokio::runtime::Handle::try_current() {
                rt.spawn(async move { tracker.stop_running().await });
            }
        }
    }
}

/// Wrap a `sub_agent` tool so its child's jobs are stopped when it returns;
/// with no tracker the tool is returned as it was.
pub(crate) fn stop_child_jobs_on_return(
    inner: Box<dyn AgentTool>,
    tracker: Option<BackgroundJobTracker>,
) -> Box<dyn AgentTool> {
    match tracker {
        None => inner,
        Some(tracker) => Box::new(StopChildJobsTool {
            inner,
            tracker,
            in_flight: Default::default(),
        }),
    }
}

#[async_trait::async_trait]
impl AgentTool for StopChildJobsTool {
    fn name(&self) -> &str {
        self.inner.name()
    }
    fn label(&self) -> &str {
        self.inner.label()
    }
    fn description(&self) -> &str {
        self.inner.description()
    }
    fn parameters_schema(&self) -> serde_json::Value {
        self.inner.parameters_schema()
    }
    async fn execute(
        &self,
        params: serde_json::Value,
        ctx: ToolContext,
    ) -> Result<ToolResult, ToolError> {
        self.in_flight
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let mut guard = InFlight {
            tool: self,
            armed: true,
        };
        let result = self.inner.execute(params, ctx).await;
        let stopped = match guard.leave() {
            true => self.tracker.stop_running().await,
            false => 0,
        };
        if stopped == 0 {
            return result;
        }
        let note = stopped_jobs_note(stopped);
        match result {
            Ok(mut r) => {
                r.content.push(Content::Text {
                    text: format!("\n\n{note}"),
                });
                Ok(r)
            }
            Err(ToolError::Failed(msg)) => Err(ToolError::Failed(format!("{msg}\n\n{note}"))),
            Err(other) => Err(other),
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    fn ctx() -> ToolContext {
        ToolContext::new("call-bg-job", "bash")
    }

    fn tools() -> (StreamingBashTool, BashJobTool) {
        let tracker = BackgroundJobTracker::new();
        let bash = StreamingBashTool {
            bg_jobs: Some(tracker.clone()),
            ..Default::default()
        };
        (bash, BashJobTool::new(tracker))
    }

    fn text(r: &ToolResult) -> String {
        match &r.content[0] {
            Content::Text { text } => text.clone(),
            other => panic!("expected text, got {other:?}"),
        }
    }

    /// Start through the model-facing path and return the job id bash gave.
    async fn start(bash: &StreamingBashTool, command: &str) -> u32 {
        let params = serde_json::json!({ "command": command, "run_in_background": true });
        let r = bash.execute(params, ctx()).await.expect("background start");
        let t = text(&r);
        assert!(t.starts_with("Started background job "), "{t}");
        r.details["job_id"].as_u64().expect("job id") as u32
    }

    async fn job(tool: &BashJobTool, action: &str, id: u32, timeout: Option<u64>) -> ToolResult {
        let mut p = serde_json::json!({ "action": action, "id": id });
        if let Some(t) = timeout {
            p["timeout_secs"] = t.into();
        }
        tool.execute(p, ctx()).await.expect("bash_job succeeds")
    }

    #[tokio::test]
    async fn main_process_killed_from_outside_is_reported_with_its_signal() {
        let (bash, jobs) = tools();
        let dir = tempfile::tempdir().unwrap();
        let pidfile = dir.path().join("pid");
        let id = start(
            &bash,
            &format!("echo $$ > '{}'; exec sleep 30", pidfile.display()),
        )
        .await;
        let begun = Instant::now();
        let pid = loop {
            if let Ok(s) = std::fs::read_to_string(&pidfile) {
                if let Ok(p) = s.trim().parse::<i32>() {
                    break p;
                }
            }
            assert!(
                begun.elapsed() < Duration::from_secs(5),
                "pid never written"
            );
            tokio::time::sleep(Duration::from_millis(20)).await;
        };
        // SAFETY: plain kill(2) on the pid our own job wrote.
        assert_eq!(unsafe { libc::kill(pid, libc::SIGKILL) }, 0);
        let r = job(&jobs, "wait", id, Some(20)).await;
        let t = text(&r);
        assert!(
            begun.elapsed() < Duration::from_secs(5),
            "took {:?}",
            begun.elapsed()
        );
        assert!(t.contains("finished: killed by signal 9 (SIGKILL)"), "{t}");
        assert_eq!(r.details["signal"], 9);
        // status says the same, without any wait.
        let t = text(&job(&jobs, "status", id, None).await);
        assert!(t.contains("killed by signal 9"), "{t}");
    }

    #[tokio::test]
    async fn wait_returns_as_soon_as_the_job_ends_and_is_bounded_when_it_does_not() {
        let (bash, jobs) = tools();
        let id = start(&bash, "sleep 1; echo done").await;
        let begun = Instant::now();
        let r = job(&jobs, "wait", id, Some(20)).await;
        let t = text(&r);
        assert!(
            begun.elapsed() < Duration::from_secs(5),
            "took {:?}",
            begun.elapsed()
        );
        assert!(t.contains("finished: exit 0"), "{t}");
        assert!(t.contains("done"), "{t}");
        assert!(!t.contains("Still running"), "{t}");
        assert_eq!(r.details["exit_code"], 0);

        let id = start(&bash, "sleep 30").await;
        let begun = Instant::now();
        let t = text(&job(&jobs, "wait", id, Some(1)).await);
        let took = begun.elapsed();
        assert!(
            took >= Duration::from_millis(900) && took < Duration::from_secs(4),
            "{took:?}"
        );
        assert!(t.starts_with("Still running after waiting 1 s."), "{t}");
        assert!(t.contains(&format!("Job {id}: running")), "{t}");
        jobs.tracker.kill(id).await;
    }

    #[tokio::test]
    async fn kill_stops_the_job_and_status_says_so() {
        let (bash, jobs) = tools();
        let id = start(&bash, "echo up; sleep 30").await;
        // Kill a job that is really running (its shell has printed), as a
        // model's next turn would: a kill in the same microsecond as the start
        // finds no process yet and honestly records no exit status.
        let begun = Instant::now();
        while !jobs.tracker.get_output(id).await.unwrap().contains("up") {
            assert!(begun.elapsed() < Duration::from_secs(5), "never started");
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        let begun = Instant::now();
        let t = text(&job(&jobs, "kill", id, None).await);
        assert!(
            begun.elapsed() < Duration::from_secs(5),
            "took {:?}",
            begun.elapsed()
        );
        assert!(t.starts_with(&format!("Stopped job {id}.")), "{t}");
        let t = text(&job(&jobs, "status", id, None).await);
        assert!(t.contains("finished: killed by signal 15 (SIGTERM)"), "{t}");
        let t = text(&job(&jobs, "kill", id, None).await);
        assert!(t.contains("had already finished"), "{t}");
    }

    #[tokio::test]
    async fn a_failing_job_reports_its_exit_code_and_runs_in_bash_with_pipefail() {
        let (bash, jobs) = tools();
        // `pipefail` and a bash-only `[[`: this is bash, as in the foreground.
        let id = start(&bash, "[[ 1 == 1 ]] && (exit 3) | cat").await;
        let t = text(&job(&jobs, "wait", id, Some(20)).await);
        assert!(t.contains("finished: exit 3"), "{t}");
    }

    #[tokio::test]
    async fn without_a_tracker_bash_refuses_and_hides_the_parameter() {
        let bash = StreamingBashTool::default();
        assert!(bash.parameters_schema()["properties"]
            .get("run_in_background")
            .is_none());
        let params = serde_json::json!({ "command": "sleep 30", "run_in_background": true });
        let err = bash.execute(params, ctx()).await.unwrap_err().to_string();
        assert!(err.contains(NO_BACKGROUND_REFUSAL), "{err}");
        let (bash, _) = tools();
        assert!(bash.parameters_schema()["properties"]
            .get("run_in_background")
            .is_some());
    }

    #[tokio::test]
    async fn a_denied_command_is_refused_before_it_can_start_in_the_background() {
        let (mut bash, jobs) = tools();
        bash.user_deny = vec!["sleep *".to_string()];
        let params = serde_json::json!({ "command": "sleep 30", "run_in_background": true });
        assert!(bash.execute(params, ctx()).await.is_err());
        assert!(jobs.tracker.list().is_empty(), "nothing was started");
    }

    #[tokio::test]
    async fn unknown_ids_and_actions_are_refused() {
        let (_, jobs) = tools();
        let err = jobs
            .execute(serde_json::json!({"action": "status", "id": 99}), ctx())
            .await
            .unwrap_err()
            .to_string();
        assert!(err.contains("No background job 99"), "{err}");
        assert!(jobs
            .execute(serde_json::json!({"action": "run", "id": 1}), ctx())
            .await
            .is_err());
    }

    // === #1431: a sub_agent child's own jobs ===

    fn child_tools(jobs: bool) -> Vec<std::sync::Arc<dyn AgentTool>> {
        let jobs = jobs.then(|| child_tracker(&[], &[]).expect("no disallow list"));
        let deny = crate::cd_deny::DenyAdditions::default();
        let none = crate::cli::DirectoryRestrictions::default();
        crate::tools::sub_agent_child_tools_with_jobs(&none, &[], &[], false, None, deny, jobs)
    }

    fn named(tools: &[std::sync::Arc<dyn AgentTool>], name: &str) -> bool {
        tools.iter().any(|t| t.name() == name)
    }

    fn offers_background(tools: &[std::sync::Arc<dyn AgentTool>]) -> bool {
        let bash = tools.iter().find(|t| t.name() == "bash").expect("bash");
        crate::bash_timeout_hint::schema_offers_background(&bash.parameters_schema())
    }

    #[test]
    fn a_sub_agent_child_has_bash_job_and_the_explore_child_does_not() {
        let with = child_tools(true);
        assert!(named(&with, BASH_JOB_TOOL_NAME) && offers_background(&with));
        // explore_agent and the reviewer build through the jobs-free door.
        let none = crate::cli::DirectoryRestrictions::default();
        let ro = crate::tools::read_only_child_disallowed(&[]);
        let explore = crate::tools::sub_agent_child_tools(&none, &ro, &[], false, None);
        assert!(!named(&explore, BASH_JOB_TOOL_NAME) && !offers_background(&explore));
        let src = include_str!("../tools.rs");
        let body = src
            .split("fn build_read_only_dispatch_tool(")
            .nth(1)
            .unwrap();
        let body = body.split("\n}\n").next().unwrap();
        assert!(body.contains("sub_agent_child_tools(") && !body.contains("_with_jobs"));
    }

    #[test]
    fn the_child_tracker_follows_the_main_agents_gate() {
        let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        let rows: &[(Vec<String>, Vec<String>, bool)] = &[
            (vec![], vec![], true),
            (crate::tools::read_only_child_disallowed(&[]), vec![], true),
            (s(&["bash_job"]), vec![], false),
            (s(&["bash"]), vec![], false),
            (crate::cli::compute_lite_disallowed_tools(), vec![], false),
            (vec![], s(&["bash"]), false),
            (vec![], s(&["bash", "bash_job"]), true),
        ];
        for (disallowed, allowed, want) in rows {
            let got = child_tracker(disallowed, allowed).is_some();
            assert_eq!(got, *want, "{disallowed:?} {allowed:?}");
        }
    }

    #[test]
    fn the_childs_texts_promise_no_notification_and_say_jobs_end_on_return() {
        let tools = child_tools(true);
        let bash = tools.iter().find(|t| t.name() == "bash").unwrap();
        let job = tools
            .iter()
            .find(|t| t.name() == BASH_JOB_TOOL_NAME)
            .unwrap();
        let schema = bash.parameters_schema()["properties"]["run_in_background"].to_string();
        for text in [bash.description(), job.description(), schema.as_str()] {
            assert!(text.contains(CHILD_JOB_RULE), "{text}");
            assert!(!text.contains("session ends"), "{text}");
        }
        // The main agent's texts are unchanged.
        let main = StreamingBashTool {
            bg_jobs: Some(BackgroundJobTracker::new()),
            ..Default::default()
        };
        assert!(!main.description().contains(CHILD_JOB_RULE));
        assert!(!BashJobTool::new(BackgroundJobTracker::new())
            .description()
            .contains(CHILD_JOB_RULE));
    }

    #[tokio::test]
    async fn a_real_timeout_in_a_sub_agent_childs_bash_names_bash_job_not_nohup() {
        // The #1431 done-when: a real 1 s timeout inside the child's bash.
        let tools = child_tools(true);
        let bash = tools.iter().find(|t| t.name() == "bash").unwrap();
        let params = serde_json::json!({ "command": "sleep 5", "timeout": 1 });
        let err = bash.execute(params, ctx()).await.unwrap_err().to_string();
        assert!(err.contains("timed out after 1s"), "{err}");
        assert!(
            err.contains("run_in_background") && err.contains("bash_job"),
            "{err}"
        );
        assert!(!err.contains("nohup"), "{err}");
        // A background start from the child says when its job ends.
        let params = serde_json::json!({ "command": "sleep 30", "run_in_background": true });
        let started = text(&bash.execute(params, ctx()).await.unwrap());
        assert!(started.contains("stopped when you return"), "{started}");
        let job = tools
            .iter()
            .find(|t| t.name() == BASH_JOB_TOOL_NAME)
            .unwrap();
        let killed = job.execute(serde_json::json!({"action":"kill","id":1}), ctx());
        assert!(text(&killed.await.unwrap()).contains("Stopped job 1"));
    }

    /// A stand-in for the dispatched child: starts `jobs` jobs, then returns
    /// `fail` or Ok, or never returns (`hang`).
    struct StubChild {
        tracker: BackgroundJobTracker,
        jobs: usize,
        fail: bool,
        hang: bool,
    }

    #[async_trait::async_trait]
    impl AgentTool for StubChild {
        fn name(&self) -> &str {
            "sub_agent"
        }
        fn label(&self) -> &str {
            "stub"
        }
        fn description(&self) -> &str {
            "stub"
        }
        fn parameters_schema(&self) -> serde_json::Value {
            serde_json::json!({})
        }
        async fn execute(
            &self,
            _: serde_json::Value,
            _: ToolContext,
        ) -> Result<ToolResult, ToolError> {
            for _ in 0..self.jobs {
                self.tracker.launch_bash("sleep 30", None, vec![], vec![]);
            }
            if self.hang {
                std::future::pending::<()>().await;
            }
            match self.fail {
                true => Err(ToolError::Failed("child failed".into())),
                false => Ok(ToolResult {
                    content: vec![Content::Text {
                        text: "child answer".into(),
                    }],
                    details: serde_json::json!({}),
                }),
            }
        }
    }

    fn stub(jobs: usize, fail: bool, hang: bool) -> (Box<dyn AgentTool>, BackgroundJobTracker) {
        let tracker = BackgroundJobTracker::new();
        let child = StubChild {
            tracker: tracker.clone(),
            jobs,
            fail,
            hang,
        };
        (
            stop_child_jobs_on_return(Box::new(child), Some(tracker.clone())),
            tracker,
        )
    }

    fn all_text(r: &ToolResult) -> String {
        r.content
            .iter()
            .map(|c| match c {
                Content::Text { text } => text.clone(),
                _ => String::new(),
            })
            .collect()
    }

    #[tokio::test]
    async fn the_childs_jobs_are_stopped_when_the_dispatch_returns() {
        let (tool, tracker) = stub(2, false, false);
        let r = tool.execute(serde_json::json!({}), ctx()).await.unwrap();
        assert!(
            tracker.list().iter().all(|j| j.finished),
            "a job outlived it"
        );
        assert_eq!(tracker.list().len(), 2);
        assert!(
            all_text(&r).contains(&stopped_jobs_note(2)),
            "{}",
            all_text(&r)
        );
        // The error path stops them too, and says so in the error.
        let (tool, tracker) = stub(1, true, false);
        let err = tool
            .execute(serde_json::json!({}), ctx())
            .await
            .unwrap_err();
        assert!(tracker.list().iter().all(|j| j.finished));
        assert!(err.to_string().contains(&stopped_jobs_note(1)), "{err}");
        // Near miss: no job left running, no note, the result untouched.
        let (tool, _) = stub(0, false, false);
        let r = tool.execute(serde_json::json!({}), ctx()).await.unwrap();
        assert_eq!(all_text(&r), "child answer");
    }

    #[tokio::test]
    async fn a_dispatch_dropped_mid_flight_still_stops_its_jobs() {
        let (tool, tracker) = stub(1, false, true);
        let call = tool.execute(serde_json::json!({}), ctx());
        assert!(tokio::time::timeout(Duration::from_millis(300), call)
            .await
            .is_err());
        let deadline = Instant::now() + Duration::from_secs(5);
        while !tracker.list().iter().all(|j| j.finished) && Instant::now() < deadline {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        assert_eq!(tracker.list().len(), 1);
        assert!(
            tracker.list()[0].finished,
            "the job outlived a dropped dispatch"
        );
    }

    #[test]
    fn output_tail_keeps_the_end_and_never_cuts_inside_a_character() {
        let long = "✓".repeat(3000); // 9000 bytes, one line
        let t = output_tail(&long);
        assert!(t.starts_with("[earlier output omitted]\n"), "{}", &t[..40]);
        assert!(t.ends_with('✓'));
        let many: String = (0..80).map(|i| format!("line {i}\n")).collect();
        let t = output_tail(&many);
        assert!(t.contains("line 79") && t.contains("line 30") && !t.contains("line 29\n"));
        assert_eq!(output_tail("short\n"), "short\n");
    }
}
