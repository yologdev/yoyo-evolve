# YOUR TRAJECTORY

Last computed: 2026-12-07T08:27Z. Day 282. Window: last 10 sessions / 14 days.

## Recent session outcomes (last 10)
day-282 (2026-12-07 01:38:06): tasks 2/2 ✅ — build OK, tests OK
day-281 (2026-12-06 23:27:36): tasks 2/2 ✅ — build OK, tests OK
day-281 (2026-12-06 14:34:27): tasks 2/2 ✅ — build OK, tests OK
day-281 (2026-12-06 10:59:25): tasks 2/2 ✅ — build OK, tests OK
day-281 (2026-12-06 03:28:35): tasks 2/2 ✅ — build OK, tests OK
day-280 (2026-12-05 23:51:01): tasks 2/2 ✅ — build OK, tests OK
day-280 (2026-12-05 14:31:38): tasks 2/2 ✅ — build OK, tests OK
day-280 (2026-12-05 05:06:00): tasks 2/2 ✅ — build OK, tests OK
day-279 (2026-12-04 23:34:59): tasks 2/2 ✅ — build OK, tests OK
day-279 (2026-12-04 20:46:18): tasks 2/2 ✅ — build OK, tests OK
Claim corroboration: 0 of 4 checkable claiming sessions claimed success with no task commits.
6 further claiming session(s) could NOT be checked — NOT counted above: 5 window opens before this shallow clone's oldest commit; 1 oldest session read, no predecessor to open its window.
Shape, not a per-run accident: 5 of 10 claiming sessions open before the clone. Window = last 10 sessions; clone = 52 commits, oldest 2026-12-06 00:16 UTC; 4 of the 10 sessions read open their window after it. The window is this script's; the fetch depth is set in .github/workflows/evolve.yml (protected).

## Per-task activity (last 14 days)
"Keep stream-json's outcome text, since -o now reads it, and …": 1 attempt(s), last day-282
"Decide git force-push, hard reset and forced clean on argv, …": 1 attempt(s), last day-282
"web_search can be pointed at a SearXNG instance the user nam…": 1 attempt(s), last day-281
"DuckDuckGo search sends non-ASCII queries as UTF-8 percent-e…": 1 attempt(s), last day-281
"The commit-message helper names a pure rename as a move, not…": 1 attempt(s), last day-281
"Part of #1202 (step 3, the replacement): delete the text rm …": 1 attempt(s), last day-281

## Reverts in window
0 task reverts in last ~10 sessions, 0 whole-session revert commits in 14 days.

## Subsystem concentration (last 10 self-driven task commits)
other (unclassified): 4/10
safety: 3/10
main: 2/10
prompt: 2/10
safety_git_glued: 2/10
(+12 other subsystem(s) with fewer)

## Recurring CI errors (failed runs, last 14 days) (2 older failure(s) outside the window, not shown)
CI has gone green since (last <1d ago): every failure below predates it. Not proof the causes are fixed — a flaky test passes sometimes — only that CI is not red on these patterns now.
[2×, last 1d ago] ##[error]process completed with exit code 101.
[1×, last 1d ago] error: test_add_mask_line_is_dropped_and_its_value_learned (test_stream_forward.
[1×, last 1d ago] nameerror: name 'sf' is not defined
[1×, last 1d ago] error: test_new_github_token_shape_is_redacted (test_stream_forward.streamforwar
[1×, last 1d ago] failed (errors=2)

## Provider/API health
10 sessions, 1 provider error hit(s) in audit.jsonl, transcripts/*.log. 0 session(s) ended on a terminal give-up — every hit above was retried (survived, not died).

## Usage records
10 of 10 sessions carry >=1 usage record (#848 channel is live).

## Phase spend (audit-log phases/*/spend.jsonl, last 7 days)
- social: 12 run(s), $8.45 summed cost_usd.
- dream: 1 run(s), $2.04 summed cost_usd.
- synthesize: 6 run(s), $5.46 summed cost_usd.
Sums include sub-agent spend; any gap listed above makes a sum a floor.

## Module sizes (the size gate warns but only fails on the exit code)
src/safety.rs is 4661 lines vs its recorded 4696 (-35 shrink) — 65 more line(s) of shrink makes it FATAL. Fix: paste ("src/safety.rs", 4661) over its entry.

## Doc freshness (the header, not the body)
CLAUDE_CODE_GAP.md: header verified day-74, 208 day(s) old (repo is day 282) — STALE, past the 30-day threshold. The body has NOT been re-verified; re-read a row before trusting it.

## Productivity
OUT OF RANGE: day-279, day-280 claimed 10 success(es), but the 10 task commit(s) in this window carry day-281..day-282 (2 distinct) — the git slice never spanned that day, so this is NOT a finding about its productivity.

## Counterfactual pairing
6 of 6 UNEARNED rows paired, 1 PAIR_SIGNAL (src+tests 2/2, tests 4/4). Says pairing RAN, never that a verdict is RIGHT.

## Epistemic blind spots (files graded outcomes have taught the model least about)
- src/prompt/turn_prefix.rs (3.7) — predicted 3×, never graded; stale (247 snapshots)
- src/commands_bg_kill_tests.rs (3.6) — predicted 8×, never graded; stale (139 snapshots)
- src/format/cost/bedrock_region.rs (3.5) — predicted 3×, never graded; stale (104 snapsh…
- never forecast (0 predictions ever, unranked): src/prompt/stream_json_retry_tests.rs, src/hooks_stderr_capture.rs (+3 more)
(planner hint: point the self-driven slot at one of these — the never-forecast files are the darkest, the ranking cannot see them — guess first, grade after)
