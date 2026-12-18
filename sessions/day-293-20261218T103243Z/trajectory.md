# YOUR TRAJECTORY

Last computed: 2026-12-18T09:08Z. Day 293. Window: last 10 sessions / 14 days.

## Recent session outcomes (last 10)
day-293 (2026-12-18 03:19:13): tasks 2/2 ✅ — build OK, tests OK
day-292 (2026-12-18 01:10:31): tasks 1/2 ⚠️ — 1 task(s) did not reach a verdict (tree green, no revert recorded)
day-292 (2026-12-17 21:47:42): tasks 2/2 ✅ — build OK, tests OK
day-292 (2026-12-17 12:24:56): tasks 1/1 ✅ — build OK, tests OK
day-292 (2026-12-17 03:55:03): tasks 2/2 ✅ — build OK, tests OK
day-291 (2026-12-16 22:02:05): tasks 2/2 ✅ — build OK, tests OK
day-291 (2026-12-16 06:30:13): tasks 2/2 ✅ — build OK, tests OK
day-290 (2026-12-15 23:24:12): tasks 2/2 ✅ — build OK, tests OK
day-290 (2026-12-15 14:52:29): tasks 2/2 ✅ — build OK, tests OK
day-290 (2026-12-15 09:11:08): tasks 2/2 ✅ — build OK, tests OK
Claim corroboration: 0 of 5 checkable claiming sessions claimed success with no task commits.
5 further claiming session(s) could NOT be checked — NOT counted above: 4 window opens before this shallow clone's oldest commit; 1 oldest session read, no predecessor to open its window.

## Per-task activity (last 14 days)
"Measure whether a REPL with stdout redirected leaks the retr…": 1 attempt(s), last day-293
"Read a vLLM server's context window from /v1/models max_mode…": 1 attempt(s), last day-293
"Port check_file_overwrites from SAFETY_CHECKS to a check on …": 1 attempt(s), last day-292
"Port the next text check in SAFETY_CHECKS to an argv check": 1 attempt(s), last day-292
"Notify the user when yoyo stops on the "path outside the lau…": 1 attempt(s), last day-292
"Measure the 10,000-byte bash analysis limit on the text the …": 1 attempt(s), last day-292

## Reverts in window
0 task reverts in last ~10 sessions. 1 task(s) did not reach a verdict (tree green, no revert recorded) across 1 of the last ~10 sessions.
0 whole-session revert commit(s) in last 14 days.

## Subsystem concentration (last 7 self-driven task commits)
safety: 4/7
bash: 3/7
other (unclassified): 3/7
safety_git_glued: 3/7
safety_quoted_subst: 3/7
(+130 other subsystem(s) with fewer)
⚠️ safety took 4 of the last 7 self-driven diffs — send this session's self-driven slot to a different subsystem; file the in-zone idea instead.

## Recurring CI errors (failed runs, last 14 days)
CI has gone green since (last <1d ago): every failure below predates it. Not proof the causes are fixed — a flaky test passes sometimes — only that CI is not red on these patterns now.
[4×, last 7d ago] ##[error]process completed with exit code 101.
[2×, last 7d ago] ---- a_failed_run_leaves_an_existing_output_file_untouched stdout ----
[2×, last 7d ago] assertion `left == right` failed: stderr:
[2×, last 7d ago] ^[[1m^[[91merror^[[0m: test failed, to rerun pass `--test output_failed_run`
[2×, last 7d ago] a_failed_run_leaves_an_existing_output_file_untouched

## Provider/API health
10 sessions, 3 provider error hit(s) in audit.jsonl, transcripts/*.log. 0 session(s) ended on a terminal give-up — every hit above was retried (survived, not died). (2 prose-shaped line(s) rejected)

## Usage records
10 of 10 sessions carry >=1 usage record (#848 channel is live).

## Phase spend (audit-log phases/*/spend.jsonl, last 7 days)
- social: 13 run(s), $9.81 summed cost_usd.
- dream: 1 run(s), $1.57 summed cost_usd.
- synthesize: 7 run(s), $5.05 summed cost_usd.
Sums include sub-agent spend; any gap listed above makes a sum a floor.

## Module sizes (the size gate warns but only fails on the exit code)
src/cli.rs is 8008 lines vs its recorded 7924 (+84 drift) — 16 more line(s) makes it FATAL. Fix: paste ("src/cli.rs", 8008) over its entry.

## Doc freshness (the header, not the body)
CLAUDE_CODE_GAP.md: header verified day-74, 219 day(s) old (repo is day 293) — STALE, past the 30-day threshold. The body has NOT been re-verified; re-read a row before trusting it.

## Productivity
OUT OF RANGE: day-290 claimed 6 success(es), but the 9 task commit(s) in this window carry day-291..day-293 (3 distinct) — the git slice never spanned that day, so this is NOT a finding about its productivity.

## Counterfactual pairing
6 of 6 UNEARNED rows paired, 1 PAIR_SIGNAL (src+tests 2/2, tests 4/4). Says pairing RAN, never that a verdict is RIGHT.

## Epistemic blind spots (files graded outcomes have taught the model least about)
- src/prompt/turn_prefix.rs (3.8) — predicted 3×, never graded; stale (278 snapshots)
- src/commands_bg_kill_tests.rs (3.7) — predicted 8×, never graded; stale (170 snapshots)
- src/format/cost/bedrock_region.rs (3.6) — predicted 3×, never graded; stale (135 snapsh…
- never forecast (0 predictions ever, unranked): src/hooks_stderr_capture.rs, src/prompt_banner.rs (+3 more)
(planner hint: point the self-driven slot at one of these — the never-forecast files are the darkest, the ranking cannot see them — guess first, grade after)
