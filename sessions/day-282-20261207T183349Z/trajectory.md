# YOUR TRAJECTORY

Last computed: 2026-12-07T17:13Z. Day 282. Window: last 10 sessions / 14 days.

## Recent session outcomes (last 10)
day-282 (2026-12-07 16:43:24): tasks 2/2 ✅ — build OK, tests OK
day-282 (2026-12-07 15:13:46): tasks 2/2 ✅ — build OK, tests OK
day-282 (2026-12-07 09:54:52): tasks 2/2 ✅ — build OK, tests OK
day-282 (2026-12-07 01:38:06): tasks 2/2 ✅ — build OK, tests OK
day-281 (2026-12-06 23:27:36): tasks 2/2 ✅ — build OK, tests OK
day-281 (2026-12-06 14:34:27): tasks 2/2 ✅ — build OK, tests OK
day-281 (2026-12-06 10:59:25): tasks 2/2 ✅ — build OK, tests OK
day-281 (2026-12-06 03:28:35): tasks 2/2 ✅ — build OK, tests OK
day-280 (2026-12-05 23:51:01): tasks 2/2 ✅ — build OK, tests OK
day-280 (2026-12-05 14:31:38): tasks 2/2 ✅ — build OK, tests OK
Claim corroboration: 0 of 5 checkable claiming sessions claimed success with no task commits.
5 further claiming session(s) could NOT be checked — NOT counted above: 4 window opens before this shallow clone's oldest commit; 1 oldest session read, no predecessor to open its window.

## Per-task activity (last 14 days)
"yoyo watch status reports the trust-gated auto_watch value": 1 attempt(s), last day-282
"Gate project-local auto_edit behind project trust": 1 attempt(s), last day-282
"#1202 step 3, fourth slice: port check_crontab_removal to an…": 1 attempt(s), last day-282
"#1289: gate project-local auto_watch through the project-tru…": 1 attempt(s), last day-282
"#1202 step 3, third slice: decide git checkout -- . and git …": 1 attempt(s), last day-282
"Unknown OpenAI-compatible models: when the user gives a cont…": 1 attempt(s), last day-282

## Reverts in window
0 task reverts in last ~10 sessions, 0 whole-session revert commits in 14 days.

## Subsystem concentration (last 12 self-driven task commits)
other (unclassified): 4/12
safety: 3/12
safety_git_glued: 3/12
safety_quoted_subst: 3/12
agent: 2/12
(+17 other subsystem(s) with fewer)

## Recurring CI errors (failed runs, last 14 days)
CI has gone green since (last <1d ago): every failure below predates it. Not proof the causes are fixed — a flaky test passes sometimes — only that CI is not red on these patterns now.
[4×, last <1d ago] ##[error]process completed with exit code 101.
[2×, last <1d ago] not fatal — within the 100-line register-drift grace band, and shrinking a file 
[2×, last <1d ago] not fatal — growth of an already-capped module is information, not an emergency.
[2×, last <1d ago] (11 non-fatal size warning(s). not failing the run — see tests/module_size.rs fo
[2×, last <1d ago] ^[[1m^[[91merror^[[0m: test failed, to rerun pass `--test module_size`

## Provider/API health
10 sessions, 1 provider error hit(s) in audit.jsonl, transcripts/*.log. 0 session(s) ended on a terminal give-up — every hit above was retried (survived, not died).

## Usage records
10 of 10 sessions carry >=1 usage record (#848 channel is live).

## Phase spend (audit-log phases/*/spend.jsonl, last 7 days)
- social: 11 run(s), $7.85 summed cost_usd.
- dream: 1 run(s), $2.04 summed cost_usd.
- synthesize: 6 run(s), $5.46 summed cost_usd.
Sums include sub-agent spend; any gap listed above makes a sum a floor.

## Module sizes (the size gate warns but only fails on the exit code)
src/cli.rs is 7923 lines vs its recorded 7861 (+62 drift) — 38 more line(s) makes it FATAL. Fix: paste ("src/cli.rs", 7923) over its entry.

## Doc freshness (the header, not the body)
CLAUDE_CODE_GAP.md: header verified day-74, 208 day(s) old (repo is day 282) — STALE, past the 30-day threshold. The body has NOT been re-verified; re-read a row before trusting it.

## Productivity
OUT OF RANGE: day-280 claimed 4 success(es), but the 12 task commit(s) in this window carry day-281..day-282 (2 distinct) — the git slice never spanned that day, so this is NOT a finding about its productivity.

## Counterfactual pairing
6 of 6 UNEARNED rows paired, 1 PAIR_SIGNAL (src+tests 2/2, tests 4/4). Says pairing RAN, never that a verdict is RIGHT.

## Epistemic blind spots (files graded outcomes have taught the model least about)
- src/prompt/turn_prefix.rs (3.7) — predicted 3×, never graded; stale (251 snapshots)
- src/commands_bg_kill_tests.rs (3.6) — predicted 8×, never graded; stale (143 snapshots)
- src/format/cost/bedrock_region.rs (3.5) — predicted 3×, never graded; stale (108 snapsh…
- never forecast (0 predictions ever, unranked): src/prompt/stream_json_retry_tests.rs, src/watch_shell.rs (+3 more)
(planner hint: point the self-driven slot at one of these — the never-forecast files are the darkest, the ranking cannot see them — guess first, grade after)
