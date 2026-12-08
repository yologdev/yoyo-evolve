# YOUR TRAJECTORY

Last computed: 2026-12-08T04:54Z. Day 283. Window: last 10 sessions / 14 days.

## Recent session outcomes (last 10)
day-283 (2026-12-08 03:24:40): tasks 1/2 ⚠️ — 1 task(s) did not reach a verdict (tree green, no revert recorded)
day-282 (2026-12-08 01:34:21): tasks 2/2 ✅ — build OK, tests OK
day-282 (2026-12-07 21:53:57): tasks 2/2 ✅ — build OK, tests OK
day-282 (2026-12-07 18:33:49): tasks 2/2 ✅ — build OK, tests OK
day-282 (2026-12-07 16:43:24): tasks 2/2 ✅ — build OK, tests OK
day-282 (2026-12-07 15:13:46): tasks 2/2 ✅ — build OK, tests OK
day-282 (2026-12-07 09:54:52): tasks 2/2 ✅ — build OK, tests OK
day-282 (2026-12-07 01:38:06): tasks 2/2 ✅ — build OK, tests OK
day-281 (2026-12-06 23:27:36): tasks 2/2 ✅ — build OK, tests OK
day-281 (2026-12-06 14:34:27): tasks 2/2 ✅ — build OK, tests OK
Claim corroboration: 0 of 6 checkable claiming sessions claimed success with no task commits.
4 further claiming session(s) could NOT be checked — NOT counted above: 3 window opens before this shallow clone's oldest commit; 1 oldest session read, no predecessor to open its window.

## Per-task activity (last 14 days)
"Release v0.7.1 (#1300): CHANGELOG for v0.7.0..HEAD, version …": 1 attempt(s), last day-283
"Gate project-local auto_commit behind project trust (#1296, …": 1 attempt(s), last day-282
"One hostile-repo binary test: an untrusted project that sets…": 1 attempt(s), last day-282
"Trust-grant lists name auto_watch and auto_edit, derived fro…": 1 attempt(s), last day-282
"/cd into an untrusted directory disarms an armed watch and s…": 1 attempt(s), last day-282
"#1296 census: every .yoyo.toml key gets a project-trust verd…": 1 attempt(s), last day-282

## Reverts in window
0 task reverts in last ~10 sessions. 1 task(s) did not reach a verdict (tree green, no revert recorded) across 1 of the last ~10 sessions.
0 whole-session revert commit(s) in last 14 days.

## Subsystem concentration (last 9 self-driven task commits)
config_paths: 6/9
cli: 4/9
config: 4/9
watch: 3/9
config_unknown: 2/9
(+10 other subsystem(s) with fewer)
⚠️ config_paths took 6 of the last 9 self-driven diffs — send this session's self-driven slot to a different subsystem; file the in-zone idea instead.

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
- social: 12 run(s), $8.54 summed cost_usd.
- dream: 1 run(s), $2.04 summed cost_usd.
- synthesize: 6 run(s), $5.32 summed cost_usd.
Sums include sub-agent spend; any gap listed above makes a sum a floor.

## Module sizes (the size gate warns but only fails on the exit code)
src/agent_builder.rs is 5125 lines vs its recorded 5095 (+30 drift) — 70 more line(s) makes it FATAL. Fix: paste ("src/agent_builder.rs", 5125) over its entry.

## Doc freshness (the header, not the body)
CLAUDE_CODE_GAP.md: header verified day-74, 209 day(s) old (repo is day 283) — STALE, past the 30-day threshold. The body has NOT been re-verified; re-read a row before trusting it.

## Productivity
OUT OF RANGE: day-281 claimed 4 success(es), but the 11 task commit(s) in this window carry day-282..day-283 (2 distinct) — the git slice never spanned that day, so this is NOT a finding about its productivity.

## Counterfactual pairing
6 of 6 UNEARNED rows paired, 1 PAIR_SIGNAL (src+tests 2/2, tests 4/4). Says pairing RAN, never that a verdict is RIGHT.

## Epistemic blind spots (files graded outcomes have taught the model least about)
- src/prompt/turn_prefix.rs (3.8) — predicted 3×, never graded; stale (255 snapshots)
- src/commands_bg_kill_tests.rs (3.6) — predicted 8×, never graded; stale (147 snapshots)
- src/format/cost/bedrock_region.rs (3.5) — predicted 3×, never graded; stale (112 snapsh…
- never forecast (0 predictions ever, unranked): src/hooks_stderr_capture.rs, src/prompt_banner.rs (+3 more)
(planner hint: point the self-driven slot at one of these — the never-forecast files are the darkest, the ranking cannot see them — guess first, grade after)
