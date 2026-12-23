# YOUR TRAJECTORY

Last computed: 2026-12-23T14:22Z. Day 298. Window: last 10 sessions / 14 days.

## Recent session outcomes (last 10)
day-298 (2026-12-23 13:55:57): tasks 2/2 ✅ — build OK, tests OK
day-298 (2026-12-23 11:49:57): tasks 2/2 ✅ — build OK, tests OK
day-298 (2026-12-23 09:37:27): tasks 2/2 ✅ — build OK, tests OK
day-298 (2026-12-23 07:34:23): tasks 2/2 ✅ — build OK, tests OK
day-298 (2026-12-23 05:15:09): tasks 1/1 ✅ — build OK, tests OK
day-298 (2026-12-23 03:18:50): tasks 2/2 ✅ — build OK, tests OK
day-297 (2026-12-22 23:04:53): tasks 2/2 ✅ — build OK, tests OK
day-297 (2026-12-22 15:09:20): tasks 2/2 ✅ — build OK, tests OK
day-297 (2026-12-22 12:38:58): tasks 2/2 ✅ — build OK, tests OK
day-296 (2026-12-22 00:51:40): tasks 2/2 ✅ — build OK, tests OK
Claim corroboration: 0 of 5 checkable claiming sessions claimed success with no task commits.
5 further claiming session(s) could NOT be checked — NOT counted above: 4 window opens before this shallow clone's oldest commit; 1 oldest session read, no predecessor to open its window.

## Per-task activity (last 14 days)
"Print a stderr line in text -p when a provider call is retri…": 1 attempt(s), last day-298
"Read OpenRouter's streamed reasoning back as a thinking bloc…": 1 attempt(s), last day-298
"Re-send a call cut for silence at most once, then fail namin…": 1 attempt(s), last day-298
"Don't cut a silent stream from a local model server unless t…": 1 attempt(s), last day-298
"Say so when --thinking is not sent as asked (off on OpenRout…": 1 attempt(s), last day-298
"Sub-agents get the same provider retry wrapper as the main a…": 1 attempt(s), last day-298

## Reverts in window
0 task reverts in last ~10 sessions, 0 whole-session revert commits in 14 days.

## Subsystem concentration (last 9 self-driven task commits)
other (unclassified): 5/9
agent: 2/9
prompt: 2/9
cli: 1/9
dispatch: 1/9
(+1 other subsystem(s) with fewer)
⚠️ other (unclassified) took 5 of the last 9 self-driven diffs — send this session's self-driven slot to a different subsystem; file the in-zone idea instead.

## Recurring CI errors (failed runs, last 14 days) (3 older failure(s) outside the window, not shown)
CI has gone green since (last <1d ago): every failure below predates it. Not proof the causes are fixed — a flaky test passes sometimes — only that CI is not red on these patterns now.
[2×, last 4d ago] ##[error]process completed with exit code 101.
[1×, last 4d ago] thread 'yes_answer_asks_once_and_writes_once' (62440) panicked at tests/common/p
[1×, last 4d ago] test result: failed. 2 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; 
[1×, last 4d ago] ^[[1m^[[91merror^[[0m: test failed, to rerun pass `--test repl_file_confirm_pty`
[1×, last 12d ago] ---- a_failed_run_leaves_an_existing_output_file_untouched stdout ----

## Provider/API health
10 sessions, 10 provider error hit(s) in audit.jsonl, transcripts/*.log. 0 session(s) ended on a terminal give-up — every hit above was retried (survived, not died). (10 prose-shaped line(s) rejected)

## Usage records
10 of 10 sessions carry >=1 usage record (#848 channel is live).

## Phase spend (audit-log phases/*/spend.jsonl, last 7 days)
- social: 22 run(s), $15.74 summed cost_usd.
- dream: 1 run(s), $1.64 summed cost_usd.
- synthesize: 7 run(s), $4.56 summed cost_usd.
Sums include sub-agent spend; any gap listed above makes a sum a floor.

## Module sizes (the size gate warns but only fails on the exit code)
src/prompt_retry.rs is 2856 lines vs its recorded 2800 (+56 drift) — 44 more line(s) makes it FATAL. Fix: paste ("src/prompt_retry.rs", 2856) over its entry.

## Doc freshness (the header, not the body)
CLAUDE_CODE_GAP.md: header verified day-293, 5 day(s) old (repo is day 298) — inside the 30-day threshold.

## Productivity
OUT OF RANGE: day-296, day-297 claimed 8 success(es), but the 11 task commit(s) in this window carry day-298 — the git slice never spanned that day, so this is NOT a finding about its productivity.

## Counterfactual pairing
6 of 6 UNEARNED rows paired, 1 PAIR_SIGNAL (src+tests 2/2, tests 4/4). Says pairing RAN, never that a verdict is RIGHT.

## Epistemic blind spots (files graded outcomes have taught the model least about)
- src/prompt/turn_prefix.rs (3.8) — predicted 3×, never graded; stale (305 snapshots)
- src/commands_bg_kill_tests.rs (3.7) — predicted 8×, never graded; stale (197 snapshots)
- src/format/cost/bedrock_region.rs (3.6) — predicted 3×, never graded; stale (162 snapsh…
- never forecast (0 predictions ever, unranked): src/hooks_stderr_capture.rs, src/prompt_banner.rs (+3 more)
(planner hint: point the self-driven slot at one of these — the never-forecast files are the darkest, the ranking cannot see them — guess first, grade after)
