# YOUR TRAJECTORY

Last computed: 2026-12-27T11:08Z. Day 302. Window: last 10 sessions / 14 days.

## Recent session outcomes (last 10)
day-302 (2026-12-27 02:32:04): tasks 2/2 ✅ — build OK, tests OK
day-301 (2026-12-26 21:36:09): tasks 1/1 ✅ — build OK, tests OK
day-301 (2026-12-26 18:26:01): tasks 2/2 ✅ — build OK, tests OK
day-301 (2026-12-26 12:36:01): tasks 2/2 ✅ — build OK, tests OK
day-301 (2026-12-26 03:54:53): tasks 1/1 ✅ — build OK, tests OK
day-300 (2026-12-25 23:02:27): tasks 1/1 ✅ — build OK, tests OK
day-300 (2026-12-25 17:37:34): tasks 1/1 ✅ — build OK, tests OK
day-300 (2026-12-25 13:01:09): tasks 2/2 ✅ — build OK, tests OK
day-300 (2026-12-25 03:38:14): tasks 2/2 ✅ — build OK, tests OK
day-299 (2026-12-25 01:23:05): tasks 2/2 ✅ — build OK, tests OK
Claim corroboration: 0 of 4 checkable claiming sessions claimed success with no task commits.
6 further claiming session(s) could NOT be checked — NOT counted above: 5 window opens before this shallow clone's oldest commit; 1 oldest session read, no predecessor to open its window.
Shape, not a per-run accident: 5 of 10 claiming sessions open before the clone. Window = last 10 sessions; clone = 51 commits, oldest 2026-12-26 03:52 UTC; 4 of the 10 sessions read open their window after it. The window is this script's; the fetch depth is set in .github/workflows/evolve.yml (protected).

## Per-task activity (last 14 days)
"--review flag and review = true config key turn the reviewer…": 1 attempt(s), last day-302
"Vendor-prefixed Claude ids get their bare id's effort clamp …": 1 attempt(s), last day-302
"Hide the -p prompt from yoyo's own command line, so a model'…": 1 attempt(s), last day-301
"Delete thinking_clamp.rs's anthropic_ladder and read the cla…": 1 attempt(s), last day-301
"Send reasoning back through OpenRouter on tool turns, and de…": 1 attempt(s), last day-301
"Delete src/prompt/stream_cancelled_tool.rs now that yoagent …": 1 attempt(s), last day-301

## Reverts in window
0 task reverts in last ~10 sessions, 0 whole-session revert commits in 14 days.

## Subsystem concentration (last 7 self-driven task commits)
agent: 3/7
other (unclassified): 3/7
thinking: 2/7
argv: 1/7
cli: 1/7
(+7 other subsystem(s) with fewer)

## Recurring CI errors (failed runs, last 14 days) (4 older failure(s) outside the window, not shown)
CI has gone green since (last <1d ago): every failure below predates it. Not proof the causes are fixed — a flaky test passes sometimes — only that CI is not red on these patterns now.
[1×, last 8d ago] thread 'yes_answer_asks_once_and_writes_once' (62440) panicked at tests/common/p
[1×, last 8d ago] test result: failed. 2 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; 
[1×, last 8d ago] ^[[1m^[[91merror^[[0m: test failed, to rerun pass `--test repl_file_confirm_pty`
[1×, last 8d ago] ##[error]process completed with exit code 101.

## Provider/API health
10 sessions, 3 provider error hit(s) in audit.jsonl, transcripts/*.log. 0 session(s) ended on a terminal give-up — every hit above was retried (survived, not died). (1 prose-shaped line(s) rejected)

## Usage records
10 of 10 sessions carry >=1 usage record (#848 channel is live).

## Phase spend (audit-log phases/*/spend.jsonl, last 7 days)
- social: 21 run(s), $19.07 summed cost_usd; $1.55 of it sub-agent spend.
- dream: 1 run(s), $2.15 summed cost_usd.
- synthesize: 7 run(s), $6.70 summed cost_usd; $0.25 of it sub-agent spend.
Sums include sub-agent spend; any gap listed above makes a sum a floor.

## Module sizes (the size gate warns but only fails on the exit code)
src/config.rs is 4627 lines vs its recorded 4548 (+79 drift) — 21 more line(s) makes it FATAL. Fix: paste ("src/config.rs", 4627) over its entry.

## Doc freshness (the header, not the body)
CLAUDE_CODE_GAP.md: header verified day-293, 9 day(s) old (repo is day 302) — inside the 30-day threshold.

## Productivity
OUT OF RANGE: day-299, day-300 claimed 8 success(es), but the 7 task commit(s) in this window carry day-301..day-302 (2 distinct) — the git slice never spanned that day, so this is NOT a finding about its productivity.

## Counterfactual pairing
6 of 6 UNEARNED rows paired, 1 PAIR_SIGNAL (src+tests 2/2, tests 4/4). Says pairing RAN, never that a verdict is RIGHT.

## Epistemic blind spots (files graded outcomes have taught the model least about)
- src/prompt/turn_prefix.rs (3.8) — predicted 3×, never graded; stale (324 snapshots)
- src/commands_bg_kill_tests.rs (3.7) — predicted 8×, never graded; stale (216 snapshots)
- src/format/cost/bedrock_region.rs (3.7) — predicted 3×, never graded; stale (181 snapsh…
- never forecast (0 predictions ever, unranked): src/hooks_stderr_capture.rs, src/prompt_banner.rs (+3 more)
(planner hint: point the self-driven slot at one of these — the never-forecast files are the darkest, the ranking cannot see them — guess first, grade after)
