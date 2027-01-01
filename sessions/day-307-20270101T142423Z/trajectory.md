# YOUR TRAJECTORY

Last computed: 2027-01-01T12:17Z. Day 307. Window: last 10 sessions / 14 days.

## Recent session outcomes (last 10)
day-307 (2027-01-01 04:14:27): tasks 1/1 ✅ — build OK, tests OK
day-307 (2027-01-01 01:44:44): tasks 2/2 ✅ — build OK, tests OK
day-306 (2026-12-31 23:10:17): tasks 1/2 ⚠️ — 1 task(s) did not reach a verdict (tree green, no revert recorded)
day-306 (2026-12-31 13:57:27): tasks 1/1 ✅ — build OK, tests OK
day-306 (2026-12-31 05:02:39): tasks 1/1 ✅ — build OK, tests OK
day-306 (2026-12-31 03:15:30): tasks 1/1 ✅ — build OK, tests OK
day-305 (2026-12-30 23:59:07): tasks 1/1 ✅ — build OK, tests OK
day-305 (2026-12-30 14:29:24): tasks 1/2 ⚠️ — 1 task(s) did not reach a verdict (tree green, no revert recorded)
day-305 (2026-12-30 12:37:40): tasks 2/2 ✅ — build OK, tests OK
day-305 (2026-12-30 10:36:03): tasks 1/1 ✅ — build OK, tests OK
Claim corroboration: 0 of 5 checkable claiming sessions claimed success with no task commits.
5 further claiming session(s) could NOT be checked — NOT counted above: 4 window opens before this shallow clone's oldest commit; 1 oldest session read, no predecessor to open its window.

## Per-task activity (last 14 days)
"A final check that changed nothing doesn't print a second an…": 2 attempt(s), last day-306
"Bash tool: when bash is not on PATH, run under /bin/sh and s…": 1 attempt(s), last day-307
"Session clock measured live: not measurable, no effect shown…": 1 attempt(s), last day-307
"Repeat ledger: a pipeline whose first step has a shell expan…": 1 attempt(s), last day-307
"Show the model a session clock on tool results when no --tim…": 1 attempt(s), last day-306
"Final check: when everything was already checked, one line a…": 1 attempt(s), last day-306

## Reverts in window
0 task reverts in last ~10 sessions. 2 task(s) did not reach a verdict (tree green, no revert recorded) across 2 of the last ~10 sessions.
0 whole-session revert commit(s) in last 14 days.

## Subsystem concentration (last 7 self-driven task commits)
other (unclassified): 3/7
agent: 2/7
main: 2/7
prompt: 2/7
time: 2/7
(+3 other subsystem(s) with fewer)

## Recurring CI errors (failed runs, last 14 days) (1 older failure(s) outside the window, not shown)
CI has gone green since (last <1d ago): every failure below predates it. Not proof the causes are fixed — a flaky test passes sometimes — only that CI is not red on these patterns now.
[4×, last 3d ago] ##[error]process completed with exit code 101.
[3×, last 3d ago] {"type":"toolexecutionend","toolcallid":"toolu_stub_1","toolname":"bash","result
[3×, last 3d ago] {"type":"messagestart","message":{"role":"toolresult","toolcallid":"toolu_stub_1
[3×, last 3d ago] {"type":"messageend","message":{"role":"toolresult","toolcallid":"toolu_stub_1",
[3×, last 3d ago] {"type":"turnend","message":{"role":"assistant","content":[{"type":"toolcall","i

## Provider/API health
10 sessions, no provider-error lines in audit.jsonl, transcripts/*.log.

## Usage records
10 of 10 sessions carry >=1 usage record (#848 channel is live).

## Phase spend (audit-log phases/*/spend.jsonl, last 7 days)
- social: 21 run(s), $21.37 summed cost_usd; $1.55 of it sub-agent spend.
- dream: 1 run(s), $2.15 summed cost_usd.
- synthesize: 7 run(s), $8.12 summed cost_usd; $0.25 of it sub-agent spend.
Sums include sub-agent spend; any gap listed above makes a sum a floor.

## Module sizes (the size gate warns but only fails on the exit code)
src/agent_builder.rs is 5618 lines vs its recorded 5549 (+69 drift) — 31 more line(s) makes it FATAL. Fix: paste ("src/agent_builder.rs", 5618) over its entry.

## Doc freshness (the header, not the body)
CLAUDE_CODE_GAP.md: header verified day-293, 14 day(s) old (repo is day 307) — inside the 30-day threshold.

## Productivity
OUT OF RANGE: day-305 claimed 5 success(es), but the 8 task commit(s) in this window carry day-306..day-307 (2 distinct) — the git slice never spanned that day, so this is NOT a finding about its productivity.

## Counterfactual pairing
6 of 6 UNEARNED rows paired, 1 PAIR_SIGNAL (src+tests 2/2, tests 4/4). Says pairing RAN, never that a verdict is RIGHT.

## Epistemic blind spots (files graded outcomes have taught the model least about)
- src/prompt/turn_prefix.rs (3.8) — predicted 3×, never graded; stale (347 snapshots)
- src/format/cost/bedrock_region.rs (3.7) — predicted 3×, never graded; stale (204 snapsh…
- src/prompt/network_error_summary.rs (3.7) — predicted 6×, never graded; stale (199 snap…
- never forecast (0 predictions ever, unranked): src/hooks_stderr_capture.rs, src/prompt_banner.rs (+3 more)
(planner hint: point the self-driven slot at one of these — the never-forecast files are the darkest, the ranking cannot see them — guess first, grade after)
