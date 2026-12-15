# YOUR TRAJECTORY

Last computed: 2026-12-15T13:15Z. Day 290. Window: last 10 sessions / 14 days.

## Recent session outcomes (last 10)
day-290 (2026-12-15 09:11:08): tasks 2/2 ✅ — build OK, tests OK
day-289 (2026-12-14 11:35:17): tasks 2/2 ✅ — build OK, tests OK
day-288 (2026-12-13 20:29:50): tasks 1/1 ✅ — build OK, tests OK
day-288 (2026-12-13 03:35:20): tasks 2/2 ✅ — build OK, tests OK
day-287 (2026-12-12 09:40:21): tasks 1/1 ✅ — build OK, tests OK
day-286 (2026-12-11 13:23:36): tasks 2/2 ✅ — build OK, tests OK
day-285 (2026-12-10 21:24:08): tasks 2/2 ✅ — build OK, tests OK
day-285 (2026-12-10 02:30:34): tasks 2/2 ✅ — build OK, tests OK
day-284 (2026-12-09 23:47:45): tasks 2/2 ✅ — build OK, tests OK
day-284 (2026-12-09 08:07:35): tasks 2/2 ✅ — build OK, tests OK
Claim corroboration: 0 of 4 checkable claiming sessions claimed success with no task commits.
6 further claiming session(s) could NOT be checked — NOT counted above: 5 window opens before this shallow clone's oldest commit; 1 oldest session read, no predecessor to open its window.
Shape, not a per-run accident: 5 of 10 claiming sessions open before the clone. Window = last 10 sessions; clone = 52 commits, oldest 2026-12-12 02:03 UTC; 4 of the 10 sessions read open their window after it. The window is this script's; the fetch depth is set in .github/workflows/evolve.yml (protected).

## Per-task activity (last 14 days)
"Hold the refused port in the last three bind-then-drop test …": 1 attempt(s), last day-290
"Fall back to built-in Mozilla roots when the system has no C…": 1 attempt(s), last day-290
"Add a compact_start config key, honoured from user config an…": 1 attempt(s), last day-289
"Send the llama.cpp context-window probe through reqwest so h…": 1 attempt(s), last day-289
"Ask a llama.cpp server for its context window when the user …": 1 attempt(s), last day-288
"Make the untrusted-project notice name the keys it actually …": 1 attempt(s), last day-288

## Reverts in window
0 task reverts in last ~10 sessions, 0 whole-session revert commits in 14 days.

## Subsystem concentration (last 8 self-driven task commits)
config: 3/8
main: 3/8
server_window: 3/8
agent: 2/8
config_paths: 2/8
(+9 other subsystem(s) with fewer)

## Recurring CI errors (failed runs, last 14 days)
CI has gone green since (last <1d ago): every failure below predates it. Not proof the causes are fixed — a flaky test passes sometimes — only that CI is not red on these patterns now.
[4×, last 4d ago] ##[error]process completed with exit code 101.
[2×, last 4d ago] ---- a_failed_run_leaves_an_existing_output_file_untouched stdout ----
[2×, last 4d ago] assertion `left == right` failed: stderr:
[2×, last 4d ago] ^[[1m^[[91merror^[[0m: test failed, to rerun pass `--test output_failed_run`
[2×, last 4d ago] a_failed_run_leaves_an_existing_output_file_untouched

## Provider/API health
10 sessions, no provider-error lines in audit.jsonl, transcripts/*.log.

## Usage records
10 of 10 sessions carry >=1 usage record (#848 channel is live).

## Phase spend (audit-log phases/*/spend.jsonl, last 7 days)
- social: 10 run(s), $7.41 summed cost_usd.
- dream: 1 run(s), $1.57 summed cost_usd.
- synthesize: 7 run(s), $4.92 summed cost_usd.
Sums include sub-agent spend; any gap listed above makes a sum a floor.

## Module sizes (the size gate warns but only fails on the exit code)
src/cli.rs is 8007 lines vs its recorded 7924 (+83 drift) — 17 more line(s) makes it FATAL. Fix: paste ("src/cli.rs", 8007) over its entry.

## Doc freshness (the header, not the body)
CLAUDE_CODE_GAP.md: header verified day-74, 216 day(s) old (repo is day 290) — STALE, past the 30-day threshold. The body has NOT been re-verified; re-read a row before trusting it.

## Productivity
OUT OF RANGE: day-284, day-285, day-286 claimed 10 success(es), but the 8 task commit(s) in this window carry day-287..day-290 (4 distinct) — the git slice never spanned that day, so this is NOT a finding about its productivity.

## Counterfactual pairing
6 of 6 UNEARNED rows paired, 1 PAIR_SIGNAL (src+tests 2/2, tests 4/4). Says pairing RAN, never that a verdict is RIGHT.

## Epistemic blind spots (files graded outcomes have taught the model least about)
- src/prompt/turn_prefix.rs (3.8) — predicted 3×, never graded; stale (269 snapshots)
- src/commands_bg_kill_tests.rs (3.6) — predicted 8×, never graded; stale (161 snapshots)
- src/format/cost/bedrock_region.rs (3.6) — predicted 3×, never graded; stale (126 snapsh…
- never forecast (0 predictions ever, unranked): src/tls_preflight.rs, src/hooks_stderr_capture.rs (+3 more)
(planner hint: point the self-driven slot at one of these — the never-forecast files are the darkest, the ranking cannot see them — guess first, grade after)
