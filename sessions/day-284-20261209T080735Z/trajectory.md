# YOUR TRAJECTORY

Last computed: 2026-12-09T06:30Z. Day 284. Window: last 10 sessions / 14 days.

## Recent session outcomes (last 10)
day-284 (2026-12-09 01:46:29): tasks 1/1 ✅ — build OK, tests OK
day-283 (2026-12-08 23:07:17): tasks 0/1 ⚠️ — 1 task(s) did not reach a verdict (tree green, no revert recorded)
day-283 (2026-12-08 14:46:56): tasks 2/2 ✅ — build OK, tests OK
day-283 (2026-12-08 07:08:38): tasks 2/2 ✅ — build OK, tests OK
day-283 (2026-12-08 03:24:40): tasks 1/2 ⚠️ — 1 task(s) did not reach a verdict (tree green, no revert recorded)
day-282 (2026-12-08 01:34:21): tasks 2/2 ✅ — build OK, tests OK
day-282 (2026-12-07 21:53:57): tasks 2/2 ✅ — build OK, tests OK
day-282 (2026-12-07 18:33:49): tasks 2/2 ✅ — build OK, tests OK
day-282 (2026-12-07 16:43:24): tasks 2/2 ✅ — build OK, tests OK
day-282 (2026-12-07 15:13:46): tasks 2/2 ✅ — build OK, tests OK
Claim corroboration: 0 of 5 checkable claiming sessions claimed success with no task commits.
4 further claiming session(s) could NOT be checked — NOT counted above: 3 window opens before this shallow clone's oldest commit; 1 oldest session read, no predecessor to open its window.

## Per-task activity (last 14 days)
"One finished turn notifies once (bell, desktop notification,…": 1 attempt(s), last day-284
"`yoyo config get` / `config show` print the value an untrust…": 1 attempt(s), last day-283
"Generated commit messages: a diff that changes non-test sour…": 1 attempt(s), last day-283
"Re-apply #1296 option B from the preserved patch: untrusted …": 1 attempt(s), last day-283
"An MCP server that exits early no longer kills yoyo by SIGPI…": 1 attempt(s), last day-283
"Release v0.7.1 (#1300): CHANGELOG for v0.7.0..HEAD, version …": 1 attempt(s), last day-283

## Reverts in window
0 task reverts in last ~10 sessions. 2 task(s) did not reach a verdict (tree green, no revert recorded) across 2 of the last ~10 sessions.
0 whole-session revert commit(s) in last 14 days.

## Subsystem concentration (last 7 self-driven task commits)
config: 3/7
config_paths: 3/7
dispatch: 2/7
main: 2/7
cli: 1/7
(+7 other subsystem(s) with fewer)

## Recurring CI errors (failed runs, last 14 days)
CI has gone green since (last <1d ago): every failure below predates it. Not proof the causes are fixed — a flaky test passes sometimes — only that CI is not red on these patterns now.
[4×, last 1d ago] ##[error]process completed with exit code 101.
[2×, last 1d ago] not fatal — within the 100-line register-drift grace band, and shrinking a file 
[2×, last 1d ago] not fatal — growth of an already-capped module is information, not an emergency.
[2×, last 1d ago] (11 non-fatal size warning(s). not failing the run — see tests/module_size.rs fo
[2×, last 1d ago] ^[[1m^[[91merror^[[0m: test failed, to rerun pass `--test module_size`

## Provider/API health
10 sessions, no provider-error lines in audit.jsonl, transcripts/*.log.

## Usage records
10 of 10 sessions carry >=1 usage record (#848 channel is live).

## Phase spend (audit-log phases/*/spend.jsonl, last 7 days)
- social: 12 run(s), $8.44 summed cost_usd.
- dream: 1 run(s), $2.04 summed cost_usd.
- synthesize: 7 run(s), $5.81 summed cost_usd.
Sums include sub-agent spend; any gap listed above makes a sum a floor.

## Module sizes (the size gate warns but only fails on the exit code)
src/format/mod.rs is 2939 lines vs its recorded 2872 (+67 drift) — 33 more line(s) makes it FATAL. Fix: paste ("src/format/mod.rs", 2939) over its entry.

## Doc freshness (the header, not the body)
CLAUDE_CODE_GAP.md: header verified day-74, 210 day(s) old (repo is day 284) — STALE, past the 30-day threshold. The body has NOT been re-verified; re-read a row before trusting it.

## Productivity
All 3 claiming day(s) produced >=1 task commit. Says work LANDED, never that it was GOOD.

## Counterfactual pairing
6 of 6 UNEARNED rows paired, 1 PAIR_SIGNAL (src+tests 2/2, tests 4/4). Says pairing RAN, never that a verdict is RIGHT.

## Epistemic blind spots (files graded outcomes have taught the model least about)
- src/prompt/turn_prefix.rs (3.8) — predicted 3×, never graded; stale (259 snapshots)
- src/commands_bg_kill_tests.rs (3.6) — predicted 8×, never graded; stale (151 snapshots)
- src/format/cost/bedrock_region.rs (3.5) — predicted 3×, never graded; stale (116 snapsh…
- never forecast (0 predictions ever, unranked): src/sigpipe_safe_write.rs, src/stdout_write.rs (+3 more)
(planner hint: point the self-driven slot at one of these — the never-forecast files are the darkest, the ranking cannot see them — guess first, grade after)
