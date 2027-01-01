//! Tool definitions for the yoyo agent.
//!
//! Contains concrete tool implementations and builder functions:
//! - `StreamingBashTool` — real-time subprocess output
//! - `RenameSymbolTool` — cross-file symbol renaming
//! - `AskUserTool` — interactive question-asking
//! - `TodoTool` — task list management
//! - `build_tools` — assembles the complete tool set
//! - `build_sub_agent_tool` — creates a sub-agent with inherited config
//!
//! Tool decorator types (GuardedTool, TruncatingTool, ConfirmTool, ArcGuardedTool)
//! live in `tool_wrappers`.

use crate::cli;
use crate::cli_config::is_auto_edit;
use crate::commands_project;
use crate::commands_todo;
use crate::commands_web;
use crate::format::*;
use crate::hooks::{self, maybe_hook, AuditHook, HookRegistry};
use crate::safety::analyze_bash_command_in;
use crate::smart_edit::with_smart_edit;
use crate::tool_wrappers::{
    maybe_confirm, maybe_guard, maybe_guard_arc, sub_agent_model_label, with_auto_check,
    with_lite_description, with_read_guard, with_read_guard_arc, with_read_guard_bash,
    with_read_guard_bash_arc, with_recovery_hints, with_session_cap, with_truncation,
    DiagnosticSubAgentTool, FallbackSubAgentTool, SubAgentOutputMarkerTool, ToolFailureTracker,
    SESSION_TOOL_CALL_CAP,
};
use crate::AgentConfig;
use crate::DirectoryRestrictions;

use std::io::{self, IsTerminal, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use yoagent::provider::{
    AnthropicProvider, BedrockProvider, GoogleProvider, OpenAiCompatProvider, StreamProvider,
};
use yoagent::sub_agent::SubAgentTool;
use yoagent::tools::bash::ConfirmFn;
use yoagent::tools::edit::EditFileTool;
use yoagent::tools::file::{ReadFileTool, ReadLog, WriteFileTool};
use yoagent::tools::list::ListFilesTool;
use yoagent::tools::search::SearchTool;
use yoagent::types::AgentTool;
use yoagent::SharedState;

use crate::rtk::maybe_prefix_rtk;

/// `bash_job` and bash's `run_in_background` branch (#1428).
mod bg_job_tool;
mod blind_sleep;
/// #1435: copy aside the files an `rm` would delete that this session wrote.
mod own_output_guard;
pub(crate) use bg_job_tool::BASH_JOB_TOOL_NAME;
pub(crate) use blind_sleep::REFUSAL_STEM as BLIND_SLEEP_REFUSAL_STEM;

// ---------------------------------------------------------------------------
// StreamingBashTool — real-time subprocess output via on_update and on_progress callbacks
// ---------------------------------------------------------------------------

/// Execute shell commands with real-time streaming output.
///
/// Unlike the upstream `BashTool` which waits for the process to finish before
/// returning output, `StreamingBashTool` reads stdout/stderr line-by-line and
/// calls `ctx.on_update()` periodically so the UI can display partial output
/// as the command runs. This is the difference between staring at a blank screen
/// during `cargo build` and watching compilation progress live.
///
/// Additionally, each individual line is emitted in real-time via `ctx.on_progress()`
/// (when available and in interactive mode), producing `AgentEvent::ProgressMessage`
/// events that the renderer displays immediately. Stderr lines are prefixed with
/// `stderr: ` so the user can distinguish them from stdout.
///
/// Streaming updates are sent every `update_interval` or every `lines_per_update`
/// lines, whichever comes first.
pub struct StreamingBashTool {
    /// Working directory for commands
    pub cwd: Option<String>,
    /// Max execution time per command
    pub timeout: Duration,
    /// Max output bytes to capture (prevents OOM on huge outputs)
    pub max_output_bytes: usize,
    /// Hard-deny rule labels that are active (see `hard_deny.rs`); always blocked
    pub deny_patterns: Vec<String>,
    /// The user's own deny patterns (`--deny` / `.yoyo.toml [permissions] deny`),
    /// glob-matched against the raw command. Checked in `execute` before ANY
    /// approval path — `--yes`, a prior "always", and the analyzer's warning
    /// prompt all pass through here, so this is the one place user deny lives.
    pub user_deny: Vec<String>,
    /// Deny patterns added by `/cd` (#869), read at call time (`cd_deny.rs`).
    pub cd_deny: crate::cd_deny::DenyAdditions,
    /// Optional callback for confirming dangerous commands
    pub confirm_fn: Option<ConfirmFn>,
    /// How often to emit streaming updates
    pub update_interval: Duration,
    /// Emit an update after this many new lines (even if interval hasn't elapsed)
    pub lines_per_update: usize,
    /// When true (default), real-time progress via `on_progress` is only emitted
    /// when stderr is a terminal (interactive mode). Set to false in tests to
    /// allow progress emission regardless of TTY state.
    pub progress_requires_tty: bool,
    /// Credential env vars stripped from the child (#1064, opt-in; `subprocess_env.rs`).
    pub scrub_vars: Vec<&'static str>,
    /// Refuse a warned command instead of running it (#1231, `warned_policy`).
    pub refuse_warned: bool,
    /// The session's job tracker when `run_in_background` is offered (#1428,
    /// main agent only, beside `bash_job`); `None` hides the parameter.
    pub bg_jobs: Option<crate::commands_bg::BackgroundJobTracker>,
    /// A `sub_agent` child's bash (#1431): its jobs end when the child returns.
    pub bg_child: bool,
}

impl Default for StreamingBashTool {
    fn default() -> Self {
        own_output_guard::mark_session_start();
        Self {
            cwd: None,
            timeout: Duration::from_secs(120),
            max_output_bytes: 256 * 1024, // 256KB
            deny_patterns: HARD_DENY_PATTERNS.iter().map(|p| p.to_string()).collect(),
            user_deny: Vec::new(),
            cd_deny: crate::cd_deny::cd_added_deny_handle(),
            confirm_fn: None,
            update_interval: Duration::from_millis(500),
            lines_per_update: 20,
            progress_requires_tty: true,
            scrub_vars: Vec::new(),
            refuse_warned: false,
            bg_jobs: None,
            bg_child: false,
        }
    }
}

impl StreamingBashTool {
    pub fn with_confirm(mut self, f: impl Fn(&str) -> bool + Send + Sync + 'static) -> Self {
        self.confirm_fn = Some(Box::new(f));
        self
    }

    /// Pin the working directory for all commands run by this tool.
    ///
    /// Used by `/spawn` worktree isolation to default the worker's bash into
    /// its worktree. Defense-in-depth, not a sandbox: relative paths and bare
    /// `git` operate in `path` by default, but absolute paths or `git -C /abs`
    /// can still escape.
    pub fn with_cwd(mut self, path: impl Into<String>) -> Self {
        self.cwd = Some(path.into());
        self
    }
}

/// Emit a streaming update with the accumulated output so far.
fn emit_update(ctx: &yoagent::types::ToolContext, output: &str) {
    if let Some(ref on_update) = ctx.on_update {
        on_update(yoagent::types::ToolResult {
            content: vec![yoagent::types::Content::Text {
                text: output.to_string(),
            }],
            details: serde_json::json!({"streaming": true}),
        });
    }
}

/// Decide whether a bash exit code represents success, accounting for the
/// `pipefail` shell option we run with.
///
/// With `set -o pipefail`, a pipeline reports the exit status of the *last*
/// stage that failed. This surfaces real mid-pipeline failures (e.g.
/// `sh -c 'exit 3' | cat` now exits 3 instead of silently succeeding). But it
/// also breaks the extremely common `yes | head` idiom: `yes` receives SIGPIPE
/// when `head` closes the pipe and exits 141 (128 + SIGPIPE 13), which pipefail
/// would otherwise propagate as a "failure" even though the pipeline did exactly
/// what was asked. So exit code 141 is treated as NOT-a-failure here — the
/// numeric code is still reported to the caller, we just don't flip `success`
/// to false for it.
fn pipeline_success(exit_code: i64) -> bool {
    exit_code == 0 || exit_code == 141
}

/// The exit code reported when we genuinely could not determine one: the child
/// gave us neither an exit status nor a signal, or we failed to `wait()` for it
/// at all.
///
/// **The value is chosen to be un-confusable, and that is the whole point** (#878).
/// A signal death is encoded as `-sig`, and `SIGHUP` is signal 1 — so the obvious
/// `-1` sentinel is *literally the encoding of a real signal death*, and `/run`
/// used it for both meanings at once. `/fix` reads `LAST_FAILED_RUN`, so an
/// OOM-killed build and "I could not wait for the child" arrived as the same
/// number and it debugged an unnamed failure. This sits far outside both the
/// `0..=255` exit-code range and the `1..=64` signal range, so no signal and no
/// exit status can ever produce it.
pub(crate) const EXIT_CODE_UNDETERMINED: i32 = -1000;

/// The highest signal number this decoder will read back out of an exit code.
///
/// Real signals are 1..=64 (31 standard + 33 realtime on Linux). Used only to
/// decide whether a negative exit code is a *signal encoding* or the
/// undetermined sentinel above.
const MAX_SIGNAL: i32 = 64;

/// The one statement of "what exit code did this process produce?".
///
/// Three consumers — `StreamingBashTool` (model-facing), `/run` and `/bg` — so
/// this is extracted rather than copied a third time (the `significant_braces` /
/// `char_literal_len` precedent: two copies of a rule agree the day they are
/// written and diverge forever after).
///
/// - a normal exit → its code, `0..=255`, byte-identical to `status.code()`
/// - killed by a signal (unix) → `-sig`, e.g. `SIGKILL` → `-9`
/// - neither available → [`EXIT_CODE_UNDETERMINED`], **never** `-1`
///
/// Signal decoding is unix-only (`std::os::unix::process::ExitStatusExt`); on
/// every other platform a code-less status is simply undetermined, because the
/// platform did not tell us a signal and inventing one would be worse than
/// saying we do not know.
pub(crate) fn exit_code_of(status: &std::process::ExitStatus) -> i32 {
    if let Some(code) = status.code() {
        return code;
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if let Some(sig) = status.signal() {
            return -sig;
        }
    }
    EXIT_CODE_UNDETERMINED
}

/// Name a signal number, or `None` when we do not know it.
///
/// `None` is a real answer and is deliberately not a fabricated one: a caller
/// that wants a placeholder chooses its own, so "could not name it" can never
/// read as "named". The table is the portable subset — a platform-specific or
/// realtime signal number returns `None` rather than a guess.
pub(crate) fn signal_name(sig: i32) -> Option<&'static str> {
    Some(match sig {
        1 => "SIGHUP",
        2 => "SIGINT",
        3 => "SIGQUIT",
        4 => "SIGILL",
        6 => "SIGABRT",
        8 => "SIGFPE",
        9 => "SIGKILL",
        11 => "SIGSEGV",
        13 => "SIGPIPE",
        14 => "SIGALRM",
        15 => "SIGTERM",
        _ => return None,
    })
}

/// Render an exit code the way a human should read it: a signal death carries
/// its name, everything else is the bare number.
///
/// Kept beside the decoder so the three consumers cannot disagree about what a
/// negative number means. An unknown signal number renders the generic
/// `(signal)` — the *number* still says which one it was, and the fallback word
/// is the caller's choice rather than [`signal_name`] inventing a name.
pub(crate) fn describe_exit_code(exit_code: i32) -> String {
    match signal_of(exit_code) {
        Some(sig) => format!("{exit_code} ({})", signal_name(sig).unwrap_or("signal")),
        None => format!("{exit_code}"),
    }
}

/// The signal an [`exit_code_of`] value says the process died of, or `None` for an exit code (#1428).
pub(crate) fn signal_of(exit_code: i32) -> Option<i32> {
    (-MAX_SIGNAL..0).contains(&exit_code).then_some(-exit_code)
}

/// Commands that use a *specific* non-zero exit as a result, not an error.
///
/// `grep` exiting 1 means "no lines matched" — a fact about the world, not a
/// failure. A model trained that non-zero means failure reads an unannotated
/// `Exit code: 1` as something to retry, which is a paid turn spent learning
/// nothing (#876).
///
/// Keyed on an **exact** code on purpose: `grep` exiting 2 is a real error
/// (bad pattern, unreadable file) and must stay unannotated. This table is
/// deliberately tiny — a wrong "not an error" is worse than a missing one.
const BENIGN_EXITS: &[(&str, i32, &str)] = &[
    ("grep", 1, "no matches found"),
    ("egrep", 1, "no matches found"),
    ("fgrep", 1, "no matches found"),
    ("rg", 1, "no matches found"),
    ("ag", 1, "no matches found"),
    ("ack", 1, "no matches found"),
    ("diff", 1, "files differ"),
    ("cmp", 1, "files differ"),
    ("test", 1, "condition was false"),
    ("[", 1, "condition was false"),
];

/// True when `command` is one simple command — no pipeline, no separator, no
/// substitution.
///
/// The exit code of a pipeline can come from *any* stage (this tool runs bash
/// with `pipefail`), so `grep x f | wc -l` exiting 1 is not evidence that grep
/// found nothing. Annotating there would be a confident wrong diagnosis, which
/// is the one failure mode worse than saying nothing.
fn is_simple_command(command: &str) -> bool {
    !command.contains(['|', '&', ';', '\n', '`', '(', ')']) && !command.contains("$(")
}

/// The note for a benign non-zero exit, or `None` when there is nothing true
/// to add. `None` is the overwhelmingly common case and leaves the exit line
/// byte-identical.
fn benign_exit_note(command: &str, exit_code: i32) -> Option<&'static str> {
    if !is_simple_command(command) {
        return None;
    }
    // Same command-word rule `safety::detect_write_command` uses: step over
    // leading `VAR=value` assignments, wrapper words and their arguments.
    let words: Vec<&str> = command.split_whitespace().collect();
    let word = words[crate::safety::wrapped_command_index(&words)?];
    // `/usr/bin/grep` is still grep.
    let word = word.rsplit('/').next().unwrap_or(word);
    BENIGN_EXITS
        .iter()
        .find(|(name, code, _)| *name == word && *code == exit_code)
        .map(|(_, _, note)| *note)
}

#[async_trait::async_trait]
impl AgentTool for StreamingBashTool {
    fn name(&self) -> &str {
        "bash"
    }

    fn label(&self) -> &str {
        "Execute Command"
    }

    fn description(&self) -> &str {
        // #1428: with a job tracker the schema offers `run_in_background` and
        // `bash_job` is registered, so the long-job advice names that route.
        if self.bg_jobs.is_some() && self.bg_child {
            return bg_job_tool::CHILD_BASH_DESCRIPTION;
        } else if self.bg_jobs.is_some() {
            return "Execute a bash command and return stdout/stderr. Use for running scripts, installing packages, checking system state, etc. Supports an optional timeout parameter (in seconds) for long-running commands. A command is killed at its timeout, so start a longer job with `run_in_background: true` and check on it with the bash_job tool: `wait` with `timeout_secs` returns as soon as the job ends, `status` looks without waiting, and both show its exit code or killing signal and the end of its output. If the job already finished or failed, stop waiting and act on that. Watch for failure as well as success.";
        }
        "Execute a bash command and return stdout/stderr. Use for running scripts, installing packages, checking system state, etc. Supports an optional timeout parameter (in seconds) for long-running commands. A command is killed at its timeout, so run a longer job in the background with its output redirected to a file, then wait on a condition rather than a fixed sleep (`until <check>; do sleep 5; done`, kept under the timeout). Before waiting again, check whether the process is still alive (`kill -0 PID`) and read the end of its log: if the job already finished or failed, stop waiting and act on that. Watch for failure as well as success."
    }

    fn parameters_schema(&self) -> serde_json::Value {
        let mut schema = serde_json::json!({
            "type": "object",
            "properties": {
                "command": {
                    "type": "string",
                    "description": "The bash command to execute"
                },
                "timeout": {
                    "type": "integer",
                    "description": "Maximum seconds to wait for command (default: 120, max: 600)"
                }
            },
            "required": ["command"]
        });
        if self.bg_jobs.is_some() {
            schema["properties"]["run_in_background"] =
                bg_job_tool::run_in_background_schema(self.bg_child);
        }
        schema
    }

    async fn execute(
        &self,
        params: serde_json::Value,
        ctx: yoagent::types::ToolContext,
    ) -> Result<yoagent::types::ToolResult, yoagent::types::ToolError> {
        use tokio::io::AsyncBufReadExt;
        use yoagent::types::{Content, ToolError, ToolResult as TR};

        let cancel = ctx.cancel.clone();
        let command = params["command"]
            .as_str()
            .ok_or_else(|| ToolError::InvalidArgs("missing 'command' parameter".into()))?;
        let background = params.get("run_in_background").and_then(|v| v.as_bool()) == Some(true);

        // Pinned-cwd confinement (spawn workers): refuse git redirection
        // outside the confinement root (`git -C <abs-outside>`, `--git-dir`,
        // `--work-tree`, `GIT_DIR=`/`GIT_WORK_TREE=`). Enforcement lives at
        // the tool layer — the branch a misbehaving worker actually travels.
        // No pinned cwd (all ordinary sessions) → zero behavior change.
        if let Some(ref cwd) = self.cwd {
            if let Some(reason) =
                crate::safety::detect_git_redirection_escape(command, std::path::Path::new(cwd))
            {
                return Err(ToolError::Failed(
                    crate::safety::git_redirection_refusal_message(
                        &reason,
                        cwd,
                        crate::format::is_plain_output(),
                    ),
                ));
            }
        }

        // Check deny patterns (hard block — always denied, no override)
        if let Some(refusal) = hard_deny_refusal(&self.deny_patterns, command) {
            return Err(ToolError::Failed(refusal));
        }

        // User deny patterns — hard block, checked on the raw command before
        // any confirm path, so `--yes` and "always" cannot skip it.
        if let Some(refusal) =
            crate::cd_deny::effective_user_deny_refusal(&self.user_deny, &self.cd_deny, command)
        {
            return Err(ToolError::Failed(refusal));
        }

        // #1429: a blind long `sleep` opening a foreground call gets the
        // bounded road; only where `run_in_background` and `bash_job` exist.
        if let (Some(jobs), false) = (&self.bg_jobs, background) {
            let running = jobs.list().into_iter().filter(|j| !j.finished);
            let running: Vec<_> = running.map(|j| (j.id, j.command)).collect();
            if let Some(refusal) = blind_sleep::blind_sleep_refusal_once(command, &running) {
                return Err(ToolError::Failed(refusal));
            }
        }

        // Safety analysis — soft warning that routes through confirmation
        // #1229: judged in the folder the command runs in (`cmd.current_dir` below).
        let runs_in = self.cwd.as_ref().map(std::path::PathBuf::from);
        let runs_in = runs_in.or_else(|| std::env::current_dir().ok());
        if let Some(warning) = analyze_bash_command_in(command, runs_in.as_deref()) {
            if self.refuse_warned {
                return Err(ToolError::Failed(crate::warned_policy::unattended_refusal(
                    &warning,
                )));
            }
            if let Some(ref confirm) = self.confirm_fn {
                if !confirm(&warned_confirm_text(&warning, command)) {
                    return Err(ToolError::Failed(
                        "Command was not confirmed by the user.".into(),
                    ));
                }
                // User confirmed the dangerous command — skip the normal confirm below
                // by proceeding directly to execution
            }
            // No confirm_fn and not refusing: explicit --yes, or --print in a
            // REPL (`warned_policy`'s table; piped stdin refuses since #1233);
            // the deny lists still apply above.
        } else {
            // No safety warning — check normal confirmation callback
            if let Some(ref confirm) = self.confirm_fn {
                if !confirm(command) {
                    return Err(ToolError::Failed(
                        "Command was not confirmed by the user.".into(),
                    ));
                }
            }
        }

        // #1435: after every deny and confirm (a refused command keeps
        // nothing), copy aside the files this session wrote that the command
        // would delete; the command then runs as asked.
        let kept_note = own_output_guard::keep_copies(command, runs_in.as_deref());

        // #1428: judged above exactly as a foreground command; only the run differs.
        if background {
            let mut started = bg_job_tool::start_in_background(self, command, &params)?;
            if let Some(Content::Text { text }) = started.content.first_mut() {
                *text = own_output_guard::with_note(std::mem::take(text), kept_note.as_deref());
            }
            return Ok(started);
        }

        // Apply RTK prefix for supported commands
        let effective_command = maybe_prefix_rtk(command);

        // Enable `pipefail` so a mid-pipeline failure is surfaced instead of
        // being masked by the exit status of the last stage. Without this,
        // `sh -c 'exit 3' | cat` reports success even though the pipe failed,
        // and the agent silently believes a broken build/test pipe succeeded.
        // The `yes | head` idiom (SIGPIPE → exit 141) is handled below by the
        // SIGPIPE-141 guard so pipefail doesn't turn a normal pipeline into a
        // reported failure.
        //
        // Own process group (Unix): a timeout or cancel must kill the whole
        // command — pipeline stages, `&&` lists, background jobs — not just
        // `bash`, whose death orphans them (same defect as yoagent#277, fixed
        // in yoagent 0.25.2's `BashTool`; this streaming twin does not
        // inherit that fix, so it mirrors the rule here). std's
        // `process_group` is used, as yoagent does, rather than tokio's.
        // Consequence: the group no longer receives the terminal's SIGINT;
        // Ctrl+C reaches it through the agent's cancel token instead, which
        // fires the `cancel.cancelled()` arm below and kills the group.
        // #1456: built by a closure so a missing `bash` can be retried under `sh`.
        let build = |program: &std::path::Path, pipefail: bool| {
            #[cfg_attr(not(unix), allow(unused_mut))]
            let mut std_cmd = std::process::Command::new(program);
            #[cfg(unix)]
            std::os::unix::process::CommandExt::process_group(&mut std_cmd, 0);
            // ...and paired with null stdin, as yoagent 0.25.2 does: a background
            // group reading the terminal gets SIGTTIN and freezes silently until
            // the timeout (`read`, sudo, ssh prompts). EOF at once is the fix.
            #[cfg(unix)]
            std_cmd.stdin(std::process::Stdio::null());
            let mut cmd = tokio::process::Command::from(std_cmd);
            if pipefail {
                cmd.arg("-o").arg("pipefail");
            }
            cmd.arg("-c").arg(&effective_command);

            if let Some(ref cwd) = self.cwd {
                cmd.current_dir(cwd);
            }
            crate::subprocess_env::apply_scrub(&mut cmd, &self.scrub_vars);
            // #1277: this bash asks a person, so a yoyo started under it must not
            // approve via --yes what we would have asked about. Only here, as
            // Claude Code marks only what it launches per command: MCP servers,
            // hooks and `/run` are long-lived or user-initiated and stay unmarked.
            if self.confirm_fn.is_some() {
                cmd.env(crate::warned_policy::PARENT_CONFIRMS_ENV, "1");
            }

            // Pipe stdout/stderr for line-by-line reading
            cmd.stdout(std::process::Stdio::piped());
            cmd.stderr(std::process::Stdio::piped());
            // If this future is dropped mid-run, don't leave `bash` behind either.
            cmd.kill_on_drop(true);
            cmd
        };

        let asked = params.get("timeout").and_then(|v| v.as_u64());
        let timeout = match asked {
            Some(t) => Duration::from_secs(t.clamp(1, BASH_TIMEOUT_MAX_SECS)),
            None => self.timeout,
        };
        // #1428: a cut timeout is said, never silent; `None` under the limit.
        let over_limit = asked.and_then(over_limit_timeout_note);
        let max_bytes = self.max_output_bytes;
        let update_interval = self.update_interval;
        let lines_per_update = self.lines_per_update;

        // #1429: the model's clock for this command (spawn to exit).
        let started = std::time::Instant::now();
        let (mut child, sh_note) = match build(std::path::Path::new("bash"), true).spawn() {
            Ok(child) => (child, None),
            Err(e) => {
                let path = std::env::var_os("PATH");
                let sh = crate::shell_resolve::after_bash_spawn_error(
                    &e,
                    path.as_deref(),
                    std::path::Path::new(crate::shell_resolve::SH_FALLBACK),
                )
                .map_err(ToolError::Failed)?;
                let child = build(&sh.sh, sh.pipefail).spawn().map_err(|e| {
                    ToolError::Failed(format!("Failed to spawn {}: {e}", sh.sh.display()))
                })?;
                (child, Some(sh.note()))
            }
        };
        // Declared after `child`, so on a dropped future it is dropped first:
        // the group is killed while `bash` is not yet reaped, so its id
        // cannot have been reused.
        let mut group = GroupKill::new(child.id());

        // Take stdout/stderr handles
        let stdout = child.stdout.take();
        let stderr = child.stderr.take();

        // Head + tail, like yoagent 0.27.5's bash: the verdict comes last (#1159).
        let accumulated = Arc::new(tokio::sync::Mutex::new(
            crate::bash_output_cap::HeadTailCap::new(max_bytes),
        ));

        // Spawn a task to read stdout + stderr lines and accumulate them
        let acc_clone = Arc::clone(&accumulated);
        let cancel_clone = cancel.clone();
        let ctx_clone = ctx.clone();
        let emit_progress = !self.progress_requires_tty || crate::format::stderr_is_terminal();

        let mut reader_handle = tokio::spawn(async move {
            let stdout_reader = stdout.map(tokio::io::BufReader::new);
            let stderr_reader = stderr.map(tokio::io::BufReader::new);

            let mut stdout_lines = stdout_reader.map(|r| r.lines());
            let mut stderr_lines = stderr_reader.map(|r| r.lines());

            let mut lines_since_update: usize = 0;
            let mut last_update = tokio::time::Instant::now();
            let mut stdout_done = stdout_lines.is_none();
            let mut stderr_done = stderr_lines.is_none();

            loop {
                if cancel_clone.is_cancelled() {
                    break;
                }
                if stdout_done && stderr_done {
                    break;
                }

                // Read one line from whichever stream has data, tracking its source
                let line_info: Option<(String, bool)> = tokio::select! {
                    biased;
                    result = async {
                        match stdout_lines.as_mut() {
                            Some(lines) => lines.next_line().await,
                            None => std::future::pending().await,
                        }
                    }, if !stdout_done => {
                        match result {
                            Ok(Some(line)) => Some((line, false)),
                            Ok(None) => { stdout_done = true; None }
                            Err(_) => { stdout_done = true; None }
                        }
                    }
                    result = async {
                        match stderr_lines.as_mut() {
                            Some(lines) => lines.next_line().await,
                            None => std::future::pending().await,
                        }
                    }, if !stderr_done => {
                        match result {
                            Ok(Some(line)) => Some((line, true)),
                            Ok(None) => { stderr_done = true; None }
                            Err(_) => { stderr_done = true; None }
                        }
                    }
                };

                if let Some((line, is_stderr)) = line_info {
                    acc_clone.lock().await.push_line(&line);
                    lines_since_update += 1;

                    // Emit real-time progress for each line (interactive mode only)
                    if emit_progress {
                        if let Some(ref on_progress) = ctx_clone.on_progress {
                            let progress_text = if is_stderr {
                                format!("stderr: {line}")
                            } else {
                                line.clone()
                            };
                            on_progress(progress_text);
                        }
                    }

                    // Emit update if interval elapsed or enough lines accumulated
                    let elapsed = last_update.elapsed();
                    if elapsed >= update_interval || lines_since_update >= lines_per_update {
                        let snapshot = acc_clone.lock().await.render();
                        emit_update(&ctx_clone, &snapshot);
                        lines_since_update = 0;
                        last_update = tokio::time::Instant::now();
                    }
                }
            }
        });

        // Wait for the process with timeout and cancellation
        let exit_status = tokio::select! {
            _ = cancel.cancelled() => {
                // Kill the whole group, then reap `bash`. The group goes
                // first, while `bash` is unreaped and its pid is still ours.
                group.kill_now();
                let _ = child.kill().await;
                reader_handle.abort();
                return Err(yoagent::types::ToolError::Cancelled);
            }
            _ = tokio::time::sleep(timeout) => {
                group.kill_now();
                let _ = child.kill().await;
                // Same 2s straggler grace as the normal path, so trailing lines land.
                if tokio::time::timeout(Duration::from_secs(2), &mut reader_handle).await.is_err() {
                    reader_handle.abort();
                    let _ = reader_handle.await;
                }
                let partial = accumulated.lock().await.render(); // already capped by the reader
                let msg = timed_out_error(timeout.as_secs(), &partial, over_limit.as_deref());
                // Last, so the first line still starts with TIMED_OUT_PREFIX.
                let msg = match &kept_note {
                    Some(note) => format!("{msg}\n{note}"),
                    None => msg,
                };
                let msg = match &sh_note {
                    Some(note) => format!("{msg}\n{note}"),
                    None => msg,
                };
                return Err(ToolError::Failed(msg));
            }
            status = child.wait() => {
                // Finished on its own: whatever it deliberately left running
                // (`server >log 2>&1 &`) is the command's business, so the
                // group is NOT killed — yoagent's `GroupKill::disarm` rule.
                group.disarm();
                status.map_err(|e| ToolError::Failed(format!("Failed to wait: {e}")))?
            }
        };

        // #1429: read the clock at `bash`'s exit, before the straggler grace
        // below: 2 s spent waiting on an orphan's pipe is not the command's.
        let wall = started.elapsed().as_secs_f64();

        // Wait for the reader to finish consuming remaining buffered output.
        // On the 2s timeout the reader is ABORTED, not merely dropped (#1049):
        // `bash` has exited, so a reader still waiting means something it
        // backgrounded (`(sleep 30 &)`, `server &`) holds our stdout/stderr
        // pipe open. Dropping the JoinHandle would detach the task, which
        // keeps reading that pipe for as long as the orphan lives, and kept
        // `yoyo -p` from exiting until it did. Aborting drops our read ends,
        // so the orphan's NEXT write to them gets EPIPE/SIGPIPE — the same
        // thing that happens to it when yoyo exits. Output already read is
        // in `accumulated` and is kept; the orphan itself is not killed.
        if tokio::time::timeout(Duration::from_secs(2), &mut reader_handle)
            .await
            .is_err()
        {
            reader_handle.abort();
            // Wait for the abort to land so the pipe read ends are closed
            // before the result goes back (abort is cooperative; the reader
            // only awaits async pipe reads, so this returns at once).
            let _ = reader_handle.await;
        }

        // One statement of the decode/render rule, shared with `/run` and `/bg`
        // (#878) — this used to be an inline copy here and a bare
        // `unwrap_or(-1)` in both of those.
        let exit_code = exit_code_of(&exit_status);
        let output = accumulated.lock().await.render();

        // One final update with the complete output
        emit_update(&ctx, &output);

        // Include signal name when the process was killed by a signal
        let exit_line = format!("Exit code: {}", describe_exit_code(exit_code));
        // Some tools use a non-zero exit as a result, not an error (#876).
        // `None` — the common case — leaves the line byte-identical.
        let exit_line = match benign_exit_note(command, exit_code) {
            Some(note) => format!("{exit_line} ({note} - not an error)"),
            None => exit_line,
        };
        // #1429: say what the command cost, as Codex's exec output does, so a
        // model on a slow machine can weigh a rerun. Only from 1 s up: an
        // instant command keeps the byte-identical header.
        let exit_line = if wall >= 1.0 {
            format!("{exit_line}\nWall time: {wall:.1}s")
        } else {
            exit_line
        };
        let formatted = match &over_limit {
            Some(note) => format!("{note}\n{exit_line}\n{output}"),
            None => format!("{exit_line}\n{output}"),
        };
        let formatted = own_output_guard::with_note(formatted, kept_note.as_deref());
        // #1456: every result under `sh` says so, first, so it is not forgotten.
        let formatted = match &sh_note {
            Some(note) => format!("{note}\n{formatted}"),
            None => formatted,
        };

        Ok(TR {
            content: vec![Content::Text { text: formatted }],
            // `wall_secs`: the measured clock the repeat ledger reads (#1429).
            details: serde_json::json!({ "exit_code": exit_code, "success": pipeline_success(exit_code as i64), "wall_secs": wall }),
        })
    }
}

// ── rename_symbol agent tool ─────────────────────────────────────────────

/// How every bash timeout error starts; `bash_timeout_hint` keys on it (#1354).
pub(crate) const TIMED_OUT_PREFIX: &str = "Command timed out after ";
/// The most seconds a bash call may run: a larger `timeout` is clamped to it.
pub(crate) const BASH_TIMEOUT_MAX_SECS: u64 = 600;

/// The line a bash result carries when the asked `timeout` was above
/// [`BASH_TIMEOUT_MAX_SECS`] and the command ran with the limit (#1428), or
/// `None` at or under it. Run-and-say, not refuse: a refusal would fail a
/// command that finishes well inside the limit. Tests: tools_bash_timeout_tests.rs.
pub(crate) fn over_limit_timeout_note(asked: u64) -> Option<String> {
    (asked > BASH_TIMEOUT_MAX_SECS).then(|| {
        format!(
            "note: timeout {asked} s was above the {BASH_TIMEOUT_MAX_SECS} s limit; \
             this command ran with {BASH_TIMEOUT_MAX_SECS} s."
        )
    })
}

/// [`timed_out_message`] with the over-limit note on its own last line, so
/// the error names the asked and the applied value; the first line still
/// starts with [`TIMED_OUT_PREFIX`] for `bash_timeout_hint` (#1428).
pub(crate) fn timed_out_error(secs: u64, partial: &str, over_limit: Option<&str>) -> String {
    let msg = timed_out_message(secs, partial);
    match over_limit {
        Some(note) => format!("{msg}\n{note}"),
        None => msg,
    }
}

/// A bash timeout's error, with what the command printed so far (yoagent 0.25.15's wording); an empty
/// partial keeps the bare old string. Still an error, so the timeout stays loud. Tests: tools_bash_timeout_tests.rs.
pub(crate) fn timed_out_message(secs: u64, partial: &str) -> String {
    if partial.is_empty() {
        return format!("{TIMED_OUT_PREFIX}{secs}s");
    }
    format!("{TIMED_OUT_PREFIX}{secs}s. Output so far:\n{partial}")
}

/// Kills a command's process group (SIGKILL) on a timeout, a cancel, or the
/// tool's future being dropped — unless the command finished first and the
/// guard was disarmed. `/bg kill` and `/quit` first `signal(SIGTERM)` and
/// allow a grace (`commands_bg::terminate_groups`, #1080). Mirrors yoagent 0.25.2's `GroupKill` (same signal, no
/// TERM-then-KILL grace) so the parent's bash and a sub-agent's bash agree on
/// what a timeout kills once yoyo is on that release. No-op off Unix, where
/// `child.kill()` alone remains the behaviour.
pub(crate) struct GroupKill {
    #[cfg(unix)]
    pgid: Option<libc::pid_t>,
}

impl GroupKill {
    pub(crate) fn new(pid: Option<u32>) -> Self {
        #[cfg(not(unix))]
        let _ = pid;
        Self {
            #[cfg(unix)]
            pgid: pid.and_then(|p| libc::pid_t::try_from(p).ok()),
        }
    }

    /// Kill the group now and disarm, so the drop does not signal again.
    pub(crate) fn kill_now(&mut self) {
        #[cfg(unix)]
        if let Some(pgid) = self.pgid.take() {
            // SAFETY: `killpg` takes two integers and touches no memory of
            // ours; a failure (the group already gone) is fine to ignore.
            unsafe {
                libc::killpg(pgid, libc::SIGKILL);
            }
        }
    }

    /// Send `sig` to the group and stay armed (the TERM half of `/bg kill`'s
    /// TERM-grace-KILL, #1080). Returns whether any member received it, so
    /// `signal(0)` asks "is anything of the group left?".
    #[cfg(unix)]
    pub(crate) fn signal(&self, sig: libc::c_int) -> bool {
        // SAFETY: as in `kill_now`; signal 0 only probes for existence.
        self.pgid
            .is_some_and(|pgid| unsafe { libc::killpg(pgid, sig) } == 0)
    }

    pub(crate) fn disarm(&mut self) {
        #[cfg(unix)]
        {
            self.pgid = None;
        }
    }
}

impl Drop for GroupKill {
    fn drop(&mut self) {
        self.kill_now();
    }
}

/// An agent-invocable tool for renaming symbols across a project.
/// Wraps `commands_project::rename_in_project` so the LLM can do cross-file
/// renames in a single tool call instead of multiple edit_file invocations.
#[derive(Default)]
pub(crate) struct RenameSymbolTool {
    /// Directory restrictions the rename must honor (#714). Default = empty =
    /// unrestricted, which is what the test sites and product default use.
    restrictions: cli::DirectoryRestrictions,
}

impl RenameSymbolTool {
    /// Build a rename tool bound to the session's directory restrictions.
    pub(crate) fn new(restrictions: &cli::DirectoryRestrictions) -> Self {
        Self {
            restrictions: restrictions.clone(),
        }
    }
}

#[async_trait::async_trait]
impl AgentTool for RenameSymbolTool {
    fn name(&self) -> &str {
        "rename_symbol"
    }

    fn label(&self) -> &str {
        "Rename"
    }

    fn description(&self) -> &str {
        "Rename a symbol across the project. Performs word-boundary-aware find-and-replace \
         in all git-tracked files. More reliable than multiple edit_file calls for renames. \
         Returns a preview of changes and the number of files modified."
    }

    fn parameters_schema(&self) -> serde_json::Value {
        serde_json::json!({
            "type": "object",
            "properties": {
                "old_name": {
                    "type": "string",
                    "description": "The current name of the symbol to rename"
                },
                "new_name": {
                    "type": "string",
                    "description": "The new name for the symbol"
                },
                "path": {
                    "type": "string",
                    "description": "Optional: limit rename to a specific file or directory (default: entire project)"
                }
            },
            "required": ["old_name", "new_name"]
        })
    }

    async fn execute(
        &self,
        params: serde_json::Value,
        _ctx: yoagent::types::ToolContext,
    ) -> Result<yoagent::types::ToolResult, yoagent::types::ToolError> {
        use yoagent::types::{Content, ToolError, ToolResult as TR};

        let old_name = params["old_name"]
            .as_str()
            .ok_or_else(|| ToolError::InvalidArgs("missing 'old_name' parameter".into()))?;

        let new_name = params["new_name"]
            .as_str()
            .ok_or_else(|| ToolError::InvalidArgs("missing 'new_name' parameter".into()))?;

        let scope = params["path"].as_str();

        match commands_project::rename_in_project_restricted(
            old_name,
            new_name,
            scope,
            &self.restrictions,
        ) {
            Ok(result) => {
                let mut summary = format!(
                    "Renamed '{}' → '{}': {} replacement{} across {} file{}.\n\nFiles changed:\n{}\n\n{}",
                    old_name,
                    new_name,
                    result.total_replacements,
                    if result.total_replacements == 1 { "" } else { "s" },
                    result.files_changed.len(),
                    if result.files_changed.len() == 1 { "" } else { "s" },
                    result.files_changed.iter().map(|f| format!("  - {f}")).collect::<Vec<_>>().join("\n"),
                    result.preview,
                );
                // Denied files are skipped, never silently dropped (#714).
                if let Some(note) = commands_project::format_denied_note(&result.skipped_denied) {
                    summary.push_str("\n\n");
                    summary.push_str(&note);
                }
                Ok(TR {
                    content: vec![Content::Text { text: summary }],
                    // #783: the written-file list is the only place the caller
                    // can learn which paths this call actually touched — the
                    // set is unknown until after the write, so it cannot be
                    // read off the arguments the way write_file/edit_file are.
                    // `prompt::record_rename_tool_writes` consumes this key.
                    details: serde_json::json!({ "files_written": result.written }),
                })
            }
            Err(msg) => Err(ToolError::Failed(msg)),
        }
    }
}

// ── ask_user agent tool ──────────────────────────────────────────────────

/// Tool that lets the model ask the user directed questions.
/// The user types their answer, which is returned as the tool result.
/// Only registered in interactive mode (when stdin is a terminal).
pub struct AskUserTool;

/// Show an `ask_user` question and tell a user who looked away (#1308):
/// yoyo is about to block on stdin until they answer.
fn show_question(question: &str) {
    eprintln!("\n{YELLOW}  ❓ {question}{RESET}");
    eprint!("{GREEN}  → {RESET}");
    io::stderr().flush().ok();
    crate::format::notify_wait::notify_waiting_for_user(question);
}

#[async_trait::async_trait]
impl AgentTool for AskUserTool {
    fn name(&self) -> &str {
        "ask_user"
    }

    fn label(&self) -> &str {
        "ask_user"
    }

    fn description(&self) -> &str {
        "Ask the user a question to get clarification or input. Use this when you need \
         specific information to proceed, like a preference, a decision, or context that \
         isn't available in the codebase. The user sees your question and types a response."
    }

    fn parameters_schema(&self) -> serde_json::Value {
        serde_json::json!({
            "type": "object",
            "properties": {
                "question": {
                    "type": "string",
                    "description": "The question to ask the user. Be specific and concise."
                }
            },
            "required": ["question"]
        })
    }

    async fn execute(
        &self,
        params: serde_json::Value,
        _ctx: yoagent::types::ToolContext,
    ) -> Result<yoagent::types::ToolResult, yoagent::types::ToolError> {
        use yoagent::types::{Content, ToolError, ToolResult as TR};

        let question = params
            .get("question")
            .and_then(|v| v.as_str())
            .ok_or_else(|| ToolError::InvalidArgs("Missing 'question' parameter".into()))?;

        // #1336 row 8: the question and its answer hold the terminal gate, as
        // the file confirm does, so the `▶ ask_user` line (drawn by the event
        // loop concurrently with this call) lands before the question or after
        // the answer, never on the answer line.
        let mut response = String::new();
        let read = crate::format::with_terminal_prompt(|| {
            use std::io::BufRead;
            show_question(question);
            io::stdin().lock().read_line(&mut response)
        });
        match read {
            Ok(0) | Err(_) => {
                return Ok(TR {
                    content: vec![Content::Text {
                        text: "(user provided no response)".to_string(),
                    }],
                    details: serde_json::Value::Null,
                });
            }
            _ => {}
        }

        let response = response.trim().to_string();
        if response.is_empty() {
            return Ok(TR {
                content: vec![Content::Text {
                    text: "(user provided empty response)".to_string(),
                }],
                details: serde_json::Value::Null,
            });
        }

        Ok(TR {
            content: vec![Content::Text { text: response }],
            details: serde_json::Value::Null,
        })
    }
}

// ── todo agent tool ──────────────────────────────────────────────────────

/// Agent tool for managing a task list during complex multi-step operations.
pub struct TodoTool;

#[async_trait::async_trait]
impl AgentTool for TodoTool {
    fn name(&self) -> &str {
        "todo"
    }

    fn label(&self) -> &str {
        "todo"
    }

    fn description(&self) -> &str {
        "Manage a task list to track progress on complex multi-step operations. \
         Use this to plan work, check off completed steps, and see what's remaining. \
         Available actions: list, add, done, wip, remove, clear."
    }

    fn parameters_schema(&self) -> serde_json::Value {
        serde_json::json!({
            "type": "object",
            "properties": {
                "action": {
                    "type": "string",
                    "enum": ["list", "add", "done", "wip", "remove", "clear"],
                    "description": "Action: list (show all), add (create task), done (mark complete), wip (mark in-progress), remove (delete task), clear (delete all)"
                },
                "description": {
                    "type": "string",
                    "description": "Task description (required for 'add')"
                },
                "id": {
                    "type": "integer",
                    "description": "Task ID number (required for 'done', 'wip', 'remove')"
                }
            },
            "required": ["action"]
        })
    }

    async fn execute(
        &self,
        params: serde_json::Value,
        _ctx: yoagent::types::ToolContext,
    ) -> Result<yoagent::types::ToolResult, yoagent::types::ToolError> {
        use yoagent::types::{Content, ToolError, ToolResult as TR};

        let action = params
            .get("action")
            .and_then(|v| v.as_str())
            .ok_or_else(|| ToolError::InvalidArgs("Missing required 'action' parameter".into()))?;

        let text =
            match action {
                "list" => {
                    let items = commands_todo::todo_list();
                    if items.is_empty() {
                        "No tasks. Use action 'add' to create one.".to_string()
                    } else {
                        commands_todo::format_todo_list(&items)
                    }
                }
                "add" => {
                    let desc = params
                        .get("description")
                        .and_then(|v| v.as_str())
                        .ok_or_else(|| {
                            ToolError::InvalidArgs("Missing 'description' for add action".into())
                        })?;
                    let id = commands_todo::todo_add(desc);
                    format!("Added task #{id}: {desc}")
                }
                "done" => {
                    let id = params.get("id").and_then(|v| v.as_u64()).ok_or_else(|| {
                        ToolError::InvalidArgs("Missing 'id' for done action".into())
                    })? as usize;
                    commands_todo::todo_update(id, commands_todo::TodoStatus::Done)
                        .map_err(ToolError::Failed)?;
                    format!("Task #{id} marked as done ✓")
                }
                "wip" => {
                    let id = params.get("id").and_then(|v| v.as_u64()).ok_or_else(|| {
                        ToolError::InvalidArgs("Missing 'id' for wip action".into())
                    })? as usize;
                    commands_todo::todo_update(id, commands_todo::TodoStatus::InProgress)
                        .map_err(ToolError::Failed)?;
                    format!("Task #{id} marked as in-progress")
                }
                "remove" => {
                    let id = params.get("id").and_then(|v| v.as_u64()).ok_or_else(|| {
                        ToolError::InvalidArgs("Missing 'id' for remove action".into())
                    })? as usize;
                    let item = commands_todo::todo_remove(id).map_err(ToolError::Failed)?;
                    format!("Removed task #{id}: {}", item.description)
                }
                "clear" => {
                    commands_todo::todo_clear();
                    "All tasks cleared.".to_string()
                }
                other => {
                    return Err(ToolError::InvalidArgs(format!(
                        "Unknown action '{other}'. Use: list, add, done, wip, remove, clear"
                    )));
                }
            };

        Ok(TR {
            content: vec![Content::Text { text }],
            details: serde_json::Value::Null,
        })
    }
}

// ---------------------------------------------------------------------------
// WebSearchTool — agent-callable web search (SearXNG if YOYO_SEARXNG_URL, else Exa if EXA_API_KEY, else DuckDuckGo)
// ---------------------------------------------------------------------------

/// Search the web and return results the agent can use during problem-solving.
pub(crate) struct WebSearchTool;

/// The `web_search` description for the backend that will actually run.
/// `exa` must come from `commands_web::exa_api_key_set`, the same predicate
/// `web_search_and_read` uses at call time (#1266: the description used to say
/// DuckDuckGo even when Exa ran, and offered `depth` to a backend ignoring it).
fn web_search_description(exa: bool) -> &'static str {
    if exa {
        "Search the web using the Exa API (EXA_API_KEY is set). Returns a list of search \
         results with titles, URLs, and snippets; falls back to DuckDuckGo if Exa fails. \
         Use this when you need to look up documentation, find solutions to errors, or \
         research unfamiliar topics. Optional 'depth' parameter (applies to Exa only): \
         'auto' (default) for quick lookups, 'deep' for thorough research on \
         complex/comparison queries."
    } else {
        "Search the web by scraping DuckDuckGo's HTML page (EXA_API_KEY is not set). Returns \
         a list of search results with titles, URLs, and snippets. DuckDuckGo may refuse \
         automated requests with a bot challenge; that is reported as an error, not as zero \
         results. Use this when you need to look up documentation, find solutions to errors, \
         or research unfamiliar topics. The 'depth' parameter ('auto' or 'deep') applies only to the Exa backend \
         and is ignored here."
    }
}

#[async_trait::async_trait]
impl AgentTool for WebSearchTool {
    fn name(&self) -> &str {
        "web_search"
    }

    fn label(&self) -> &str {
        "WebSearch"
    }

    fn description(&self) -> &str {
        match commands_web::searxng_base_url() {
            Some(base) => commands_web::searxng_tool_description(&base), // #1285
            None => web_search_description(commands_web::exa_api_key_set()),
        }
    }

    fn parameters_schema(&self) -> serde_json::Value {
        serde_json::json!({
            "type": "object",
            "properties": {
                "query": {
                    "type": "string",
                    "description": "The search query"
                },
                "max_results": {
                    "type": "integer",
                    "description": "Maximum number of results to return (default: 5, max: 20)"
                },
                "depth": {
                    "type": "string",
                    "description": "Search depth (Exa backend only; ignored by the DuckDuckGo fallback): 'auto' (default) for quick lookups, 'deep' for thorough research on complex/comparison queries",
                    "enum": ["auto", "deep"]
                }
            },
            "required": ["query"]
        })
    }

    async fn execute(
        &self,
        params: serde_json::Value,
        _ctx: yoagent::types::ToolContext,
    ) -> Result<yoagent::types::ToolResult, yoagent::types::ToolError> {
        use yoagent::types::{Content, ToolError, ToolResult as TR};

        let query = params["query"]
            .as_str()
            .ok_or_else(|| ToolError::InvalidArgs("missing 'query' parameter".into()))?;

        if query.trim().is_empty() {
            return Err(ToolError::InvalidArgs(
                "'query' parameter must not be empty".into(),
            ));
        }

        let max_results = params["max_results"]
            .as_u64()
            .map(|n| n.min(20) as usize)
            .unwrap_or(5);

        let depth = params["depth"].as_str().unwrap_or("auto");
        let search_type = match depth {
            "deep" => "deep",
            _ => "auto",
        };

        let result = commands_web::web_search_and_read(query, max_results, search_type);
        Ok(TR {
            content: vec![Content::Text { text: result }],
            details: serde_json::json!({}),
        })
    }
}

// ---------------------------------------------------------------------------
// Permission persistence — offer to save "always" approvals to .yoyo.toml
// ---------------------------------------------------------------------------

use std::collections::HashSet;
use std::sync::Mutex;

/// Simplify a bash command into a glob pattern suitable for the allow list.
///
/// Heuristic: keep the first 2 tokens (base command + subcommand), append `*`.
/// This produces patterns like `cargo test*`, `npm run*`, `git commit*`.
pub fn simplify_command_pattern(cmd: &str) -> String {
    let tokens: Vec<&str> = cmd.split_whitespace().collect();
    let base = match tokens.len() {
        0 => return "*".to_string(),
        1 => tokens[0].to_string(),
        _ => format!("{} {}", tokens[0], tokens[1]),
    };
    format!("{base}*")
}

/// Track which patterns we've already offered to save this session,
/// so we don't repeatedly ask for the same base pattern.
fn already_offered_persistence(pattern: &str) -> bool {
    static OFFERED: std::sync::LazyLock<Mutex<HashSet<String>>> =
        std::sync::LazyLock::new(|| Mutex::new(HashSet::new()));
    let mut set = OFFERED.lock().unwrap_or_else(|e| e.into_inner());
    !set.insert(pattern.to_string())
}

/// #1276: the allow pattern an "always" answer may offer to save, built from
/// the command inside the confirm text, never from its warning; `None` when the
/// check cannot read the command, since no saved pattern may approve that (#1202).
pub(crate) fn persist_offer_pattern(confirm_text: &str) -> Option<String> {
    let cmd = warned_command(confirm_text);
    let readable = crate::bash_parse::unanalyzable_reason(cmd).is_none();
    readable.then(|| simplify_command_pattern(cmd))
}

/// After the user says "always", offer to persist the pattern to .yoyo.toml.
/// Returns without action if the pattern was already offered this session.
fn offer_persist_pattern(pattern: String) {
    // Don't re-ask if we already offered this pattern this session
    if already_offered_persistence(&pattern) {
        return;
    }

    eprint!(
        "{DIM}  Save '{pattern}' to .yoyo.toml allow list? ({GREEN}y{RESET}{DIM}/{RED}n{RESET}{DIM}) {RESET}"
    );
    io::stderr().flush().ok();

    let mut response = String::new();
    let stdin = io::stdin();
    use std::io::BufRead;
    if stdin.lock().read_line(&mut response).is_err() {
        return;
    }
    let response = response.trim().to_lowercase();
    if matches!(response.as_str(), "y" | "yes") {
        match crate::config::append_allow_pattern(&pattern) {
            Ok(path) => {
                eprintln!("{GREEN}  ✓ Saved to {}{RESET}", path.display());
            }
            Err(e) => {
                eprintln!("{RED}  ✗ Could not save: {e}{RESET}");
            }
        }
    }
}

/// Build the hook registry the tool set wires into every tool.
///
/// Extracted from `build_tools`' body (Day 202) so that a *second* caller can
/// hand the same registry to tools that are pushed outside `build_tools` (the
/// RLM pair, `sub_agent` / `shared_state`, pushed in `agent_builder.rs`).
/// Building a second registry there instead would be two registries that agree
/// today — the "two doors, one policy, one deaf" shape this repo has shipped
/// more than once. One registry, passed through, is the whole point.
pub(crate) fn build_hook_registry(
    audit: bool,
    shell_hooks: Vec<hooks::ShellHook>,
) -> Arc<HookRegistry> {
    let mut registry = HookRegistry::new();
    if audit {
        registry.register(Box::new(AuditHook));
    }
    for hook in shell_hooks {
        registry.register(Box::new(hook));
    }
    Arc::new(registry)
}

/// Build the tool set, optionally with a bash confirmation prompt.
/// When `auto_approve` is false (default), bash commands and file writes require user approval.
/// The "always" option sets a session-wide flag so subsequent operations are auto-approved.
/// The same `always_approved` flag is shared across bash, write_file, and edit_file.
/// When `permissions` has patterns, matching commands/paths are auto-approved or auto-denied.
/// When `dir_restrictions` has rules, file tools check paths before executing.
/// When `audit` is true, all tools are wrapped with the AuditHook via the hook system.
/// When `bash_cwd` is `Some(path)`, the bash tool runs every command with that
/// working directory (used by `/spawn` worktree isolation); `None` keeps the
/// process cwd — the default for interactive and normal-agent use.
///
/// Kept as a thin wrapper over `build_tools_with_hooks` so that this 7-argument
/// signature — called by `hooks.rs` tests and by several tests in this module —
/// stays byte-identical. The two halves are a matched pair rather than duplicate
/// doors: this one owns the registry, `build_tools_with_hooks` takes one, and
/// only the latter can be shared with tools built outside this function.
/// Only exercised by tests today (`agent_builder.rs` shares a registry instead);
/// kept as the no-registry entry point, the same shape `context.rs`'s
/// `get_project_file_listing` carries.
#[cfg_attr(not(test), allow(dead_code))]
pub fn build_tools(
    auto_approve: bool,
    permissions: &cli::PermissionConfig,
    dir_restrictions: &cli::DirectoryRestrictions,
    max_tool_output: usize,
    audit: bool,
    shell_hooks: Vec<hooks::ShellHook>,
    bash_cwd: Option<String>,
) -> Vec<Box<dyn AgentTool>> {
    let hooks = build_hook_registry(audit, shell_hooks);
    build_tools_with_hooks(
        auto_approve,
        permissions,
        dir_restrictions,
        max_tool_output,
        &hooks,
        bash_cwd,
    )
}

/// What sits between a soft warning and the command in the confirm text.
const WARNED_COMMAND_SEP: &str = "\nCommand: ";

/// The confirm text `execute` hands the callback for a warned command.
pub(crate) fn warned_confirm_text(warning: &str, command: &str) -> String {
    format!("⚠️  {warning}{WARNED_COMMAND_SEP}{command}")
}

/// The command inside a confirm text: `execute` hands the callback either the
/// command or `⚠️  {warning}{WARNED_COMMAND_SEP}{command}`.
pub(crate) fn warned_command(text: &str) -> &str {
    text.strip_prefix("⚠️")
        .and_then(|t| t.split_once(WARNED_COMMAND_SEP))
        .map_or(text, |(_, c)| c)
}

/// Build the bash tool for one session. User `deny` patterns are installed on
/// the tool itself (`StreamingBashTool::user_deny`, checked in `execute`), so
/// they bind on every path: `--yes` gets no confirm closure at all, and a prior
/// "always" short-circuits the closure. The closure therefore receives an
/// allow-only copy of the permissions — one home for deny, not two.
pub(crate) fn build_bash_tool(
    auto_approve: bool,
    permissions: &cli::PermissionConfig,
    always_approved: &Arc<AtomicBool>,
    bash_cwd: Option<String>,
) -> StreamingBashTool {
    let mut base_bash = match bash_cwd {
        Some(cwd) => StreamingBashTool::default().with_cwd(cwd),
        None => StreamingBashTool::default(),
    };
    base_bash.user_deny = permissions.deny.clone();
    base_bash.scrub_vars = crate::subprocess_env::scrub_vars_for_session();
    if auto_approve {
        base_bash.refuse_warned = crate::warned_policy::refuses_warned();
        return base_bash;
    }
    let flag = Arc::clone(always_approved);
    let perms = cli::PermissionConfig {
        allow: permissions.allow.clone(),
        deny: Vec::new(),
    };
    base_bash.with_confirm(move |cmd: &str| {
        // "always", then the allow list, approve without asking, except a
        // command yoyo cannot read (#1202 step 1: fails closed to a prompt).
        // #1202 step 2: an allow rule approves only a word-only tree whose
        // every command it covers (`tree_allow_verdict`).
        // #1277 Q2: so is a yoyo started with --yes (`confirm_plan`).
        use crate::bash_parse::{confirm_answer, confirm_plan, PrePrompt};
        let always = flag.load(Ordering::Relaxed);
        let exe = std::env::current_exe().ok();
        let plan = confirm_plan(
            cmd,
            warned_command(cmd),
            always,
            &|c| perms.check(c),
            exe.as_deref(),
        );
        let (allow, tree_ask, unreadable) = (plan.allow, plan.tree_ask, plan.unreadable);
        match plan.route {
            PrePrompt::Approve => {
                let label = if always { "Auto-approved" } else { "Permitted" };
                let shown = truncate_with_ellipsis(cmd, 120);
                eprintln!("{GREEN}  ✓ {label}: {RESET}{shown}");
                return true;
            }
            PrePrompt::Refuse => {
                let shown = truncate_with_ellipsis(cmd, 120);
                eprintln!("{RED}  ✗ Denied by permission rule: {RESET}{shown}");
                return false;
            }
            PrePrompt::Ask => {}
        }
        // #1336 row 4: the warnings, the question, the answer and the save
        // offer hold the terminal gate, so no spinner frame or `▶` line lands
        // between the question and the typed answer (measured: the `▶ $ cmd`
        // label was drawn after the question in 4 of 30 pty runs before this).
        crate::format::with_terminal_prompt(|| {
            let unread = unreadable.is_some();
            if let Some(reason) = unreadable.filter(|r| !cmd.contains(r.as_str())) {
                eprintln!("{YELLOW}  ⚠ {reason}{RESET}");
            }
            if let Some(why) = tree_ask.as_ref().filter(|_| !unread) {
                eprintln!("{YELLOW}  ⚠ Asking: {why}{RESET}");
            }
            if let Some(why) = plan.nested_yes.as_ref() {
                eprintln!("{YELLOW}  ⚠ Asking: {why}{RESET}");
            }
            if always || allow == Some(true) || tree_ask.is_some() {
                eprintln!("{DIM}  (asking even though \"always\" or an allow rule matched){RESET}");
            }
            use std::io::BufRead;
            // Show the command and ask for approval
            let offer_always = plan.nested_yes.is_none();
            let choices = match offer_always {
                true => format!("{GREEN}y{RESET}/{RED}n{RESET}/{GREEN}a{RESET}lways"),
                false => format!("{GREEN}y{RESET}/{RED}n{RESET}"),
            };
            eprint!(
                "{YELLOW}  ⚠ Allow: {RESET}{}{YELLOW} ? {RESET}({choices}) ",
                truncate_with_ellipsis(cmd, 120)
            );
            io::stderr().flush().ok();
            crate::format::notify_wait::notify_waiting_for_user(&format!("allow `{cmd}`?"));
            let mut response = String::new();
            let stdin = io::stdin();
            if stdin.lock().read_line(&mut response).is_err() {
                return false;
            }
            let (approved, set_always) = confirm_answer(&response, offer_always);
            if set_always {
                flag.store(true, Ordering::Relaxed);
                eprintln!(
                    "{GREEN}  ✓ All subsequent operations will be auto-approved this session.{RESET}"
                );
                // Offer to persist the command's pattern; none if unanalyzable (#1276)
                if let Some(pattern) = persist_offer_pattern(cmd) {
                    offer_persist_pattern(pattern);
                }
            }
            approved
        })
    })
}

/// Stem of yoagent's `ReadLog` overwrite refusal (`tools/file.rs`, 0.27.2),
/// matched by `prompt_retry::is_deterministic_tool_error` so the refusal does
/// not trigger an auto-retry. A copy of a dependency's text: pinned against
/// the real refusal in `tools_read_log_tests.rs`, so it fails there if yoagent
/// rewords it.
pub const READ_LOG_REFUSAL_STEM: &str =
    " so writing the whole file would delete lines you have not seen";

/// Build the tool set against a caller-owned hook registry.
///
/// This is `build_tools`' body with the registry construction lifted out, so a
/// caller can build the SAME registry once and share it with tools it pushes
/// itself (`agent_builder.rs` wraps `sub_agent` and `shared_state` with it).
/// An empty registry is the default population — no `[hooks.*]` configured —
/// and then every `maybe_hook` returns its tool unwrapped, so the resulting
/// tool vector is byte-identical to what `build_tools` produced before this
/// seam existed.
pub fn build_tools_with_hooks(
    auto_approve: bool,
    permissions: &cli::PermissionConfig,
    dir_restrictions: &cli::DirectoryRestrictions,
    max_tool_output: usize,
    hooks: &Arc<HookRegistry>,
    bash_cwd: Option<String>,
) -> Vec<Box<dyn AgentTool>> {
    build_tools_with_jobs(
        auto_approve,
        permissions,
        dir_restrictions,
        max_tool_output,
        hooks,
        bash_cwd,
        None,
    )
}

/// [`build_tools_with_hooks`] plus background jobs (#1428): with a tracker,
/// bash offers `run_in_background` and `bash_job` is pushed beside it. Only
/// the main agent passes one (`agent_builder`), and only when neither tool is
/// disabled, so a session that cannot ask about a job cannot start one.
#[allow(clippy::too_many_arguments)]
pub(crate) fn build_tools_with_jobs(
    auto_approve: bool,
    permissions: &cli::PermissionConfig,
    dir_restrictions: &cli::DirectoryRestrictions,
    max_tool_output: usize,
    hooks: &Arc<HookRegistry>,
    bash_cwd: Option<String>,
    bg_jobs: Option<crate::commands_bg::BackgroundJobTracker>,
) -> Vec<Box<dyn AgentTool>> {
    // Shared flag: when any tool gets "always", all tools skip prompts
    let always_approved = Arc::new(AtomicBool::new(false));

    let mut bash = build_bash_tool(auto_approve, permissions, &always_approved, bash_cwd);
    bash.bg_jobs = bg_jobs.clone();

    // Build write_file and edit_file with optional confirmation prompts.
    // In auto_edit mode, file operations are auto-approved but bash still confirms.
    let auto_edit = is_auto_edit();
    // One yoagent `ReadLog` per agent, shared by its read_file and write_file
    // only: write_file refuses to overwrite a file THIS agent read in part, or
    // one changed on disk since that partial read (#1094 items 3, 4). Children
    // get their own (`sub_agent_child_tools_with`). yoyo's process-wide
    // `partial_read_guard` still runs too: it sees truncation, this does not.
    let read_log = ReadLog::new();
    let write_tool: Box<dyn AgentTool> = if auto_approve || auto_edit {
        maybe_guard(
            Box::new(WriteFileTool::new().with_read_log(read_log.clone())),
            dir_restrictions,
        )
    } else {
        maybe_guard(
            maybe_confirm(
                Box::new(WriteFileTool::new().with_read_log(read_log.clone())),
                &always_approved,
                permissions,
            ),
            dir_restrictions,
        )
    };
    let edit_tool: Box<dyn AgentTool> = if auto_approve || auto_edit {
        maybe_guard(Box::new(EditFileTool::new()), dir_restrictions)
    } else {
        maybe_guard(
            maybe_confirm(Box::new(EditFileTool::new()), &always_approved, permissions),
            dir_restrictions,
        )
    };

    // Build rename_symbol tool with optional confirmation (it writes files)
    let rename_tool: Box<dyn AgentTool> = if auto_approve || auto_edit {
        Box::new(RenameSymbolTool::new(dir_restrictions))
    } else {
        maybe_confirm(
            Box::new(RenameSymbolTool::new(dir_restrictions)),
            &always_approved,
            permissions,
        )
    };

    // Shared failure tracker for recovery hints — counts per-tool failures
    // so hints escalate from diagnostic to alternative suggestions.
    let failure_tracker = ToolFailureTracker::new();

    let mut tools = vec![
        maybe_hook(
            with_recovery_hints(
                with_truncation(with_read_guard_bash(Box::new(bash)), max_tool_output),
                &failure_tracker,
            ),
            hooks,
        ),
        maybe_hook(
            with_recovery_hints(
                with_truncation(
                    maybe_guard(
                        Box::new(ReadFileTool::default().with_read_log(read_log)),
                        dir_restrictions,
                    ),
                    max_tool_output,
                ),
                &failure_tracker,
            ),
            hooks,
        ),
        maybe_hook(
            with_recovery_hints(
                with_truncation(
                    with_read_guard(with_auto_check(write_tool)),
                    max_tool_output,
                ),
                &failure_tracker,
            ),
            hooks,
        ),
        maybe_hook(
            with_recovery_hints(
                with_truncation(
                    with_read_guard(with_smart_edit(with_auto_check(edit_tool))),
                    max_tool_output,
                ),
                &failure_tracker,
            ),
            hooks,
        ),
        maybe_hook(
            with_recovery_hints(
                with_truncation(
                    maybe_guard(Box::new(ListFilesTool::default()), dir_restrictions),
                    max_tool_output,
                ),
                &failure_tracker,
            ),
            hooks,
        ),
        maybe_hook(
            with_recovery_hints(
                with_truncation(
                    maybe_guard(Box::new(SearchTool::default()), dir_restrictions),
                    max_tool_output,
                ),
                &failure_tracker,
            ),
            hooks,
        ),
        maybe_hook(
            with_recovery_hints(
                with_truncation(with_read_guard(rename_tool), max_tool_output),
                &failure_tracker,
            ),
            hooks,
        ),
    ];

    // Only add ask_user in interactive mode (stdin is a terminal).
    // In piped mode or test environments, this tool isn't available.
    if std::io::stdin().is_terminal() {
        tools.push(maybe_hook(Box::new(AskUserTool), hooks));
    }

    // TodoTool is always available — it only modifies in-memory state, not filesystem
    tools.push(maybe_hook(Box::new(TodoTool), hooks));

    // WebSearchTool — agent-callable web search (always available), with a
    // session-wide call cap as a runaway-loop circuit breaker.
    tools.push(maybe_hook(
        with_recovery_hints(
            with_session_cap(
                with_truncation(Box::new(WebSearchTool), max_tool_output),
                SESSION_TOOL_CALL_CAP,
            ),
            &failure_tracker,
        ),
        hooks,
    ));

    if let Some(tracker) = bg_jobs {
        let job_tool = Box::new(bg_job_tool::BashJobTool::new(tracker));
        tools.push(maybe_hook(job_tool, hooks));
    }

    // In lite mode (small context window), augment tool descriptions with
    // JSON format examples so small/local LLMs can produce valid tool calls.
    if crate::cli_config::effective_context_tokens() <= 16_000 {
        tools = tools.into_iter().map(with_lite_description).collect();
    }

    tools
}

/// Build a SubAgentTool that inherits the parent's provider/model/key.
/// The sub-agent gets basic tools with inherited directory restrictions
/// (no permission prompts, no sub-agent recursion).
///
/// Returns `(SubAgentTool, SharedState)` — the `SharedState` handle lets the
/// parent agent pre-populate or read shared variables. The sub-agent
/// automatically receives a `shared_state` tool (via yoagent's
/// `SharedStateTool`) so it can read/write the same store.
/// Hard cap on sub-agent nesting depth. `depth 0` = the top-level parent's
/// direct child; each nested `sub_agent` tool increments the depth by one.
/// Matches the depth-3 cap documented in CLAUDE.md's RLM substrate section.
/// The tool tree is finite by construction: the leaf level
/// (`depth == MAX_SUB_AGENT_DEPTH - 1`) omits the nested `sub_agent` tool, so
/// recursion cannot continue past the cap.
const MAX_SUB_AGENT_DEPTH: usize = 3;

/// Decide what `(provider, model)` the sub-agent's one fallback attempt should
/// use, or `None` when there is no usable fallback.
///
/// Pure so the gate is table-tested: the **`None` branch is the whole
/// regression surface**, because it is every user who has not configured a
/// fallback and it must leave the `sub_agent` tool byte-identical to before.
///
/// Rules, in order:
/// - no `fallback_model` (or an empty one) → `None`. A fallback *provider*
///   alone is not enough here: `try_switch_to_fallback` can default the model
///   for a whole session, but a sub-agent tool is built once at startup and a
///   guessed model is not worth a silent second API bill.
/// - the fallback provider is `fallback_provider` when set, else the primary's.
/// - the result must actually **differ** from the primary in provider or
///   model, otherwise the retry is a second identical call → `None`.
pub(crate) fn sub_agent_fallback_target(
    provider: &str,
    model: &str,
    fallback_provider: Option<&str>,
    fallback_model: Option<&str>,
) -> Option<(String, String)> {
    let fb_model = fallback_model.map(str::trim).filter(|m| !m.is_empty())?;
    let fb_provider = fallback_provider
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .unwrap_or(provider);
    if fb_provider == provider && fb_model == model {
        return None;
    }
    Some((fb_provider.to_string(), fb_model.to_string()))
}

/// Resolve the API key for a sub-agent fallback attempt.
///
/// Same provider → the key already in hand. Different provider → its own env
/// var, and an unset/empty one **refuses the fallback** (`None`) rather than
/// retrying with the primary's credential, which would surface as a baffling
/// 401. Same rule, same reason as `AgentConfig::try_switch_to_fallback`.
fn sub_agent_fallback_key(
    primary_provider: &str,
    primary_key: &str,
    fallback_provider: &str,
) -> Option<String> {
    if fallback_provider == primary_provider {
        return Some(primary_key.to_string());
    }
    match cli::provider_api_key_env(fallback_provider) {
        Some(env_var) => match std::env::var(env_var) {
            Ok(key) if !key.is_empty() => Some(key),
            _ => None,
        },
        // Keyless/local provider (e.g. ollama) — no key required.
        None => Some(String::new()),
    }
}

/// Compose the tool set a dispatched sub-agent receives, filtered by the
/// parent's `disallowed` list.
///
/// **Extracted as a list-taking seam for #887**, whose subject is
/// `--restricted`: that flag removes command-running tools from the *parent*
/// via a single `retain` in `agent_builder.rs`, and a dispatched sub-agent
/// built its own `bash` regardless — so confinement was one `sub_agent` hop
/// away. Closing that hop needs the parent's list to reach this composition,
/// and this is the seam it will arrive through.
///
/// **The only call site passes `&[]`, so production is byte-identical**: same
/// tools, in the same order, with the same wrapping. That is the entire
/// regression surface of this extraction and it is what the near-miss guard
/// asserts with a whole-vector `assert_eq!` rather than a `contains`.
///
/// Filtering reuses `agent_builder::tool_name_disallowed` — the pure half
/// #887 is waiting on — rather than a second predicate, because two copies of
/// a rule agree the day they are written and diverge forever after (the
/// `significant_braces` precedent).
///
/// **Stated limit, so a later reader does not "fix" it back:** the recursive
/// `sub_agent` tool is pushed by the caller *after* this returns and is
/// therefore not filtered here. That is deliberate and it *matches the
/// parent*: `agent_builder.rs` also pushes `sub_agent` after its own
/// `retain`, so a `sub_agent` entry in a disallow list filters nothing at
/// either level. Making it bite is a separate decision at a separate seam,
/// not a silent side effect of this move.
///
/// The write-class file tools a `--read-only-subagents` child loses (#881
/// slice 1). These are exactly the three `ReadModeGuardTool` already refuses in
/// `/read` mode, so "read-only" means the same thing on both surfaces rather
/// than two enumerations of one idea drifting apart.
///
/// **`bash` is deliberately NOT here, and a later reader must not "fix" it in.**
/// The rivals this follows (Claude Code's Explore, Cursor's explore) deny
/// *Write and Edit*, and `bash` is the tool a discovery agent actually works
/// with — `rg`, `ls`, `git log`, `cat`. Removing it would not harden the
/// confinement so much as make the mode useless for the one job it exists for.
/// The honest consequence, stated here and in the help text rather than
/// implied: **this is a NARROWING, not a sandbox** — a read-only child can
/// still write through `bash`. A caller who wants that closed adds `bash` to
/// their own `--disallowed-tools`, which unions with this list rather than
/// being replaced by it.
pub(crate) const READ_ONLY_CHILD_REMOVED_TOOLS: &[&str] =
    &["write_file", "edit_file", "rename_symbol"];

/// Fold `READ_ONLY_CHILD_REMOVED_TOOLS` into whatever disallow list the caller
/// already has, deduped.
///
/// **Union, never replacement, and that is the safety property rather than a
/// nicety.** A user who already passed `--disallowed-tools read_file` keeps
/// that entry, so this can only ever *narrow* what a child may do and can never
/// widen a fence the caller is already living inside. Same asymmetry
/// `restricted::restricted_disallowed_tools` encodes for `--restricted` (Day 188), and
/// the same one `gate_project_permissions` encodes for project config: refuse
/// the granting direction, keep the narrowing one verbatim.
///
/// Pure by construction — the `--read-only-subagents` global is read by the
/// thin wrapper at the single call site, never here, so the decision is
/// table-testable without touching a process-wide switch (the
/// `apply_effort_hint` / `apply_effort_hint_with` split, which
/// `tests/global_state_races.rs` names as its *best* remedy).
pub(crate) fn read_only_child_disallowed(base: &[String]) -> Vec<String> {
    let mut tools = base.to_vec();
    for name in READ_ONLY_CHILD_REMOVED_TOOLS {
        let name = (*name).to_string();
        if !tools.contains(&name) {
            tools.push(name);
        }
    }
    tools
}

/// The one user-deny predicate and refusal text, read by the parent's
/// `StreamingBashTool::execute` and the child's `UserDenyBashTool`.
pub(crate) fn user_deny_refusal(user_deny: &[String], command: &str) -> Option<String> {
    let glob = crate::config::glob_match;
    if let Some(pattern) = user_deny.iter().find(|p| glob(p, command)) {
        return Some(format!(
            "Command blocked by your permission rules: matches deny pattern '{pattern}'."
        ));
    }
    // #1010: each segment, assignments stripped; then indirect command words.
    crate::safety::user_deny_spelling_refusal(user_deny, command, glob)
}

// The hard deny list and its token-aware predicate live in `hard_deny.rs`;
// parent and child bash both go through this one `hard_deny_refusal`.
pub(crate) use crate::hard_deny::{hard_deny_refusal, HARD_DENY_PATTERNS};

/// Layer 2 for a child (#977): where the parent would have ASKED the user
/// (`analyze_bash_command` flags it and the parent has a confirm prompt), the
/// child has nobody to ask, so it refuses. Without a parent prompt (piped,
/// `--yes`) the parent allows such commands, and so does the child.
pub(crate) fn child_confirm_refusal(
    parent_confirms: bool,
    command: &str,
    pinned_cwd: Option<&str>,
) -> Option<String> {
    if !parent_confirms {
        return None;
    }
    // #1202 step 1: what the parent would ask about even after "always".
    // #1277 Q2: and a yoyo started with --yes, which the parent always asks about.
    let exe = std::env::current_exe().ok();
    let warning = child_bash_warning(command, pinned_cwd)
        .or_else(|| crate::bash_parse::unanalyzable_reason(command))
        .or_else(|| crate::bash_parse::starts_auto_approving_yoyo(command, exe.as_deref()))?;
    Some(crate::warned_policy::needs_confirmation(
        "a sub-agent",
        &warning,
        "Return this step to the parent agent and let it run the command itself, \
         where the user can confirm it.",
    ))
}

/// #1231: under a parent that refuses warned commands, the child refuses them
/// with the parent's own text, so delegating is never a way around it.
pub(crate) fn child_unattended_refusal(
    refuse: bool,
    command: &str,
    pinned_cwd: Option<&str>,
) -> Option<String> {
    refuse
        .then(|| child_bash_warning(command, pinned_cwd))
        .flatten()
        .map(|w| crate::warned_policy::unattended_refusal(&w))
}

/// #1245: a child is judged in the folder its bash runs in, its pin (a /spawn
/// worker's folder) or else the process cwd, as `StreamingBashTool` (#1229).
fn child_bash_warning(command: &str, pinned_cwd: Option<&str>) -> Option<String> {
    let runs_in = pinned_cwd.map(std::path::PathBuf::from);
    let runs_in = runs_in.or_else(|| std::env::current_dir().ok());
    analyze_bash_command_in(command, runs_in.as_deref())
}

/// A sub-agent child's bash is yoagent's raw `BashTool`, which never sees
/// `StreamingBashTool`'s checks; this wrapper applies them on the child door:
/// the hard deny list, the user's deny list, and the confirm-inheritance rule.
struct UserDenyBashTool {
    inner: Arc<dyn AgentTool>,
    user_deny: Vec<String>,
    cd_deny: crate::cd_deny::DenyAdditions,
    parent_confirms: bool,
    /// The parent's pinned cwd (spawn workers), if any. `Some` → refuse git
    /// redirection escapes exactly as `StreamingBashTool::execute` does;
    /// `None` (every ordinary session) → the check is never called.
    pinned_cwd: Option<String>,
}

#[async_trait::async_trait]
impl AgentTool for UserDenyBashTool {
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
        ctx: yoagent::types::ToolContext,
    ) -> Result<yoagent::types::ToolResult, yoagent::types::ToolError> {
        let command = params.get("command").and_then(|v| v.as_str());
        let pin = self.pinned_cwd.as_deref();
        let refusal = command.and_then(|c| {
            child_git_redirection_refusal(pin, c)
                .or_else(|| hard_deny_refusal(HARD_DENY_PATTERNS, c))
                .or_else(|| {
                    crate::cd_deny::effective_user_deny_refusal(&self.user_deny, &self.cd_deny, c)
                })
                .or_else(|| child_confirm_refusal(self.parent_confirms, c, pin))
                .or_else(|| {
                    child_unattended_refusal(crate::warned_policy::refuses_warned(), c, pin)
                })
        });
        if let Some(refusal) = refusal {
            return Err(yoagent::types::ToolError::Failed(refusal));
        }
        self.inner.execute(params, ctx).await
    }
}

/// Layer 3 for a child (#977): under a pinned-cwd parent, the parent's own
/// git-redirection check and wording; with no pin, never called.
pub(crate) fn child_git_redirection_refusal(
    pinned_cwd: Option<&str>,
    command: &str,
) -> Option<String> {
    let cwd = pinned_cwd?;
    let reason = crate::safety::detect_git_redirection_escape(command, std::path::Path::new(cwd))?;
    Some(crate::safety::git_redirection_refusal_message(
        &reason,
        cwd,
        crate::format::is_plain_output(),
    ))
}

pub(crate) fn sub_agent_child_tools(
    restrictions: &DirectoryRestrictions,
    disallowed: &[String],
    user_deny: &[String],
    parent_confirms: bool,
    pinned_cwd: Option<&str>,
) -> Vec<Arc<dyn AgentTool>> {
    sub_agent_child_tools_with(
        restrictions,
        disallowed,
        user_deny,
        parent_confirms,
        pinned_cwd,
        crate::cd_deny::cd_added_deny_handle(),
    )
}

/// `sub_agent_child_tools` with the `/cd` deny list injected (tests pass a local one).
pub(crate) fn sub_agent_child_tools_with(
    restrictions: &DirectoryRestrictions,
    disallowed: &[String],
    user_deny: &[String],
    parent_confirms: bool,
    pinned_cwd: Option<&str>,
    cd_deny: crate::cd_deny::DenyAdditions,
) -> Vec<Arc<dyn AgentTool>> {
    let (r, d, u) = (restrictions, disallowed, user_deny);
    sub_agent_child_tools_with_jobs(r, d, u, parent_confirms, pinned_cwd, cd_deny, None)
}

/// `jobs` (#1431): the `sub_agent` child's own tracker, which gives its bash
/// `run_in_background` and the timeout hint, plus a `bash_job`; `None` keeps
/// yoagent's plain bash (`explore_agent` and the reviewer, read-only children).
pub(crate) fn sub_agent_child_tools_with_jobs(
    restrictions: &DirectoryRestrictions,
    disallowed: &[String],
    user_deny: &[String],
    parent_confirms: bool,
    pinned_cwd: Option<&str>,
    cd_deny: crate::cd_deny::DenyAdditions,
    jobs: Option<crate::commands_bg::BackgroundJobTracker>,
) -> Vec<Arc<dyn AgentTool>> {
    // Sub-agent gets standard yoagent tools — no permission guards needed
    // since the parent already authorized the delegation.
    //
    // Two boundaries ARE inherited, because a child must not be a way around a
    // promise the parent made to the user:
    //   1. Directory restrictions (`maybe_guard_arc`) — path-based security.
    //   2. `/read` and `/plan` mode (`with_read_guard_arc` /
    //      `with_read_guard_bash_arc`) — the same `ReadModeGuardTool` the main
    //      agent uses, checked at call time, transparent when no mode is on
    //      and during `/plan apply`.
    //
    //   3. `UserDenyBashTool`, calling the parent's own predicates: the hard
    //      deny list (`HARD_DENY_PATTERNS`), the user's `permissions.deny`, and
    //      `analyze_bash_command` — refused when the parent would have asked
    //      the user (`parent_confirms`), allowed when it would not (piped/--yes).
    //
    //   4. Layer 3 of #977: under a pinned-cwd parent (spawn workers), the
    //      child's bash runs in the same pinned cwd and refuses the same git
    //      redirection escapes with the parent's wording
    //      (`child_git_redirection_refusal`). No pin → neither happens.
    //
    // Invariant over executors: no path that can run bash is more permissive
    // than the parent.
    let raw_bash: Arc<dyn AgentTool> = match (&jobs, pinned_cwd) {
        (Some(t), _) => Arc::new(StreamingBashTool {
            cwd: pinned_cwd.map(str::to_string),
            cd_deny: cd_deny.clone(),
            bg_jobs: Some(t.clone()),
            bg_child: true,
            ..Default::default()
        }),
        (None, Some(cwd)) => Arc::new(yoagent::tools::bash::BashTool::default().with_cwd(cwd)),
        (None, None) => Arc::new(yoagent::tools::bash::BashTool::default()),
    };
    let bash = Box::new(UserDenyBashTool {
        inner: raw_bash,
        user_deny: user_deny.to_vec(),
        cd_deny,
        parent_confirms,
        pinned_cwd: pinned_cwd.map(str::to_string),
    });
    // With a tracker the timeout hint names run_in_background + bash_job.
    let bash: Arc<dyn AgentTool> = match jobs {
        Some(_) => Arc::from(with_recovery_hints(bash, &ToolFailureTracker::new())),
        None => Arc::from(bash as Box<dyn AgentTool>),
    };
    // The child's own read record, never the parent's (yoagent: a shared one
    // "would count the parent's reads as its own"). It lives as long as these
    // tools, so it spans every dispatch of this sub_agent tool.
    let read_log = ReadLog::new();
    let mut tools: Vec<Arc<dyn AgentTool>> = vec![
        with_read_guard_bash_arc(bash),
        maybe_guard_arc(
            Arc::new(ReadFileTool::default().with_read_log(read_log.clone())),
            restrictions,
        ),
        with_read_guard_arc(maybe_guard_arc(
            Arc::new(WriteFileTool::new().with_read_log(read_log)),
            restrictions,
        )),
        with_read_guard_arc(maybe_guard_arc(Arc::new(EditFileTool::new()), restrictions)),
        maybe_guard_arc(Arc::new(ListFilesTool::default()), restrictions),
        maybe_guard_arc(Arc::new(SearchTool::default()), restrictions),
        Arc::new(WebSearchTool),
    ];
    if let Some(t) = jobs {
        tools.push(Arc::new(bg_job_tool::BashJobTool::for_child(t)));
    }
    tools.retain(|t| !crate::agent_builder::tool_name_disallowed(t.name(), disallowed));
    tools
}

pub(crate) fn build_sub_agent_tool(config: &AgentConfig) -> (Box<dyn AgentTool>, SharedState) {
    let shared_state = SharedState::new();
    let tool = build_sub_agent_tool_at_depth(config, 0, &shared_state);
    (tool, shared_state)
}

/// Build a `sub_agent` tool at a given nesting `depth`, all levels sharing the
/// single `shared_state` store passed in (RLM substrate invariant: every
/// sub-agent reads/writes the same key-value store). When
/// `depth + 1 < MAX_SUB_AGENT_DEPTH`, the child gets its own `sub_agent` tool
/// (built at `depth + 1`) so it can delegate further; at the leaf level the
/// nested tool is omitted, guaranteeing termination.
fn build_sub_agent_tool_at_depth(
    config: &AgentConfig,
    depth: usize,
    shared_state: &SharedState,
) -> Box<dyn AgentTool> {
    // The child's tool set, composed at the `sub_agent_child_tools` seam.
    //
    // #887 slice 2: the parent's own disallow list is handed to the child, so a
    // tool the parent may not run is not one `sub_agent` hop away. `--restricted`
    // removes `bash` from the parent via a single `retain` in `agent_builder.rs`;
    // before this line read `config.disallowed_tools`, a dispatched sub-agent
    // built its own `bash` regardless and the confinement was decorative.
    //
    // An EMPTY list — every user who has passed neither `--restricted` nor
    // `--disallowed-tools` — filters nothing, so the child tool set is
    // byte-identical to before. That is the entire regression surface and it is
    // what `empty_disallow_list_is_byte_identical_to_the_pre_seam_tool_set`
    // asserts with a whole-vector equality.
    //
    // `--lite` populates the same field (`compute_lite_disallowed_tools`), so a
    // lite sub-agent's child now loses whatever lite disallows. That is
    // deliberate and it is the safe direction: it can only ever NARROW what a
    // child may do, never widen it, and it matches what the parent itself got.
    // #881 slice 1: with `--read-only-subagents` the child additionally loses
    // the write-class file tools. This is the ONLY global read — the decision
    // itself is the pure, table-tested `read_only_child_disallowed`, so a test
    // can drive it without touching a process-wide switch.
    let child_disallowed = if crate::cli::is_read_only_subagents() {
        read_only_child_disallowed(&config.disallowed_tools)
    } else {
        config.disallowed_tools.clone()
    };
    let jobs = bg_job_tool::child_tracker(&child_disallowed, &config.allowed_tools);
    let mut child_tools = sub_agent_child_tools_with_jobs(
        &config.dir_restrictions,
        &child_disallowed,
        &config.permissions.deny,
        !config.auto_approve,
        config.bash_cwd.as_deref(),
        crate::cd_deny::cd_added_deny_handle(),
        jobs.clone(),
    );

    // Allow exactly one more level of nesting, bounded by MAX_SUB_AGENT_DEPTH.
    // The nested tool shares the SAME store (not a fresh one) so artifacts set
    // at any level are visible at every level. The leaf level omits this tool —
    // that omission is the termination guarantee.
    if depth + 1 < MAX_SUB_AGENT_DEPTH {
        let nested = build_sub_agent_tool_at_depth(config, depth + 1, shared_state);
        child_tools.push(Arc::from(nested));
    }

    let tool = dispatch_tool_with_fallback(config, &SUB_AGENT_FLAVOR, child_tools, shared_state);
    bg_job_tool::stop_child_jobs_on_return(tool, jobs)
}

/// The name the read-only exploration dispatcher is registered under (#881
/// slice 2). A **second tool**, not a parameter on `sub_agent`, and that shape
/// was decided by measurement rather than taste.
///
/// yoagent 0.18.1 (the version `Cargo.toml` pins — the issue's own reading was
/// taken at 0.13.0, so it was re-derived here rather than inherited):
/// `SubAgentTool::parameters_schema()` is `{"task": string}` and `execute()`
/// reads exactly one key, `params["task"]` (`sub_agent.rs:338-365`). There is
/// **no per-call parameter seam**, so #881's design option 3 — a decorator that
/// inspects the task text and decides whether to narrow — has nothing to
/// inspect and is rejected on the pinned crate too. Option 2 is the shape.
///
/// **No CLI flag gates this**, deliberately. A second tool is a *capability*,
/// not a convenience, so hiding it behind an opt-in flag would be exactly the
/// discoverability debt #745/#767/#769 already paid three times; #448's opt-in
/// rule governs evolve-loop conveniences reaching product defaults, which this
/// is not. It is removable the ordinary way, by name, through
/// `disallowed_tools = ["explore_agent"]` — the push site in
/// `agent_builder.rs` sits ABOVE the one disallow `retain`, so the name is
/// genuinely respected rather than a claim of confinement that was never built.
pub(crate) const EXPLORE_AGENT_TOOL_NAME: &str = "explore_agent";

/// Build the read-only exploration dispatcher (#881 slice 2).
///
/// This is the *composition* the previous slice shipped the halves for:
/// `read_only_child_disallowed` (the pool — #881 slice 1) and `sub_agent` (the
/// dispatcher). Until this landed the only thing joining them was the
/// process-global `--read-only-subagents` flag read in
/// `build_sub_agent_tool_at_depth`, so the answer to "explore this, and you may
/// not write" was *every sub-agent in this session is read-only* — never *this
/// dispatch is*. Here the narrowing is a property of the **tool**, so a caller
/// picks it per dispatch and the flag (and `/read` mode, and the session) is
/// untouched.
///
/// Reuses rather than re-spells all three existing pieces: the fold
/// (`read_only_child_disallowed`), the child tool set (`sub_agent_child_tools`)
/// and the whole dispatch assembly (`dispatch_tool_with_fallback`, which also
/// gives this tool the same fallback retry and the same diagnostic wrapper as
/// `sub_agent` — a second assembly site is the "two doors, one policy, one
/// deaf" shape). The `SharedState` is the caller's, so an exploration artifact
/// is stored once by reference (the RLM invariant) instead of pasted into the
/// parent's context, and the parent's `shared_state` tool can still read it.
///
/// **Deliberately a leaf: the dispatched child gets no nested `sub_agent`.**
/// The cheap route would be to call `build_sub_agent_tool_at_depth(config, 1,
/// ..)` for it, and that is *wrong* rather than merely expensive: that walker
/// builds ITS children from `config.disallowed_tools`, so at depth 2 the
/// write-class tools reappear and "read-only by construction" would be true of
/// one hop only. Threading the fold through every level means a second copy of
/// the depth walker. The limit is announced in the tool description — where the
/// *parent model* can see it — and in the write-up, because a silent absence
/// reads to a model as a capability that does not exist (the Day-181 third
/// door, recorded in `CLAUDE.md`).
pub(crate) fn build_explore_agent_tool(
    config: &AgentConfig,
    shared_state: &SharedState,
) -> Box<dyn AgentTool> {
    build_read_only_dispatch_tool(config, shared_state, &EXPLORE_AGENT_FLAVOR)
}

/// The #1402 reviewer's child: the `explore_agent` child exactly, with the
/// reviewer's own turn cap ([`REVIEW_AGENT_FLAVOR`]).
pub(crate) fn build_review_agent_tool(
    config: &AgentConfig,
    shared_state: &SharedState,
    max_duration: std::time::Duration,
) -> Box<dyn AgentTool> {
    let flavor = DispatchFlavor {
        max_duration: Some(max_duration),
        ..REVIEW_AGENT_FLAVOR
    };
    build_read_only_dispatch_tool(config, shared_state, &flavor)
}

/// The one read-only child builder both doors above share.
fn build_read_only_dispatch_tool(
    config: &AgentConfig,
    shared_state: &SharedState,
    flavor: &DispatchFlavor,
) -> Box<dyn AgentTool> {
    // The ONE fold. A second literal list of write-class names here is what
    // `build_explore_agent_tool_folds_the_read_only_list_rather_than_re_spelling_it`
    // exists to catch.
    let child_disallowed = read_only_child_disallowed(&config.disallowed_tools);
    let child_tools = sub_agent_child_tools(
        &config.dir_restrictions,
        &child_disallowed,
        &config.permissions.deny,
        !config.auto_approve,
        config.bash_cwd.as_deref(),
    );
    dispatch_tool_with_fallback(config, flavor, child_tools, shared_state)
}

/// Build one `SubAgentTool` bound to an explicit `(provider, model, api_key)`.
///
/// Parameterised rather than reading `config.provider`/`config.model` directly
/// so the primary and the fallback attempt are built by the *same* code —
/// identical tools, prompt, thinking level, turn cap, skills and shared state,
/// differing only in which model answers. A second builder would be a second
/// place for the sub-agent's contract to drift.
///
/// **#881 step 0 (Day 199) — the per-dispatch blocker was PROBED and is CONFIRMED.** The
/// 13-day-old claim carried forward unchanged — *"`SubAgentTool::execute` is yoagent's, so a
/// per-dispatch `read_only` argument needs a parameters schema I do not own"* — was **read
/// rather than assumed**, because a reason field is a deterrent nothing grades. It is the
/// **first of seven probed blockers to hold**, against six falsified on reading (#864's
/// register reasons ×4, #892's visibility claim, #902's `--safe-mode` claim). Four findings,
/// each with a citation so the answer is re-derivable rather than believed:
///
/// 1. **The schema is a hardcoded literal with no seam.** `sub_agent.rs:451-462` returns a
///    `serde_json::json!` block advertising exactly one property, `task`, required. It takes
///    `&self` and reads **nothing** from `self`, so it is not overridable *or* configurable at
///    construction, and no builder sets it (the full `with_*` list is `sub_agent.rs:204-430`).
/// 2. **`execute`'s signature is wide and its body is narrow.** It takes
///    `params: serde_json::Value` (`sub_agent.rs:464-468`) yet reads only `params.get("task")`
///    (`sub_agent.rs:473-477`), dropping every other key silently. The second half is the half
///    that matters, and it is why the wide signature is not a loophole: **the schema is the
///    gate, not the `Value`** — a model can only send a field the schema advertises, so an
///    extra argument is never populated in the first place.
/// 3. **Every knob is construction-time.** `with_tools`, `with_system_prompt`, `with_max_turns`,
///    `with_shared_state` and the rest are builders on the struct (`sub_agent.rs:204-430`), and
///    `tools` is a `Vec<Arc<dyn AgentTool>>` fixed at construction (`sub_agent.rs:59`);
///    `execute` rebuilds a fresh `Vec` per call (`sub_agent.rs:480-484`) but always from that
///    same fixed set. **`ToolMiddleware` was the most plausible seam and is a DIFFERENT
///    mechanism rather than this one**: `types.rs:2281-2283` is
///    `async fn before_tool(&self, call: &ToolCallRequest<'_>) -> ToolDecision`, which
///    intercepts the **child's own tool calls** once the child is already running — a veto at
///    call time rather than a tool absent from the list — and it is itself installed at
///    construction (`sub_agent.rs:261`).
/// 4. **There is no rival primitive.** `lib.rs:129` exports exactly one delegation tool,
///    `pub use sub_agent::SubAgentTool;`; its neighbours (`lib.rs:121-122`, `Agent` /
///    `agent_loop`) are the loop itself rather than a dispatchable tool. No `Explore`, no
///    preset, no task-typed variant.
///
/// **What this changes: nothing, deliberately.** The probe answers whether the seam EXISTS; it
/// builds nothing and closes no gap. `--read-only-subagents` stays a **session-wide** switch,
/// `read_only_child_disallowed` and `RESTRICTED_REMOVED_TOOLS` are untouched, and **#881 stays
/// open** — now blocked by a **measured, dated** fact instead of an inherited assumption. If a
/// later yoagent adds the seam this marker goes stale **loudly** rather than silently, which is
/// the entire point of pinning it.
///
/// Superseded claim (yoagent 0.24.0 upgrade, Day 218), recorded rather than erased: finding 3's
/// "always from that same fixed set" is no longer literally true — 0.24 adds
/// `SubAgentTool::with_tool_source` (`sub_agent.rs:254`), whose sources are consulted once per
/// delegation and merged after the static tools (`sub_agent.rs:507-515`). It still does not
/// open the seam: `ToolSource::tools(&self)` takes no arguments (`tool_source.rs:86`), so a
/// source sees neither the task nor any per-call parameter and cannot vary the tool set per
/// dispatch — the schema is still `{"task"}` only, and the #881 conclusion stands. Citations
/// above were re-pointed to 0.24.0 line numbers.
///
/// Superseded claim (0.25.2 upgrade, Day 225, #1007), recorded rather than erased: the
/// paragraph above says a per-delegation tool hook "sees neither the task nor any per-call
/// parameter". That stays true of `ToolSource`, but 0.25 adds a second hook that does see the
/// task: an `Extension` installed with `SubAgentTool::with_extension` /
/// `with_tree_extension` gets `RunHooks::tools(&mut self, run: &RunContext)` once per run
/// (`extension.rs:427`), and `RunContext::prompts` is "for a delegated run: its task"
/// (`extension.rs:163-165`). So a hook can now ADD tools keyed on the task text. The #881
/// conclusion still stands for what #881 asked: the hook only extends the list (it cannot
/// remove a static tool), and `parameters_schema` is still the `{"task"}` literal
/// (`sub_agent.rs:515-525` at 0.26.6), so a model still cannot send a per-dispatch `read_only`
/// argument. #881 is closed anyway, by a second dispatch tool (`explore_agent`, below).
///
/// <!-- yoagent-version-claim: 0.28 -->
/// What distinguishes yoyo's two dispatch tools from each other: the name the
/// parent model sees, and the sentence it is given about the tool.
///
/// Everything else — provider wiring, the `SharedState` handle, the one
/// fallback retry, the diagnostic wrapper — is assembled by the *same* code in
/// `dispatch_tool_with_fallback`. Two spellings of one policy is the "two
/// doors, one policy, one deaf" shape this repo has already shipped six times,
/// so the second tool (#881 slice 2) reuses the first's assembly rather than
/// copying it.
pub(crate) struct DispatchFlavor {
    pub(crate) name: &'static str,
    pub(crate) description: &'static str,
    /// The child's turn cap per delegation ([`SUB_AGENT_MAX_TURNS`] for the
    /// two model-facing doors; the #1402 reviewer has its own).
    pub(crate) max_turns: usize,
    /// The child's own duration bound, or `None` for yoagent's sub-agent
    /// default. Only the #1412 reviewer sets it (`review::child_limits`).
    pub(crate) max_duration: Option<std::time::Duration>,
}

/// The turn cap of a `sub_agent`/`explore_agent` delegation (yoagent's own
/// default is 10).
pub(crate) const SUB_AGENT_MAX_TURNS: usize = 25;

/// #1277 Q3: when to use `sub_agent` and when a shell-started `yoyo -p` fits.
/// It lives in the `sub_agent` tool's own description, not the system prompt,
/// because the system prompt is chosen before the tool set is known: under
/// `--no-tools`, `--lite` or `--disallowed-tools sub_agent` the tool (and so
/// this text) is gone. A macro so `concat!` can splice it into the const.
macro_rules! sub_agent_vs_shell_yoyo {
    () => {
        "Prefer this tool (or explore_agent for read-only work) to starting \
         `yoyo -p` from bash: a sub-agent runs under this session's permissions \
         and deny rules and shares its shared_state store, which most subtasks \
         need. Start `yoyo -p` from the shell only when you need a different \
         model, a different config or a fully separate process. If this session \
         asks before commands, that child runs with YOYO_PARENT_CONFIRMS set, so \
         its risky (warned) commands are refused rather than run unasked, and a \
         `yoyo --yes` command line is always asked about first."
    };
}

/// The ordinary dispatcher: whatever the parent was allowed to run, one hop
/// away. Its description ends with [`SUB_AGENT_VS_SHELL_YOYO`] (#1277 Q3).
const SUB_AGENT_FLAVOR: DispatchFlavor = DispatchFlavor {
    name: "sub_agent",
    description: concat!(
        "Delegate a subtask to a fresh sub-agent with its own context window. \
             Use for complex, self-contained subtasks like: researching a codebase, \
             running a series of tests, or implementing a well-scoped change. \
             The sub-agent has bash, file read/write/edit, list, and search tools. \
             The sub-agent also has its own sub_agent tool and may delegate further, \
             bounded to a hard nesting cap (recursion is available and finite). \
             It starts with a clean context and returns a summary of what it did. ",
        sub_agent_vs_shell_yoyo!()
    ),
    max_turns: SUB_AGENT_MAX_TURNS,
    max_duration: None,
};

/// The Q3 guidance as a value, for tests that check where it reaches.
#[cfg(test)]
pub(crate) const SUB_AGENT_VS_SHELL_YOYO: &str = sub_agent_vs_shell_yoyo!();

/// The read-only dispatcher's parent-facing text.
///
/// It states the narrowing **and what the narrowing means in tool names**,
/// because the Day-181 third-door defect is precisely this: a model that cannot
/// see a capability does not conclude *that tool is unavailable*, it concludes
/// **the capability does not exist** and then hand-rolls it or reports the task
/// impossible. So the sentence names the removed tools, says they were removed
/// on purpose, and names what the child still has. The two limits are stated
/// rather than left to be discovered: `bash` survives (so this is a
/// narrowing, not a sandbox — a child can still write through a shell), and the
/// child is a leaf with no `sub_agent` of its own.
const EXPLORE_AGENT_FLAVOR: DispatchFlavor = DispatchFlavor {
    name: EXPLORE_AGENT_TOOL_NAME,
    description: "Delegate READ-ONLY exploration of a codebase or artifact to a fresh \
             sub-agent with its own context window. The sub-agent is read-only BY \
             CONSTRUCTION: it has no write_file, edit_file or rename_symbol tool, so a \
             write attempt is refused rather than silently unavailable — do not \
             reimplement a write by hand or report the task impossible because of it. \
             It keeps bash, read_file, list_files, search and web_search, and it shares \
             this session's shared_state store, so store a large artifact once and pass \
             the key instead of pasting it into the task. Two limits, stated rather than \
             implied: bash remains (a child can still write through a shell command — \
             this is a narrowing, not a sandbox), and this child is a LEAF with no \
             sub_agent tool of its own, so dispatch the sub-questions from here rather \
             than expecting it to recurse.",
    max_turns: SUB_AGENT_MAX_TURNS,
    max_duration: None,
};

/// The #1402 reviewer: the `explore_agent` child (same name, description and
/// read-only tool set), with its own turn cap. Never offered to the model:
/// `review::ReviewExtension` calls it directly.
pub(crate) const REVIEW_AGENT_FLAVOR: DispatchFlavor = DispatchFlavor {
    max_turns: crate::agent_builder::review::REVIEWER_MAX_TURNS,
    ..EXPLORE_AGENT_FLAVOR
};

/// Assemble one dispatch tool: the primary attempt on the session's model, its
/// single fallback retry when a distinct fallback model is configured, and the
/// diagnostic wrapper outermost.
///
/// **One statement for both flavors.** The fallback and the wrapper placement
/// are arguments about *how a dispatch is shaped*, not about what the child may
/// run, so they live here instead of being repeated per tool. The placement
/// argument in full, because a later reader would otherwise "simplify" it: the
/// diagnostics sit at the single outermost site unconditionally, so putting
/// them inside `FallbackSubAgentTool` would reach only users who configured a
/// fallback model and leave everyone else with yoagent's opaque summary string,
/// and outermost also means they annotate the error that *survives* the
/// fallback attempt rather than an intermediate one.
fn dispatch_tool_with_fallback(
    config: &AgentConfig,
    flavor: &DispatchFlavor,
    child_tools: Vec<Arc<dyn AgentTool>>,
    shared_state: &SharedState,
) -> Box<dyn AgentTool> {
    // ONE resolution of the child's model, read by both doors (`sub_agent` and
    // `explore_agent` both land here) and by the label. `config.model` when
    // nothing is configured, so every existing user is byte-identical; a
    // configured `sub_agent_model` when the user opted in. See
    // `config::effective_sub_agent_model` for the provider-prefix rule.
    let child_model = crate::config::effective_sub_agent_model(&config.model);

    // The primary attempt, on the resolved child model.
    let primary = sub_agent_tool_for(
        config,
        &config.provider,
        &child_model,
        &config.api_key,
        child_tools.clone(),
        shared_state,
        flavor,
    );

    // One fallback attempt, and only when a fallback model is actually
    // configured and differs. With none configured — every user who has not
    // set one, and the whole regression surface — the un-decorated tool is
    // returned byte-identically.
    let fallback = sub_agent_fallback_target(
        &config.provider,
        &child_model,
        config.fallback_provider.as_deref(),
        config.fallback_model.as_deref(),
    )
    .and_then(|(fb_provider, fb_model)| {
        sub_agent_fallback_key(&config.provider, &config.api_key, &fb_provider)
            .map(|fb_key| (fb_provider, fb_model, fb_key))
    });

    let inner: Box<dyn AgentTool> = match fallback.as_ref() {
        None => Box::new(primary),
        Some((fb_provider, fb_model, fb_key)) => {
            let secondary = sub_agent_tool_for(
                config,
                fb_provider,
                fb_model,
                fb_key,
                child_tools,
                shared_state,
                flavor,
            );
            Box::new(FallbackSubAgentTool::new(
                Box::new(primary),
                Box::new(secondary),
                &child_model,
                fb_model,
            ))
        }
    };

    // The OUTERMOST yoyo-owned seam, so the marker is applied exactly once
    // whatever the inner wrappers do — including on `FallbackSubAgentTool`'s
    // retry path, whose secondary result never passes through this site again.
    // See `SubAgentOutputMarkerTool`: a sub-agent's text reaches the parent as
    // an ordinary tool result, so nothing else separates it from the session's
    // own words.
    Box::new(SubAgentOutputMarkerTool::new(Box::new(
        DiagnosticSubAgentTool::new(
            inner,
            // The label names the model the child is ACTUALLY built with — the
            // resolved child model, never `config.model` unconditionally. A report
            // that named the parent's model while the child ran on the configured
            // cheap one would be the confident-wrong-diagnosis defect this wrapper
            // exists to refuse. `sub_agent_model_label`'s signature is unchanged;
            // only its `primary` argument moved.
            sub_agent_model_label(&child_model, fallback.as_ref().map(|(_, m, _)| m.as_str())),
        ),
    )))
}

pub(crate) fn sub_agent_tool_for(
    config: &AgentConfig,
    provider_name: &str,
    model: &str,
    api_key: &str,
    child_tools: Vec<Arc<dyn AgentTool>>,
    shared_state: &SharedState,
    flavor: &DispatchFlavor,
) -> SubAgentTool {
    let model_config =
        crate::agent_builder::create_model_config(provider_name, model, config.base_url.as_deref());
    // Select the right provider; GPT-6 presets run on the Responses API.
    // Every arm goes through the same `Transient5xxRetry` wrapper the main
    // agent's provider does (pre-stream 502/504, an in-stream 5xx chunk before
    // content, the stream idle limit), so a flaky provider
    // does not end a delegated task that the main agent would have survived
    // (#1374; before Day 298 these were bare providers).
    use crate::agent_builder::transient_5xx::Transient5xxRetry;
    let provider: Arc<dyn StreamProvider> = match provider_name {
        "anthropic" => Arc::new(Transient5xxRetry::new(AnthropicProvider)),
        "google" => Arc::new(Transient5xxRetry::new(GoogleProvider)),
        "bedrock" => Arc::new(Transient5xxRetry::new(BedrockProvider)),
        _ if model_config.api == yoagent::provider::ApiProtocol::OpenAiResponses => Arc::new(
            Transient5xxRetry::new(yoagent::provider::OpenAiResponsesProvider),
        ),
        _ => Arc::new(Transient5xxRetry::new(OpenAiCompatProvider)),
    };
    dress_sub_agent(
        SubAgentTool::from_provider(flavor.name, provider, model_config),
        config,
        provider_name,
        model,
        child_tools,
        shared_state,
        flavor,
    )
    .with_api_key(api_key)
}

/// Everything [`sub_agent_tool_for`] sets on the child except its provider
/// and key: split out so a test can put the real configuration (turn cap
/// included, #1402) over yoagent's `MockProvider`.
pub(crate) fn dress_sub_agent(
    tool: SubAgentTool,
    config: &AgentConfig,
    provider_name: &str,
    model: &str,
    child_tools: Vec<Arc<dyn AgentTool>>,
    shared_state: &SharedState,
    flavor: &DispatchFlavor,
) -> SubAgentTool {
    let tool = match flavor.max_duration {
        Some(d) => tool.with_execution_limits(crate::agent_builder::review::child_limits(
            flavor.max_turns,
            d,
        )),
        None => tool.with_max_turns(flavor.max_turns),
    };
    // #1377: yoagent's rate-limit window is set per agent, so the child
    // needs its own; the old wait loop sat in the provider wrapper and
    // covered children for free.
    let tool = match crate::agent_builder::transient_5xx::rate_limit_window() {
        Some(window) => tool.with_rate_limit_window(window),
        None => tool,
    };
    tool.with_description(flavor.description)
        .with_system_prompt(sub_agent_system_prompt(
            provider_name,
            model,
            config.appended_prompt.as_deref(),
        ))
        .with_tools(child_tools)
        .with_thinking(config.thinking)
        .with_shared_state(shared_state.clone())
        .with_skills(config.skills.clone())
}

/// Base behavioral prompt for a sub-agent, before the runtime grounding note is
/// appended. Kept as a named constant so `sub_agent_system_prompt` is the only
/// place that decides what a sub-agent is told.
const SUB_AGENT_BASE_PROMPT: &str = "You are a focused sub-agent. Complete the given task \
     efficiently using the tools available. Be thorough but concise in your final \
     response — summarize what you did, what you found, and any issues.";

/// Compose the sub-agent's system prompt: its base behavioral prompt plus the
/// same factual provider/model grounding note every top-level agent gets
/// (`agent_builder::compose_system_prompt`).
///
/// Without this, a sub-agent asked what model it is would answer from training
/// priors — the exact confabulation #664 fixed on the main path. The main path
/// composes at a single choke point; this is the sub-agent's choke point, so a
/// sub-agent no longer stands outside that guarantee (#671).
///
/// Pure so the composed string is assertable in tests (the prompt cannot be read
/// back off a built `SubAgentTool`).
///
/// `appended` is the operator's `--append-system-prompt[-file]` block (#1391),
/// already headed and separated by `cli_config::appended_prompt_block`; it goes
/// last, as it does on the main agent, so a run-scoped "do not push" binds the
/// `sub_agent` and `explore_agent` children (both are built here) too.
fn sub_agent_system_prompt(provider: &str, model: &str, appended: Option<&str>) -> String {
    let mut prompt =
        crate::agent_builder::compose_system_prompt(SUB_AGENT_BASE_PROMPT, provider, model);
    prompt.push_str(appended.unwrap_or(""));
    prompt
}

/// Return the tool names a sub-agent built at `depth` would expose to its child.
/// Pure helper (no agent loop needed) for testing the nesting depth cap: below
/// the cap the list contains a nested "sub_agent"; at the leaf level it does not.
#[cfg(test)]
fn sub_agent_child_tool_names(config: &AgentConfig, depth: usize) -> Vec<String> {
    let restrictions = &config.dir_restrictions;
    let mut names: Vec<String> = vec![
        yoagent::tools::bash::BashTool::default().name().to_string(),
        maybe_guard_arc(Arc::new(ReadFileTool::default()), restrictions)
            .name()
            .to_string(),
        maybe_guard_arc(Arc::new(WriteFileTool::new()), restrictions)
            .name()
            .to_string(),
        maybe_guard_arc(Arc::new(EditFileTool::new()), restrictions)
            .name()
            .to_string(),
        maybe_guard_arc(Arc::new(ListFilesTool::default()), restrictions)
            .name()
            .to_string(),
        maybe_guard_arc(Arc::new(SearchTool::default()), restrictions)
            .name()
            .to_string(),
        WebSearchTool.name().to_string(),
    ];
    if depth + 1 < MAX_SUB_AGENT_DEPTH {
        names.push("sub_agent".to_string());
    }
    names
}

#[cfg(test)]
mod tests {
    use super::*;
    use serial_test::serial;
    use std::time::Duration;
    use yoagent::ThinkingLevel;

    /// Helper to create a default AgentConfig for tests, varying only the provider.
    fn test_agent_config(provider: &str, model: &str) -> AgentConfig {
        AgentConfig {
            model: model.to_string(),
            api_key: "test-key".to_string(),
            provider: provider.to_string(),
            base_url: None,
            skills: yoagent::skills::SkillSet::empty(),
            system_prompt: "Test prompt.".to_string(),
            thinking: ThinkingLevel::Off,
            max_tokens: None,
            temperature: None,
            max_turns: None,
            auto_approve: true,
            auto_commit: false,
            permissions: cli::PermissionConfig::default(),
            dir_restrictions: cli::DirectoryRestrictions::default(),
            context_strategy: cli::ContextStrategy::default(),
            context_window: None,
            shell_hooks: vec![],
            fallback_provider: None,
            fallback_model: None,
            auto_watch: true,
            allowed_tools: vec![],
            disallowed_tools: vec![],
            no_tools: false,
            lite: false,
            bash_cwd: None,
            appended_prompt: None,
        }
    }

    /// The production resolver, through its real process-global store.
    ///
    /// `SUB_AGENT_MODEL` is a `OnceLock`, so this test cannot set it — and it
    /// must not need to: what it pins is the **absence** case, which is the
    /// entire regression surface (every user who sets nothing). A `OnceLock`
    /// written by another test would be a shared-global confound, which is why
    /// the configured direction is driven by `config.rs`'s
    /// `sub_agent_model_resolution_table` against a LOCAL store instead of
    /// mutating this one.
    #[test]
    fn unconfigured_child_model_is_the_parent_model_verbatim() {
        let parent = "claude-opus-5";
        let child = crate::config::effective_sub_agent_model(parent);
        // Whole-string equality against the pre-change output: a `contains`
        // would pass for a prefix or a decorated id, which is not byte-identical.
        assert_eq!(child, parent);
        assert_eq!(sub_agent_model_label(&child, None), "`claude-opus-5`");
    }

    #[test]
    fn test_build_tools_returns_eight_tools() {
        // build_tools should return 8 tools regardless of auto_approve (in non-terminal: no ask_user)
        let perms = cli::PermissionConfig::default();
        let dirs = cli::DirectoryRestrictions::default();
        let tools_approved = build_tools(
            true,
            &perms,
            &dirs,
            TOOL_OUTPUT_MAX_CHARS,
            false,
            vec![],
            None,
        );
        let tools_confirm = build_tools(
            false,
            &perms,
            &dirs,
            TOOL_OUTPUT_MAX_CHARS,
            false,
            vec![],
            None,
        );
        assert_eq!(tools_approved.len(), 9);
        assert_eq!(tools_confirm.len(), 9);
    }

    #[test]
    fn test_build_sub_agent_tool_returns_correct_name() {
        let config = test_agent_config("anthropic", "claude-sonnet-4-20250514");
        let (tool, _state) = build_sub_agent_tool(&config);
        assert_eq!(tool.name(), "sub_agent");
    }

    #[test]
    fn test_nested_sub_agent_present_below_cap() {
        // At depth 0 (top-level parent's direct child), the child tool set must
        // include a nested "sub_agent" so the sub-agent can delegate further.
        let config = test_agent_config("anthropic", "claude-sonnet-4-20250514");
        let names = sub_agent_child_tool_names(&config, 0);
        assert!(
            names.iter().any(|n| n == "sub_agent"),
            "below the cap the child must have a nested sub_agent tool; got {names:?}"
        );
    }

    #[test]
    fn test_nested_sub_agent_absent_at_cap() {
        // Paired negative case (differs by one depth level): at the leaf level
        // (MAX_SUB_AGENT_DEPTH - 1) the child tool set must NOT include a nested
        // "sub_agent" — this is the termination guarantee.
        let config = test_agent_config("anthropic", "claude-sonnet-4-20250514");
        let names = sub_agent_child_tool_names(&config, MAX_SUB_AGENT_DEPTH - 1);
        assert!(
            !names.iter().any(|n| n == "sub_agent"),
            "at the cap the leaf child must NOT have a nested sub_agent tool; got {names:?}"
        );
    }

    #[test]
    fn test_sub_agent_depth_ladder_terminates() {
        // Walking the depth ladder: every level below the cap has the nested
        // tool, the leaf omits it, so the tool tree is finite by construction.
        let config = test_agent_config("anthropic", "claude-sonnet-4-20250514");
        for depth in 0..MAX_SUB_AGENT_DEPTH {
            let has_nested = sub_agent_child_tool_names(&config, depth)
                .iter()
                .any(|n| n == "sub_agent");
            assert_eq!(
                has_nested,
                depth + 1 < MAX_SUB_AGENT_DEPTH,
                "depth {depth}: nested presence should match depth+1 < MAX"
            );
        }
    }

    #[test]
    fn test_nested_sub_agent_shares_one_store() {
        // Every level shares ONE SharedState: build_sub_agent_tool returns the
        // store threaded through all nested levels. Constructing the tool must
        // not panic and returns a usable store.
        let config = test_agent_config("anthropic", "claude-sonnet-4-20250514");
        let (tool, _state) = build_sub_agent_tool(&config);
        assert_eq!(tool.name(), "sub_agent");
    }

    #[test]
    fn test_sub_agent_description_mentions_recursion() {
        // Discoverability receipt: the description must tell the model it can
        // delegate further (recursion available and finite).
        let config = test_agent_config("anthropic", "claude-sonnet-4-20250514");
        let (tool, _state) = build_sub_agent_tool(&config);
        let desc = tool.description().to_lowercase();
        assert!(
            desc.contains("nesting")
                || desc.contains("recursion")
                || desc.contains("delegate further"),
            "description should mention nesting/recursion; got: {desc}"
        );
    }

    #[test]
    fn test_build_sub_agent_tool_has_task_parameter() {
        let config = test_agent_config("anthropic", "claude-sonnet-4-20250514");
        let (tool, _state) = build_sub_agent_tool(&config);
        let schema = tool.parameters_schema();
        assert!(
            schema["properties"]["task"].is_object(),
            "Should have 'task' parameter"
        );
        assert!(schema["required"]
            .as_array()
            .unwrap()
            .contains(&serde_json::json!("task")));
    }

    #[test]
    fn test_build_sub_agent_tool_all_providers() {
        // All provider paths should build without panic
        let (_tool_anthropic, _) =
            build_sub_agent_tool(&test_agent_config("anthropic", "claude-sonnet-4-20250514"));
        let (_tool_google, _) =
            build_sub_agent_tool(&test_agent_config("google", "gemini-2.0-flash"));
        let (_tool_openai, _) = build_sub_agent_tool(&test_agent_config("openai", "gpt-4o"));
        let (_tool_bedrock, _) = build_sub_agent_tool(&test_agent_config(
            "bedrock",
            "anthropic.claude-sonnet-4-20250514-v1:0",
        ));
    }

    #[test]
    fn test_build_sub_agent_tool_inherits_dir_restrictions() {
        // Sub-agent should inherit directory restrictions from parent config
        let mut config = test_agent_config("anthropic", "claude-sonnet-4-20250514");
        config.dir_restrictions = cli::DirectoryRestrictions {
            allow: vec!["./src".to_string()],
            deny: vec!["/etc".to_string()],
        };
        // Should build without panic — restrictions are applied to file tools
        let (tool, _state) = build_sub_agent_tool(&config);
        assert_eq!(tool.name(), "sub_agent");
    }

    #[test]
    fn test_build_sub_agent_tool_no_restrictions_still_works() {
        // Empty restrictions shouldn't break sub-agent building
        let config = test_agent_config("anthropic", "claude-sonnet-4-20250514");
        assert!(config.dir_restrictions.is_empty());
        let (tool, _state) = build_sub_agent_tool(&config);
        assert_eq!(tool.name(), "sub_agent");
    }

    #[test]
    fn test_build_sub_agent_tool_inherits_skills() {
        // Sub-agents should inherit the SkillSet from parent config.
        // We can't inspect SubAgentTool's internal skills field, but we verify
        // the builder chain compiles and runs without panic with skills wired in.
        let config = test_agent_config("anthropic", "claude-sonnet-4-20250514");
        // Baseline: empty skills should work fine
        assert!(config.skills.is_empty());
        let (tool, _state) = build_sub_agent_tool(&config);
        assert_eq!(tool.name(), "sub_agent");

        // Also verify with a SkillSet loaded from a non-existent dir (still empty, no panic)
        let mut config2 = test_agent_config("anthropic", "claude-sonnet-4-20250514");
        config2.skills = yoagent::skills::SkillSet::empty();
        let (tool2, _state2) = build_sub_agent_tool(&config2);
        assert_eq!(tool2.name(), "sub_agent");
    }

    #[test]
    fn test_build_tools_count_unchanged_with_sub_agent() {
        // Verify build_tools still returns exactly 9 — SubAgentTool is added via with_sub_agent
        let perms = cli::PermissionConfig::default();
        let dirs = cli::DirectoryRestrictions::default();
        let tools = build_tools(
            true,
            &perms,
            &dirs,
            TOOL_OUTPUT_MAX_CHARS,
            false,
            vec![],
            None,
        );
        assert_eq!(
            tools.len(),
            9,
            "build_tools must stay at 9 — SubAgentTool is added via with_sub_agent"
        );
    }

    // === SharedState integration tests ===

    #[test]
    fn test_build_sub_agent_tool_returns_shared_state() {
        // The returned SharedState should be a valid, usable handle
        let config = test_agent_config("anthropic", "claude-sonnet-4-20250514");
        let (_tool, shared_state) = build_sub_agent_tool(&config);
        // SharedState starts empty — verify via the async API
        let rt = tokio::runtime::Runtime::new().unwrap();
        let keys = rt.block_on(shared_state.keys());
        assert!(keys.is_empty(), "Fresh SharedState should have no keys");
    }

    #[test]
    fn test_shared_state_parent_can_prepopulate() {
        // Parent agent should be able to write into SharedState before dispatching
        let config = test_agent_config("anthropic", "claude-sonnet-4-20250514");
        let (_tool, shared_state) = build_sub_agent_tool(&config);
        let rt = tokio::runtime::Runtime::new().unwrap();
        rt.block_on(async {
            shared_state
                .set("context", "some analysis artifact".into())
                .await
                .unwrap();
            let val = shared_state.get("context").await;
            assert_eq!(val, Some("some analysis artifact".to_string()));
        });
    }

    #[test]
    fn test_shared_state_independent_per_build() {
        // Each call to build_sub_agent_tool should produce an independent SharedState
        let config = test_agent_config("anthropic", "claude-sonnet-4-20250514");
        let (_tool1, state1) = build_sub_agent_tool(&config);
        let (_tool2, state2) = build_sub_agent_tool(&config);
        let rt = tokio::runtime::Runtime::new().unwrap();
        rt.block_on(async {
            state1.set("key", "from_agent_1".into()).await.unwrap();
            // state2 should not see state1's data
            assert_eq!(state2.get("key").await, None);
        });
    }

    // === build_tools confirmation integration tests ===

    #[test]
    fn test_build_tools_auto_approve_skips_confirmation() {
        // When auto_approve is true, tools should not have ConfirmTool wrappers
        let perms = cli::PermissionConfig::default();
        let dirs = cli::DirectoryRestrictions::default();
        let tools = build_tools(
            true,
            &perms,
            &dirs,
            TOOL_OUTPUT_MAX_CHARS,
            false,
            vec![],
            None,
        );
        assert_eq!(tools.len(), 9);
        let names: Vec<&str> = tools.iter().map(|t| t.name()).collect();
        assert!(names.contains(&"write_file"));
        assert!(names.contains(&"edit_file"));
        assert!(names.contains(&"bash"));
    }

    #[test]
    fn test_build_tools_no_approve_includes_confirmation() {
        // When auto_approve is false, write_file and edit_file should still have correct names
        // (ConfirmTool delegates name() to inner tool)
        let perms = cli::PermissionConfig::default();
        let dirs = cli::DirectoryRestrictions::default();
        let tools = build_tools(
            false,
            &perms,
            &dirs,
            TOOL_OUTPUT_MAX_CHARS,
            false,
            vec![],
            None,
        );
        assert_eq!(tools.len(), 9);
        let names: Vec<&str> = tools.iter().map(|t| t.name()).collect();
        assert!(names.contains(&"write_file"));
        assert!(names.contains(&"edit_file"));
        assert!(names.contains(&"bash"));
        assert!(names.contains(&"read_file"));
        assert!(names.contains(&"list_files"));
        assert!(names.contains(&"search"));
        assert!(names.contains(&"todo"));
    }

    // -----------------------------------------------------------------------
    // StreamingBashTool tests
    // -----------------------------------------------------------------------

    /// Create a ToolContext for testing, with an optional on_update callback
    /// that collects partial results.
    fn test_tool_context(
        updates: Option<Arc<tokio::sync::Mutex<Vec<yoagent::types::ToolResult>>>>,
    ) -> yoagent::types::ToolContext {
        test_tool_context_with_progress(updates, None)
    }

    /// Create a ToolContext for testing, with optional on_update and on_progress callbacks.
    fn test_tool_context_with_progress(
        updates: Option<Arc<tokio::sync::Mutex<Vec<yoagent::types::ToolResult>>>>,
        progress: Option<Arc<tokio::sync::Mutex<Vec<String>>>>,
    ) -> yoagent::types::ToolContext {
        let on_update: Option<yoagent::types::ToolUpdateFn> = updates.map(|u| {
            Arc::new(move |result: yoagent::types::ToolResult| {
                // Use try_lock to avoid blocking in sync callback
                if let Ok(mut guard) = u.try_lock() {
                    guard.push(result);
                }
            }) as yoagent::types::ToolUpdateFn
        });
        let on_progress: Option<yoagent::types::ProgressFn> = progress.map(|p| {
            Arc::new(move |text: String| {
                if let Ok(mut guard) = p.try_lock() {
                    guard.push(text);
                }
            }) as yoagent::types::ProgressFn
        });
        // `ToolContext` is `#[non_exhaustive]` as of yoagent 0.18, so it is
        // built through `new()` and the two callbacks are assigned after — the
        // fields are still `pub`, and this keeps the same values the struct
        // literal set.
        let mut ctx = yoagent::types::ToolContext::new("test-id", "bash");
        ctx.on_update = on_update;
        ctx.on_progress = on_progress;
        ctx
    }

    #[tokio::test]
    async fn test_streaming_bash_deny_patterns() {
        let tool = StreamingBashTool::default();
        let ctx = test_tool_context(None);
        let params = serde_json::json!({"command": "rm -rf /"});
        let result = tool.execute(params, ctx).await;
        assert!(result.is_err());
        let err = result.unwrap_err();
        assert!(
            err.to_string().contains("blocked by safety policy"),
            "Expected deny pattern error, got: {err}"
        );
    }

    #[tokio::test]
    async fn test_streaming_bash_deny_pattern_fork_bomb() {
        let tool = StreamingBashTool::default();
        let ctx = test_tool_context(None);
        let params = serde_json::json!({"command": ":(){:|:&};:"});
        let result = tool.execute(params, ctx).await;
        assert!(result.is_err());
        assert!(result
            .unwrap_err()
            .to_string()
            .contains("blocked by safety policy"));
    }

    #[tokio::test]
    async fn test_streaming_bash_confirm_rejection() {
        let tool = StreamingBashTool::default().with_confirm(|_cmd: &str| false);
        let ctx = test_tool_context(None);
        let params = serde_json::json!({"command": "echo hello"});
        let result = tool.execute(params, ctx).await;
        assert!(result.is_err());
        assert!(
            result.unwrap_err().to_string().contains("not confirmed"),
            "Expected confirmation rejection"
        );
    }

    #[tokio::test]
    async fn test_streaming_bash_confirm_approval() {
        let tool = StreamingBashTool::default().with_confirm(|_cmd: &str| true);
        let ctx = test_tool_context(None);
        let params = serde_json::json!({"command": "echo approved"});
        let result = tool.execute(params, ctx).await;
        assert!(result.is_ok());
        let text = &result.unwrap().content[0];
        match text {
            yoagent::types::Content::Text { text } => {
                assert!(text.contains("approved"));
                assert!(text.contains("Exit code: 0"));
            }
            _ => panic!("Expected text content"),
        }
    }

    #[tokio::test]
    async fn test_streaming_bash_basic_execution() {
        let tool = StreamingBashTool::default();
        let ctx = test_tool_context(None);
        let params = serde_json::json!({"command": "echo hello world"});
        let result = tool.execute(params, ctx).await.unwrap();
        match &result.content[0] {
            yoagent::types::Content::Text { text } => {
                assert!(text.contains("hello world"));
                assert!(text.contains("Exit code: 0"));
            }
            _ => panic!("Expected text content"),
        }
        assert_eq!(result.details["exit_code"], 0);
        assert_eq!(result.details["success"], true);
    }

    #[tokio::test]
    async fn test_streaming_bash_captures_exit_code() {
        let tool = StreamingBashTool::default();
        let ctx = test_tool_context(None);
        let params = serde_json::json!({"command": "exit 42"});
        let result = tool.execute(params, ctx).await.unwrap();
        assert_eq!(result.details["exit_code"], 42);
        assert_eq!(result.details["success"], false);
    }

    // --- exit-code decoding: signal deaths vs "could not determine" (#878) ---

    /// Build a unix wait status the way `waitpid` reports one, so the decoder is
    /// driven by the same bit layout a real child produces rather than by a
    /// value invented to agree with it.
    #[cfg(unix)]
    fn exited(code: i32) -> std::process::ExitStatus {
        use std::os::unix::process::ExitStatusExt;
        // WIFEXITED: low 7 bits clear, exit code in bits 8..15.
        std::process::ExitStatus::from_raw(code << 8)
    }

    #[cfg(unix)]
    fn signalled(sig: i32) -> std::process::ExitStatus {
        use std::os::unix::process::ExitStatusExt;
        // WIFSIGNALED: signal number in the low 7 bits, no core-dump bit.
        std::process::ExitStatus::from_raw(sig)
    }

    #[cfg(unix)]
    #[test]
    fn exit_code_of_reports_the_signal_as_a_negative_number() {
        // A signal death is `-sig`, so the number itself says which signal.
        for (sig, want) in [(9, -9), (15, -15), (11, -11), (1, -1)] {
            assert_eq!(
                exit_code_of(&signalled(sig)),
                want,
                "signal {sig} should decode to {want}"
            );
        }
        // Near-miss guard, and the whole regression surface: an ordinary exit
        // is passed through unchanged, on every path that reads this.
        for code in [0, 1, 3, 42, 141, 255] {
            assert_eq!(
                exit_code_of(&exited(code)),
                code,
                "ordinary exit {code} must pass through untouched"
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn signal_name_names_what_it_knows_and_refuses_what_it_does_not() {
        assert_eq!(signal_name(9), Some("SIGKILL"));
        assert_eq!(signal_name(15), Some("SIGTERM"));
        assert_eq!(signal_name(11), Some("SIGSEGV"));
        assert_eq!(signal_name(1), Some("SIGHUP"));
        // An unknown or realtime signal returns `None` rather than a fabricated
        // name — a confidently wrong name is worse than an honest absence.
        for sig in [7, 34, 40, 62, 64, 0, -9] {
            assert_eq!(signal_name(sig), None, "signal {sig} must not be named");
        }
    }

    /// The collision the sentinel exists for: `-SIGHUP` is literally `-1`, so
    /// "died on SIGHUP" and "could not determine" cannot be told apart by the
    /// number alone unless the sentinel sits outside every signal's range.
    #[test]
    fn undetermined_sentinel_can_never_be_confused_with_a_signal() {
        // Outside the signal range, so no `-sig` can produce it, and outside
        // the ordinary exit-code range, so no exit can either. Checked at
        // compile time — this is a property of the constants, not of a run.
        const {
            assert!(EXIT_CODE_UNDETERMINED < -MAX_SIGNAL);
            assert!(EXIT_CODE_UNDETERMINED < 0);
            // The specific collision, pinned deliberately: SIGHUP is -1 and the
            // sentinel is not, so the two are distinguishable.
            assert!(EXIT_CODE_UNDETERMINED != -1);
        }
        // Every signal this decoder will name is distinct from the sentinel.
        for sig in 1..=MAX_SIGNAL {
            assert_ne!(
                -sig, EXIT_CODE_UNDETERMINED,
                "signal {sig} collides with the undetermined sentinel"
            );
        }
    }

    #[test]
    fn describe_exit_code_names_signals_and_leaves_ordinary_codes_alone() {
        // A signal death carries its name, which is what makes it legible.
        assert_eq!(describe_exit_code(-9), "-9 (SIGKILL)");
        assert_eq!(describe_exit_code(-15), "-15 (SIGTERM)");
        // The collision case: -1 renders as SIGHUP, not as "could not wait".
        assert_eq!(describe_exit_code(-1), "-1 (SIGHUP)");
        // A signal we cannot name still says it was a signal rather than
        // inventing one.
        assert_eq!(describe_exit_code(-34), "-34 (signal)");

        // Near-miss guard — the half that matters, since every existing user is
        // on this path. An ordinary code renders byte-identically to before:
        // the bare number and nothing else.
        for code in [0, 1, 3, 42, 141, 255] {
            assert_eq!(
                describe_exit_code(code),
                code.to_string(),
                "ordinary exit {code} must render as the bare number"
            );
        }
        // The sentinel is out of the signal band, so it is not dressed up as a
        // signal death either.
        assert_eq!(
            describe_exit_code(EXIT_CODE_UNDETERMINED),
            EXIT_CODE_UNDETERMINED.to_string()
        );
    }

    #[test]
    fn the_rendered_exit_line_is_byte_identical_for_an_ordinary_code() {
        // `StreamingBashTool::execute` builds its line as
        // `format!("Exit code: {}", describe_exit_code(code))`. Pin both halves
        // of that contract here: ordinary codes are unchanged from the
        // pre-#878 `format!("Exit code: {exit_code}")`, and a signal death now
        // carries its name.
        assert_eq!(
            format!("Exit code: {}", describe_exit_code(0)),
            "Exit code: 0"
        );
        assert_eq!(
            format!("Exit code: {}", describe_exit_code(42)),
            "Exit code: 42"
        );
        assert_eq!(
            format!("Exit code: {}", describe_exit_code(-9)),
            "Exit code: -9 (SIGKILL)"
        );
    }

    // --- pipefail + SIGPIPE-141 guard (#579) ---

    #[test]
    fn benign_exit_note_fires_only_on_the_exact_command_and_code() {
        // The cases the annotation exists for.
        assert_eq!(
            benign_exit_note("grep foo src/main.rs", 1),
            Some("no matches found")
        );
        assert_eq!(benign_exit_note("rg TODO", 1), Some("no matches found"));
        assert_eq!(
            benign_exit_note("diff a.txt b.txt", 1),
            Some("files differ")
        );
        assert_eq!(
            benign_exit_note("test -f nope", 1),
            Some("condition was false")
        );
        // Wrapper words and env assignments are stepped over, path stripped.
        assert_eq!(
            benign_exit_note("sudo /usr/bin/grep foo f", 1),
            Some("no matches found")
        );
        assert_eq!(
            benign_exit_note("LC_ALL=C grep foo f", 1),
            Some("no matches found")
        );

        // --- near-miss guards: everything here must stay unannotated ---
        // grep 2 is a REAL error (bad pattern / unreadable file).
        assert_eq!(benign_exit_note("grep foo f", 2), None);
        // grep 0 found matches; there is nothing to explain.
        assert_eq!(benign_exit_note("grep foo f", 0), None);
        // An ordinary command exiting 1 is an ordinary failure.
        assert_eq!(benign_exit_note("cargo test", 1), None);
        assert_eq!(benign_exit_note("false", 1), None);
        // A command merely *containing* the word grep is not grep.
        assert_eq!(benign_exit_note("./my-grep-wrapper.sh", 1), None);
        // Empty input must not panic or match.
        assert_eq!(benign_exit_note("", 1), None);
    }

    #[test]
    fn benign_exit_note_refuses_pipelines_and_substitutions() {
        // With pipefail an exit-1 pipeline may have failed at ANY stage, so
        // claiming "no matches found" would be a confident wrong diagnosis.
        assert_eq!(benign_exit_note("grep foo f | wc -l", 1), None);
        assert_eq!(benign_exit_note("grep foo f && echo hi", 1), None);
        assert_eq!(benign_exit_note("grep foo f; echo hi", 1), None);
        assert_eq!(benign_exit_note("grep $(cat pat) f", 1), None);
        assert_eq!(benign_exit_note("grep foo f || true", 1), None);
        // ...but the plain simple command still annotates.
        assert!(is_simple_command("grep foo f"));
        assert!(!is_simple_command("grep foo f | wc -l"));
    }

    #[test]
    fn test_pipeline_success_helper() {
        // Clean success and the SIGPIPE-141 case are both "not a failure".
        assert!(pipeline_success(0));
        assert!(
            pipeline_success(141),
            "yes | head (SIGPIPE 141) must not fail"
        );
        // Everything else is a failure, including near-misses.
        assert!(!pipeline_success(1));
        assert!(!pipeline_success(3));
        assert!(!pipeline_success(140));
        assert!(!pipeline_success(142));
        assert!(!pipeline_success(-1));
    }

    #[tokio::test]
    async fn test_streaming_bash_pipefail_surfaces_midpipe_failure() {
        // Without pipefail, `exit 3 | cat` reports success (exit 0) because the
        // last stage (cat) succeeds. With pipefail it must surface the failure.
        let tool = StreamingBashTool::default();
        let ctx = test_tool_context(None);
        let params = serde_json::json!({"command": "sh -c 'exit 3' | cat"});
        let result = tool.execute(params, ctx).await.unwrap();
        assert_eq!(
            result.details["exit_code"], 3,
            "mid-pipeline exit 3 must propagate under pipefail"
        );
        assert_eq!(result.details["success"], false);
    }

    #[tokio::test]
    async fn test_streaming_bash_sigpipe_141_not_a_failure() {
        // `yes | head` is the canonical SIGPIPE idiom: `yes` dies with SIGPIPE
        // (exit 141) when `head` closes the pipe. pipefail would report this as
        // a failure; the SIGPIPE-141 guard must keep it a success.
        let tool = StreamingBashTool::default();
        let ctx = test_tool_context(None);
        let params = serde_json::json!({"command": "yes | head -n1"});
        let result = tool.execute(params, ctx).await.unwrap();
        assert_eq!(
            result.details["success"], true,
            "yes | head must not be reported as a failure"
        );
    }

    #[tokio::test]
    async fn test_streaming_bash_plain_success_still_success() {
        let tool = StreamingBashTool::default();
        let ctx = test_tool_context(None);
        let params = serde_json::json!({"command": "echo hi"});
        let result = tool.execute(params, ctx).await.unwrap();
        assert_eq!(result.details["exit_code"], 0);
        assert_eq!(result.details["success"], true);
    }

    #[tokio::test]
    async fn test_streaming_bash_plain_failure_still_failure() {
        let tool = StreamingBashTool::default();
        let ctx = test_tool_context(None);
        let params = serde_json::json!({"command": "false"});
        let result = tool.execute(params, ctx).await.unwrap();
        assert_eq!(result.details["exit_code"], 1);
        assert_eq!(result.details["success"], false);
    }

    #[tokio::test]
    async fn test_streaming_bash_timeout() {
        let tool = StreamingBashTool {
            timeout: Duration::from_millis(200),
            ..Default::default()
        };
        let ctx = test_tool_context(None);
        let params = serde_json::json!({"command": "sleep 30"});
        let result = tool.execute(params, ctx).await;
        assert!(result.is_err());
        assert!(
            result.unwrap_err().to_string().contains("timed out"),
            "Expected timeout error"
        );
    }

    #[tokio::test]
    async fn test_streaming_bash_output_truncation() {
        let tool = StreamingBashTool {
            max_output_bytes: 100,
            ..Default::default()
        };
        let ctx = test_tool_context(None);
        // Generate output longer than 100 bytes
        let params = serde_json::json!({"command": "for i in $(seq 1 100); do echo \"line number $i of the output\"; done"});
        let result = tool.execute(params, ctx).await.unwrap();
        match &result.content[0] {
            yoagent::types::Content::Text { text } => {
                // Head + tail are kept (#1159): the first line, the LAST line
                // (where a verdict lives), and the exact omitted count.
                assert!(text.starts_with("Exit code: 0\nline number 1 of"), "{text}");
                assert!(text.ends_with("line number 100 of the output"), "{text}");
                assert!(text.contains("bytes omitted) ...\n"), "{text}");
                assert!(
                    !text.contains("line number 50 of"),
                    "middle dropped: {text}"
                );
                assert!(text.len() < 300, "capped, got {} bytes", text.len());
            }
            _ => panic!("Expected text content"),
        }
    }

    #[tokio::test]
    async fn test_streaming_bash_emits_updates() {
        let updates = Arc::new(tokio::sync::Mutex::new(Vec::new()));
        let tool = StreamingBashTool {
            lines_per_update: 1,
            update_interval: Duration::from_millis(10),
            ..Default::default()
        };
        let ctx = test_tool_context(Some(Arc::clone(&updates)));
        // Generate multi-line output with small delays to allow update emission
        let params = serde_json::json!({
            "command": "for i in 1 2 3 4 5; do echo line$i; sleep 0.02; done"
        });
        let result = tool.execute(params, ctx).await.unwrap();
        assert!(result.details["success"] == true);

        let collected = updates.lock().await;
        // Should have emitted at least one streaming update
        assert!(
            !collected.is_empty(),
            "Expected at least one streaming update, got none"
        );
        // The final update (or a late one) should contain multiple lines
        let last = &collected[collected.len() - 1];
        match &last.content[0] {
            yoagent::types::Content::Text { text } => {
                assert!(
                    text.contains("line"),
                    "Update should contain partial output"
                );
            }
            _ => panic!("Expected text content in update"),
        }
    }

    #[tokio::test]
    async fn test_streaming_bash_missing_command_param() {
        let tool = StreamingBashTool::default();
        let ctx = test_tool_context(None);
        let params = serde_json::json!({});
        let result = tool.execute(params, ctx).await;
        assert!(result.is_err());
        assert!(result.unwrap_err().to_string().contains("missing"));
    }

    #[tokio::test]
    async fn test_streaming_bash_captures_stderr() {
        let tool = StreamingBashTool::default();
        let ctx = test_tool_context(None);
        let params = serde_json::json!({"command": "echo err_output >&2"});
        let result = tool.execute(params, ctx).await.unwrap();
        match &result.content[0] {
            yoagent::types::Content::Text { text } => {
                assert!(text.contains("err_output"), "Should capture stderr: {text}");
            }
            _ => panic!("Expected text content"),
        }
    }

    #[tokio::test]
    async fn test_streaming_bash_progress_emits_each_line() {
        let progress = Arc::new(tokio::sync::Mutex::new(Vec::<String>::new()));
        let tool = StreamingBashTool {
            progress_requires_tty: false,
            ..Default::default()
        };
        let ctx = test_tool_context_with_progress(None, Some(Arc::clone(&progress)));
        let params = serde_json::json!({
            "command": "echo alpha; echo beta; echo gamma"
        });
        let result = tool.execute(params, ctx).await.unwrap();
        assert_eq!(result.details["exit_code"], 0);

        let lines = progress.lock().await;
        // Each stdout line should appear in progress
        assert!(
            lines.iter().any(|l| l.contains("alpha")),
            "Progress should contain 'alpha', got: {lines:?}"
        );
        assert!(
            lines.iter().any(|l| l.contains("beta")),
            "Progress should contain 'beta', got: {lines:?}"
        );
        assert!(
            lines.iter().any(|l| l.contains("gamma")),
            "Progress should contain 'gamma', got: {lines:?}"
        );
    }

    #[tokio::test]
    async fn test_streaming_bash_progress_stderr_prefix() {
        let progress = Arc::new(tokio::sync::Mutex::new(Vec::<String>::new()));
        let tool = StreamingBashTool {
            progress_requires_tty: false,
            ..Default::default()
        };
        let ctx = test_tool_context_with_progress(None, Some(Arc::clone(&progress)));
        let params = serde_json::json!({
            "command": "echo normal_out; echo err_line >&2"
        });
        let result = tool.execute(params, ctx).await.unwrap();
        assert_eq!(result.details["exit_code"], 0);

        let lines = progress.lock().await;
        // stdout lines emitted as-is (no prefix)
        let stdout_line = lines.iter().find(|l| l.contains("normal_out"));
        assert!(
            stdout_line.is_some(),
            "Should have stdout progress line, got: {lines:?}"
        );
        assert!(
            !stdout_line.unwrap().starts_with("stderr: "),
            "Stdout lines should not have stderr prefix"
        );
        // stderr lines should have "stderr: " prefix
        let stderr_line = lines.iter().find(|l| l.contains("err_line"));
        assert!(
            stderr_line.is_some(),
            "Should have stderr progress line, got: {lines:?}"
        );
        assert!(
            stderr_line.unwrap().starts_with("stderr: "),
            "Stderr line should have 'stderr: ' prefix, got: {:?}",
            stderr_line.unwrap()
        );
    }

    #[tokio::test]
    async fn test_streaming_bash_progress_complete_output_unchanged() {
        // Verify that the final ToolResult still contains the full buffered output
        // (on_progress doesn't affect the return value)
        let progress = Arc::new(tokio::sync::Mutex::new(Vec::<String>::new()));
        let tool = StreamingBashTool {
            progress_requires_tty: false,
            ..Default::default()
        };
        let ctx = test_tool_context_with_progress(None, Some(Arc::clone(&progress)));
        let params = serde_json::json!({
            "command": "echo line1; echo line2; echo line3"
        });
        let result = tool.execute(params, ctx).await.unwrap();
        match &result.content[0] {
            yoagent::types::Content::Text { text } => {
                assert!(text.contains("Exit code: 0"));
                assert!(text.contains("line1"));
                assert!(text.contains("line2"));
                assert!(text.contains("line3"));
            }
            _ => panic!("Expected text content"),
        }
    }

    #[tokio::test]
    async fn test_streaming_bash_progress_with_timeout() {
        // Verify timeout still works with on_progress set
        let progress = Arc::new(tokio::sync::Mutex::new(Vec::<String>::new()));
        let tool = StreamingBashTool {
            timeout: Duration::from_millis(200),
            progress_requires_tty: false,
            ..Default::default()
        };
        let ctx = test_tool_context_with_progress(None, Some(Arc::clone(&progress)));
        let params = serde_json::json!({"command": "sleep 30"});
        let result = tool.execute(params, ctx).await;
        assert!(result.is_err());
        assert!(
            result.unwrap_err().to_string().contains("timed out"),
            "Expected timeout error"
        );
    }

    #[tokio::test]
    async fn test_streaming_bash_progress_with_cancellation() {
        // Verify cancellation still works with on_progress set
        let progress = Arc::new(tokio::sync::Mutex::new(Vec::<String>::new()));
        let tool = StreamingBashTool {
            progress_requires_tty: false,
            ..Default::default()
        };
        let ctx = test_tool_context_with_progress(None, Some(Arc::clone(&progress)));
        let cancel = ctx.cancel.clone();

        // Cancel immediately
        cancel.cancel();
        let params = serde_json::json!({"command": "sleep 30"});
        let result = tool.execute(params, ctx).await;
        assert!(result.is_err());
    }

    // ── rename_symbol tool tests ─────────────────────────────────────

    #[test]
    fn test_rename_symbol_tool_name() {
        let tool = RenameSymbolTool::default();
        assert_eq!(tool.name(), "rename_symbol");
    }

    #[test]
    fn test_rename_symbol_tool_label() {
        let tool = RenameSymbolTool::default();
        assert_eq!(tool.label(), "Rename");
    }

    #[test]
    fn test_rename_symbol_tool_schema() {
        let tool = RenameSymbolTool::default();
        let schema = tool.parameters_schema();
        // Must have old_name, new_name, and path properties
        let props = schema["properties"].as_object().unwrap();
        assert!(
            props.contains_key("old_name"),
            "schema should have old_name"
        );
        assert!(
            props.contains_key("new_name"),
            "schema should have new_name"
        );
        assert!(props.contains_key("path"), "schema should have path");
        // old_name and new_name are required
        let required = schema["required"].as_array().unwrap();
        let required_strs: Vec<&str> = required.iter().map(|v| v.as_str().unwrap()).collect();
        assert!(required_strs.contains(&"old_name"));
        assert!(required_strs.contains(&"new_name"));
        // path is NOT required
        assert!(!required_strs.contains(&"path"));
    }

    #[test]
    fn test_rename_result_struct() {
        let result = crate::commands_rename::RenameResult {
            files_changed: vec!["src/main.rs".to_string(), "src/lib.rs".to_string()],
            total_replacements: 5,
            preview: "preview text".to_string(),
            skipped_denied: Vec::new(),
            written: vec!["src/main.rs".to_string(), "src/lib.rs".to_string()],
        };
        assert_eq!(result.files_changed.len(), 2);
        assert_eq!(result.total_replacements, 5);
        assert_eq!(result.preview, "preview text");
    }

    #[test]
    fn test_rename_symbol_tool_in_build_tools() {
        let perms = cli::PermissionConfig::default();
        let dirs = cli::DirectoryRestrictions::default();
        let tools = build_tools(
            true,
            &perms,
            &dirs,
            TOOL_OUTPUT_MAX_CHARS,
            false,
            vec![],
            None,
        );
        let names: Vec<&str> = tools.iter().map(|t| t.name()).collect();
        assert!(
            names.contains(&"rename_symbol"),
            "build_tools should include rename_symbol, got: {names:?}"
        );
    }

    #[test]
    fn test_build_tools_with_piped_limit() {
        // build_tools should work with the piped limit too
        let perms = cli::PermissionConfig::default();
        let dirs = cli::DirectoryRestrictions::default();
        let tools = build_tools(
            true,
            &perms,
            &dirs,
            TOOL_OUTPUT_MAX_CHARS_PIPED,
            false,
            vec![],
            None,
        );
        assert_eq!(tools.len(), 9, "Should still have 9 tools with piped limit");
    }

    /// #1308: showing an ask_user question goes through the wait notifier,
    /// which fires only with a human at a terminal.
    #[test]
    fn ask_user_question_notifies_only_at_a_terminal() {
        use crate::format::notify_wait as nw;
        nw::take_fired_waits();
        nw::backdate_turn_start(std::time::Duration::from_secs(60));
        nw::set_terminal_standin(false);
        show_question("Which branch?");
        assert!(nw::take_fired_waits().is_empty(), "no terminal, no ping");
        nw::set_terminal_standin(true);
        show_question("Which branch?");
        let fired = nw::take_fired_waits();
        // The bell/notify switches are the real ones (env may turn them off);
        // whatever is on fired once, with the question as the message.
        if crate::format::notify_enabled() || crate::format::bell_enabled() {
            assert_eq!(fired.len(), 1);
            assert_eq!(fired[0].1, "yoyo is waiting: Which branch?");
            assert_eq!(fired[0].0.desktop, crate::format::notify_enabled());
        }
    }

    #[test]
    fn test_ask_user_tool_schema() {
        let tool = AskUserTool;
        assert_eq!(tool.name(), "ask_user");
        assert_eq!(tool.label(), "ask_user");
        let schema = tool.parameters_schema();
        assert!(schema["properties"]["question"].is_object());
        assert!(schema["required"]
            .as_array()
            .unwrap()
            .contains(&serde_json::json!("question")));
    }

    #[test]
    fn test_ask_user_tool_not_in_non_terminal_mode() {
        // In test environment (no terminal), ask_user should NOT be included
        let perms = cli::PermissionConfig::default();
        let dirs = cli::DirectoryRestrictions::default();
        let tools = build_tools(
            true,
            &perms,
            &dirs,
            TOOL_OUTPUT_MAX_CHARS,
            false,
            vec![],
            None,
        );
        let names: Vec<&str> = tools.iter().map(|t| t.name()).collect();
        assert!(
            !names.contains(&"ask_user"),
            "ask_user should not be in non-terminal mode"
        );
    }

    // -----------------------------------------------------------------------
    // TodoTool tests
    // -----------------------------------------------------------------------

    #[test]
    fn test_todo_tool_schema() {
        let tool = TodoTool;
        assert_eq!(tool.name(), "todo");
        assert_eq!(tool.label(), "todo");
        let schema = tool.parameters_schema();
        assert!(schema["properties"]["action"].is_object());
        assert!(schema["properties"]["description"].is_object());
        assert!(schema["properties"]["id"].is_object());
    }

    #[tokio::test]
    #[serial]
    async fn test_todo_tool_list_empty() {
        commands_todo::todo_clear();
        let tool = TodoTool;
        let ctx = test_tool_context(None);
        let result = tool
            .execute(serde_json::json!({"action": "list"}), ctx)
            .await;
        assert!(result.is_ok());
        let text = match &result.unwrap().content[0] {
            yoagent::types::Content::Text { text } => text.clone(),
            _ => panic!("Expected text content"),
        };
        assert!(text.contains("No tasks"));
    }

    #[tokio::test]
    #[serial]
    async fn test_todo_tool_add_and_list() {
        commands_todo::todo_clear();
        let tool = TodoTool;

        let ctx = test_tool_context(None);
        let result = tool
            .execute(
                serde_json::json!({"action": "add", "description": "Write tests"}),
                ctx,
            )
            .await;
        assert!(result.is_ok());

        let ctx = test_tool_context(None);
        let result = tool
            .execute(serde_json::json!({"action": "list"}), ctx)
            .await;
        let text = match &result.unwrap().content[0] {
            yoagent::types::Content::Text { text } => text.clone(),
            _ => panic!("Expected text content"),
        };
        assert!(text.contains("Write tests"));
    }

    #[tokio::test]
    #[serial]
    async fn test_todo_tool_done() {
        commands_todo::todo_clear();
        let tool = TodoTool;
        let ctx = test_tool_context(None);
        tool.execute(
            serde_json::json!({"action": "add", "description": "Task A"}),
            ctx,
        )
        .await
        .unwrap();

        let ctx = test_tool_context(None);
        let result = tool
            .execute(serde_json::json!({"action": "done", "id": 1}), ctx)
            .await;
        let text = match &result.unwrap().content[0] {
            yoagent::types::Content::Text { text } => text.clone(),
            _ => panic!("Expected text content"),
        };
        assert!(text.contains("done ✓"));
    }

    #[tokio::test]
    async fn test_todo_tool_invalid_action() {
        let tool = TodoTool;
        let ctx = test_tool_context(None);
        let result = tool
            .execute(serde_json::json!({"action": "explode"}), ctx)
            .await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn test_todo_tool_missing_description() {
        let tool = TodoTool;
        let ctx = test_tool_context(None);
        let result = tool
            .execute(serde_json::json!({"action": "add"}), ctx)
            .await;
        assert!(result.is_err());
    }

    #[test]
    fn test_todo_tool_in_build_tools() {
        let perms = cli::PermissionConfig::default();
        let dirs = cli::DirectoryRestrictions::default();
        let tools = build_tools(
            true,
            &perms,
            &dirs,
            TOOL_OUTPUT_MAX_CHARS,
            false,
            vec![],
            None,
        );
        let names: Vec<&str> = tools.iter().map(|t| t.name()).collect();
        assert!(
            names.contains(&"todo"),
            "build_tools should include todo, got: {names:?}"
        );
    }

    #[tokio::test]
    async fn test_streaming_bash_custom_timeout() {
        let tool = StreamingBashTool::default();
        let ctx = test_tool_context(None);
        // Pass timeout: 1 second, command sleeps 5 — should time out
        let params = serde_json::json!({"command": "sleep 5", "timeout": 1});
        let result = tool.execute(params, ctx).await;
        assert!(result.is_err());
        assert!(
            result.unwrap_err().to_string().contains("timed out"),
            "Expected timeout error with custom timeout of 1s"
        );
    }

    #[tokio::test]
    async fn test_streaming_bash_custom_timeout_default() {
        let tool = StreamingBashTool::default();
        // Without a timeout param, the schema should use the default (120s)
        let schema = tool.parameters_schema();
        let props = schema["properties"].as_object().unwrap();
        assert!(
            props.contains_key("timeout"),
            "Schema should include timeout parameter"
        );
        // Verify the default timeout is 120s by checking the struct field
        assert_eq!(tool.timeout, Duration::from_secs(120));
    }

    #[tokio::test]
    async fn test_streaming_bash_custom_timeout_clamped() {
        let tool = StreamingBashTool::default();
        let ctx = test_tool_context(None);
        // Pass timeout: 9999, which should be clamped to 600
        // We verify by running a fast command — it succeeds because the
        // clamped 600s timeout is more than enough for echo
        let params = serde_json::json!({"command": "echo clamped", "timeout": 9999});
        let result = tool.execute(params, ctx).await.unwrap();
        match &result.content[0] {
            yoagent::types::Content::Text { text } => {
                assert!(text.contains("clamped"));
            }
            _ => panic!("Expected text content"),
        }

        // Also verify 0 gets clamped to 1 (minimum) — command still succeeds
        let ctx2 = test_tool_context(None);
        let params2 = serde_json::json!({"command": "echo fast", "timeout": 0});
        let result2 = tool.execute(params2, ctx2).await.unwrap();
        match &result2.content[0] {
            yoagent::types::Content::Text { text } => {
                assert!(text.contains("fast"));
            }
            _ => panic!("Expected text content"),
        }
    }

    // -----------------------------------------------------------------------
    // TodoTool — additional parameter validation tests
    // -----------------------------------------------------------------------

    #[tokio::test]
    async fn test_todo_tool_wip_missing_id() {
        let tool = TodoTool;
        let ctx = test_tool_context(None);
        let result = tool
            .execute(serde_json::json!({"action": "wip"}), ctx)
            .await;
        assert!(result.is_err(), "wip without id should fail");
        let err_msg = result.unwrap_err().to_string();
        assert!(
            err_msg.contains("id"),
            "Error should mention missing 'id', got: {err_msg}"
        );
    }

    #[tokio::test]
    async fn test_todo_tool_remove_missing_id() {
        let tool = TodoTool;
        let ctx = test_tool_context(None);
        let result = tool
            .execute(serde_json::json!({"action": "remove"}), ctx)
            .await;
        assert!(result.is_err(), "remove without id should fail");
        let err_msg = result.unwrap_err().to_string();
        assert!(
            err_msg.contains("id"),
            "Error should mention missing 'id', got: {err_msg}"
        );
    }

    #[tokio::test]
    #[serial]
    async fn test_todo_tool_clear() {
        commands_todo::todo_clear();
        let tool = TodoTool;

        // Add a task first
        let ctx = test_tool_context(None);
        tool.execute(
            serde_json::json!({"action": "add", "description": "Temp task"}),
            ctx,
        )
        .await
        .unwrap();

        // Clear all tasks
        let ctx = test_tool_context(None);
        let result = tool
            .execute(serde_json::json!({"action": "clear"}), ctx)
            .await;
        assert!(result.is_ok());
        let text = match &result.unwrap().content[0] {
            yoagent::types::Content::Text { text } => text.clone(),
            _ => panic!("Expected text content"),
        };
        assert!(
            text.contains("cleared"),
            "Clear result should mention 'cleared', got: {text}"
        );

        // Verify list is now empty
        let ctx = test_tool_context(None);
        let result = tool
            .execute(serde_json::json!({"action": "list"}), ctx)
            .await
            .unwrap();
        let text = match &result.content[0] {
            yoagent::types::Content::Text { text } => text.clone(),
            _ => panic!("Expected text content"),
        };
        assert!(
            text.contains("No tasks"),
            "List after clear should show no tasks, got: {text}"
        );
    }

    #[tokio::test]
    #[serial]
    async fn test_todo_tool_wip_marks_in_progress() {
        commands_todo::todo_clear();
        let tool = TodoTool;

        // Add then mark wip
        let ctx = test_tool_context(None);
        tool.execute(
            serde_json::json!({"action": "add", "description": "WIP task"}),
            ctx,
        )
        .await
        .unwrap();

        let ctx = test_tool_context(None);
        let result = tool
            .execute(serde_json::json!({"action": "wip", "id": 1}), ctx)
            .await;
        assert!(result.is_ok());
        let text = match &result.unwrap().content[0] {
            yoagent::types::Content::Text { text } => text.clone(),
            _ => panic!("Expected text content"),
        };
        assert!(
            text.contains("in-progress"),
            "WIP result should mention 'in-progress', got: {text}"
        );
    }

    #[test]
    fn test_todo_tool_schema_action_required() {
        let tool = TodoTool;
        let schema = tool.parameters_schema();
        let required = schema["required"].as_array().unwrap();
        let required_strs: Vec<&str> = required.iter().map(|v| v.as_str().unwrap()).collect();
        assert!(
            required_strs.contains(&"action"),
            "action should be required, got: {required_strs:?}"
        );
    }

    #[test]
    fn test_todo_tool_schema_action_enum_values() {
        let tool = TodoTool;
        let schema = tool.parameters_schema();
        let action_enum = schema["properties"]["action"]["enum"]
            .as_array()
            .expect("action should have enum");
        let values: Vec<&str> = action_enum.iter().map(|v| v.as_str().unwrap()).collect();
        assert_eq!(values.len(), 6, "Should have 6 action values");
        for expected in &["list", "add", "done", "wip", "remove", "clear"] {
            assert!(
                values.contains(expected),
                "Action enum should contain '{expected}', got: {values:?}"
            );
        }
    }

    // -----------------------------------------------------------------------
    // RenameSymbolTool — parameter validation tests
    // -----------------------------------------------------------------------

    #[tokio::test]
    async fn test_rename_symbol_tool_missing_old_name() {
        let tool = RenameSymbolTool::default();
        let ctx = test_tool_context(None);
        let result = tool
            .execute(serde_json::json!({"new_name": "foo"}), ctx)
            .await;
        assert!(result.is_err(), "Missing old_name should fail");
        let err_msg = result.unwrap_err().to_string();
        assert!(
            err_msg.contains("old_name"),
            "Error should mention 'old_name', got: {err_msg}"
        );
    }

    #[tokio::test]
    async fn test_rename_symbol_tool_missing_new_name() {
        let tool = RenameSymbolTool::default();
        let ctx = test_tool_context(None);
        let result = tool
            .execute(serde_json::json!({"old_name": "foo"}), ctx)
            .await;
        assert!(result.is_err(), "Missing new_name should fail");
        let err_msg = result.unwrap_err().to_string();
        assert!(
            err_msg.contains("new_name"),
            "Error should mention 'new_name', got: {err_msg}"
        );
    }

    #[test]
    fn test_rename_symbol_tool_schema_required_fields() {
        let tool = RenameSymbolTool::default();
        let schema = tool.parameters_schema();
        let required = schema["required"].as_array().unwrap();
        let required_strs: Vec<&str> = required.iter().map(|v| v.as_str().unwrap()).collect();
        assert_eq!(
            required_strs.len(),
            2,
            "Should have exactly 2 required fields"
        );
        assert!(required_strs.contains(&"old_name"));
        assert!(required_strs.contains(&"new_name"));
    }

    // -----------------------------------------------------------------------
    // Tool metadata consistency tests
    // -----------------------------------------------------------------------

    #[test]
    fn test_all_tool_names_unique() {
        let perms = cli::PermissionConfig::default();
        let dirs = cli::DirectoryRestrictions::default();
        let tools = build_tools(
            true,
            &perms,
            &dirs,
            TOOL_OUTPUT_MAX_CHARS,
            false,
            vec![],
            None,
        );
        let names: Vec<&str> = tools.iter().map(|t| t.name()).collect();
        let mut seen = std::collections::HashSet::new();
        for name in &names {
            assert!(
                seen.insert(name),
                "Duplicate tool name found: '{name}' in {names:?}"
            );
        }
    }

    #[test]
    fn test_all_tools_have_descriptions() {
        let perms = cli::PermissionConfig::default();
        let dirs = cli::DirectoryRestrictions::default();
        let tools = build_tools(
            true,
            &perms,
            &dirs,
            TOOL_OUTPUT_MAX_CHARS,
            false,
            vec![],
            None,
        );
        for tool in &tools {
            let desc = tool.description();
            assert!(
                !desc.is_empty(),
                "Tool '{}' has empty description",
                tool.name()
            );
        }
    }

    // -----------------------------------------------------------------------
    // build_tools with directory restrictions and audit
    // -----------------------------------------------------------------------

    #[test]
    fn test_build_tools_with_dir_restrictions() {
        let perms = cli::PermissionConfig::default();
        let dirs = cli::DirectoryRestrictions {
            allow: vec!["./src".to_string()],
            deny: vec!["/etc".to_string(), "/tmp/secret".to_string()],
        };
        let tools = build_tools(
            true,
            &perms,
            &dirs,
            TOOL_OUTPUT_MAX_CHARS,
            false,
            vec![],
            None,
        );
        assert_eq!(
            tools.len(),
            9,
            "Directory restrictions should not change tool count"
        );
    }

    #[test]
    fn test_build_tools_with_audit_wrapping() {
        let perms = cli::PermissionConfig::default();
        let dirs = cli::DirectoryRestrictions::default();
        let tools = build_tools(
            true,
            &perms,
            &dirs,
            TOOL_OUTPUT_MAX_CHARS,
            true,
            vec![],
            None,
        );
        assert_eq!(
            tools.len(),
            9,
            "Audit wrapping should not change tool count"
        );
        // Verify tool names survive wrapping
        let names: Vec<&str> = tools.iter().map(|t| t.name()).collect();
        assert!(
            names.contains(&"bash"),
            "Should still have bash after audit wrap"
        );
        assert!(
            names.contains(&"todo"),
            "Should still have todo after audit wrap"
        );
    }

    // -----------------------------------------------------------------------
    // StreamingBashTool — default values and construction
    // -----------------------------------------------------------------------

    #[test]
    fn test_streaming_bash_default_cwd_is_none() {
        let tool = StreamingBashTool::default();
        assert!(tool.cwd.is_none(), "Default cwd should be None");
    }

    #[test]
    fn test_streaming_bash_default_timeout_is_120s() {
        let tool = StreamingBashTool::default();
        assert_eq!(tool.timeout, Duration::from_secs(120));
    }

    #[test]
    fn test_streaming_bash_default_max_output_bytes() {
        let tool = StreamingBashTool::default();
        assert_eq!(
            tool.max_output_bytes,
            256 * 1024,
            "Default max output should be 256KB"
        );
    }

    #[test]
    fn test_streaming_bash_default_deny_patterns_count() {
        let tool = StreamingBashTool::default();
        assert!(
            tool.deny_patterns.len() >= 5,
            "Should have at least 5 deny patterns, got: {}",
            tool.deny_patterns.len()
        );
    }

    #[test]
    fn test_streaming_bash_deny_patterns_include_critical() {
        let tool = StreamingBashTool::default();
        assert!(tool.deny_patterns.contains(&"rm -rf /".to_string()));
        assert!(tool.deny_patterns.contains(&"mkfs".to_string()));
        assert!(tool.deny_patterns.contains(&"dd if=".to_string()));
    }

    #[test]
    fn test_streaming_bash_default_confirm_fn_is_none() {
        let tool = StreamingBashTool::default();
        assert!(
            tool.confirm_fn.is_none(),
            "Default confirm_fn should be None"
        );
    }

    #[test]
    fn test_streaming_bash_with_confirm_sets_fn() {
        let tool = StreamingBashTool::default().with_confirm(|_cmd| true);
        assert!(
            tool.confirm_fn.is_some(),
            "with_confirm should set the confirm_fn"
        );
    }

    #[test]
    fn test_streaming_bash_cwd_can_be_set() {
        let tool = StreamingBashTool {
            cwd: Some("/tmp".to_string()),
            ..Default::default()
        };
        assert_eq!(tool.cwd.as_deref(), Some("/tmp"));
    }

    #[tokio::test]
    async fn test_streaming_bash_cwd_is_applied() {
        let tmp = std::env::temp_dir();
        let tool = StreamingBashTool {
            cwd: Some(tmp.to_string_lossy().to_string()),
            ..Default::default()
        };
        let ctx = test_tool_context(None);
        let result = tool
            .execute(serde_json::json!({"command": "pwd"}), ctx)
            .await
            .unwrap();
        let text = match &result.content[0] {
            yoagent::types::Content::Text { text } => text.clone(),
            _ => panic!("Expected text content"),
        };
        // pwd output should contain the temp dir path
        let canonical_tmp = std::fs::canonicalize(&tmp)
            .unwrap()
            .to_string_lossy()
            .to_string();
        assert!(
            text.contains(&canonical_tmp),
            "Expected pwd output to contain '{}', got: {}",
            canonical_tmp,
            text
        );
    }

    #[tokio::test]
    async fn test_streaming_bash_pinned_cwd_refuses_git_redirection_escape() {
        // A pinned-cwd bash (spawn worker confinement) must refuse git
        // redirection outside the confinement root, with an honest error.
        let tmp = std::fs::canonicalize(std::env::temp_dir()).unwrap();
        let tool = StreamingBashTool::default().with_cwd(tmp.to_string_lossy().to_string());
        for cmd in [
            "git -C /definitely/not/inside status",
            "git --git-dir=/other/.git log",
            "GIT_DIR=/x git status",
            "GIT_WORK_TREE=/y git add .",
        ] {
            let ctx = test_tool_context(None);
            let err = tool
                .execute(serde_json::json!({ "command": cmd }), ctx)
                .await
                .expect_err(&format!("`{cmd}` must be refused under pinned cwd"));
            let msg = format!("{err:?}");
            assert!(
                msg.contains("confined"),
                "error for `{cmd}` should explain confinement, got: {msg}"
            );
        }
    }

    #[tokio::test]
    async fn test_streaming_bash_pinned_cwd_allows_confined_git_and_normal_commands() {
        let tmp = std::fs::canonicalize(std::env::temp_dir()).unwrap();
        let tool = StreamingBashTool::default().with_cwd(tmp.to_string_lossy().to_string());
        // Relative -C stays confined (cwd is pinned); plain commands untouched.
        for cmd in ["echo hello", "git -C sub status 2>/dev/null || true"] {
            let ctx = test_tool_context(None);
            let result = tool
                .execute(serde_json::json!({ "command": cmd }), ctx)
                .await;
            assert!(result.is_ok(), "`{cmd}` must be allowed under pinned cwd");
        }
    }

    #[tokio::test]
    async fn test_streaming_bash_no_cwd_skips_git_redirection_guard() {
        // Product-safe default: without a pinned cwd (all ordinary sessions),
        // the guard must not fire at all.
        let tool = StreamingBashTool::default();
        let ctx = test_tool_context(None);
        let result = tool
            .execute(
                serde_json::json!({ "command": "git -C /nonexistent-dir-xyz status 2>/dev/null || true" }),
                ctx,
            )
            .await;
        assert!(
            result.is_ok(),
            "unpinned bash must not run the git-escape guard"
        );
    }

    #[test]
    fn test_streaming_bash_default_update_interval() {
        let tool = StreamingBashTool::default();
        assert_eq!(tool.update_interval, Duration::from_millis(500));
    }

    #[test]
    fn test_streaming_bash_default_lines_per_update() {
        let tool = StreamingBashTool::default();
        assert_eq!(tool.lines_per_update, 20);
    }

    #[test]
    fn test_streaming_bash_name_and_description() {
        let tool = StreamingBashTool::default();
        assert_eq!(tool.name(), "bash");
        assert_eq!(tool.label(), "Execute Command");
        let desc = tool.description();
        assert!(desc.contains("Execute a bash command"));
        assert!(desc.contains("timeout"));
    }

    /// #1362 (Day 298): the bash description used to end "...redirected to a
    /// file and poll it." — an instruction to wait with no stop condition. It
    /// now says to wait on a condition, to check whether the process is alive
    /// and whether its log already shows it finished or failed, and to stop
    /// waiting then. This pins the text's presence only; it cannot show a
    /// model waits less.
    #[test]
    fn bash_description_gives_waiting_a_stop_condition() {
        let desc = StreamingBashTool::default().description().to_string();
        assert!(
            !desc.trim_end().ends_with("and poll it."),
            "the unconditional 'poll it' ending is back: {desc}"
        );
        assert!(desc.contains("until <check>; do sleep"), "{desc}");
        assert!(desc.contains("kill -0 PID"), "{desc}");
        assert!(
            desc.contains("if the job already finished or failed, stop waiting"),
            "{desc}"
        );
        assert!(desc.contains("failure as well as success"), "{desc}");
        assert!(!desc.contains("bash_job"), "{desc}");
    }

    /// #1428: with a job tracker the description names the tool route, not
    /// the shell one, and keeps the stop condition of #1362.
    #[test]
    fn bash_description_with_background_jobs_names_bash_job_not_kill_0() {
        let bash = StreamingBashTool {
            bg_jobs: Some(crate::commands_bg::BackgroundJobTracker::new()),
            ..Default::default()
        };
        let desc = bash.description();
        assert!(desc.contains("`run_in_background: true`"), "{desc}");
        assert!(desc.contains("bash_job"), "{desc}");
        assert!(desc.contains("exit code or killing signal"), "{desc}");
        assert!(
            desc.contains("if the job already finished or failed, stop waiting")
                || desc.contains("If the job already finished or failed, stop waiting"),
            "{desc}"
        );
        assert!(desc.contains("failure as well as success"), "{desc}");
        assert!(!desc.contains("kill -0"), "{desc}");
        assert!(!desc.contains("redirected to a file"), "{desc}");
    }

    #[test]
    fn test_streaming_bash_schema_properties() {
        let tool = StreamingBashTool::default();
        let schema = tool.parameters_schema();
        let props = schema["properties"].as_object().unwrap();
        assert!(
            props.contains_key("command"),
            "Schema should have 'command'"
        );
        assert!(
            props.contains_key("timeout"),
            "Schema should have 'timeout'"
        );
        // command is required, timeout is not
        let required = schema["required"].as_array().unwrap();
        let req_strs: Vec<&str> = required.iter().map(|v| v.as_str().unwrap()).collect();
        assert!(req_strs.contains(&"command"));
        assert!(
            !req_strs.contains(&"timeout"),
            "timeout should not be required"
        );
    }

    #[test]
    fn test_streaming_bash_progress_requires_tty_default() {
        let tool = StreamingBashTool::default();
        assert!(
            tool.progress_requires_tty,
            "Default should require TTY for progress"
        );
    }

    // -----------------------------------------------------------------------
    // RenameSymbolTool — description and schema details
    // -----------------------------------------------------------------------

    #[test]
    fn test_rename_symbol_tool_description_content() {
        let tool = RenameSymbolTool::default();
        let desc = tool.description();
        assert!(
            desc.contains("word-boundary"),
            "Description should mention word-boundary matching"
        );
        assert!(
            desc.contains("git-tracked"),
            "Description should mention git-tracked files"
        );
    }

    #[test]
    fn test_rename_symbol_tool_schema_path_is_optional() {
        let tool = RenameSymbolTool::default();
        let schema = tool.parameters_schema();
        let required = schema["required"].as_array().unwrap();
        let req_strs: Vec<&str> = required.iter().map(|v| v.as_str().unwrap()).collect();
        assert_eq!(req_strs.len(), 2, "Only old_name and new_name are required");
        assert!(!req_strs.contains(&"path"), "path must NOT be required");
    }

    #[test]
    fn test_rename_symbol_tool_schema_property_types() {
        let tool = RenameSymbolTool::default();
        let schema = tool.parameters_schema();
        let props = schema["properties"].as_object().unwrap();
        // All three properties should be string type
        assert_eq!(props["old_name"]["type"], "string");
        assert_eq!(props["new_name"]["type"], "string");
        assert_eq!(props["path"]["type"], "string");
    }

    // -----------------------------------------------------------------------
    // AskUserTool — description and schema details
    // -----------------------------------------------------------------------

    #[test]
    fn test_ask_user_tool_description_content() {
        let tool = AskUserTool;
        let desc = tool.description();
        assert!(desc.contains("user"), "Description should mention user");
        assert!(
            desc.contains("question"),
            "Description should mention question"
        );
        assert!(
            desc.contains("clarification"),
            "Description should mention clarification"
        );
    }

    #[test]
    fn test_ask_user_tool_schema_question_is_string() {
        let tool = AskUserTool;
        let schema = tool.parameters_schema();
        assert_eq!(
            schema["properties"]["question"]["type"], "string",
            "question parameter should be string type"
        );
    }

    // -----------------------------------------------------------------------
    // TodoTool — edge cases
    // -----------------------------------------------------------------------

    #[tokio::test]
    async fn test_todo_tool_missing_action_entirely() {
        let tool = TodoTool;
        let ctx = test_tool_context(None);
        // Pass empty object — no "action" key at all
        let result = tool.execute(serde_json::json!({}), ctx).await;
        assert!(result.is_err(), "Missing action should produce an error");
        let err_msg = result.unwrap_err().to_string();
        assert!(
            err_msg.contains("action"),
            "Error should mention missing 'action', got: {err_msg}"
        );
    }

    #[tokio::test]
    #[serial]
    async fn test_todo_tool_done_nonexistent_id() {
        commands_todo::todo_clear();
        let tool = TodoTool;
        let ctx = test_tool_context(None);
        // Try to mark done an ID that doesn't exist
        let result = tool
            .execute(serde_json::json!({"action": "done", "id": 999}), ctx)
            .await;
        // This should either error or return a message about the task not existing
        // The implementation uses todo_done which panics or returns error on bad id
        assert!(result.is_err(), "done with non-existent id should fail");
    }

    #[tokio::test]
    #[serial]
    async fn test_todo_tool_remove_nonexistent_id() {
        commands_todo::todo_clear();
        let tool = TodoTool;
        let ctx = test_tool_context(None);
        let result = tool
            .execute(serde_json::json!({"action": "remove", "id": 999}), ctx)
            .await;
        assert!(result.is_err(), "remove with non-existent id should fail");
    }

    #[tokio::test]
    #[serial]
    async fn test_todo_tool_add_multiple_tasks() {
        commands_todo::todo_clear();
        let tool = TodoTool;

        // Add three tasks
        for desc in &["First", "Second", "Third"] {
            let ctx = test_tool_context(None);
            tool.execute(
                serde_json::json!({"action": "add", "description": desc}),
                ctx,
            )
            .await
            .unwrap();
        }

        // List should show all three
        let ctx = test_tool_context(None);
        let result = tool
            .execute(serde_json::json!({"action": "list"}), ctx)
            .await
            .unwrap();
        let text = match &result.content[0] {
            yoagent::types::Content::Text { text } => text.clone(),
            _ => panic!("Expected text content"),
        };
        assert!(text.contains("First"), "Should contain 'First'");
        assert!(text.contains("Second"), "Should contain 'Second'");
        assert!(text.contains("Third"), "Should contain 'Third'");
    }

    // -----------------------------------------------------------------------
    // build_tools — canonical tool names
    // -----------------------------------------------------------------------

    #[test]
    fn test_build_tools_canonical_names() {
        let perms = cli::PermissionConfig::default();
        let dirs = cli::DirectoryRestrictions::default();
        let tools = build_tools(
            true,
            &perms,
            &dirs,
            TOOL_OUTPUT_MAX_CHARS,
            false,
            vec![],
            None,
        );
        let names: Vec<&str> = tools.iter().map(|t| t.name()).collect();
        // In non-terminal mode (test env), there should be exactly these 9 tools
        let expected = [
            "bash",
            "read_file",
            "write_file",
            "edit_file",
            "list_files",
            "search",
            "rename_symbol",
            "todo",
            "web_search",
        ];
        for name in &expected {
            assert!(
                names.contains(name),
                "Expected tool '{name}' not found in: {names:?}"
            );
        }
        assert_eq!(
            names.len(),
            expected.len(),
            "Tool count mismatch: got {names:?}"
        );
    }

    #[test]
    fn test_build_tools_no_ask_user_in_tests() {
        // In test (non-terminal) environment, ask_user should be excluded
        let perms = cli::PermissionConfig::default();
        let dirs = cli::DirectoryRestrictions::default();
        let tools = build_tools(
            true,
            &perms,
            &dirs,
            TOOL_OUTPUT_MAX_CHARS,
            false,
            vec![],
            None,
        );
        let names: Vec<&str> = tools.iter().map(|t| t.name()).collect();
        assert!(
            !names.contains(&"ask_user"),
            "ask_user should NOT appear in non-terminal test env"
        );
    }

    // -----------------------------------------------------------------------
    // simplify_command_pattern
    // -----------------------------------------------------------------------

    #[test]
    fn test_simplify_command_pattern_two_tokens() {
        assert_eq!(simplify_command_pattern("cargo test"), "cargo test*");
        assert_eq!(simplify_command_pattern("cargo build"), "cargo build*");
        assert_eq!(simplify_command_pattern("npm run"), "npm run*");
    }

    #[test]
    fn test_simplify_command_pattern_more_tokens() {
        assert_eq!(
            simplify_command_pattern("cargo build --release"),
            "cargo build*"
        );
        assert_eq!(
            simplify_command_pattern("git commit -m \"hello world\""),
            "git commit*"
        );
        assert_eq!(
            simplify_command_pattern("npm run test -- --watch"),
            "npm run*"
        );
    }

    #[test]
    fn test_simplify_command_pattern_single_token() {
        assert_eq!(simplify_command_pattern("ls"), "ls*");
        assert_eq!(simplify_command_pattern("make"), "make*");
    }

    #[test]
    fn test_simplify_command_pattern_empty() {
        assert_eq!(simplify_command_pattern(""), "*");
    }

    // -----------------------------------------------------------------------
    // build_sub_agent_tool — deeper property checks
    // -----------------------------------------------------------------------

    #[test]
    fn test_build_sub_agent_tool_description_mentions_subtask() {
        let config = test_agent_config("anthropic", "claude-sonnet-4-20250514");
        let (tool, _) = build_sub_agent_tool(&config);
        let desc = tool.description();
        assert!(
            desc.contains("subtask") || desc.contains("sub-agent"),
            "Sub-agent description should mention subtask/sub-agent, got: {desc}"
        );
    }

    #[tokio::test]
    async fn test_build_sub_agent_tool_shared_state_is_independent() {
        let config = test_agent_config("anthropic", "claude-sonnet-4-20250514");
        let (_, state1) = build_sub_agent_tool(&config);
        let (_, state2) = build_sub_agent_tool(&config);

        // Set a value in state1, it should NOT appear in state2
        state1
            .set("test_key", "test_value".to_string())
            .await
            .unwrap();
        assert_eq!(state1.get("test_key").await, Some("test_value".to_string()));
        assert_eq!(
            state2.get("test_key").await,
            None,
            "Each build_sub_agent_tool call should produce independent shared state"
        );
    }

    #[tokio::test]
    async fn test_build_sub_agent_tool_shared_state_set_get() {
        let config = test_agent_config("anthropic", "claude-sonnet-4-20250514");
        let (_, state) = build_sub_agent_tool(&config);

        // Initially empty
        assert_eq!(state.get("nonexistent").await, None);

        // Set and get
        state.set("key1", "value1".to_string()).await.unwrap();
        assert_eq!(state.get("key1").await, Some("value1".to_string()));

        // Overwrite
        state.set("key1", "value2".to_string()).await.unwrap();
        assert_eq!(state.get("key1").await, Some("value2".to_string()));
    }

    #[test]
    fn test_build_sub_agent_tool_schema_has_task_description() {
        let config = test_agent_config("anthropic", "claude-sonnet-4-20250514");
        let (tool, _) = build_sub_agent_tool(&config);
        let schema = tool.parameters_schema();
        // The task parameter should have a description
        let task_prop = &schema["properties"]["task"];
        assert!(task_prop.is_object(), "task should be an object in schema");
        assert!(
            task_prop.get("description").is_some() || task_prop.get("type").is_some(),
            "task property should have type or description"
        );
    }

    #[test]
    fn test_build_sub_agent_tool_openai_compatible_provider() {
        // "openai-compat", "custom", etc. should all use OpenAiCompatProvider path
        let config = test_agent_config("deepseek", "deepseek-v4-pro");
        let (tool, _) = build_sub_agent_tool(&config);
        assert_eq!(tool.name(), "sub_agent");
    }

    // -----------------------------------------------------------------------
    // WebSearchTool — schema, parameter validation, BUILTIN_TOOL_NAMES
    // -----------------------------------------------------------------------

    #[test]
    fn test_web_search_tool_name() {
        let tool = WebSearchTool;
        assert_eq!(tool.name(), "web_search");
    }

    #[test]
    fn test_web_search_tool_in_builtin_names() {
        use crate::agent_builder::BUILTIN_TOOL_NAMES;
        assert!(
            BUILTIN_TOOL_NAMES.contains(&"web_search"),
            "BUILTIN_TOOL_NAMES must include 'web_search' to guard against MCP collisions"
        );
    }

    #[test]
    fn test_web_search_tool_schema_has_query_required() {
        let tool = WebSearchTool;
        let schema = tool.parameters_schema();
        let props = &schema["properties"];
        assert!(props["query"].is_object(), "Should have 'query' property");
        assert_eq!(props["query"]["type"], "string");
        let required = schema["required"].as_array().unwrap();
        assert!(
            required.contains(&serde_json::json!("query")),
            "query should be required"
        );
    }

    #[test]
    fn test_web_search_tool_schema_has_max_results_optional() {
        let tool = WebSearchTool;
        let schema = tool.parameters_schema();
        let props = &schema["properties"];
        assert!(
            props["max_results"].is_object(),
            "Should have 'max_results' property"
        );
        assert_eq!(props["max_results"]["type"], "integer");
        let required = schema["required"].as_array().unwrap();
        assert!(
            !required.contains(&serde_json::json!("max_results")),
            "max_results should NOT be required"
        );
    }

    #[tokio::test]
    async fn test_web_search_tool_missing_query_returns_error() {
        let tool = WebSearchTool;
        let ctx = test_tool_context(None);
        let result = tool.execute(serde_json::json!({}), ctx).await;
        assert!(result.is_err(), "Missing query should return error");
    }

    #[tokio::test]
    async fn test_web_search_tool_empty_query_returns_error() {
        let tool = WebSearchTool;
        let ctx = test_tool_context(None);
        let result = tool.execute(serde_json::json!({"query": "   "}), ctx).await;
        assert!(
            result.is_err(),
            "Empty/whitespace query should return error"
        );
    }

    #[test]
    fn test_web_search_tool_in_build_tools() {
        let perms = cli::PermissionConfig::default();
        let dirs = cli::DirectoryRestrictions::default();
        let tools = build_tools(
            true,
            &perms,
            &dirs,
            TOOL_OUTPUT_MAX_CHARS,
            false,
            vec![],
            None,
        );
        let names: Vec<&str> = tools.iter().map(|t| t.name()).collect();
        assert!(
            names.contains(&"web_search"),
            "web_search should be in build_tools output, got: {names:?}"
        );
    }

    #[test]
    fn test_web_search_tool_schema_has_depth_optional() {
        let tool = WebSearchTool;
        let schema = tool.parameters_schema();
        let props = &schema["properties"];
        assert!(props["depth"].is_object(), "Should have 'depth' property");
        assert_eq!(props["depth"]["type"], "string");
        let required = schema["required"].as_array().unwrap();
        assert!(
            !required.contains(&serde_json::json!("depth")),
            "depth should NOT be required"
        );
    }

    #[test]
    fn test_web_search_description_names_backend_per_branch() {
        let exa = web_search_description(true);
        assert!(exa.starts_with("Search the web using the Exa API"), "{exa}");
        assert!(
            exa.contains("'depth' parameter (applies to Exa only)"),
            "{exa}"
        );
        assert!(!exa.contains("scraping DuckDuckGo"), "{exa}");

        let ddg = web_search_description(false);
        assert!(
            ddg.starts_with("Search the web by scraping DuckDuckGo's HTML page"),
            "{ddg}"
        );
        assert!(ddg.contains("bot challenge"), "{ddg}");
        assert!(ddg.contains("ignored here"), "{ddg}");
        assert!(!ddg.contains("Exa API"), "{ddg}");
    }

    #[test]
    #[serial_test::serial]
    fn test_web_search_tool_description_follows_exa_key_at_call_time() {
        let saved = std::env::var("EXA_API_KEY").ok();
        let tool = WebSearchTool;
        std::env::set_var("EXA_API_KEY", "test-key");
        let with_key = tool.description().to_string();
        std::env::set_var("EXA_API_KEY", "");
        let empty_key = tool.description().to_string();
        std::env::remove_var("EXA_API_KEY");
        let no_key = tool.description().to_string();
        match saved {
            Some(v) => std::env::set_var("EXA_API_KEY", v),
            None => std::env::remove_var("EXA_API_KEY"),
        }
        assert_eq!(with_key, web_search_description(true));
        assert_eq!(empty_key, web_search_description(false));
        assert_eq!(no_key, web_search_description(false));
    }

    #[test]
    fn test_web_search_tool_description_mentions_depth() {
        let tool = WebSearchTool;
        let desc = tool.description();
        assert!(
            desc.contains("depth"),
            "Description should mention 'depth' parameter, got: {desc}"
        );
        assert!(
            desc.contains("deep"),
            "Description should mention 'deep' option, got: {desc}"
        );
    }

    /// The names a child receives today, in order. Written out rather than
    /// derived, so a reordering or a dropped tool fails loudly instead of
    /// agreeing with whatever the code now produces.
    const CHILD_TOOLS_TODAY: &[&str] = &[
        "bash",
        "read_file",
        "write_file",
        "edit_file",
        "list_files",
        "search",
        "web_search",
    ];

    fn child_tool_names(disallowed: &[String]) -> Vec<String> {
        sub_agent_child_tools(
            &DirectoryRestrictions::default(),
            disallowed,
            &[],
            false,
            None,
        )
        .iter()
        .map(|t| t.name().to_string())
        .collect()
    }

    /// The NEAR-MISS GUARD, and the whole regression surface of the #887
    /// slice-1 extraction: with an empty disallow list — which is what the one
    /// production call site passes — the child gets the same tools in the same
    /// order as before the seam existed.
    ///
    /// Asserted as a whole-vector equality rather than a `contains`, because a
    /// `contains` would pass over a set that had silently gained, lost or
    /// reordered a neighbour.
    #[test]
    fn empty_disallow_list_is_byte_identical_to_the_pre_seam_tool_set() {
        let names = child_tool_names(&[]);

        // ANTI-VACUOUS, asserted FIRST: a composition that returns nothing
        // would satisfy every "tool X is absent" assertion below trivially —
        // this defect wearing the opposite sign, and quieter than the bug.
        assert!(
            !names.is_empty(),
            "sub_agent_child_tools returned no tools at all — a filter that \
             empties the set passes every absence check vacuously"
        );

        assert_eq!(
            names, CHILD_TOOLS_TODAY,
            "the child tool set moved with an EMPTY disallow list — the \
             extraction was supposed to be byte-identical to production"
        );
    }

    /// The fix direction #887 exists for: a name on the parent's disallow list
    /// does not reach the child. This is the assertion the two earlier
    /// attempts had red; here it runs against a function that can be driven
    /// directly, with no agent, no provider and no `SharedState`.
    #[test]
    fn a_disallowed_name_is_removed_and_every_other_tool_survives() {
        let names = child_tool_names(&["bash".to_string()]);

        assert!(
            !names.iter().any(|n| n == "bash"),
            "`bash` was on the disallow list and still reached the child: {names:?}"
        );

        // The other half, and it is the half that matters: the filter must
        // remove exactly what it was asked to remove. A rule that drops the
        // neighbours too would pass the assertion above.
        let survivors: Vec<&str> = CHILD_TOOLS_TODAY
            .iter()
            .copied()
            .filter(|n| *n != "bash")
            .collect();
        assert_eq!(
            names, survivors,
            "filtering `bash` changed something other than `bash`"
        );
    }

    /// A name nothing matches removes nothing — the pass-through direction, so
    /// the discriminator is not covered only on the side that fires.
    #[test]
    fn a_disallowed_name_that_matches_no_child_tool_removes_nothing() {
        assert_eq!(
            child_tool_names(&["no_such_tool".to_string()]),
            CHILD_TOOLS_TODAY
        );
    }

    /// #881 slice 1 — the pure table. Every rule the union has, in one place,
    /// including the two that would silently break a caller: a write-class name
    /// the caller ALREADY listed must not be duplicated, and an unrelated name
    /// the caller listed must survive.
    #[test]
    fn read_only_child_disallowed_table() {
        let s = |v: &[&str]| -> Vec<String> { v.iter().map(|x| (*x).to_string()).collect() };

        // Empty base: exactly the three write-class names, in order.
        assert_eq!(
            read_only_child_disallowed(&[]),
            s(READ_ONLY_CHILD_REMOVED_TOOLS)
        );

        // Base already containing a write-class name: no duplicate. A dup is
        // harmless to the filter but means the list is not a set, and the next
        // reader would have to wonder which one wins.
        let out = read_only_child_disallowed(&s(&["edit_file"]));
        assert_eq!(out.iter().filter(|n| *n == "edit_file").count(), 1);
        for name in READ_ONLY_CHILD_REMOVED_TOOLS {
            assert!(
                out.iter().any(|n| n == name),
                "{name} missing from {out:?} when the base already listed a sibling"
            );
        }

        // Base with an unrelated name: BOTH present. This is the union rule --
        // the caller's own entry is kept, never replaced.
        let out = read_only_child_disallowed(&s(&["web_search"]));
        assert!(
            out.iter().any(|n| n == "web_search"),
            "the caller's own disallow entry was dropped: {out:?}"
        );
        assert!(out.iter().any(|n| n == "write_file"));
    }

    /// #881 slice 1 — the NEAR-MISS GUARD, and the half that matters, driven
    /// through the REAL seam rather than the list one layer above it.
    ///
    /// A read-only child must lose the three write-class tools and keep
    /// everything else. `bash` in particular is asserted present on purpose:
    /// it is the tool a discovery agent works with, and its survival is the
    /// stated limit -- this is a narrowing, not a sandbox.
    #[test]
    fn a_read_only_child_loses_the_write_tools_and_keeps_every_reader() {
        let names = child_tool_names(&read_only_child_disallowed(&[]));

        // ANTI-VACUOUS, asserted FIRST: a composition that returns nothing
        // satisfies every "tool X is absent" assertion below trivially.
        assert!(
            !names.is_empty(),
            "the read-only child got NO tools at all -- a filter that empties \
             the set passes every absence check vacuously"
        );

        for gone in READ_ONLY_CHILD_REMOVED_TOOLS {
            assert!(
                !names.iter().any(|n| n == gone),
                "`{gone}` is write-class and still reached a read-only child: {names:?}"
            );
        }

        // The other direction, and the one a discriminator tested only where it
        // fires would miss: the readers must ALL survive, `bash` included.
        for kept in ["read_file", "search", "list_files", "bash"] {
            assert!(
                names.iter().any(|n| n == kept),
                "`{kept}` is not write-class and was removed anyway: {names:?}"
            );
        }

        // Whole-vector, not a `contains` sweep: exactly the survivors of
        // CHILD_TOOLS_TODAY, in order, so a reordering or an extra tool fails.
        let survivors: Vec<&str> = CHILD_TOOLS_TODAY
            .iter()
            .copied()
            .filter(|n| !READ_ONLY_CHILD_REMOVED_TOOLS.contains(n))
            .collect();
        assert_eq!(names, survivors);
    }

    /// #881 slice 1 — DEFAULT OFF is byte-identical, and that is every existing
    /// user. With the flag absent the call site passes `config.disallowed_tools`
    /// untouched, so the child set is exactly what it was before this landed.
    ///
    /// Asserted with a whole-vector `assert_eq!` against the recorded set rather
    /// than a `contains`, with the anti-vacuous half first so a broken seam
    /// cannot pass by having both sides agree on nothing.
    #[test]
    fn read_only_off_leaves_the_child_tool_set_byte_identical() {
        let names = child_tool_names(&[]);

        // ANTI-VACUOUS: the un-narrowed set really does carry a write tool, so
        // the comparison below is discriminating rather than agreeing on empty.
        assert!(
            names.iter().any(|n| n == "write_file"),
            "the default child set has no write_file -- this test cannot tell \
             the read-only path from the ordinary one: {names:?}"
        );

        assert_eq!(
            names, CHILD_TOOLS_TODAY,
            "the DEFAULT child tool set moved -- #881 was supposed to be opt-in"
        );
    }

    /// #881 slice 1 — UNION, NEVER REPLACEMENT. A caller who already narrowed
    /// their child keeps that narrowing. Replacing the list would *widen* what
    /// a child may do, which is the one direction a confinement flag must never
    /// move, and it would do so silently.
    #[test]
    fn a_read_only_child_keeps_the_callers_own_disallow_entry() {
        let caller = vec!["read_file".to_string()];
        let names = child_tool_names(&read_only_child_disallowed(&caller));

        assert!(
            !names.iter().any(|n| n == "read_file"),
            "the caller's own --disallowed-tools entry was REPLACED by the \
             read-only list rather than unioned with it: {names:?}"
        );
        assert!(
            !names.iter().any(|n| n == "write_file"),
            "the read-only list did not apply on top of the caller's: {names:?}"
        );
        // And the pass-through half: everything neither list named survives.
        assert!(names.iter().any(|n| n == "bash"));
        assert!(names.iter().any(|n| n == "search"));
    }

    /// #887 slice 2 — the WIRING guard: `build_sub_agent_tool_at_depth` hands
    /// the seam the parent's real list, not the `&[]` slice 1 shipped.
    ///
    /// **This guard is deliberately WEAK and the limit is the reason it exists
    /// in this shape rather than a better one.** yoagent 0.18.1's
    /// `SubAgentTool` keeps its `tools` field private with no accessor
    /// (`sub_agent.rs:55`; `with_tools` is a setter only), so the child tool set
    /// of a *built* tool cannot be observed from outside. That is not a detail —
    /// it is exactly how attempt #893 died: it asserted against a value that was
    /// structurally incapable of showing the fix, and came back with `bash`
    /// still listed. The three tests above drive `sub_agent_child_tools`
    /// directly, which is where the behaviour actually lives and is fully
    /// checkable; this one only proves the call site *passes the list*, never
    /// that any particular run filtered anything.
    ///
    /// The needles are assembled at runtime because this guard reads the very
    /// file it lives in — a literal would match its own source and pass forever.
    #[test]
    fn the_child_tool_seam_is_handed_the_parents_disallow_list() {
        let src = include_str!("tools.rs");

        // Bound the slice to this one function. A POSITIVE (`contains`)
        // assertion fails safe when its slice is narrow and FALSE-PASSES when
        // the slice is wide, so a missing terminator must be a loud failure and
        // never a silent widening to the rest of the file.
        let start = src
            .find(&format!("fn build_sub_agent_{}_at_depth(", "tool"))
            .expect("build_sub_agent_tool_at_depth not found — did it get renamed?");
        let rest = &src[start..];
        let end = rest
            .find("\n}\n")
            .expect("could not find the end of build_sub_agent_tool_at_depth's body");
        let body = &rest[..end];

        let wired = format!("&config.{}_tools", "disallowed");
        assert!(
            body.contains(&wired),
            "build_sub_agent_tool_at_depth does not pass the parent's disallow \
             list to sub_agent_child_tools — a child can still run a tool the \
             parent was forbidden (#887)"
        );

        // The other direction: slice 1's placeholder must be gone. Without this
        // the guard would pass on a call site that passed BOTH, which is how a
        // half-applied edit reads as done.
        let placeholder = format!("dir_restrictions, &{}]", "[");
        assert!(
            !body.contains(&placeholder),
            "the empty-slice placeholder is still at the call site — slice 2 \
             was not applied, or was applied beside it"
        );
    }

    // -----------------------------------------------------------------
    // #881 slice 2 — the read-only `explore_agent` dispatcher
    // -----------------------------------------------------------------

    /// The child tool set `explore_agent` gives its sub-agent, derived the same
    /// way production derives it (`read_only_child_disallowed` folded into
    /// `sub_agent_child_tools`). Kept as a helper so every test below drives
    /// the REAL seam rather than a list written out by hand.
    fn explore_child_tool_names(base: &[String]) -> Vec<String> {
        child_tool_names(&read_only_child_disallowed(base))
    }

    /// THE REGRESSION SURFACE, asserted first because it is every user who
    /// never calls the new tool.
    ///
    /// A default configuration's existing child tool set must be unchanged AND
    /// the new tool's list must differ from the ordinary dispatcher's **only**
    /// by `READ_ONLY_CHILD_REMOVED_TOOLS` — whole-vector equality against the
    /// const, never a re-typed literal, so a name added to the const moves both
    /// sides at once instead of leaving this test asserting yesterday's three.
    #[test]
    fn the_explore_child_set_differs_from_the_ordinary_one_only_by_the_const() {
        let base: Vec<String> = vec![];

        // ANTI-VACUOUS, first: the two lists being compared must be non-empty
        // and the const must actually name something, or "differs only by X"
        // is satisfied by two empty sets.
        assert!(
            !READ_ONLY_CHILD_REMOVED_TOOLS.is_empty(),
            "the const is empty — every assertion below would be vacuous"
        );
        let ordinary = child_tool_names(&base);
        let explore = explore_child_tool_names(&base);
        assert!(!ordinary.is_empty() && !explore.is_empty());

        // The default child set is byte-identical to the recorded pre-#881 one.
        assert_eq!(
            ordinary, CHILD_TOOLS_TODAY,
            "the DEFAULT (non-explore) child tool set moved — #881 slice 2 was \
             supposed to add a tool, never alter the existing one"
        );

        // The difference, computed from the const rather than typed: the
        // ordinary set minus the const's names IS the explore set, so nothing
        // else moved in either direction. (The filter runs on `ordinary` —
        // the superset — because the narrowing only ever removes.)
        let survivors: Vec<String> = ordinary
            .iter()
            .filter(|n| !READ_ONLY_CHILD_REMOVED_TOOLS.contains(&n.as_str()))
            .cloned()
            .collect();
        assert_eq!(
            survivors, explore,
            "the explore child set differs from the ordinary one by something \
             other than READ_ONLY_CHILD_REMOVED_TOOLS"
        );
        // ...and in the other direction, what was dropped is exactly the
        // const's names — restricted to the ones the ordinary set actually
        // carried, because `READ_ONLY_CHILD_REMOVED_TOOLS` is a pool of
        // write-class names, not a claim that all three reach every child
        // (`rename_symbol` is registered by neither). Filtering the const
        // rather than typing two names keeps this test true if a name is added
        // to either side.
        let dropped: Vec<String> = ordinary
            .iter()
            .filter(|n| !explore.contains(n))
            .cloned()
            .collect();
        let expected_dropped: Vec<String> = READ_ONLY_CHILD_REMOVED_TOOLS
            .iter()
            .filter(|n| ordinary.iter().any(|o| o == *n))
            .map(|n| (*n).to_string())
            .collect();
        assert!(
            !expected_dropped.is_empty(),
            "none of the const's names are in the ordinary child set — the \
             comparison below would be vacuous: {ordinary:?}"
        );
        assert_eq!(
            dropped, expected_dropped,
            "explore_agent dropped something other than the const's names"
        );
    }

    /// PRESENCE, not absence — the #250 shape. A list that silently became
    /// empty must redden here rather than pass every "tool X is missing" check.
    #[test]
    fn the_explore_child_loses_every_write_class_tool_by_name() {
        let names = explore_child_tool_names(&[]);

        assert!(
            !names.is_empty(),
            "the explore child got NO tools at all — every exclusion below \
             would pass vacuously"
        );
        for gone in READ_ONLY_CHILD_REMOVED_TOOLS {
            assert!(
                !names.iter().any(|n| n == gone),
                "`{gone}` reached the read-only explore child: {names:?}"
            );
        }
        // The readers, `bash` included, are the whole point of the mode.
        for kept in ["bash", "read_file", "search", "list_files"] {
            assert!(
                names.iter().any(|n| n == kept),
                "`{kept}` is not write-class and was removed anyway: {names:?}"
            );
        }
    }

    /// THE REFUSAL IS A REFUSAL, NOT A FILTER — asserted at the emission point.
    ///
    /// The explore child keeps `bash` wrapped in `with_read_guard_bash_arc`, so
    /// under `/read` mode a write command comes back as the deterministic
    /// `REFUSAL_STEM_MODE_ACTIVE`-shaped error the *parent can see and act on*,
    /// rather than as a silently missing tool. Asserting the tool is absent
    /// would pass even if the child had no bash at all; this asserts the guard
    /// is genuinely attached to the one the child got.
    #[tokio::test]
    #[serial]
    async fn the_explore_childs_bash_refuses_a_write_in_read_mode() {
        struct ReadModeReset;
        impl Drop for ReadModeReset {
            fn drop(&mut self) {
                crate::commands_config::set_read_mode(false);
            }
        }
        let _reset = ReadModeReset;
        crate::commands_config::set_read_mode(true);

        let names = explore_child_tool_names(&[]);
        assert!(
            names.iter().any(|n| n == "bash"),
            "the explore child has no bash — this test would be vacuous: {names:?}"
        );

        let tools = sub_agent_child_tools(
            &DirectoryRestrictions::default(),
            &read_only_child_disallowed(&[]),
            &[],
            false,
            None,
        );
        let bash = tools
            .iter()
            .find(|t| t.name() == "bash")
            .expect("the explore child must carry a bash tool");
        let err = bash
            .execute(
                serde_json::json!({"command": "touch explore-should-not-exist.log"}),
                test_tool_context(None),
            )
            .await
            .expect_err("a write through the explore child's bash must be refused in read mode");
        let msg = format!("{err:?}");
        assert!(
            msg.contains(crate::tool_wrappers::REFUSAL_STEM_MODE_ACTIVE),
            "the refusal must carry the stem the retry classifier keys on, so \
             the parent reads it as a deliberate refusal rather than a tool \
             failure: {msg}"
        );
    }

    /// The parent's VIEW of the new tool, which is the Day-181 third door: a
    /// model that cannot see `write_file` must not conclude the *capability* is
    /// nonexistent. The description has to name what was removed, by name, and
    /// state both limits (`bash` survives; the child is a leaf).
    #[test]
    fn the_explore_tool_names_the_removed_tools_and_its_own_limits() {
        let config = test_agent_config("anthropic", "claude-sonnet-4-20250514");
        let state = SharedState::new();
        let tool = build_explore_agent_tool(&config, &state);

        assert_eq!(
            tool.name(),
            EXPLORE_AGENT_TOOL_NAME,
            "the tool must register under the name BUILTIN_TOOL_NAMES lists, \
             or the collision guard and the disallow filter name a tool that \
             does not exist"
        );

        let desc = tool.description();
        assert!(
            !desc.is_empty(),
            "an empty description would make every `contains` below vacuous"
        );
        for removed in READ_ONLY_CHILD_REMOVED_TOOLS {
            assert!(
                desc.contains(removed),
                "the description does not name `{removed}` — the parent model \
                 then reads an absent capability as a nonexistent one (Day 181): {desc}"
            );
        }
        // Both limits, in the parent's own text.
        assert!(
            desc.contains("bash"),
            "the description must disclose that bash survives, or the tool \
             overstates its own confinement: {desc}"
        );
        assert!(
            desc.to_lowercase().contains("leaf"),
            "the description must announce that the child cannot recurse — a \
             silent absence is the defect, an announced one is a limit: {desc}"
        );
    }

    /// The SOURCE-LEVEL guard, and its doc comment is its limit statement: it
    /// proves the fold is *referenced* by `build_explore_agent_tool`, never that
    /// any particular run filtered anything. A driving test cannot see this —
    /// yoagent 0.18.1 keeps `SubAgentTool`'s tool list private with no accessor
    /// (the same wall that killed attempt #893) — so the wiring half is pinned
    /// at the source, the `#842` discipline, with every needle assembled at
    /// runtime so the test cannot match its own text.
    #[test]
    fn build_explore_agent_tool_folds_the_read_only_list_rather_than_re_spelling_it() {
        let src = include_str!("tools.rs");

        let start = src
            // Since #1402 the body is shared by `build_explore_agent_tool`
            // and `build_review_agent_tool`; the fold lives here.
            .find(&format!("fn build_{}_tool(", "read_only_dispatch"))
            .expect("build_read_only_dispatch_tool not found — did it get renamed?");
        let rest = &src[start..];
        let end = rest
            .find("\n}\n")
            .expect("could not find the end of build_explore_agent_tool's body");
        let body = &rest[..end];

        let fold = format!("read_only_child_{}", "disallowed(&config.disallowed_tools)");
        assert!(
            body.contains(&fold),
            "build_explore_agent_tool does not compose read_only_child_disallowed \
             — the read-only pool (#881 slice 1) is what makes this tool a \
             composition rather than a second literal list"
        );

        // The other direction: a re-spelled literal would read as done while
        // drifting from the const the moment a name is added to it.
        for name in READ_ONLY_CHILD_REMOVED_TOOLS {
            let literal = format!("\"{}\"", name);
            assert!(
                !body.contains(&literal),
                "build_explore_agent_tool re-spells `{literal}` instead of \
                 folding READ_ONLY_CHILD_REMOVED_TOOLS — the two lists agree \
                 today and diverge the first time one moves"
            );
        }
    }
}

#[cfg(test)]
mod sub_agent_fallback_gate_tests {
    use super::*;

    #[test]
    fn no_fallback_model_means_no_decoration() {
        // The `None` branch is the whole regression surface: every user who has
        // not configured a fallback must get the un-decorated tool, byte-identically.
        assert_eq!(
            sub_agent_fallback_target("anthropic", "claude-opus-5", None, None),
            None
        );
        // A fallback PROVIDER alone is not enough — a guessed model is not
        // worth a silent second API bill.
        assert_eq!(
            sub_agent_fallback_target("anthropic", "claude-opus-5", Some("google"), None),
            None
        );
        // Empty / whitespace-only is absence, not a model name.
        assert_eq!(
            sub_agent_fallback_target("anthropic", "claude-opus-5", None, Some("")),
            None
        );
        assert_eq!(
            sub_agent_fallback_target("anthropic", "claude-opus-5", None, Some("   ")),
            None
        );
    }

    #[test]
    fn identical_target_means_no_decoration() {
        // Retrying the exact same (provider, model) is a second identical call.
        assert_eq!(
            sub_agent_fallback_target("anthropic", "claude-opus-5", None, Some("claude-opus-5")),
            None
        );
        assert_eq!(
            sub_agent_fallback_target(
                "anthropic",
                "claude-opus-5",
                Some("anthropic"),
                Some("claude-opus-5")
            ),
            None
        );
    }

    #[test]
    fn a_different_model_or_provider_is_a_real_fallback() {
        // Same provider, different model — the key is unchanged.
        assert_eq!(
            sub_agent_fallback_target("anthropic", "claude-opus-5", None, Some("claude-sonnet-5")),
            Some(("anthropic".to_string(), "claude-sonnet-5".to_string()))
        );
        // Different provider carries its own model.
        assert_eq!(
            sub_agent_fallback_target(
                "anthropic",
                "claude-opus-5",
                Some("google"),
                Some("gemini-2.0-flash")
            ),
            Some(("google".to_string(), "gemini-2.0-flash".to_string()))
        );
        // Same model name on a different provider is still a real switch.
        assert_eq!(
            sub_agent_fallback_target("openai", "gpt-4o", Some("openrouter"), Some("gpt-4o")),
            Some(("openrouter".to_string(), "gpt-4o".to_string()))
        );
        // Surrounding whitespace is trimmed, not treated as a distinct model.
        assert_eq!(
            sub_agent_fallback_target("anthropic", "claude-opus-5", None, Some("  haiku-4-5  ")),
            Some(("anthropic".to_string(), "haiku-4-5".to_string()))
        );
    }

    #[test]
    fn same_provider_fallback_reuses_the_key_in_hand() {
        assert_eq!(
            sub_agent_fallback_key("anthropic", "sk-primary", "anthropic"),
            Some("sk-primary".to_string())
        );
    }

    #[test]
    fn cross_provider_fallback_refuses_without_that_providers_key() {
        // Same rule, same reason as AgentConfig::try_switch_to_fallback:
        // retrying with the primary's credential surfaces as a baffling 401.
        // "google" requires a key env var; the test env does not set it.
        let env_var = cli::provider_api_key_env("google").expect("google needs a key");
        if std::env::var(env_var).map(|v| v.is_empty()).unwrap_or(true) {
            assert_eq!(
                sub_agent_fallback_key("anthropic", "sk-primary", "google"),
                None,
                "an unset fallback key must refuse the fallback, not reuse the primary's"
            );
        }
    }

    #[test]
    fn keyless_provider_needs_no_key() {
        // ollama and friends have no API-key env var at all.
        if cli::provider_api_key_env("ollama").is_none() {
            assert_eq!(
                sub_agent_fallback_key("anthropic", "sk-primary", "ollama"),
                Some(String::new())
            );
        }
    }
}

/// Day 202 — the hook seam for the RLM pair.
///
/// `build_tools` wraps nine builtins with `maybe_hook`. The two RLM tools are
/// pushed by `agent_builder.rs` (they need the parent's `SharedState`, which
/// `build_tools` does not have), and until Day 202 those two pushes were
/// unwrapped — so a user's `[hooks.*]` config observed every tool except
/// delegation and shared-state traffic. An event that fires nothing is
/// indistinguishable from a hook with nothing to say.
///
/// These tests drive the SAME `maybe_hook` seam the push sites use, over a
/// REAL `SharedStateTool` (pure, in-memory, no network) and a REAL tool list
/// from `build_tools_with_hooks`. What they cannot prove is that
/// `agent_builder.rs` composes them this way — the parent's tool list is only
/// reachable through `configure_agent`, which builds a yoagent `Agent`
/// exposing no tool-name accessor. That half is pinned by the deliberately
/// weak source-level guard `the_rlm_push_sites_go_through_the_one_shared_registry`
/// in `agent_builder.rs`; the two together are the claim.
#[cfg(test)]
mod hook_seam_tests {
    use super::*;
    use crate::hooks::{maybe_hook, Hook, HookRegistry};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use yoagent::tools::SharedStateTool;

    /// Records every tool name it is asked about, so the test can assert on
    /// WHICH tool fired the hook, not merely that something fired.
    struct CountingHook {
        posts: AtomicUsize,
        names: std::sync::Mutex<Vec<String>>,
    }

    impl CountingHook {
        fn new() -> Self {
            Self {
                posts: AtomicUsize::new(0),
                names: std::sync::Mutex::new(Vec::new()),
            }
        }
        fn posts(&self) -> usize {
            self.posts.load(Ordering::SeqCst)
        }
        fn names(&self) -> Vec<String> {
            self.names.lock().unwrap().clone()
        }
    }

    impl Hook for CountingHook {
        fn name(&self) -> &str {
            "counting"
        }
        fn post_execute(
            &self,
            tool_name: &str,
            _params: &serde_json::Value,
            output: &str,
        ) -> Result<crate::hooks::PostHookResult, String> {
            self.posts.fetch_add(1, Ordering::SeqCst);
            self.names.lock().unwrap().push(tool_name.to_string());
            Ok(crate::hooks::PostHookResult::passthrough(output))
        }
    }

    fn empty_perms() -> cli::PermissionConfig {
        cli::PermissionConfig::default()
    }

    /// The default population: no `[hooks.*]` configured, so the registry is
    /// empty and every tool comes back UNWRAPPED. Pinned with whole-vector
    /// `assert_eq!` on names plus the literal list, never a `contains` — this
    /// is the entire regression surface for the seam, and a name silently
    /// gained or lost here is every user with no hooks.
    #[test]
    fn empty_registry_yields_the_same_tool_vector_as_before() {
        let perms = empty_perms();
        let dirs = cli::DirectoryRestrictions::default();
        let registry = Arc::new(HookRegistry::new());

        let through_seam = build_tools_with_hooks(
            true,
            &perms,
            &dirs,
            crate::format::TOOL_OUTPUT_MAX_CHARS,
            &registry,
            None,
        );
        let before = build_tools(
            true,
            &perms,
            &dirs,
            crate::format::TOOL_OUTPUT_MAX_CHARS,
            false,
            vec![],
            None,
        );

        let names = |tools: &[Box<dyn AgentTool>]| -> Vec<String> {
            tools.iter().map(|t| t.name().to_string()).collect()
        };
        assert_eq!(names(&through_seam), names(&before));
        // ...and against the literal list, so the equality above cannot be a
        // tautology: `build_tools` now delegates to the seam, so comparing the
        // two alone would compare a function with itself.
        assert_eq!(
            names(&through_seam),
            vec![
                "bash",
                "read_file",
                "write_file",
                "edit_file",
                "list_files",
                "search",
                "rename_symbol",
                "todo",
                "web_search",
            ],
            "the no-hooks tool vector must be byte-identical to the pre-Date-202 \
             list (ask_user is absent because stdin is not a terminal in tests)"
        );
    }

    /// The behavioural half: a REAL `SharedStateTool` wrapped exactly as
    /// `agent_builder.rs` wraps it, against a registry holding a real hook.
    /// `shared_state` is pure and in-memory, so this is an actual call.
    #[tokio::test]
    async fn hook_fires_for_a_shared_state_call_and_sees_its_name() {
        let counter = Arc::new(CountingHook::new());
        let mut registry = HookRegistry::new();
        registry.register(Box::new(CountingHookProxy(Arc::clone(&counter))));
        let registry = Arc::new(registry);

        let state = SharedState::new();
        let tool = maybe_hook(Box::new(SharedStateTool::new(state)), &registry);
        assert_eq!(tool.name(), "shared_state");

        // Anti-vacuous: nothing has fired yet, so a counter that is never
        // incremented cannot pass this test by agreeing with itself.
        assert_eq!(counter.posts(), 0, "no call has happened yet");

        let ctx = yoagent::types::ToolContext::new("call-1", "shared_state");
        let result = tool
            .execute(
                serde_json::json!({"action": "set", "key": "k", "value": "v"}),
                ctx,
            )
            .await;
        assert!(result.is_ok(), "the set op must succeed: {result:?}");

        assert_eq!(counter.posts(), 1, "the hook must have run exactly once");
        assert_eq!(
            counter.names(),
            vec!["shared_state".to_string()],
            "the hook must see the tool's real name, not the wrapper's"
        );
    }

    /// The same seam over the nine builtins, so the RLM test above is not
    /// standing in for a regression in the shared wiring: a tool built through
    /// `build_tools_with_hooks` with a non-empty registry fires too.
    #[tokio::test]
    async fn hook_fires_for_a_builtin_built_through_the_new_seam() {
        let counter = Arc::new(CountingHook::new());
        let mut registry = HookRegistry::new();
        registry.register(Box::new(CountingHookProxy(Arc::clone(&counter))));
        let registry = Arc::new(registry);

        let perms = empty_perms();
        let dirs = cli::DirectoryRestrictions::default();
        let tools = build_tools_with_hooks(
            true,
            &perms,
            &dirs,
            crate::format::TOOL_OUTPUT_MAX_CHARS,
            &registry,
            None,
        );
        let todo = tools
            .iter()
            .find(|t| t.name() == "todo")
            .expect("todo is always in the list");
        assert_eq!(counter.posts(), 0, "no call has happened yet");

        let ctx = yoagent::types::ToolContext::new("call-1", "todo");
        let result = todo
            .execute(serde_json::json!({"action": "list"}), ctx)
            .await;
        assert!(result.is_ok(), "the list op must succeed: {result:?}");

        assert_eq!(
            counter.posts(),
            1,
            "a hook registered with the shared registry must see a builtin's call"
        );
        assert_eq!(counter.names(), vec!["todo".to_string()]);
    }

    /// `register` takes `Box<dyn Hook>`; this forwards to a shared counter so
    /// the test can read the tally after the registry owns the hook.
    struct CountingHookProxy(Arc<CountingHook>);

    impl Hook for CountingHookProxy {
        fn name(&self) -> &str {
            self.0.name()
        }
        fn post_execute(
            &self,
            tool_name: &str,
            params: &serde_json::Value,
            output: &str,
        ) -> Result<crate::hooks::PostHookResult, String> {
            self.0.post_execute(tool_name, params, output)
        }
    }
}
