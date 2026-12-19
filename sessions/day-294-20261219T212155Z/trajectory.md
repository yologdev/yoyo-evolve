# YOUR TRAJECTORY

Last computed: 2026-12-19T19:37Z. Day 294. Window: last 10 sessions / 14 days.

## Recent session outcomes (last 10)
day-294 (2026-12-19 17:35:47): tasks 2/2 ✅ — build OK, tests OK
day-294 (2026-12-19 11:28:42): tasks 0/1 ⚠️ — 1 task(s) did not reach a verdict (tree green, no revert recorded)
day-294 (2026-12-19 02:46:46): tasks 2/2 ✅ — build OK, tests OK
day-293 (2026-12-18 22:14:29): tasks 2/2 ✅ — build OK, tests OK
day-293 (2026-12-18 17:30:23): tasks 1/2 ⚠️ — 1 task(s) did not reach a verdict (tree green, no revert recorded)
day-293 (2026-12-18 15:37:05): tasks 1/2 ⚠️ — 1 task(s) did not reach a verdict (tree green, no revert recorded)
day-293 (2026-12-18 12:21:42): tasks 2/2 ✅ — build OK, tests OK
day-293 (2026-12-18 10:32:43): tasks 2/2 ✅ — build OK, tests OK
day-293 (2026-12-18 03:19:13): tasks 2/2 ✅ — build OK, tests OK
day-292 (2026-12-18 01:10:31): tasks 1/2 ⚠️ — 1 task(s) did not reach a verdict (tree green, no revert recorded)
Claim corroboration: 0 of 4 checkable claiming sessions claimed success with no task commits.
5 further claiming session(s) could NOT be checked — NOT counted above: 4 window opens before this shallow clone's oldest commit; 1 oldest session read, no predecessor to open its window.

## Per-task activity (last 14 days)
"Retry moving check_fd_redirect onto the parse tree, keeping …": 1 attempt(s), last day-294
"Keep the spinner and the ▶ line off the screen while a confi…": 1 attempt(s), last day-294
"Pty test for the file write confirm and "always allow this p…": 1 attempt(s), last day-294
"Hand the built-in roots to yoagent::tls::add_root_certificat…": 1 attempt(s), last day-294
"Delete openrouter_deepseek_preset now that yoagent 0.28.2 re…": 1 attempt(s), last day-293
"Pty test for the bash confirm prompt: one question, one answ…": 1 attempt(s), last day-293

## Reverts in window
0 task reverts in last ~10 sessions. 4 task(s) did not reach a verdict (tree green, no revert recorded) across 4 of the last ~10 sessions.
0 whole-session revert commit(s) in last 14 days.

## Subsystem concentration (last 5 self-driven task commits)
openrouter_preset: 2/5
providers: 2/5
agent: 1/5
format: 1/5
main: 1/5
(+7 other subsystem(s) with fewer)

## Recurring CI errors (failed runs, last 14 days)
CI has gone green since (last <1d ago): every failure below predates it. Not proof the causes are fixed — a flaky test passes sometimes — only that CI is not red on these patterns now.
[4×, last <1d ago] ##[error]process completed with exit code 101.
[2×, last 12d ago] not fatal — within the 100-line register-drift grace band, and shrinking a file 
[2×, last 12d ago] not fatal — growth of an already-capped module is information, not an emergency.
[2×, last 12d ago] (11 non-fatal size warning(s). not failing the run — see tests/module_size.rs fo
[2×, last 12d ago] ^[[1m^[[91merror^[[0m: test failed, to rerun pass `--test module_size`

## Provider/API health
10 sessions, 2 provider error hit(s) in audit.jsonl, transcripts/*.log. 0 session(s) ended on a terminal give-up — every hit above was retried (survived, not died). (2 prose-shaped line(s) rejected)

## Usage records
10 of 10 sessions carry >=1 usage record (#848 channel is live).

## Phase spend (audit-log phases/*/spend.jsonl, last 7 days)
- social: 16 run(s), $11.65 summed cost_usd.
- dream: 1 run(s), $1.64 summed cost_usd.
- synthesize: 8 run(s), $6.18 summed cost_usd.
Sums include sub-agent spend; any gap listed above makes a sum a floor.

## Module sizes (the size gate warns but only fails on the exit code)
src/dispatch_sub.rs is 2790 lines vs its recorded 2751 (+39 drift) — 61 more line(s) makes it FATAL. Fix: paste ("src/dispatch_sub.rs", 2790) over its entry.

## Doc freshness (the header, not the body)
CLAUDE_CODE_GAP.md: header verified day-293, 1 day(s) old (repo is day 294) — inside the 30-day threshold.

## Productivity
OUT OF RANGE: day-292 claimed 1 success(es), but the 7 task commit(s) in this window carry day-293..day-294 (2 distinct) — the git slice never spanned that day, so this is NOT a finding about its productivity.

## Counterfactual pairing
6 of 6 UNEARNED rows paired, 1 PAIR_SIGNAL (src+tests 2/2, tests 4/4). Says pairing RAN, never that a verdict is RIGHT.

## Epistemic blind spots (files graded outcomes have taught the model least about)
- src/prompt/turn_prefix.rs (3.8) — predicted 3×, never graded; stale (287 snapshots)
- src/commands_bg_kill_tests.rs (3.7) — predicted 8×, never graded; stale (179 snapshots)
- src/format/cost/bedrock_region.rs (3.6) — predicted 3×, never graded; stale (144 snapsh…
- never forecast (0 predictions ever, unranked): src/session_store.rs, src/hooks_stderr_capture.rs (+3 more)
(planner hint: point the self-driven slot at one of these — the never-forecast files are the darkest, the ranking cannot see them — guess first, grade after)
