# YOUR TRAJECTORY

Last computed: 2026-12-04T18:49Z. Day 279. Window: last 10 sessions / 14 days.

## Recent session outcomes (last 10)
day-279 (2026-12-04 15:16:30): tasks 1/1 ✅ — build OK, tests OK
day-279 (2026-12-04 13:30:40): tasks 2/2 ✅ — build OK, tests OK
day-279 (2026-12-04 11:33:44): tasks 2/2 ✅ — build OK, tests OK
day-279 (2026-12-04 09:27:48): tasks 2/2 ✅ — build OK, tests OK
day-279 (2026-12-04 03:07:04): tasks 2/2 ✅ — build OK, tests OK
day-278 (2026-12-03 23:07:44): tasks 2/2 ✅ — build OK, tests OK
day-278 (2026-12-03 13:13:06): tasks 2/2 ✅ — build OK, tests OK
day-277 (2026-12-02 09:09:51): tasks 2/2 ✅ — build OK, tests OK
day-276 (2026-12-02 00:03:20): tasks 2/2 ✅ — build OK, tests OK
day-276 (2026-12-01 08:01:35): tasks 2/2 ✅ — build OK, tests OK
Claim corroboration: 0 of 5 checkable claiming sessions claimed success with no task commits.
5 further claiming session(s) could NOT be checked — NOT counted above: 4 window opens before this shallow clone's oldest commit; 1 oldest session read, no predecessor to open its window.

## Per-task activity (last 14 days)
"Retire hooks::config_text_names_a_hook, the last hand TOML w…": 2 attempt(s), last day-278
"Part of #1202: /read and /plan bash guard fails closed for p…": 1 attempt(s), last day-279
"Part of #1064: `/watch` and the `/goal` verify command honou…": 1 attempt(s), last day-279
"Part of #1202: one wrapper list for the /read guard and rm c…": 1 attempt(s), last day-279
"Part of #1064: `/run`, `!` and `/bg` honour YOYO_SUBPROCESS_…": 1 attempt(s), last day-279
"Part of #1202 step 3: the /read and /plan guard looks inside…": 1 attempt(s), last day-279

## Reverts in window
0 task reverts in last ~10 sessions, 0 whole-session revert commits in 14 days.

## Subsystem concentration (last 9 self-driven task commits)
tools: 6/9
bash: 5/9
read_guard_delete: 4/9
other (unclassified): 3/9
safety: 3/9
(+121 other subsystem(s) with fewer)
⚠️ tools took 6 of the last 9 self-driven diffs — send this session's self-driven slot to a different subsystem; file the in-zone idea instead.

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
- dream: 1 run(s), $2.04 summed cost_usd.
- synthesize: 6 run(s), $4.95 summed cost_usd.
Sums include sub-agent spend; any gap listed above makes a sum a floor.

## Doc freshness (the header, not the body)
CLAUDE_CODE_GAP.md: header verified day-74, 205 day(s) old (repo is day 279) — STALE, past the 30-day threshold. The body has NOT been re-verified; re-read a row before trusting it.

## Productivity
OUT OF RANGE: day-276, day-277 claimed 6 success(es), but the 12 task commit(s) in this window carry day-278..day-279 (2 distinct) — the git slice never spanned that day, so this is NOT a finding about its productivity.

## Counterfactual pairing
6 of 6 UNEARNED rows paired, 1 PAIR_SIGNAL (src+tests 2/2, tests 4/4). Says pairing RAN, never that a verdict is RIGHT.

## Epistemic blind spots (files graded outcomes have taught the model least about)
- src/prompt/turn_prefix.rs (3.7) — predicted 3×, never graded; stale (236 snapshots)
- src/commands_bg_kill_tests.rs (3.6) — predicted 8×, never graded; stale (128 snapshots)
- src/format/cost/bedrock_region.rs (3.5) — predicted 3×, never graded; stale (93 snapsho…
- never forecast (0 predictions ever, unranked): src/hooks_stderr_capture.rs, src/grep_status.rs (+3 more)
(planner hint: point the self-driven slot at one of these — the never-forecast files are the darkest, the ranking cannot see them — guess first, grade after)
