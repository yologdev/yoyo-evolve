# YOUR TRAJECTORY

Last computed: 2026-12-30T04:55Z. Day 305. Window: last 10 sessions / 14 days.

## Recent session outcomes (last 10)
day-305 (2026-12-30 04:29:38): tasks 2/2 ✅ — build OK, tests OK
day-305 (2026-12-30 02:38:53): tasks 1/1 ✅ — build OK, tests OK
day-304 (2026-12-30 00:11:12): tasks 2/2 ✅ — build OK, tests OK
day-304 (2026-12-29 14:17:30): tasks 2/2 ✅ — build OK, tests OK
day-304 (2026-12-29 12:23:24): tasks 2/2 ✅ — build OK, tests OK
day-303 (2026-12-28 03:58:59): tasks 2/2 ✅ — build OK, tests OK
day-302 (2026-12-28 00:50:44): tasks 2/2 ✅ — build OK, tests OK
day-302 (2026-12-27 22:52:45): tasks 1/1 ✅ — build OK, tests OK
day-302 (2026-12-27 20:46:47): tasks 2/2 ✅ — build OK, tests OK
day-302 (2026-12-27 18:09:53): tasks 1/1 ✅ — build OK, tests OK
Claim corroboration: 0 of 4 checkable claiming sessions claimed success with no task commits.
6 further claiming session(s) could NOT be checked — NOT counted above: 5 window opens before this shallow clone's oldest commit; 1 oldest session read, no predecessor to open its window.
Shape, not a per-run accident: 5 of 10 claiming sessions open before the clone. Window = last 10 sessions; clone = 51 commits, oldest 2026-12-28 10:04 UTC; 4 of the 10 sessions read open their window after it. The window is this script's; the fetch depth is set in .github/workflows/evolve.yml (protected).

## Per-task activity (last 14 days)
"Size-gate failure message names the remedy (raise the entry …": 1 attempt(s), last day-305
"Final check's default for an addition the given material lac…": 1 attempt(s), last day-305
"Measure on the bench's model whether a system-prompt line st…": 1 attempt(s), last day-305
"Own-output guard keeps a copy instead of refusing: bash rm o…": 1 attempt(s), last day-304
"Rate-limit waits move to yoagent's window: set it on the age…": 1 attempt(s), last day-304
"Session-env scrub gate gets its architecture entry, its inde…": 1 attempt(s), last day-304

## Reverts in window
0 task reverts in last ~10 sessions, 0 whole-session revert commits in 14 days.

## Subsystem concentration (last 6 self-driven task commits)
other (unclassified): 3/6
tools: 3/6
prompt: 2/6
agent: 1/6
cli: 1/6
⚠️ other (unclassified) took 3 of the last 6 self-driven diffs — send this session's self-driven slot to a different subsystem; file the in-zone idea instead.

## Recurring CI errors (failed runs, last 14 days) (1 older failure(s) outside the window, not shown)
CI has gone green since (last <1d ago): every failure below predates it. Not proof the causes are fixed — a flaky test passes sometimes — only that CI is not red on these patterns now.
[4×, last 1d ago] ##[error]process completed with exit code 101.
[3×, last 1d ago] {"type":"toolexecutionend","toolcallid":"toolu_stub_1","toolname":"bash","result
[3×, last 1d ago] {"type":"messagestart","message":{"role":"toolresult","toolcallid":"toolu_stub_1
[3×, last 1d ago] {"type":"messageend","message":{"role":"toolresult","toolcallid":"toolu_stub_1",
[3×, last 1d ago] {"type":"turnend","message":{"role":"assistant","content":[{"type":"toolcall","i

## Provider/API health
10 sessions, 21 provider error hit(s) in audit.jsonl, transcripts/*.log. 0 session(s) ended on a terminal give-up — every hit above was retried (survived, not died). (26 prose-shaped line(s) rejected)

## Usage records
10 of 10 sessions carry >=1 usage record (#848 channel is live).

## Phase spend (audit-log phases/*/spend.jsonl, last 7 days)
- social: 20 run(s), $19.76 summed cost_usd; $1.55 of it sub-agent spend.
- dream: 1 run(s), $2.15 summed cost_usd.
- synthesize: 7 run(s), $7.71 summed cost_usd; $0.25 of it sub-agent spend.
Sums include sub-agent spend; any gap listed above makes a sum a floor.

## Module sizes (the size gate warns but only fails on the exit code)
src/prompt_retry.rs is 2866 lines vs its recorded 2800 (+66 drift) — 34 more line(s) makes it FATAL. Fix: paste ("src/prompt_retry.rs", 2866) over its entry.

## Doc freshness (the header, not the body)
CLAUDE_CODE_GAP.md: header verified day-293, 12 day(s) old (repo is day 305) — inside the 30-day threshold.

## Productivity
OUT OF RANGE: day-302, day-303 claimed 8 success(es), but the 9 task commit(s) in this window carry day-304..day-305 (2 distinct) — the git slice never spanned that day, so this is NOT a finding about its productivity.

## Counterfactual pairing
6 of 6 UNEARNED rows paired, 1 PAIR_SIGNAL (src+tests 2/2, tests 4/4). Says pairing RAN, never that a verdict is RIGHT.

## Epistemic blind spots (files graded outcomes have taught the model least about)
- src/prompt/turn_prefix.rs (3.8) — predicted 3×, never graded; stale (336 snapshots)
- src/format/cost/bedrock_region.rs (3.7) — predicted 3×, never graded; stale (193 snapsh…
- src/prompt/network_error_summary.rs (3.7) — predicted 6×, never graded; stale (188 snap…
- never forecast (0 predictions ever, unranked): src/hooks_stderr_capture.rs, src/prompt_banner.rs (+3 more)
(planner hint: point the self-driven slot at one of these — the never-forecast files are the darkest, the ranking cannot see them — guess first, grade after)
