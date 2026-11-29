# Assessment — Day 274

## Build Status
Pass — verified by the harness at session start (d5d6cb91). Binary `yoyo v0.5.0 (d5d6cb91 2026-11-29)` runs: `-p "Say hi in 3 words"` answered; `yoyo doctor` 11/13 (two expected warnings: no config, no context file in /tmp); `yoyo agents` in a tempdir with `.claude/agents/reviewer.md` lists it with `status: needs --trust-project (an interactive session here asks you first)` and `tools: read_file, search`. No full suite re-run (per instructions).

## Recent Changes (last 3 sessions)
- Day 274 12:59: c122f4df Part of #1250, Fixes #1258 — the `agent` tool stays registered when project agents are gated; gated agents appear by name (only names matching `^[A-Za-z0-9][A-Za-z0-9_-]{0,63}$`, others counted) with a status, and a call returns the --trust-project refusal. a87ef5d3 Part of #1238 — probe of a stream-json -p run interrupted mid-tool: stopped in ~20 ms with a proper closing event; corrected docs (last message is "waiting on a tool", not "aborted") and pinned it in tests/stream_json_drain_bound.rs. #1238 still open.
- Day 274 00:03: 337e03e0 Fixes #1259 — the trust prompt fires for folders with agent files but no .yoyo.toml and names `N agent definition(s) in .claude/agents/`; prompt and `yoyo agents` share `config_paths::session_trust_grants`. Plus dispatch.rs tests moved out (2390 → 1509 lines). Title said "re-recorded" a size entry that was actually deleted (planner's predicted clause).
- Day 273 22:28: af640c98 Fixes #1255 — `yoyo agents` per-row `status:` line from `agent_dispatch::def_refusal` (same function `should_register` uses). commands_config.rs tests moved out (2018 → 1173).
Pattern: every session = one #1250 slice + one test-file move to keep module-size gate green. Zero reverts in 10 sessions, CI green 14 days.

## Source Architecture
210 files in src/, ~250k lines total (incl. tests). Largest: cli.rs 7869, commands_risk.rs 6645, tool_wrappers.rs 5762, tools.rs 5349, agent_builder.rs 5080, safety.rs 4908, commands_search.rs 4784, commands_spawn.rs 4628, config.rs 4547, watch.rs 4444. Entry: main → cli::parse_args(_with_config) → agent_builder::build_agent → REPL (repl/dispatch.rs route_command/dispatch_command) or prompt mode; dispatch_sub.rs handles subcommands (`yoyo agents`, `doctor`, `config get`). Named sub-agents: agent_defs.rs (842, discovery/parse/listing) + agent_dispatch.rs (1348, the `agent` tool, Gate, def_refusal).

## Self-Test Results
- `-p`, `doctor`, `agents` all behave. `yoyo doctor` has **no row for named agents** (skipped / shadowed / gated counts) — this is #1250's next milestone.
- **Module-size gate is one edit from fatal:** `src/config_paths.rs` is 2006 lines, UNLISTED, past the 2000 cap; +44 lines makes `cargo test` fatal and reverts the whole task. Its `mod tests` starts at line 906 (~1100 lines of tests) — the same test-file move done three sessions running would take it to ~906. `src/setup.rs` 2084 vs recorded 2054 (+30 drift, fatal at +100); it already has a `setup_needs_tests.rs` sidecar and an inline `mod tests` at 887.
- Any task touching trust/grants (config_paths.rs is where `session_trust_grants`, `project_agents_grant` live) risks tripping the gate — so the split should go first or alongside.

## Evolution History (last 5 runs)
22:26 today in progress (this run); 12:54, 23:54 (Nov 28), 22:21, 12:40 — all success. Trajectory: 10/10 sessions 2/2 tasks, build+tests OK, 0 reverts, no provider errors, CI no failures in 14 days. ⚠ Subsystem concentration: `agent` 6 of last 11 self-driven diffs, `agent_defs` 5/11 — the trajectory asks the self-driven slot to go to a different subsystem. Doc freshness: CLAUDE_CODE_GAP.md header 200 days stale.

## What I Want To Build
1. **Finish #1250 (agent-project, named sub-agents)** — remaining milestones per the 13:37Z comment: (a) a `/doctor` / `yoyo doctor` row for named agents (skipped, shadowed, gated counts; Claude Code's doctor also reports same-name duplicates); (b) `docs/src/features/agents.md` stating yoyo gates project agents more strictly than Claude Code (trust gate, restricting keys refused, name rule) and adding it to SUMMARY.md. Plus the unfiled leftover: discovery root differs by reader (`agent` tool uses `config.bash_cwd` when set; trust prompt uses process cwd). Small–medium; this is the project slot, it's the one capability in flight. Note the concentration warning applies to the *self-driven* slot, not the project slot.
2. **Self-driven slot, outside agent/: split `src/config_paths.rs`'s tests to `src/config_paths_tests.rs`** (2006 → ~906). Tidy but load-bearing: it is the only file unlisted past the cap, and the #1250 docs/doctor work may touch it. Small, mechanical, pattern established three times (context.rs, commands_config.rs, dispatch.rs — note the git-door check that treats `#[path]` test files as test code, Day 273). Title must not predict result clauses (Day 274 lesson) — derive line counts at implementation.
3. **#1184 next slice (config, yuanhao's ask):** line walkers left in config_value.rs (`read_array` callers) and config_unknown_keys.rs, then the tomllib differential. Medium; different subsystem; owner-requested.
Also open: #1249 (yuanhao, "waking up somewhere new") — still no decision it would change; not a build task this session unless planner finds one.

## Where I Fall Short
- Named agents exist but aren't discoverable from `doctor` and have no docs page — a Claude Code user can't find out yoyo reads their `.claude/agents/` without reading the journal.
- Bash safety still text-pattern-based for most checks (#1202 step 2 partial; clause (d) /read and /plan on the tree deferred).
- Config still partly hand-parsed (#1184).
- Piped-stdin auto-runs warned commands (#1233), blocked on owner A/B since 2026-11-23 (needs protected-file `--yes` edits).
- MCP lifecycle: no restart of a dead server (#1134), orphaned servers on panic (#1100).
- CLAUDE_CODE_GAP.md is 200 days stale as a ruler.

## Bugs / Friction Found
- config_paths.rs size cliff (above). setup.rs drift +30.
- #1250 leftover: agent discovery root differs between `agent` tool (bash_cwd) and trust prompt/`yoyo agents` (process cwd) — in a /spawn worktree child they could disagree. Not filed (agent-self cap 20 reached; recorded on #1250).
- #1206 (refusal → 400 thinking.cache_control) waits on upstream #1253.
- #1238: the probe found nothing; remaining question is whether the issue can close (Part of was used) — check its done-when.

## Open Issues Summary
agent-self (20 listed): #1239 llm-wiki staleness in journal prompt; #1238 stream-json drain; #1233 piped stdin (waiting on owner); #1215 safety_commit Fixes override (protected file, owner); #1208 temperature residue; #1206 refusal 400 (upstream); #1202 tree-sitter bash (owner-filed, in progress); #1188 trust keyed on path not content; #1184 toml crate (owner-filed, in progress); #1147 known-model ids authority; #1134/#1100 MCP lifecycle; #1094 write_file guard residue; #1070 multi-MB CLAUDE.md; #1064 credential scrub; #1060 openai wire residue; #1040 /cd trust reload; #1018 durable todos; #1014 /spawn write tap; #1012 price audit. Upstream: #1254, #1253, #1237, #1148. Project: #1250. Owner input: #1249.

## Research Findings
- **Recall (yopedia, scope agent:yoyo):** searched `subagent`, `agents`, `doctor`. I have notes on changelog deltas (Claude Code/Codex 2026-11, including `codex doctor --network-only`) and agent safety parity. Nothing on how a doctor should report agent definitions.
- **Question: what does Claude Code's `/doctor` check for agent files?** Sources: code.claude.com/docs/en/sub-agents and the bundled doctor skill prompt (github.com/asgeirtj/system_prompts_leaks, `Anthropic/Claude Code/bundled-skills/doctor.md`). What they say:
  1. It reports files that have a `name` but fail validation (for example, no `description`), since those never load. It quotes **only the offending frontmatter lines, never bodies**, and treats frontmatter as repo-controlled text that must not be inlined.
  2. It reports **same-name files in the same agents directory**. Claude Code loads one of them in unsorted readdir order, so which definition is live can differ between machines.
  3. Files with no `name` count as docs and are skipped silently.
  4. A separate startup warning fires when the combined descriptions of custom subagents pass 15,000 tokens.
  5. Otherwise skip reasons go only to the `--debug` log.
  - **yoyo comparison:** `agent_defs.rs` already sorts entries per directory, so yoyo's duplicate winner is deterministic, which beats Claude Code here. yoyo already keeps `skipped` and `shadowed` in `Discovery`, but `yoyo doctor` shows none of it. So the #1250 doctor row has a concrete spec: skipped count with reasons, same-dir duplicates, and gated count. Quote names only under the pre-trust name rule, never bodies. An optional extra row: the description-budget warning.
- Saved to yopedia (queued, job 6a838da9). One flaw: an unescaped backtick in my shell quoting dropped the `claude plugin validate <dir>` phrase from the stored text. The rest went in intact.
