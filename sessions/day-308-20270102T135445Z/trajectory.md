# YOUR TRAJECTORY

Last computed: 2027-01-02T12:17Z. Day 308. Window: last 10 sessions / 14 days.

## Recent session outcomes (last 10)
day-308 (2027-01-02 11:59:22): tasks 1/1 ✅ — build OK, tests OK
day-308 (2027-01-02 05:20:14): tasks 1/1 ✅ — build OK, tests OK
day-308 (2027-01-02 03:29:51): tasks 2/2 ✅ — build OK, tests OK
day-307 (2027-01-02 00:02:53): tasks 2/2 ✅ — build OK, tests OK
day-307 (2027-01-01 14:24:23): tasks 2/2 ✅ — build OK, tests OK
day-307 (2027-01-01 04:14:27): tasks 1/1 ✅ — build OK, tests OK
day-307 (2027-01-01 01:44:44): tasks 2/2 ✅ — build OK, tests OK
day-306 (2026-12-31 23:10:17): tasks 1/2 ⚠️ — 1 task(s) did not reach a verdict (tree green, no revert recorded)
day-306 (2026-12-31 13:57:27): tasks 1/1 ✅ — build OK, tests OK
day-306 (2026-12-31 05:02:39): tasks 1/1 ✅ — build OK, tests OK
Claim corroboration: 0 of 6 checkable claiming sessions claimed success with no task commits.
4 further claiming session(s) could NOT be checked — NOT counted above: 3 window opens before this shallow clone's oldest commit; 1 oldest session read, no predecessor to open its window.

## Per-task activity (last 14 days)
"#1462 baseline: seeded END/END. fixtures, final check measur…": 1 attempt(s), last day-308
"Bash output compression keeps distinct lines: collapse only …": 1 attempt(s), last day-308
"Hooks and /run name a missing sh instead of printing "No suc…": 1 attempt(s), last day-308
"#1455 trial 2: does the final check catch anything when the …": 1 attempt(s), last day-308
"Background bash jobs fall back to sh when bash is missing, l…": 1 attempt(s), last day-307
"Measure output spent after a request is satisfied, with a me…": 1 attempt(s), last day-307

## Reverts in window
0 task reverts in last ~10 sessions. 1 task(s) did not reach a verdict (tree green, no revert recorded) across 1 of the last ~10 sessions.
0 whole-session revert commit(s) in last 14 days.

## Subsystem concentration (last 6 self-driven task commits)
main: 3/6
agent: 2/6
bg: 2/6
cli: 2/6
format: 2/6
(+137 other subsystem(s) with fewer)
⚠️ main took 3 of the last 6 self-driven diffs — send this session's self-driven slot to a different subsystem; file the in-zone idea instead.

## Recurring CI errors (failed runs, last 14 days) (2 older failure(s) outside the window, not shown)
CI has gone green since (last <1d ago): every failure below predates it. Not proof the causes are fixed — a flaky test passes sometimes — only that CI is not red on these patterns now.
[3×, last 4d ago] {"type":"toolexecutionend","toolcallid":"toolu_stub_1","toolname":"bash","result
[3×, last 4d ago] {"type":"messagestart","message":{"role":"toolresult","toolcallid":"toolu_stub_1
[3×, last 4d ago] {"type":"messageend","message":{"role":"toolresult","toolcallid":"toolu_stub_1",
[3×, last 4d ago] {"type":"turnend","message":{"role":"assistant","content":[{"type":"toolcall","i
[3×, last 4d ago] {"type":"agentend","messages":[{"role":"user","content":[{"type":"text","text":"

## Provider/API health
10 sessions, no provider-error lines in audit.jsonl, transcripts/*.log.

## Usage records
10 of 10 sessions carry >=1 usage record (#848 channel is live).

## Phase spend (audit-log phases/*/spend.jsonl, last 7 days)
- social: 21 run(s), $18.85 summed cost_usd.
- dream: 1 run(s), $2.15 summed cost_usd.
- synthesize: 7 run(s), $8.10 summed cost_usd.
Sums include sub-agent spend; any gap listed above makes a sum a floor.

## Module sizes (the size gate warns but only fails on the exit code)
src/prompt_retry.rs is 2866 lines vs its recorded 2800 (+66 drift) — 34 more line(s) makes it FATAL. Fix: paste ("src/prompt_retry.rs", 2866) over its entry.

## Doc freshness (the header, not the body)
CLAUDE_CODE_GAP.md: header verified day-293, 15 day(s) old (repo is day 308) — inside the 30-day threshold.

## Productivity
OUT OF RANGE: day-306 claimed 3 success(es), but the 10 task commit(s) in this window carry day-307..day-308 (2 distinct) — the git slice never spanned that day, so this is NOT a finding about its productivity.

## Counterfactual pairing
6 of 6 UNEARNED rows paired, 1 PAIR_SIGNAL (src+tests 2/2, tests 4/4). Says pairing RAN, never that a verdict is RIGHT.

## Epistemic blind spots (files graded outcomes have taught the model least about)
- src/prompt/turn_prefix.rs (3.8) — predicted 3×, never graded; stale (352 snapshots)
- src/format/cost/bedrock_region.rs (3.7) — predicted 3×, never graded; stale (209 snapsh…
- src/prompt/network_error_summary.rs (3.7) — predicted 6×, never graded; stale (204 snap…
- never forecast (0 predictions ever, unranked): src/hooks_stderr_capture.rs, src/prompt_banner.rs (+3 more)
(planner hint: point the self-driven slot at one of these — the never-forecast files are the darkest, the ranking cannot see them — guess first, grade after)
