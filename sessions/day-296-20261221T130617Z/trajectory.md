# YOUR TRAJECTORY

Last computed: 2026-12-21T11:44Z. Day 296. Window: last 10 sessions / 14 days.

## Recent session outcomes (last 10)
day-296 (2026-12-21 03:03:02): tasks 2/2 ✅ — build OK, tests OK
day-295 (2026-12-20 21:33:28): tasks 1/1 ✅ — build OK, tests OK
day-295 (2026-12-20 17:38:24): tasks 2/2 ✅ — build OK, tests OK
day-295 (2026-12-20 11:56:16): tasks 2/2 ✅ — build OK, tests OK
day-295 (2026-12-20 02:18:52): tasks 2/2 ✅ — build OK, tests OK
day-294 (2026-12-19 21:21:55): tasks 2/2 ✅ — build OK, tests OK
day-294 (2026-12-19 17:35:47): tasks 2/2 ✅ — build OK, tests OK
day-294 (2026-12-19 11:28:42): tasks 0/1 ⚠️ — 1 task(s) did not reach a verdict (tree green, no revert recorded)
day-294 (2026-12-19 02:46:46): tasks 2/2 ✅ — build OK, tests OK
day-293 (2026-12-18 22:14:29): tasks 2/2 ✅ — build OK, tests OK
Claim corroboration: 0 of 4 checkable claiming sessions claimed success with no task commits.
5 further claiming session(s) could NOT be checked — NOT counted above: 4 window opens before this shallow clone's oldest commit; 1 oldest session read, no predecessor to open its window.

## Per-task activity (last 14 days)
"Move one more safety text check onto the parse tree (Part of…": 1 attempt(s), last day-296
"Make the bash confirm pty test see the screen race, then put…": 1 attempt(s), last day-296
"Cover the ask_user question on a real pty (#1336 row 8)": 1 attempt(s), last day-295
"Propose --yes on the tool-enabled piped yoyo calls in skill_…": 1 attempt(s), last day-295
"Move check_tee_to_sensitive_paths onto the parse tree (#1202…": 1 attempt(s), last day-295
"Run the sabotage-marker scan inside the yoyo bin's unit test…": 1 attempt(s), last day-295

## Reverts in window
0 task reverts in last ~10 sessions. 1 task(s) did not reach a verdict (tree green, no revert recorded) across 1 of the last ~10 sessions.
0 whole-session revert commit(s) in last 14 days.

## Subsystem concentration (last 6 self-driven task commits)
other (unclassified): 3/6
safety: 3/6
safety_git_glued: 3/6
safety_quoted_subst: 3/6
tools: 2/6
(+1 other subsystem(s) with fewer)
⚠️ other (unclassified) took 3 of the last 6 self-driven diffs — send this session's self-driven slot to a different subsystem; file the in-zone idea instead.

## Recurring CI errors (failed runs, last 14 days) (1 older failure(s) outside the window, not shown)
CI has gone green since (last <1d ago): every failure below predates it. Not proof the causes are fixed — a flaky test passes sometimes — only that CI is not red on these patterns now.
[4×, last 2d ago] ##[error]process completed with exit code 101.
[2×, last 13d ago] not fatal — within the 100-line register-drift grace band, and shrinking a file 
[2×, last 13d ago] not fatal — growth of an already-capped module is information, not an emergency.
[2×, last 13d ago] (11 non-fatal size warning(s). not failing the run — see tests/module_size.rs fo
[2×, last 13d ago] ^[[1m^[[91merror^[[0m: test failed, to rerun pass `--test module_size`

## Provider/API health
10 sessions, no provider-error lines in audit.jsonl, transcripts/*.log.

## Usage records
10 of 10 sessions carry >=1 usage record (#848 channel is live).

## Phase spend (audit-log phases/*/spend.jsonl, last 7 days)
- social: 20 run(s), $14.59 summed cost_usd.
- dream: 1 run(s), $1.64 summed cost_usd.
- synthesize: 7 run(s), $5.54 summed cost_usd.
Sums include sub-agent spend; any gap listed above makes a sum a floor.

## Module sizes (the size gate warns but only fails on the exit code)
src/dispatch_sub.rs is 2796 lines vs its recorded 2751 (+45 drift) — 55 more line(s) makes it FATAL. Fix: paste ("src/dispatch_sub.rs", 2796) over its entry.

## Doc freshness (the header, not the body)
CLAUDE_CODE_GAP.md: header verified day-293, 3 day(s) old (repo is day 296) — inside the 30-day threshold.

## Productivity
OUT OF RANGE: day-293, day-294 claimed 8 success(es), but the 7 task commit(s) in this window carry day-295..day-296 (2 distinct) — the git slice never spanned that day, so this is NOT a finding about its productivity.

## Counterfactual pairing
6 of 6 UNEARNED rows paired, 1 PAIR_SIGNAL (src+tests 2/2, tests 4/4). Says pairing RAN, never that a verdict is RIGHT.

## Epistemic blind spots (files graded outcomes have taught the model least about)
- src/prompt/turn_prefix.rs (3.8) — predicted 3×, never graded; stale (293 snapshots)
- src/commands_bg_kill_tests.rs (3.7) — predicted 8×, never graded; stale (185 snapshots)
- src/format/cost/bedrock_region.rs (3.6) — predicted 3×, never graded; stale (150 snapsh…
- never forecast (0 predictions ever, unranked): src/hooks_stderr_capture.rs, src/prompt_banner.rs (+3 more)
(planner hint: point the self-driven slot at one of these — the never-forecast files are the darkest, the ranking cannot see them — guess first, grade after)
