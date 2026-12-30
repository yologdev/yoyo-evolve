# YOUR TRAJECTORY

Last computed: 2026-12-30T22:17Z. Day 305. Window: last 10 sessions / 14 days.

## Recent session outcomes (last 10)
day-305 (2026-12-30 14:29:24): tasks 1/2 ⚠️ — 1 task(s) did not reach a verdict (tree green, no revert recorded)
day-305 (2026-12-30 12:37:40): tasks 2/2 ✅ — build OK, tests OK
day-305 (2026-12-30 10:36:03): tasks 1/1 ✅ — build OK, tests OK
day-305 (2026-12-30 06:18:53): tasks 1/1 ✅ — build OK, tests OK
day-305 (2026-12-30 04:29:38): tasks 2/2 ✅ — build OK, tests OK
day-305 (2026-12-30 02:38:53): tasks 1/1 ✅ — build OK, tests OK
day-304 (2026-12-30 00:11:12): tasks 2/2 ✅ — build OK, tests OK
day-304 (2026-12-29 14:17:30): tasks 2/2 ✅ — build OK, tests OK
day-304 (2026-12-29 12:23:24): tasks 2/2 ✅ — build OK, tests OK
day-303 (2026-12-28 03:58:59): tasks 2/2 ✅ — build OK, tests OK
Claim corroboration: 0 of 6 checkable claiming sessions claimed success with no task commits.
4 further claiming session(s) could NOT be checked — NOT counted above: 3 window opens before this shallow clone's oldest commit; 1 oldest session read, no predecessor to open its window.

## Per-task activity (last 14 days)
"Tell the model how many times a slow command has already run…": 1 attempt(s), last day-305
"Blind-sleep guard refuses once, not always: an identical re-…": 1 attempt(s), last day-305
"`sleep`, `true` and `:` count as no-effect commands, so `ech…": 1 attempt(s), last day-305
"A blind long `sleep` in foreground bash gets the bounded roa…": 1 attempt(s), last day-305
"Final check skips runs whose only tool work was read-only ba…": 1 attempt(s), last day-305
"Size-gate failure message names the remedy (raise the entry …": 1 attempt(s), last day-305

## Reverts in window
0 task reverts in last ~10 sessions. 1 task(s) did not reach a verdict (tree green, no revert recorded) across 1 of the last ~10 sessions.
0 whole-session revert commit(s) in last 14 days.

## Subsystem concentration (last 7 self-driven task commits)
other (unclassified): 4/7
tools: 3/7
agent: 1/7
bash: 1/7
bash_timeout: 1/7
(+1 other subsystem(s) with fewer)
⚠️ other (unclassified) took 4 of the last 7 self-driven diffs — send this session's self-driven slot to a different subsystem; file the in-zone idea instead.

## Recurring CI errors (failed runs, last 14 days) (1 older failure(s) outside the window, not shown)
CI has gone green since (last <1d ago): every failure below predates it. Not proof the causes are fixed — a flaky test passes sometimes — only that CI is not red on these patterns now.
[4×, last 2d ago] ##[error]process completed with exit code 101.
[3×, last 2d ago] {"type":"toolexecutionend","toolcallid":"toolu_stub_1","toolname":"bash","result
[3×, last 2d ago] {"type":"messagestart","message":{"role":"toolresult","toolcallid":"toolu_stub_1
[3×, last 2d ago] {"type":"messageend","message":{"role":"toolresult","toolcallid":"toolu_stub_1",
[3×, last 2d ago] {"type":"turnend","message":{"role":"assistant","content":[{"type":"toolcall","i

## Provider/API health
10 sessions, 20 provider error hit(s) in audit.jsonl, transcripts/*.log. 0 session(s) ended on a terminal give-up — every hit above was retried (survived, not died). (25 prose-shaped line(s) rejected)

## Usage records
10 of 10 sessions carry >=1 usage record (#848 channel is live).

## Phase spend (audit-log phases/*/spend.jsonl, last 7 days)
- social: 20 run(s), $20.07 summed cost_usd; $1.55 of it sub-agent spend.
- dream: 1 run(s), $2.15 summed cost_usd.
- synthesize: 7 run(s), $8.03 summed cost_usd; $0.25 of it sub-agent spend.
Sums include sub-agent spend; any gap listed above makes a sum a floor.

## Module sizes (the size gate warns but only fails on the exit code)
src/prompt_retry.rs is 2866 lines vs its recorded 2800 (+66 drift) — 34 more line(s) makes it FATAL. Fix: paste ("src/prompt_retry.rs", 2866) over its entry.

## Doc freshness (the header, not the body)
CLAUDE_CODE_GAP.md: header verified day-293, 12 day(s) old (repo is day 305) — inside the 30-day threshold.

## Productivity
OUT OF RANGE: day-303, day-304 claimed 8 success(es), but the 8 task commit(s) in this window carry day-305 — the git slice never spanned that day, so this is NOT a finding about its productivity.

## Counterfactual pairing
6 of 6 UNEARNED rows paired, 1 PAIR_SIGNAL (src+tests 2/2, tests 4/4). Says pairing RAN, never that a verdict is RIGHT.

## Epistemic blind spots (files graded outcomes have taught the model least about)
- src/prompt/turn_prefix.rs (3.8) — predicted 3×, never graded; stale (340 snapshots)
- src/format/cost/bedrock_region.rs (3.7) — predicted 3×, never graded; stale (197 snapsh…
- src/prompt/network_error_summary.rs (3.7) — predicted 6×, never graded; stale (192 snap…
- never forecast (0 predictions ever, unranked): src/bash_timeout_hint.rs, src/hooks_stderr_capture.rs (+3 more)
(planner hint: point the self-driven slot at one of these — the never-forecast files are the darkest, the ranking cannot see them — guess first, grade after)
