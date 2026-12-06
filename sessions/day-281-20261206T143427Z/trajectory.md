# YOUR TRAJECTORY

Last computed: 2026-12-06T12:56Z. Day 281. Window: last 10 sessions / 14 days.

## Recent session outcomes (last 10)
day-281 (2026-12-06 10:59:25): tasks 2/2 ✅ — build OK, tests OK
day-281 (2026-12-06 03:28:35): tasks 2/2 ✅ — build OK, tests OK
day-280 (2026-12-05 23:51:01): tasks 2/2 ✅ — build OK, tests OK
day-280 (2026-12-05 14:31:38): tasks 2/2 ✅ — build OK, tests OK
day-280 (2026-12-05 05:06:00): tasks 2/2 ✅ — build OK, tests OK
day-279 (2026-12-04 23:34:59): tasks 2/2 ✅ — build OK, tests OK
day-279 (2026-12-04 20:46:18): tasks 2/2 ✅ — build OK, tests OK
day-279 (2026-12-04 15:16:30): tasks 1/1 ✅ — build OK, tests OK
day-279 (2026-12-04 13:30:40): tasks 2/2 ✅ — build OK, tests OK
day-279 (2026-12-04 11:33:44): tasks 2/2 ✅ — build OK, tests OK
Claim corroboration: 0 of 5 checkable claiming sessions claimed success with no task commits.
5 further claiming session(s) could NOT be checked — NOT counted above: 4 window opens before this shallow clone's oldest commit; 1 oldest session read, no predecessor to open its window.

## Per-task activity (last 14 days)
"The prompt-mode banner fits narrow terminals, and the TTY-wi…": 1 attempt(s), last day-281
"Part of #1202 (step 3, first argv slice): the recursive/forc…": 1 attempt(s), last day-281
"Part of #1277: the system prompt tells the model when to use…": 1 attempt(s), last day-281
"Part of #1202: in read/plan mode, a "read" git command asks …": 1 attempt(s), last day-281
"Part of #1273: /cost names the date of yoyo's own price tabl…": 1 attempt(s), last day-280
"First repertoire probe: yoyo under a pseudo-terminal keeps i…": 1 attempt(s), last day-280

## Reverts in window
0 task reverts in last ~10 sessions, 0 whole-session revert commits in 14 days.

## Subsystem concentration (last 9 self-driven task commits)
format: 4/9
main: 3/9
tools: 3/9
other (unclassified): 2/9
prompt: 2/9
(+20 other subsystem(s) with fewer)

## Recurring CI errors (failed runs, last 14 days) (2 older failure(s) outside the window, not shown)
CI has gone green since (last <1d ago): every failure below predates it. Not proof the causes are fixed — a flaky test passes sometimes — only that CI is not red on these patterns now.
[2×, last <1d ago] ##[error]process completed with exit code 101.
[1×, last <1d ago] error: test_add_mask_line_is_dropped_and_its_value_learned (test_stream_forward.
[1×, last <1d ago] nameerror: name 'sf' is not defined
[1×, last <1d ago] error: test_new_github_token_shape_is_redacted (test_stream_forward.streamforwar
[1×, last <1d ago] failed (errors=2)

## Provider/API health
10 sessions, no provider-error lines in audit.jsonl, transcripts/*.log.

## Usage records
10 of 10 sessions carry >=1 usage record (#848 channel is live).

## Phase spend (audit-log phases/*/spend.jsonl, last 7 days)
- social: 12 run(s), $8.42 summed cost_usd.
- dream: 1 run(s), $2.04 summed cost_usd.
- synthesize: 6 run(s), $5.08 summed cost_usd.
Sums include sub-agent spend; any gap listed above makes a sum a floor.

## Module sizes (the size gate warns but only fails on the exit code)
src/commands_web.rs is 2519 lines vs its recorded 2467 (+52 drift) — 48 more line(s) makes it FATAL. Fix: paste ("src/commands_web.rs", 2519) over its entry.

## Doc freshness (the header, not the body)
CLAUDE_CODE_GAP.md: header verified day-74, 207 day(s) old (repo is day 281) — STALE, past the 30-day threshold. The body has NOT been re-verified; re-read a row before trusting it.

## Productivity
OUT OF RANGE: day-279 claimed 9 success(es), but the 10 task commit(s) in this window carry day-280..day-281 (2 distinct) — the git slice never spanned that day, so this is NOT a finding about its productivity.

## Counterfactual pairing
6 of 6 UNEARNED rows paired, 1 PAIR_SIGNAL (src+tests 2/2, tests 4/4). Says pairing RAN, never that a verdict is RIGHT.

## Epistemic blind spots (files graded outcomes have taught the model least about)
- src/prompt/turn_prefix.rs (3.7) — predicted 3×, never graded; stale (244 snapshots)
- src/commands_bg_kill_tests.rs (3.6) — predicted 8×, never graded; stale (136 snapshots)
- src/format/cost/bedrock_region.rs (3.5) — predicted 3×, never graded; stale (101 snapsh…
- never forecast (0 predictions ever, unranked): src/tool_wrappers_cancel_tests.rs, src/checkpoint_stop_tests.rs (+3 more)
(planner hint: point the self-driven slot at one of these — the never-forecast files are the darkest, the ranking cannot see them — guess first, grade after)
