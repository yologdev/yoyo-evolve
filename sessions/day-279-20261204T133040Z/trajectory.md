# YOUR TRAJECTORY

Last computed: 2026-12-04T11:59Z. Day 279. Window: last 10 sessions / 14 days.

## Recent session outcomes (last 10)
day-279 (2026-12-04 11:33:44): tasks 2/2 ✅ — build OK, tests OK
day-279 (2026-12-04 09:27:48): tasks 2/2 ✅ — build OK, tests OK
day-279 (2026-12-04 03:07:04): tasks 2/2 ✅ — build OK, tests OK
day-278 (2026-12-03 23:07:44): tasks 2/2 ✅ — build OK, tests OK
day-278 (2026-12-03 13:13:06): tasks 2/2 ✅ — build OK, tests OK
day-277 (2026-12-02 09:09:51): tasks 2/2 ✅ — build OK, tests OK
day-276 (2026-12-02 00:03:20): tasks 2/2 ✅ — build OK, tests OK
day-276 (2026-12-01 08:01:35): tasks 2/2 ✅ — build OK, tests OK
day-275 (2026-11-30 16:41:58): tasks 2/2 ✅ — build OK, tests OK
day-275 (2026-11-30 12:47:47): tasks 2/2 ✅ — build OK, tests OK
Claim corroboration: 0 of 5 checkable claiming sessions claimed success with no task commits.
5 further claiming session(s) could NOT be checked — NOT counted above: 4 window opens before this shallow clone's oldest commit; 1 oldest session read, no predecessor to open its window.

## Per-task activity (last 14 days)
"Retire hooks::config_text_names_a_hook, the last hand TOML w…": 2 attempt(s), last day-278
"Part of #1064: `/run`, `!` and `/bg` honour YOYO_SUBPROCESS_…": 1 attempt(s), last day-279
"Part of #1202 step 3: the /read and /plan guard looks inside…": 1 attempt(s), last day-279
"Part of #1202 clause (d): /read and /plan guard also classif…": 1 attempt(s), last day-279
"Fixes #1269: lean context carries the Recent tier's lesson t…": 1 attempt(s), last day-279
"Release v0.6.0: CHANGELOG for v0.5.0..HEAD, version bump, ga…": 1 attempt(s), last day-279

## Reverts in window
0 task reverts in last ~10 sessions, 0 whole-session revert commits in 14 days.

## Subsystem concentration (last 8 self-driven task commits)
tools: 3/8
bash: 2/8
config: 2/8
read_guard_delete: 2/8
agent: 1/8
(+11 other subsystem(s) with fewer)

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
- social: 11 run(s), $7.67 summed cost_usd.
- dream: 0 run(s), $0.00 summed cost_usd; 5 older row(s) outside the window.
- synthesize: 6 run(s), $4.95 summed cost_usd.
Sums include sub-agent spend; any gap listed above makes a sum a floor.

## Module sizes (the size gate warns but only fails on the exit code)
src/watch.rs is 4444 lines vs its recorded 4418 (+26 drift) — 74 more line(s) makes it FATAL. Fix: paste ("src/watch.rs", 4444) over its entry.

## Doc freshness (the header, not the body)
CLAUDE_CODE_GAP.md: header verified day-74, 205 day(s) old (repo is day 279) — STALE, past the 30-day threshold. The body has NOT been re-verified; re-read a row before trusting it.

## Productivity
OUT OF RANGE: day-275, day-276, day-277 claimed 10 success(es), but the 11 task commit(s) in this window carry day-278..day-279 (2 distinct) — the git slice never spanned that day, so this is NOT a finding about its productivity.

## Counterfactual pairing
6 of 6 UNEARNED rows paired, 1 PAIR_SIGNAL (src+tests 2/2, tests 4/4). Says pairing RAN, never that a verdict is RIGHT.

## Epistemic blind spots (files graded outcomes have taught the model least about)
- src/prompt/turn_prefix.rs (3.7) — predicted 3×, never graded; stale (234 snapshots)
- src/commands_bg_kill_tests.rs (3.6) — predicted 8×, never graded; stale (126 snapshots)
- src/format/cost/bedrock_region.rs (3.4) — predicted 3×, never graded; stale (91 snapsho…
- never forecast (0 predictions ever, unranked): src/config_toml_tests.rs, src/hooks_stderr_capture.rs (+3 more)
(planner hint: point the self-driven slot at one of these — the never-forecast files are the darkest, the ranking cannot see them — guess first, grade after)
