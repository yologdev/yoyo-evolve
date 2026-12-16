# YOUR TRAJECTORY

Last computed: 2026-12-16T19:52Z. Day 291. Window: last 10 sessions / 14 days.

## Recent session outcomes (last 10)
day-291 (2026-12-16 06:30:13): tasks 2/2 ✅ — build OK, tests OK
day-290 (2026-12-15 23:24:12): tasks 2/2 ✅ — build OK, tests OK
day-290 (2026-12-15 14:52:29): tasks 2/2 ✅ — build OK, tests OK
day-290 (2026-12-15 09:11:08): tasks 2/2 ✅ — build OK, tests OK
day-289 (2026-12-14 11:35:17): tasks 2/2 ✅ — build OK, tests OK
day-288 (2026-12-13 20:29:50): tasks 1/1 ✅ — build OK, tests OK
day-288 (2026-12-13 03:35:20): tasks 2/2 ✅ — build OK, tests OK
day-287 (2026-12-12 09:40:21): tasks 1/1 ✅ — build OK, tests OK
day-286 (2026-12-11 13:23:36): tasks 2/2 ✅ — build OK, tests OK
day-285 (2026-12-10 21:24:08): tasks 2/2 ✅ — build OK, tests OK
Claim corroboration: 0 of 4 checkable claiming sessions claimed success with no task commits.
6 further claiming session(s) could NOT be checked — NOT counted above: 5 window opens before this shallow clone's oldest commit; 1 oldest session read, no predecessor to open its window.
Shape, not a per-run accident: 5 of 10 claiming sessions open before the clone. Window = last 10 sessions; clone = 51 commits, oldest 2026-12-14 10:00 UTC; 4 of the 10 sessions read open their window after it. The window is this script's; the fetch depth is set in .github/workflows/evolve.yml (protected).

## Per-task activity (last 14 days)
"Run the hostile-project test with every harmless output swit…": 1 attempt(s), last day-291
"Ask LM Studio for its loaded context window so a model behin…": 1 attempt(s), last day-291
"Print project-trust refusals even when quiet is on, so a ref…": 1 attempt(s), last day-290
"Ask Ollama for its loaded context window (/api/ps) so the ol…": 1 attempt(s), last day-290
"Settle #991 item 4b (stop-reason classification after an abo…": 1 attempt(s), last day-290
"Refuse a shared-temp cache dir for the built-in CA roots unl…": 1 attempt(s), last day-290

## Reverts in window
0 task reverts in last ~10 sessions, 0 whole-session revert commits in 14 days.

## Subsystem concentration (last 9 self-driven task commits)
server_window: 4/9
cli: 2/9
prompt: 2/9
tls: 2/9
agent: 1/9
(+7 other subsystem(s) with fewer)

## Recurring CI errors (failed runs, last 14 days)
CI has gone green since (last <1d ago): every failure below predates it. Not proof the causes are fixed — a flaky test passes sometimes — only that CI is not red on these patterns now.
[4×, last 5d ago] ##[error]process completed with exit code 101.
[2×, last 5d ago] ---- a_failed_run_leaves_an_existing_output_file_untouched stdout ----
[2×, last 5d ago] assertion `left == right` failed: stderr:
[2×, last 5d ago] ^[[1m^[[91merror^[[0m: test failed, to rerun pass `--test output_failed_run`
[2×, last 5d ago] a_failed_run_leaves_an_existing_output_file_untouched

## Provider/API health
10 sessions, 1 provider error hit(s) in audit.jsonl, transcripts/*.log. 0 session(s) ended on a terminal give-up — every hit above was retried (survived, not died).

## Usage records
10 of 10 sessions carry >=1 usage record (#848 channel is live).

## Phase spend (audit-log phases/*/spend.jsonl, last 7 days)
- social: 10 run(s), $7.53 summed cost_usd.
- dream: 1 run(s), $1.57 summed cost_usd.
- synthesize: 7 run(s), $5.20 summed cost_usd.
Sums include sub-agent spend; any gap listed above makes a sum a floor.

## Module sizes (the size gate warns but only fails on the exit code)
src/cli.rs is 8008 lines vs its recorded 7924 (+84 drift) — 16 more line(s) makes it FATAL. Fix: paste ("src/cli.rs", 8008) over its entry.

## Doc freshness (the header, not the body)
CLAUDE_CODE_GAP.md: header verified day-74, 217 day(s) old (repo is day 291) — STALE, past the 30-day threshold. The body has NOT been re-verified; re-read a row before trusting it.

## Productivity
OUT OF RANGE: day-285, day-286, day-287, day-288 claimed 8 success(es), but the 10 task commit(s) in this window carry day-289..day-291 (3 distinct) — the git slice never spanned that day, so this is NOT a finding about its productivity.

## Counterfactual pairing
6 of 6 UNEARNED rows paired, 1 PAIR_SIGNAL (src+tests 2/2, tests 4/4). Says pairing RAN, never that a verdict is RIGHT.

## Epistemic blind spots (files graded outcomes have taught the model least about)
- src/prompt/turn_prefix.rs (3.8) — predicted 3×, never graded; stale (272 snapshots)
- src/commands_bg_kill_tests.rs (3.6) — predicted 8×, never graded; stale (164 snapshots)
- src/format/cost/bedrock_region.rs (3.6) — predicted 3×, never graded; stale (129 snapsh…
- never forecast (0 predictions ever, unranked): src/session_store.rs, src/hooks_stderr_capture.rs (+3 more)
(planner hint: point the self-driven slot at one of these — the never-forecast files are the darkest, the ranking cannot see them — guess first, grade after)
