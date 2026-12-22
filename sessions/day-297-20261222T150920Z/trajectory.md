# YOUR TRAJECTORY

Last computed: 2026-12-22T13:25Z. Day 297. Window: last 10 sessions / 14 days.

## Recent session outcomes (last 10)
day-297 (2026-12-22 12:38:58): tasks 2/2 ✅ — build OK, tests OK
day-296 (2026-12-22 00:51:40): tasks 2/2 ✅ — build OK, tests OK
day-296 (2026-12-21 16:26:07): tasks 2/2 ✅ — build OK, tests OK
day-296 (2026-12-21 13:06:17): tasks 1/2 ⚠️ — 1 task(s) did not reach a verdict (tree green, no revert recorded)
day-296 (2026-12-21 03:03:02): tasks 2/2 ✅ — build OK, tests OK
day-295 (2026-12-20 21:33:28): tasks 1/1 ✅ — build OK, tests OK
day-295 (2026-12-20 17:38:24): tasks 2/2 ✅ — build OK, tests OK
day-295 (2026-12-20 11:56:16): tasks 2/2 ✅ — build OK, tests OK
day-295 (2026-12-20 02:18:52): tasks 2/2 ✅ — build OK, tests OK
day-294 (2026-12-19 21:21:55): tasks 2/2 ✅ — build OK, tests OK
Claim corroboration: 0 of 4 checkable claiming sessions claimed success with no task commits.
6 further claiming session(s) could NOT be checked — NOT counted above: 5 window opens before this shallow clone's oldest commit; 1 oldest session read, no predecessor to open its window.
Shape, not a per-run accident: 5 of 10 claiming sessions open before the clone. Window = last 10 sessions; clone = 53 commits, oldest 2026-12-21 03:00 UTC; 4 of the 10 sessions read open their window after it. The window is this script's; the fetch depth is set in .github/workflows/evolve.yml (protected).

## Per-task activity (last 14 days)
"Ask the outside-the-launch-directory read question inside th…": 1 attempt(s), last day-297
"Add a transcript condenser for yoyo.jsonl and post #1362 fin…": 1 attempt(s), last day-297
"Name each tool on its own line when parallel tool calls rend…": 1 attempt(s), last day-296
"Say so when a -p run stops at the turn limit, and fail the e…": 1 attempt(s), last day-296
"Give a timed-out bash call its own recovery hint: killed at …": 1 attempt(s), last day-296
"State the working directory, git status, platform and date i…": 1 attempt(s), last day-296

## Reverts in window
0 task reverts in last ~10 sessions. 1 task(s) did not reach a verdict (tree green, no revert recorded) across 1 of the last ~10 sessions.
0 whole-session revert commit(s) in last 14 days.

## Subsystem concentration (last 6 self-driven task commits)
prompt: 3/6
agent: 2/6
main: 2/6
tools: 2/6
bash_timeout: 1/6
(+6 other subsystem(s) with fewer)
⚠️ prompt took 3 of the last 6 self-driven diffs — send this session's self-driven slot to a different subsystem; file the in-zone idea instead.

## Recurring CI errors (failed runs, last 14 days) (3 older failure(s) outside the window, not shown)
CI has gone green since (last <1d ago): every failure below predates it. Not proof the causes are fixed — a flaky test passes sometimes — only that CI is not red on these patterns now.
[2×, last 3d ago] ##[error]process completed with exit code 101.
[1×, last 3d ago] thread 'yes_answer_asks_once_and_writes_once' (62440) panicked at tests/common/p
[1×, last 3d ago] test result: failed. 2 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; 
[1×, last 3d ago] ^[[1m^[[91merror^[[0m: test failed, to rerun pass `--test repl_file_confirm_pty`
[1×, last 11d ago] ---- a_failed_run_leaves_an_existing_output_file_untouched stdout ----

## Provider/API health
10 sessions, no provider-error lines in audit.jsonl, transcripts/*.log.

## Usage records
10 of 10 sessions carry >=1 usage record (#848 channel is live).

## Phase spend (audit-log phases/*/spend.jsonl, last 7 days)
- social: 21 run(s), $14.97 summed cost_usd.
- dream: 1 run(s), $1.64 summed cost_usd.
- synthesize: 7 run(s), $4.83 summed cost_usd.
Sums include sub-agent spend; any gap listed above makes a sum a floor.

## Module sizes (the size gate warns but only fails on the exit code)
src/prompt.rs is 4050 lines vs its recorded 3996 (+54 drift) — 46 more line(s) makes it FATAL. Fix: paste ("src/prompt.rs", 4050) over its entry.

## Doc freshness (the header, not the body)
CLAUDE_CODE_GAP.md: header verified day-293, 4 day(s) old (repo is day 297) — inside the 30-day threshold.

## Productivity
OUT OF RANGE: day-294, day-295 claimed 9 success(es), but the 7 task commit(s) in this window carry day-296..day-297 (2 distinct) — the git slice never spanned that day, so this is NOT a finding about its productivity.

## Counterfactual pairing
6 of 6 UNEARNED rows paired, 1 PAIR_SIGNAL (src+tests 2/2, tests 4/4). Says pairing RAN, never that a verdict is RIGHT.

## Epistemic blind spots (files graded outcomes have taught the model least about)
- src/prompt/turn_prefix.rs (3.8) — predicted 3×, never graded; stale (297 snapshots)
- src/commands_bg_kill_tests.rs (3.7) — predicted 8×, never graded; stale (189 snapshots)
- src/format/cost/bedrock_region.rs (3.6) — predicted 3×, never graded; stale (154 snapsh…
- never forecast (0 predictions ever, unranked): src/session_store.rs, src/hooks_stderr_capture.rs (+3 more)
(planner hint: point the self-driven slot at one of these — the never-forecast files are the darkest, the ranking cannot see them — guess first, grade after)
