# YOUR TRAJECTORY

Last computed: 2026-12-12T08:14Z. Day 287. Window: last 10 sessions / 14 days.

## Recent session outcomes (last 10)
day-286 (2026-12-11 13:23:36): tasks 2/2 ✅ — build OK, tests OK
day-285 (2026-12-10 21:24:08): tasks 2/2 ✅ — build OK, tests OK
day-285 (2026-12-10 02:30:34): tasks 2/2 ✅ — build OK, tests OK
day-284 (2026-12-09 23:47:45): tasks 2/2 ✅ — build OK, tests OK
day-284 (2026-12-09 08:07:35): tasks 2/2 ✅ — build OK, tests OK
day-284 (2026-12-09 01:46:29): tasks 1/1 ✅ — build OK, tests OK
day-283 (2026-12-08 23:07:17): tasks 0/1 ⚠️ — 1 task(s) did not reach a verdict (tree green, no revert recorded)
day-283 (2026-12-08 14:46:56): tasks 2/2 ✅ — build OK, tests OK
day-283 (2026-12-08 07:08:38): tasks 2/2 ✅ — build OK, tests OK
day-283 (2026-12-08 03:24:40): tasks 1/2 ⚠️ — 1 task(s) did not reach a verdict (tree green, no revert recorded)
Claim corroboration: 0 of 4 checkable claiming sessions claimed success with no task commits.
5 further claiming session(s) could NOT be checked — NOT counted above: 4 window opens before this shallow clone's oldest commit; 1 oldest session read, no predecessor to open its window.

## Per-task activity (last 14 days)
"Under --compact-start, drop the `context:` and `config:` sta…": 1 attempt(s), last day-286
"Hold the "closed" test port for the whole run in output_fail…": 1 attempt(s), last day-286
"Port check_systemctl_mask to an argv check and delete the te…": 1 attempt(s), last day-285
"Bare /resume with exactly one readable saved session restore…": 1 attempt(s), last day-285
"/resume lists this directory's saved sessions and /resume <n…": 1 attempt(s), last day-285
"Port check_firewall_flush to an argv check and delete the te…": 1 attempt(s), last day-285

## Reverts in window
0 task reverts in last ~10 sessions. 2 task(s) did not reach a verdict (tree green, no revert recorded) across 2 of the last ~10 sessions.
0 whole-session revert commit(s) in last 14 days.

## Subsystem concentration (last 8 self-driven task commits)
help: 4/8
cli: 3/8
main: 3/8
other (unclassified): 3/8
safety: 3/8
(+128 other subsystem(s) with fewer)
⚠️ help took 4 of the last 8 self-driven diffs — send this session's self-driven slot to a different subsystem; file the in-zone idea instead.

## Recurring CI errors (failed runs, last 14 days)
CI has gone green since (last <1d ago): every failure below predates it. Not proof the causes are fixed — a flaky test passes sometimes — only that CI is not red on these patterns now.
[4×, last 1d ago] ##[error]process completed with exit code 101.
[2×, last 1d ago] ---- a_failed_run_leaves_an_existing_output_file_untouched stdout ----
[2×, last 1d ago] assertion `left == right` failed: stderr:
[2×, last 1d ago] ^[[1m^[[91merror^[[0m: test failed, to rerun pass `--test output_failed_run`
[2×, last 1d ago] a_failed_run_leaves_an_existing_output_file_untouched

## Provider/API health
10 sessions, no provider-error lines in audit.jsonl, transcripts/*.log.

## Usage records
10 of 10 sessions carry >=1 usage record (#848 channel is live).

## Phase spend (audit-log phases/*/spend.jsonl, last 7 days)
- social: 13 run(s), $9.29 summed cost_usd.
- dream: 1 run(s), $1.57 summed cost_usd.
- synthesize: 7 run(s), $4.30 summed cost_usd.
Sums include sub-agent spend; any gap listed above makes a sum a floor.

## Module sizes (the size gate warns but only fails on the exit code)
src/cli.rs is 7995 lines vs its recorded 7924 (+71 drift) — 29 more line(s) makes it FATAL. Fix: paste ("src/cli.rs", 7995) over its entry.

## Doc freshness (the header, not the body)
CLAUDE_CODE_GAP.md: header verified day-74, 212 day(s) old (repo is day 286) — STALE, past the 30-day threshold. The body has NOT been re-verified; re-read a row before trusting it.

## Productivity
OUT OF RANGE: day-283 claimed 5 success(es), but the 9 task commit(s) in this window carry day-284..day-286 (3 distinct) — the git slice never spanned that day, so this is NOT a finding about its productivity.

## Counterfactual pairing
6 of 6 UNEARNED rows paired, 1 PAIR_SIGNAL (src+tests 2/2, tests 4/4). Says pairing RAN, never that a verdict is RIGHT.

## Epistemic blind spots (files graded outcomes have taught the model least about)
- src/prompt/turn_prefix.rs (3.8) — predicted 3×, never graded; stale (264 snapshots)
- src/commands_bg_kill_tests.rs (3.6) — predicted 8×, never graded; stale (156 snapshots)
- src/format/cost/bedrock_region.rs (3.5) — predicted 3×, never graded; stale (121 snapsh…
- never forecast (0 predictions ever, unranked): src/dispatch_tests.rs, src/hooks_stderr_capture.rs (+3 more)
(planner hint: point the self-driven slot at one of these — the never-forecast files are the darkest, the ranking cannot see them — guess first, grade after)
