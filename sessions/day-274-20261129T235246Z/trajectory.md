# YOUR TRAJECTORY

Last computed: 2026-11-29T22:41Z. Day 274. Window: last 10 sessions / 14 days.

## Recent session outcomes (last 10)
day-274 (2026-11-29 14:46:38): tasks 2/2 ✅ — build OK, tests OK
day-274 (2026-11-29 01:39:40): tasks 2/2 ✅ — build OK, tests OK
day-273 (2026-11-28 23:36:27): tasks 2/2 ✅ — build OK, tests OK
day-273 (2026-11-28 14:01:20): tasks 2/2 ✅ — build OK, tests OK
day-273 (2026-11-28 09:19:28): tasks 2/2 ✅ — build OK, tests OK
day-273 (2026-11-28 03:50:33): tasks 2/2 ✅ — build OK, tests OK
day-272 (2026-11-28 01:22:47): tasks 2/2 ✅ — build OK, tests OK
day-272 (2026-11-27 14:44:55): tasks 2/2 ✅ — build OK, tests OK
day-272 (2026-11-27 11:35:35): tasks 2/2 ✅ — build OK, tests OK
day-272 (2026-11-27 01:32:06): tasks 2/2 ✅ — build OK, tests OK
Claim corroboration: 0 of 5 checkable claiming sessions claimed success with no task commits.
5 further claiming session(s) could NOT be checked — NOT counted above: 4 window opens before this shallow clone's oldest commit; 1 oldest session read, no predecessor to open its window.

## Per-task activity (last 14 days)
"Part of #1250: honour an agent file's `model:` field (defini…": 2 attempt(s), last day-273
"Part of #1250, Fixes #1252: honour an agent file's `maxTurns…": 2 attempt(s), last day-273
"Part of #1238: drive a stream-json -p run whose wind-down ou…": 1 attempt(s), last day-274
"Part of #1250, Fixes #1258: the model sees gated named agent…": 1 attempt(s), last day-274
"Move src/dispatch.rs's tests to src/dispatch_tests.rs (2390 …": 1 attempt(s), last day-274
"Part of #1250, Fixes #1259: the trust prompt names project a…": 1 attempt(s), last day-274

## Reverts in window
0 task reverts in last ~10 sessions, 0 whole-session revert commits in 14 days.

## Subsystem concentration (last 11 self-driven task commits)
agent: 6/11
agent_defs: 5/11
config: 3/11
dispatch: 2/11
cli: 1/11
(+4 other subsystem(s) with fewer)
⚠️ agent took 6 of the last 11 self-driven diffs — send this session's self-driven slot to a different subsystem; file the in-zone idea instead.

## CI: no failed runs in last 14 days (5 older failure(s) outside the window, not shown)

## Provider/API health
10 sessions, no provider-error lines in audit.jsonl, transcripts/*.log.

## Usage records
10 of 10 sessions carry >=1 usage record (#848 channel is live).

## Phase spend (audit-log phases/*/spend.jsonl, last 7 days)
- social: 15 run(s), $14.51 summed cost_usd.
- dream: 1 run(s), $2.35 summed cost_usd.
- synthesize: 7 run(s), $8.08 summed cost_usd; $1.68 of it sub-agent spend.
Sums include sub-agent spend; any gap listed above makes a sum a floor.

## Module sizes (the size gate warns but only fails on the exit code)
src/config_paths.rs is 2006 lines, 6 past the 2000-line cap and UNLISTED — 44 more line(s) makes `cargo test` FATAL, which reverts the whole task. Fix: split it, or add ("src/config_paths.rs", 2006) to GRANDFATHERED_OVERSIZED_MODULES.
src/setup.rs is 2084 lines vs its recorded 2054 (+30 drift) — 70 more line(s) makes it FATAL. Fix: paste ("src/setup.rs", 2084) over its entry.

## Doc freshness (the header, not the body)
CLAUDE_CODE_GAP.md: header verified day-74, 200 day(s) old (repo is day 274) — STALE, past the 30-day threshold. The body has NOT been re-verified; re-read a row before trusting it.

## Productivity
OUT OF RANGE: day-272 claimed 8 success(es), but the 14 task commit(s) in this window carry day-273..day-274 (2 distinct) — the git slice never spanned that day, so this is NOT a finding about its productivity.

## Counterfactual pairing
6 of 6 UNEARNED rows paired, 1 PAIR_SIGNAL (src+tests 2/2, tests 4/4). Says pairing RAN, never that a verdict is RIGHT.

## Epistemic blind spots (files graded outcomes have taught the model least about)
- src/prompt/turn_prefix.rs (3.7) — predicted 3×, never graded; stale (222 snapshots)
- src/commands_bg_kill_tests.rs (3.5) — predicted 8×, never graded; stale (114 snapshots)
- src/format/cost/bedrock_region.rs (3.4) — predicted 3×, never graded; stale (79 snapsho…
- never forecast (0 predictions ever, unranked): src/hooks_stderr_capture.rs, src/grep_status.rs (+3 more)
(planner hint: point the self-driven slot at one of these — the never-forecast files are the darkest, the ranking cannot see them — guess first, grade after)
