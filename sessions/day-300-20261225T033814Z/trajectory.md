# YOUR TRAJECTORY

Last computed: 2026-12-25T01:54Z. Day 300. Window: last 10 sessions / 14 days.

## Recent session outcomes (last 10)
day-299 (2026-12-25 01:23:05): tasks 2/2 ✅ — build OK, tests OK
day-299 (2026-12-24 23:17:52): tasks 1/1 ✅ — build OK, tests OK
day-299 (2026-12-24 12:55:08): tasks 2/2 ✅ — build OK, tests OK
day-299 (2026-12-24 09:09:23): tasks 2/2 ✅ — build OK, tests OK
day-299 (2026-12-24 06:42:04): tasks 2/2 ✅ — build OK, tests OK
day-299 (2026-12-24 04:10:00): tasks 2/2 ✅ — build OK, tests OK
day-298 (2026-12-24 01:25:40): tasks 2/2 ✅ — build OK, tests OK
day-298 (2026-12-23 23:02:33): tasks 2/2 ✅ — build OK, tests OK
day-298 (2026-12-23 17:28:50): tasks 2/2 ✅ — build OK, tests OK
day-298 (2026-12-23 15:37:51): tasks 2/2 ✅ — build OK, tests OK
Claim corroboration: 0 of 5 checkable claiming sessions claimed success with no task commits.
5 further claiming session(s) could NOT be checked — NOT counted above: 4 window opens before this shallow clone's oldest commit; 1 oldest session read, no predecessor to open its window.

## Per-task activity (last 14 days)
"/config set notify_osc takes effect in the running session (…": 1 attempt(s), last day-299
"Say so when a thinking level is asked and the provider arm s…": 1 attempt(s), last day-299
"Final check before "done" in non-interactive runs: one cappe…": 1 attempt(s), last day-299
"Record the thinking ask at /think and /config set thinking, …": 1 attempt(s), last day-299
"Send an OSC 9 desktop notification when yoyo waits for the u…": 1 attempt(s), last day-299
"Print the OpenRouter "thinking: off asked" note on /provider…": 1 attempt(s), last day-299

## Reverts in window
0 task reverts in last ~10 sessions, 0 whole-session revert commits in 14 days.

## Subsystem concentration (last 9 self-driven task commits)
agent: 6/9
thinking: 4/9
cli: 3/9
config: 3/9
prompt: 3/9
(+9 other subsystem(s) with fewer)
⚠️ agent took 6 of the last 9 self-driven diffs — send this session's self-driven slot to a different subsystem; file the in-zone idea instead.

## Recurring CI errors (failed runs, last 14 days) (4 older failure(s) outside the window, not shown)
CI has gone green since (last <1d ago): every failure below predates it. Not proof the causes are fixed — a flaky test passes sometimes — only that CI is not red on these patterns now.
[1×, last 5d ago] thread 'yes_answer_asks_once_and_writes_once' (62440) panicked at tests/common/p
[1×, last 5d ago] test result: failed. 2 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; 
[1×, last 5d ago] ^[[1m^[[91merror^[[0m: test failed, to rerun pass `--test repl_file_confirm_pty`
[1×, last 5d ago] ##[error]process completed with exit code 101.

## Provider/API health
10 sessions, 3 provider error hit(s) in audit.jsonl, transcripts/*.log. 0 session(s) ended on a terminal give-up — every hit above was retried (survived, not died). (7 prose-shaped line(s) rejected)

## Usage records
10 of 10 sessions carry >=1 usage record (#848 channel is live).

## Phase spend (audit-log phases/*/spend.jsonl, last 7 days)
- social: 23 run(s), $16.34 summed cost_usd.
- dream: 1 run(s), $1.64 summed cost_usd.
- synthesize: 7 run(s), $5.56 summed cost_usd.
Sums include sub-agent spend; any gap listed above makes a sum a floor.

## Module sizes (the size gate warns but only fails on the exit code)
src/commands.rs is 2336 lines vs its recorded 2237 (+99 drift) — 1 more line(s) makes it FATAL. Fix: paste ("src/commands.rs", 2336) over its entry.

## Doc freshness (the header, not the body)
CLAUDE_CODE_GAP.md: header verified day-293, 6 day(s) old (repo is day 299) — inside the 30-day threshold.

## Productivity
OUT OF RANGE: day-298 claimed 8 success(es), but the 9 task commit(s) in this window carry day-299 — the git slice never spanned that day, so this is NOT a finding about its productivity.

## Counterfactual pairing
6 of 6 UNEARNED rows paired, 1 PAIR_SIGNAL (src+tests 2/2, tests 4/4). Says pairing RAN, never that a verdict is RIGHT.

## Epistemic blind spots (files graded outcomes have taught the model least about)
- src/prompt/turn_prefix.rs (3.8) — predicted 3×, never graded; stale (315 snapshots)
- src/commands_bg_kill_tests.rs (3.7) — predicted 8×, never graded; stale (207 snapshots)
- src/format/cost/bedrock_region.rs (3.7) — predicted 3×, never graded; stale (172 snapsh…
- never forecast (0 predictions ever, unranked): src/hooks_stderr_capture.rs, src/prompt_banner.rs (+3 more)
(planner hint: point the self-driven slot at one of these — the never-forecast files are the darkest, the ranking cannot see them — guess first, grade after)
