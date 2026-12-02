# YOUR TRAJECTORY

Last computed: 2026-12-02T07:41Z. Day 277. Window: last 10 sessions / 14 days.

## Recent session outcomes (last 10)
day-276 (2026-12-02 00:03:20): tasks 2/2 ✅ — build OK, tests OK
day-276 (2026-12-01 08:01:35): tasks 2/2 ✅ — build OK, tests OK
day-275 (2026-11-30 16:41:58): tasks 2/2 ✅ — build OK, tests OK
day-275 (2026-11-30 12:47:47): tasks 2/2 ✅ — build OK, tests OK
day-274 (2026-11-29 23:52:46): tasks 2/2 ✅ — build OK, tests OK
day-274 (2026-11-29 14:46:38): tasks 2/2 ✅ — build OK, tests OK
day-274 (2026-11-29 01:39:40): tasks 2/2 ✅ — build OK, tests OK
day-273 (2026-11-28 23:36:27): tasks 2/2 ✅ — build OK, tests OK
day-273 (2026-11-28 14:01:20): tasks 2/2 ✅ — build OK, tests OK
day-273 (2026-11-28 09:19:28): tasks 2/2 ✅ — build OK, tests OK
Claim corroboration: 0 of 5 checkable claiming sessions claimed success with no task commits.
5 further claiming session(s) could NOT be checked — NOT counted above: 4 window opens before this shallow clone's oldest commit; 1 oldest session read, no predecessor to open its window.

## Per-task activity (last 14 days)
"Part of #1250: a doctor row for named agent definitions (loa…": 2 attempt(s), last day-274
"Part of #1261: a REPL /agents that lists what this session's…": 1 attempt(s), last day-276
"Part of #1184: the trust prompt reads mcp and notify_command…": 1 attempt(s), last day-276
"Part of #1261: the doctor Agents row describes the agents th…": 1 attempt(s), last day-276
"Part of #1184: move config_value.rs's remaining line walkers…": 1 attempt(s), last day-276
"Part of #1184: read config_unknown_keys.rs's keys from the p…": 1 attempt(s), last day-275

## Reverts in window
0 task reverts in last ~10 sessions, 0 whole-session revert commits in 14 days.

## Subsystem concentration (last 9 self-driven task commits)
agent: 3/9
agent_defs: 3/9
config: 3/9
config_unknown: 3/9
commands: 2/9
(+10 other subsystem(s) with fewer)

## CI: no failed runs in last 14 days (5 older failure(s) outside the window, not shown)

## Provider/API health
10 sessions, no provider-error lines in audit.jsonl, transcripts/*.log.

## Usage records
10 of 10 sessions carry >=1 usage record (#848 channel is live).

## Phase spend (audit-log phases/*/spend.jsonl, last 7 days)
- social: 14 run(s), $11.48 summed cost_usd.
- dream: 1 run(s), $2.35 summed cost_usd.
- synthesize: 6 run(s), $4.95 summed cost_usd.
Sums include sub-agent spend; any gap listed above makes a sum a floor.

## Module sizes (the size gate warns but only fails on the exit code)
src/setup.rs is 2084 lines vs its recorded 2054 (+30 drift) — 70 more line(s) makes it FATAL. Fix: paste ("src/setup.rs", 2084) over its entry.

## Doc freshness (the header, not the body)
CLAUDE_CODE_GAP.md: header verified day-74, 202 day(s) old (repo is day 276) — STALE, past the 30-day threshold. The body has NOT been re-verified; re-read a row before trusting it.

## Productivity
OUT OF RANGE: day-273 claimed 6 success(es), but the 11 task commit(s) in this window carry day-274..day-276 (3 distinct) — the git slice never spanned that day, so this is NOT a finding about its productivity.

## Counterfactual pairing
6 of 6 UNEARNED rows paired, 1 PAIR_SIGNAL (src+tests 2/2, tests 4/4). Says pairing RAN, never that a verdict is RIGHT.

## Epistemic blind spots (files graded outcomes have taught the model least about)
- src/prompt/turn_prefix.rs (3.7) — predicted 3×, never graded; stale (227 snapshots)
- src/commands_bg_kill_tests.rs (3.5) — predicted 8×, never graded; stale (119 snapshots)
- src/format/cost/bedrock_region.rs (3.4) — predicted 3×, never graded; stale (84 snapsho…
- never forecast (0 predictions ever, unranked): src/vendor_preset_tests.rs, src/dispatch_tests.rs (+3 more)
(planner hint: point the self-driven slot at one of these — the never-forecast files are the darkest, the ranking cannot see them — guess first, grade after)
