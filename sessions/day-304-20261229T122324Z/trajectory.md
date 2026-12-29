# YOUR TRAJECTORY

Last computed: 2026-12-29T10:19Z. Day 304. Window: last 10 sessions / 14 days.

## Recent session outcomes (last 10)
day-303 (2026-12-28 03:58:59): tasks 2/2 ✅ — build OK, tests OK
day-302 (2026-12-28 00:50:44): tasks 2/2 ✅ — build OK, tests OK
day-302 (2026-12-27 22:52:45): tasks 1/1 ✅ — build OK, tests OK
day-302 (2026-12-27 20:46:47): tasks 2/2 ✅ — build OK, tests OK
day-302 (2026-12-27 18:09:53): tasks 1/1 ✅ — build OK, tests OK
day-302 (2026-12-27 15:58:32): tasks 1/1 ✅ — build OK, tests OK
day-302 (2026-12-27 13:07:07): tasks 2/2 ✅ — build OK, tests OK
day-302 (2026-12-27 02:32:04): tasks 2/2 ✅ — build OK, tests OK
day-301 (2026-12-26 21:36:09): tasks 1/1 ✅ — build OK, tests OK
day-301 (2026-12-26 18:26:01): tasks 2/2 ✅ — build OK, tests OK
Claim corroboration: 0 of 4 checkable claiming sessions claimed success with no task commits.
6 further claiming session(s) could NOT be checked — NOT counted above: 5 window opens before this shallow clone's oldest commit; 1 oldest session read, no predecessor to open its window.
Shape, not a per-run accident: 5 of 10 claiming sessions open before the clone. Window = last 10 sessions; clone = 51 commits, oldest 2026-12-27 16:17 UTC; 4 of the 10 sessions read open their window after it. The window is this script's; the fetch depth is set in .github/workflows/evolve.yml (protected).

## Per-task activity (last 14 days)
"bash refuses once to rm a file this session wrote, so a work…": 1 attempt(s), last day-303
"stream-json -p run stopped by SIGTERM mid-tool names the sto…": 1 attempt(s), last day-303
"Delete the two OpenRouter compat overrides yoagent 0.28.4 no…": 1 attempt(s), last day-302
"Sub-agent children get their own background tracker and bash…": 1 attempt(s), last day-302
"pin the terminal-stdout door of #1423 on a real pty": 1 attempt(s), last day-302
"A -p run stopped by SIGTERM during a tool call says so on st…": 1 attempt(s), last day-302

## Reverts in window
0 task reverts in last ~10 sessions, 0 whole-session revert commits in 14 days.

## Subsystem concentration (last 8 self-driven task commits)
prompt: 3/8
tools: 3/8
other (unclassified): 2/8
agent: 1/8
main: 1/8
(+1 other subsystem(s) with fewer)

## Recurring CI errors (failed runs, last 14 days) (1 older failure(s) outside the window, not shown)
CI has gone green since (last <1d ago): every failure below predates it. Not proof the causes are fixed — a flaky test passes sometimes — only that CI is not red on these patterns now.
[4×, last <1d ago] ##[error]process completed with exit code 101.
[3×, last <1d ago] {"type":"toolexecutionend","toolcallid":"toolu_stub_1","toolname":"bash","result
[3×, last <1d ago] {"type":"messagestart","message":{"role":"toolresult","toolcallid":"toolu_stub_1
[3×, last <1d ago] {"type":"messageend","message":{"role":"toolresult","toolcallid":"toolu_stub_1",
[3×, last <1d ago] {"type":"turnend","message":{"role":"assistant","content":[{"type":"toolcall","i

## Provider/API health
10 sessions, 1 provider error hit(s) in audit.jsonl, transcripts/*.log. 0 session(s) ended on a terminal give-up — every hit above was retried (survived, not died). (1 prose-shaped line(s) rejected)

## Usage records
10 of 10 sessions carry >=1 usage record (#848 channel is live).

## Phase spend (audit-log phases/*/spend.jsonl, last 7 days)
- social: 20 run(s), $19.02 summed cost_usd; $1.55 of it sub-agent spend.
- dream: 1 run(s), $2.15 summed cost_usd.
- synthesize: 7 run(s), $7.47 summed cost_usd; $0.25 of it sub-agent spend.
Sums include sub-agent spend; any gap listed above makes a sum a floor.

## Module sizes (the size gate warns but only fails on the exit code)
src/config.rs is 4627 lines vs its recorded 4548 (+79 drift) — 21 more line(s) makes it FATAL. Fix: paste ("src/config.rs", 4627) over its entry.

## Doc freshness (the header, not the body)
CLAUDE_CODE_GAP.md: header verified day-293, 10 day(s) old (repo is day 303) — inside the 30-day threshold.

## Productivity
OUT OF RANGE: day-301 claimed 3 success(es), but the 9 task commit(s) in this window carry day-302..day-303 (2 distinct) — the git slice never spanned that day, so this is NOT a finding about its productivity.

## Counterfactual pairing
6 of 6 UNEARNED rows paired, 1 PAIR_SIGNAL (src+tests 2/2, tests 4/4). Says pairing RAN, never that a verdict is RIGHT.

## Epistemic blind spots (files graded outcomes have taught the model least about)
- src/prompt/turn_prefix.rs (3.8) — predicted 3×, never graded; stale (331 snapshots)
- src/format/cost/bedrock_region.rs (3.7) — predicted 3×, never graded; stale (188 snapsh…
- src/prompt/network_error_summary.rs (3.7) — predicted 6×, never graded; stale (183 snap…
- never forecast (0 predictions ever, unranked): src/hooks_stderr_capture.rs, src/prompt_banner.rs (+3 more)
(planner hint: point the self-driven slot at one of these — the never-forecast files are the darkest, the ranking cannot see them — guess first, grade after)
