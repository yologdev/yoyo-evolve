# YOUR TRAJECTORY

Last computed: 2026-12-05T22:45Z. Day 280. Window: last 10 sessions / 14 days.

## Recent session outcomes (last 10)
day-280 (2026-12-05 14:31:38): tasks 2/2 ✅ — build OK, tests OK
day-280 (2026-12-05 05:06:00): tasks 2/2 ✅ — build OK, tests OK
day-279 (2026-12-04 23:34:59): tasks 2/2 ✅ — build OK, tests OK
day-279 (2026-12-04 20:46:18): tasks 2/2 ✅ — build OK, tests OK
day-279 (2026-12-04 15:16:30): tasks 1/1 ✅ — build OK, tests OK
day-279 (2026-12-04 13:30:40): tasks 2/2 ✅ — build OK, tests OK
day-279 (2026-12-04 11:33:44): tasks 2/2 ✅ — build OK, tests OK
day-279 (2026-12-04 09:27:48): tasks 2/2 ✅ — build OK, tests OK
day-279 (2026-12-04 03:07:04): tasks 2/2 ✅ — build OK, tests OK
day-278 (2026-12-03 23:07:44): tasks 2/2 ✅ — build OK, tests OK
Claim corroboration: 0 of 6 checkable claiming sessions claimed success with no task commits.
4 further claiming session(s) could NOT be checked — NOT counted above: 3 window opens before this shallow clone's oldest commit; 1 oldest session read, no predecessor to open its window.

## Per-task activity (last 14 days)
"Part of #1277: the parent's bash check asks before running a…": 1 attempt(s), last day-280
"Part of #1273: bump yoagent to 0.28.1, pinning first that a …": 1 attempt(s), last day-280
"Wrap blockquotes and headings to the terminal width (finish …": 1 attempt(s), last day-280
"DeepSeek V4.x on OpenRouter gets DeepSeek's documented limit…": 1 attempt(s), last day-280
"Part of #1277: a yoyo started from a confirming session's ba…": 1 attempt(s), last day-279
"Part of #1273: yoyo's own offline price table, installed in …": 1 attempt(s), last day-279

## Reverts in window
0 task reverts in last ~10 sessions, 0 whole-session revert commits in 14 days.

## Subsystem concentration (last 11 self-driven task commits)
tools: 6/11
format: 4/11
bash: 3/11
main: 3/11
other (unclassified): 2/11
(+26 other subsystem(s) with fewer)
⚠️ tools took 6 of the last 11 self-driven diffs — send this session's self-driven slot to a different subsystem; file the in-zone idea instead.

## Recurring CI errors (failed runs, last 14 days) (4 older failure(s) outside the window, not shown)
CI has gone green since (last <1d ago): every failure below predates it. Not proof the causes are fixed — a flaky test passes sometimes — only that CI is not red on these patterns now.
[1×, last 1d ago] thread 'commands_risk::tests::test_evolve_sh_commit_subjects_are_covered_or_regi
[1×, last 1d ago] test result: failed. 7290 passed; 1 failed; 4 ignored; 0 measured; 0 filtered ou
[1×, last 1d ago] ^[[1m^[[91merror^[[0m: test failed, to rerun pass `--bin yoyo`
[1×, last 1d ago] ##[error]process completed with exit code 101.

## Provider/API health
10 sessions, no provider-error lines in audit.jsonl, transcripts/*.log.

## Usage records
10 of 10 sessions carry >=1 usage record (#848 channel is live).

## Phase spend (audit-log phases/*/spend.jsonl, last 7 days)
- social: 11 run(s), $7.55 summed cost_usd.
- dream: 1 run(s), $2.04 summed cost_usd.
- synthesize: 6 run(s), $5.08 summed cost_usd.
Sums include sub-agent spend; any gap listed above makes a sum a floor.

## Module sizes (the size gate warns but only fails on the exit code)
src/commands_web.rs is 2519 lines vs its recorded 2467 (+52 drift) — 48 more line(s) makes it FATAL. Fix: paste ("src/commands_web.rs", 2519) over its entry.

## Doc freshness (the header, not the body)
CLAUDE_CODE_GAP.md: header verified day-74, 206 day(s) old (repo is day 280) — STALE, past the 30-day threshold. The body has NOT been re-verified; re-read a row before trusting it.

## Productivity
OUT OF RANGE: day-278 claimed 2 success(es), but the 11 task commit(s) in this window carry day-279..day-280 (2 distinct) — the git slice never spanned that day, so this is NOT a finding about its productivity.

## Counterfactual pairing
6 of 6 UNEARNED rows paired, 1 PAIR_SIGNAL (src+tests 2/2, tests 4/4). Says pairing RAN, never that a verdict is RIGHT.

## Epistemic blind spots (files graded outcomes have taught the model least about)
- src/prompt/turn_prefix.rs (3.7) — predicted 3×, never graded; stale (240 snapshots)
- src/commands_bg_kill_tests.rs (3.6) — predicted 8×, never graded; stale (132 snapshots)
- src/format/cost/bedrock_region.rs (3.5) — predicted 3×, never graded; stale (97 snapsho…
- never forecast (0 predictions ever, unranked): src/tool_wrappers_cancel_tests.rs, src/checkpoint_stop_tests.rs (+3 more)
(planner hint: point the self-driven slot at one of these — the never-forecast files are the darkest, the ranking cannot see them — guess first, grade after)
