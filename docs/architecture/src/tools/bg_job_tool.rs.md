# `src/tools/bg_job_tool.rs`

**Day 302 (2026-12-27, 10:58, Task 2), #1428 (Part of): the model's background jobs.**

What it is. A child module of `src/tools.rs` (`mod bg_job_tool;`). It holds two things:

- bash's `run_in_background` branch (`start_in_background`). `StreamingBashTool::execute` calls it after the hard deny list, the user and `/cd` deny lists, the safety analysis and the confirm prompt, so a background command is judged exactly like a foreground one. It starts the command on the session's `BackgroundJobTracker` (`commands_bg::session_tracker`, the same tracker `/bg` uses) with `launch_bash`: `bash -o pipefail -c`, in the bash tool's pinned folder if it has one, with the same credential scrub and the same `YOYO_PARENT_CONFIRMS` mark as the foreground run. It returns at once: `Started background job N: <cmd>` plus how to wait, look and stop. `details.job_id` carries the id. A `timeout` sent with it gets a one-line note that it does not apply.
- the `bash_job` tool (`BashJobTool`): `action` ∈ `status | wait | kill | list`, `id`, `timeout_secs` (wait only; default 30, clamped to 1..=`BASH_TIMEOUT_MAX_SECS`, 600). It runs no command, and an id this tracker did not start is refused with the list of jobs it did start. `status`, `wait` and `kill` answer with one report: `Job N: <state>`, the command, the runtime (`so far` while running; `unknown` for a finished job that never stamped one, #736), and the output's last 50 lines capped at the last 4 KB. The cut moves forward to a char boundary and says `[earlier output omitted]`. States: `running`, `finished: exit 0`, `finished: exit 3`, `finished: killed by signal 9 (SIGKILL)` (from `commands_bg::job_end_text`, task 1), and `finished: no exit status recorded` for `EXIT_CODE_UNDETERMINED` (yoyo stopped it before its shell reported one, or it never spawned). `details` has `job_id`, `finished`, `exit_code`, `signal`. `wait` checks `is_finished` every 200 ms and returns at the first check after it flips; when the time runs out it says `Still running after waiting N s.` above the report. It returns `Cancelled` on the turn's cancel token. `kill` is `BackgroundJobTracker::kill` (SIGTERM to the group, 10 s grace, SIGKILL); on a job already finished it says so and signals nothing.

Wiring (outside this file):
- `tools::build_tools_with_jobs(.., bg_jobs)` sets `StreamingBashTool::bg_jobs` and pushes `bash_job` (through `maybe_hook`) when it is `Some`. `build_tools_with_hooks` is the same build with `None`. With `None`, bash's schema has no `run_in_background` and a sent one is refused with `NO_BACKGROUND_REFUSAL`.
- `AgentConfig::background_jobs` (`src/agent_builder.rs`) passes the session tracker only when both `bash` and `bash_job` survive `--allowed-tools` and `session_disabled_tools()`. So `--lite` (`bash_job` is not in `LITE_TOOLS`), `--restricted` (no `bash`) and `--disallowed-tools bash_job` get neither, and a session can never start a job it has no tool to ask about. `"bash_job"` is in `BUILTIN_TOOL_NAMES`, the one authority for the MCP collision guard, `--lite`, `--no-tools` and the hook-name warning.
- Session end: `commands_bg::stop_session_jobs()` runs beside every `close_live_mcp_servers` call in `src/main.rs` (`exit_after_shutdown`, the `-p` and piped returns, the REPL return) and in `src/prompt/sigterm.rs`. The REPL's `/quit` already stopped `/bg` jobs, and now that tracker is the session one. Each job runs in its own process group, so nothing else would stop them. A session that never touched the tracker skips it (`OnceLock::get`).

Decisions:
- **Start through `bash`, not a start tool.** `src/tool_wrappers.rs` keys its permission, deny, hook and guard wrappers on the tool name `bash`. A separate tool that starts commands would skip every one of them. Rejected.
- **Main agent only.** Sub-agent and explore-agent children build their own bash with `bg_jobs: None`. A child's jobs would outlive the child, and its parent would have no id to ask about.
- **One process-wide tracker**, not one per agent build. `/model`, `/clear` and other rebuilds must not orphan running jobs, and the user sees the model's jobs in `/bg list`.
- **Deferred: promoting a timed-out foreground command to a job.** A timeout still kills the command, as before.
- **Not applied: the rtk output prefix** (`maybe_prefix_rtk`). Background output is read as a tail, not streamed into a result.

Not covered (known limits):
- If a job's main process dies while children it started keep running, the report shows what the tracker sees: the shell ended, with its status. The output gets `BG_HELD_OPEN_NOTE` if a child still holds the pipe. The surviving children are not reported or stopped. The session-end stop signals only groups of jobs still running.
- No notification when a job ends. The model learns that through `status`/`wait`. Claude Code injects one; that is a later slice.
- ~~`src/bash_timeout_hint.rs` still teaches `nohup … &` after a timeout. Pointing it at `run_in_background` is the next slice of #1428.~~ Superseded Day 302 (14:12): the hint, and bash's own description, name `run_in_background` + `bash_job` whenever bash has a tracker; `nohup` stays only where it does not (see `docs/architecture/src/bash_timeout_hint.rs.md`).
- No pid in the start message. The spawn happens inside the tracker's task, after `launch` has returned the id.
- A `kill` sent in the same instant as the start can find no process yet. The job is then marked finished with no exit status, which is what the report says. A model's next turn is never that fast.
- Windows: `kill` stops the shell only, as with `/bg`.

Tests (`src/tools/bg_job_tool.rs`, `mod tests`, unix). Each one starts the job through the model-facing path (`bash` with `run_in_background`):
- `main_process_killed_from_outside_is_reported_with_its_signal`: `echo $$ > pid; exec sleep 30`, SIGKILL to that pid from the test, then `bash_job wait` (20 s) gives `finished: killed by signal 9 (SIGKILL)` and `details.signal = 9` in under 5 s. `status` says the same.
- `wait_returns_as_soon_as_the_job_ends_and_is_bounded_when_it_does_not`: `sleep 1; echo done` with wait 20 returns in under 5 s with exit 0 and `done`. `sleep 30` with wait 1 returns `Still running after waiting 1 s.` in 0.9 to 4 s.
- `kill_stops_the_job_and_status_says_so`: `finished: killed by signal 15 (SIGTERM)`, then a second kill says `had already finished`.
- Also: exit 3 through `pipefail` with a bash-only `[[`; no tracker means no parameter and the refusal; a user deny pattern refuses before anything starts (the tracker stays empty); unknown id/action; the tail's char-boundary cut on 9000 bytes of `✓`.
- `agent_builder::tests::background_jobs_only_when_bash_and_bash_job_both_survive`: a table over the disallow and allowed lists, `--lite` included.

Positive controls, each run as one command with the restore and run serially: (1) `wait`'s loop condition with `!is_finished` removed (marked NEUTERED). The killed-from-outside and bounded-wait tests failed by name: the wait ran its full 20 s. (2) `state_text` rendering the raw code instead of `job_end_text` (marked NEUTERED). Three tests failed by name. Both were restored: 8/8 pass and 0 NEUTERED markers remain.
