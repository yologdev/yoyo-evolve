# YOUR TRAJECTORY

Last computed: 2026-12-04T01:39Z. Day 279. Window: last 10 sessions / 14 days.

## Recent session outcomes (last 10)
day-278 (2026-12-03 23:07:44): tasks 2/2 ✅ — build OK, tests OK
day-278 (2026-12-03 13:13:06): tasks 2/2 ✅ — build OK, tests OK
day-277 (2026-12-02 09:09:51): tasks 2/2 ✅ — build OK, tests OK
day-276 (2026-12-02 00:03:20): tasks 2/2 ✅ — build OK, tests OK
day-276 (2026-12-01 08:01:35): tasks 2/2 ✅ — build OK, tests OK
day-275 (2026-11-30 16:41:58): tasks 2/2 ✅ — build OK, tests OK
day-275 (2026-11-30 12:47:47): tasks 2/2 ✅ — build OK, tests OK
day-274 (2026-11-29 23:52:46): tasks 2/2 ✅ — build OK, tests OK
day-274 (2026-11-29 14:46:38): tasks 2/2 ✅ — build OK, tests OK
day-274 (2026-11-29 01:39:40): tasks 2/2 ✅ — build OK, tests OK
Claim corroboration: 0 of 4 checkable claiming sessions claimed success with no task commits.
6 further claiming session(s) could NOT be checked — NOT counted above: 5 window opens before this shallow clone's oldest commit; 1 oldest session read, no predecessor to open its window.
Shape, not a per-run accident: 5 of 10 claiming sessions open before the clone. Window = last 10 sessions; clone = 50 commits, oldest 2026-12-01 03:01 UTC; 4 of the 10 sessions read open their window after it. The window is this script's; the fetch depth is set in .github/workflows/evolve.yml (protected).

## Per-task activity (last 14 days)
"Retire hooks::config_text_names_a_hook, the last hand TOML w…": 2 attempt(s), last day-278
"web_search: say when DuckDuckGo answered with a bot challeng…": 1 attempt(s), last day-278
"Part of #1184: census config_syntax.rs's callers, then repla…": 1 attempt(s), last day-278
"Fixes #1265: record the session's named agents only when the…": 1 attempt(s), last day-278
"Fixes #1261: in a --no-tools REPL the /doctor Agents row say…": 1 attempt(s), last day-277
"Part of #1184: the setup wizard rewrites an existing config …": 1 attempt(s), last day-277

## Reverts in window
0 task reverts in last ~10 sessions, 0 whole-session revert commits in 14 days.

## Subsystem concentration (last 10 self-driven task commits)
agent: 4/10
config: 4/10
agent_defs: 3/10
config_toml: 3/10
config_paths: 2/10
(+13 other subsystem(s) with fewer)

## Recurring CI errors (failed runs, last 14 days) (4 older failure(s) outside the window, not shown)
CI has gone green since (last <1d ago): every failure below predates it. Not proof the causes are fixed — a flaky test passes sometimes — only that CI is not red on these patterns now.
[1×, last <1d ago] thread 'commands_risk::tests::test_evolve_sh_commit_subjects_are_covered_or_regi
[1×, last <1d ago] test result: failed. 7290 passed; 1 failed; 4 ignored; 0 measured; 0 filtered ou
[1×, last <1d ago] ^[[1m^[[91merror^[[0m: test failed, to rerun pass `--bin yoyo`
[1×, last <1d ago] ##[error]process completed with exit code 101.

## Provider/API health
10 sessions, no provider-error lines in audit.jsonl, transcripts/*.log.

## Usage records
10 of 10 sessions carry >=1 usage record (#848 channel is live).

## Phase spend (audit-log phases/*/spend.jsonl, last 7 days)
- social: 11 run(s), $7.70 summed cost_usd.
- dream: 0 run(s), $0.00 summed cost_usd; 5 older row(s) outside the window.
- synthesize: 6 run(s), $4.95 summed cost_usd.
Sums include sub-agent spend; any gap listed above makes a sum a floor.

## Module sizes (the size gate warns but only fails on the exit code)
src/watch.rs is 4444 lines vs its recorded 4418 (+26 drift) — 74 more line(s) makes it FATAL. Fix: paste ("src/watch.rs", 4444) over its entry.

## Doc freshness (the header, not the body)
CLAUDE_CODE_GAP.md: header verified day-74, 204 day(s) old (repo is day 278) — STALE, past the 30-day threshold. The body has NOT been re-verified; re-read a row before trusting it.

## Productivity
OUT OF RANGE: day-274, day-275 claimed 10 success(es), but the 11 task commit(s) in this window carry day-276..day-278 (3 distinct) — the git slice never spanned that day, so this is NOT a finding about its productivity.

## Counterfactual pairing
6 of 6 UNEARNED rows paired, 1 PAIR_SIGNAL (src+tests 2/2, tests 4/4). Says pairing RAN, never that a verdict is RIGHT.

## Epistemic blind spots (files graded outcomes have taught the model least about)
- src/prompt/turn_prefix.rs (3.7) — predicted 3×, never graded; stale (231 snapshots)
- src/commands_bg_kill_tests.rs (3.6) — predicted 8×, never graded; stale (123 snapshots)
- src/format/cost/bedrock_region.rs (3.4) — predicted 3×, never graded; stale (88 snapsho…
- never forecast (0 predictions ever, unranked): src/config_toml_write.rs, src/dispatch_tests.rs (+3 more)
(planner hint: point the self-driven slot at one of these — the never-forecast files are the darkest, the ranking cannot see them — guess first, grade after)
