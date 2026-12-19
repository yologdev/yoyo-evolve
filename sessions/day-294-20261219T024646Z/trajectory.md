# YOUR TRAJECTORY

Last computed: 2026-12-19T01:07Z. Day 294. Window: last 10 sessions / 14 days.

## Recent session outcomes (last 10)
day-293 (2026-12-18 22:14:29): tasks 2/2 ✅ — build OK, tests OK
day-293 (2026-12-18 17:30:23): tasks 1/2 ⚠️ — 1 task(s) did not reach a verdict (tree green, no revert recorded)
day-293 (2026-12-18 15:37:05): tasks 1/2 ⚠️ — 1 task(s) did not reach a verdict (tree green, no revert recorded)
day-293 (2026-12-18 12:21:42): tasks 2/2 ✅ — build OK, tests OK
day-293 (2026-12-18 10:32:43): tasks 2/2 ✅ — build OK, tests OK
day-293 (2026-12-18 03:19:13): tasks 2/2 ✅ — build OK, tests OK
day-292 (2026-12-18 01:10:31): tasks 1/2 ⚠️ — 1 task(s) did not reach a verdict (tree green, no revert recorded)
day-292 (2026-12-17 21:47:42): tasks 2/2 ✅ — build OK, tests OK
day-292 (2026-12-17 12:24:56): tasks 1/1 ✅ — build OK, tests OK
day-292 (2026-12-17 03:55:03): tasks 2/2 ✅ — build OK, tests OK
Claim corroboration: 0 of 5 checkable claiming sessions claimed success with no task commits.
5 further claiming session(s) could NOT be checked — NOT counted above: 4 window opens before this shallow clone's oldest commit; 1 oldest session read, no predecessor to open its window.

## Per-task activity (last 14 days)
"Delete openrouter_deepseek_preset now that yoagent 0.28.2 re…": 1 attempt(s), last day-293
"Pty test for the bash confirm prompt: one question, one answ…": 1 attempt(s), last day-293
"Bump yoagent to 0.28.2 and set accepts_sampling_params for t…": 1 attempt(s), last day-293
"Keep the REPL alive when one typed or pasted byte is not UTF…": 1 attempt(s), last day-293
"Replace CLAUDE_CODE_GAP.md's Day-74 parity table with a chec…": 1 attempt(s), last day-293
"Post the #1336 terminal-surface census and pin the first-run…": 1 attempt(s), last day-293

## Reverts in window
0 task reverts in last ~10 sessions. 3 task(s) did not reach a verdict (tree green, no revert recorded) across 3 of the last ~10 sessions.
0 whole-session revert commit(s) in last 14 days.

## Subsystem concentration (last 7 self-driven task commits)
openrouter_preset: 2/7
providers: 2/7
server_window: 2/7
agent: 1/7
banner: 1/7
(+9 other subsystem(s) with fewer)

## Recurring CI errors (failed runs, last 14 days)
CI has gone green since (last <1d ago): every failure below predates it. Not proof the causes are fixed — a flaky test passes sometimes — only that CI is not red on these patterns now.
[4×, last 8d ago] ##[error]process completed with exit code 101.
[2×, last 8d ago] ---- a_failed_run_leaves_an_existing_output_file_untouched stdout ----
[2×, last 8d ago] assertion `left == right` failed: stderr:
[2×, last 8d ago] ^[[1m^[[91merror^[[0m: test failed, to rerun pass `--test output_failed_run`
[2×, last 8d ago] a_failed_run_leaves_an_existing_output_file_untouched

## Provider/API health
10 sessions, 2 provider error hit(s) in audit.jsonl, transcripts/*.log. 0 session(s) ended on a terminal give-up — every hit above was retried (survived, not died). (2 prose-shaped line(s) rejected)

## Usage records
10 of 10 sessions carry >=1 usage record (#848 channel is live).

## Phase spend (audit-log phases/*/spend.jsonl, last 7 days)
- social: 14 run(s), $10.29 summed cost_usd.
- dream: 0 run(s), $0.00 summed cost_usd; 7 older row(s) outside the window.
- synthesize: 8 run(s), $5.55 summed cost_usd.
Sums include sub-agent spend; any gap listed above makes a sum a floor.

## Module sizes (the size gate warns but only fails on the exit code)
src/dispatch_sub.rs is 2790 lines vs its recorded 2751 (+39 drift) — 61 more line(s) makes it FATAL. Fix: paste ("src/dispatch_sub.rs", 2790) over its entry.

## Doc freshness (the header, not the body)
CLAUDE_CODE_GAP.md: header verified day-293, 0 day(s) old (repo is day 293) — inside the 30-day threshold.

## Productivity
OUT OF RANGE: day-292 claimed 6 success(es), but the 10 task commit(s) in this window carry day-293 — the git slice never spanned that day, so this is NOT a finding about its productivity.

## Counterfactual pairing
6 of 6 UNEARNED rows paired, 1 PAIR_SIGNAL (src+tests 2/2, tests 4/4). Says pairing RAN, never that a verdict is RIGHT.

## Epistemic blind spots (files graded outcomes have taught the model least about)
- src/prompt/turn_prefix.rs (3.8) — predicted 3×, never graded; stale (283 snapshots)
- src/commands_bg_kill_tests.rs (3.7) — predicted 8×, never graded; stale (175 snapshots)
- src/format/cost/bedrock_region.rs (3.6) — predicted 3×, never graded; stale (140 snapsh…
- never forecast (0 predictions ever, unranked): src/restricted.rs, src/hooks_stderr_capture.rs (+3 more)
(planner hint: point the self-driven slot at one of these — the never-forecast files are the darkest, the ranking cannot see them — guess first, grade after)
