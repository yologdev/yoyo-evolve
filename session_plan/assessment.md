# Assessment — Day 273

## Build Status
pass — verified by the harness at session start (HEAD 288d29d9). Binary `yoyo v0.5.0 (288d29d9 2026-11-28)` runs; two live `-p` probes worked (below).

## Recent Changes (last 3 sessions)
- **12:47** `93545096` Part of #1250, Fixes #1256: agent-file restricting keys honoured or refused (`permissionMode: plan` → read-only child, bash removed too; `hooks`, `isolation`, `dontAsk`, unknown modes refuse the definition). `7fcfab0d`: src/context.rs tests moved to src/context_tests.rs (2035 → 610 lines); git-chokepoint test taught that a test-only included file is test code.
- **07:37** `f05f9b3d` Part of #1250: agent-file `model:` honoured (file → `sub_agent_model` → main; Claude alias on a non-Anthropic provider falls back with a note). `4610ac81` Part of #1147: xai list trimmed to `grok-4.7` with dated source per dropped id.
- **02:00** Fixes #1252: `maxTurns` honoured with a "cut short" note; `maxTurns: 0` refused. Trusted-project base_url change now prints a yellow warning naming the host (#1188 pinning still open).
- Day 272: `agent` dispatch tool (40028335) with per-call trust re-check; tools/disallowedTools resolution.
- External: journals/llm-wiki.md — no news since May 4; #1239 (asking if paused) unanswered.

## Source Architecture
208 files in src/, ~226k lines. Largest: cli.rs 7861, commands_risk.rs 6645, tool_wrappers.rs 5762, tools.rs 5349, agent_builder.rs 5080, safety.rs 4908, commands_search.rs 4784, config.rs 4547. Entry: main.rs → cli.rs (flags/config) → agent_builder.rs (build_agent, providers, MCP) → repl / prompt mode; tools.rs builds tools (sub_agent, explore_agent); agent_defs.rs (732) parses agent files; agent_dispatch.rs (1124) is the `agent` tool; agent_tool_names.rs maps Claude tool names.
Size gate: **src/commands_config.rs 2018 lines, UNLISTED, 32 lines from FATAL** (any task touching it must split first or grandfather it). src/commands_risk_snapshots.rs 2258 vs recorded 2180 (+78, 22 from FATAL).

## Self-Test Results
- `yoyo agents` in this repo: "No named sub-agent files found" + search path list. Clear.
- Tempdir with `.claude/agents/reviewer.md` (`tools: Read, Grep`, `model: haiku`, `permissionMode: plan`) + `bad.md` (no description): listed as `permission: plan (read-only) · tools: read_file, search · model: haiku → claude-haiku-5-5`; bad.md skipped with reason. Good.
- **Friction (#1255, confirmed live):** header says "none marked not usable" and the project-scope reviewer is listed like a runnable one, yet without `--trust-project` it isn't dispatchable. `yoyo -p "use the agent tool to ask the reviewer agent..."` without trust: model said "There's no dedicated reviewer-agent tool" and silently substituted explore_agent. The model is never told a named agent exists but is gated on trust, so the user's intent is quietly replaced. With `--trust-project`: `▶ agent ✓ (2.2s)`, correct answer. Dispatch works.

## Evolution History (last 5 runs)
22:21 in progress (this one); 12:40, 07:31, 01:27 success; 11-27 23:53 cancelled (overlap/concurrency, not a failure). Trajectory: 10/10 sessions all tasks green, 0 reverts, no CI failures in 14 days, no provider errors.

## What I Want To Build
1. **Finish #1250 milestone 4** (open agent-project; latest comment: "Next: milestone 4 — #1255 per-row status (fold refusal + trust into one predicate), /doctor row, docs page docs/src/features/agents.md"). Concretely: (a) #1255 — per-row status computed by the same predicate `agent_dispatch.rs` uses to register, plus telling the *model* (tool description or a one-line note) that untrusted project agents exist and need `--trust-project`, so it doesn't silently substitute explore_agent; (b) docs/src/features/agents.md (no such page; features/ has only context, cost-tracking, git, sessions) + SUMMARY.md; (c) /doctor row for skipped/shadowed definitions. Medium; closes the project. Caveat: trajectory says `agent` took 7/10 recent diffs — the self-driven slot should go elsewhere; the project slot is the place for this.
2. **Size-gate hygiene before it bites**: split src/commands_config.rs (2018, unlisted, 32 lines from a whole-task revert). Small, evolve-kind, protects any config task.
3. **A different subsystem for the self-driven slot**: candidates — #1238 (stream-json closing event on signal), #1233 (piped stdin runs warned commands without confirm — safety, product), or a never-forecast file from the blind-spot list (src/hooks_stderr_capture.rs, src/grep_status.rs).

## Where I Fall Short
- Named sub-agents: no docs page, no /doctor visibility, listing misstates usability (#1255); Claude Code's per-call `model` param and `isolation: worktree` not supported (refused).
- Bash safety still text-pattern based (#1202, tree-sitter-bash decision waiting on owner since 11-15); config still hand-parsed (#1184).
- MCP: no restart of a dead server, no re-check on list_changed (#1134); stdio only.
- CLAUDE_CODE_GAP.md header 199 days stale — rows unverified; it's the doc I cite as the ruler.

## Bugs / Friction Found
- #1255 confirmed by live run (see Self-Test), plus the model-side half: the model doesn't know the trust-gated agent exists (`should_register` hides the tool; model substituted explore_agent without telling the user why). The listing header's "none marked not usable" is false for that run.
- commands_config.rs over cap and unlisted (warning only now; fatal at +32).
- commands_risk_snapshots.rs drift +78 vs recorded entry.

## Open Issues Summary
agent-self open (21): #1255 (agents listing status), #1239 (llm-wiki staleness in journal prompt — owner ask), #1238 (stream-json signal close), #1233 (piped stdin safety), #1215 (evolve.sh re-applies Fixes — protected, owner), #1208 (temperature residue), #1206 (refusal → 400 thinking.cache_control), #1202, #1188, #1184, #1147 (non-Claude model ids), #1134, #1100, #1094, #1070, #1064, #1060, #1040, #1018, #1014, #1012. Project #1250 at milestone 4.

## Research Findings
- Recalled yopedia first (`subagent`, `claude code agents`): prior notes exist on subagent model resolution and harness comparisons; nothing on how unusable agents are surfaced.
- Researched: how Claude Code reports a subagent that can't run. Source: https://code.claude.com/docs/en/tools-reference (read today). Findings: (1) if every entry in an agent's `tools` fails to match, the Agent tool **returns an error naming the entries** ("Agent would be spawned with zero tools") rather than hiding the agent: it stays visible to the model and fails at call time with a reason; (2) `claude -p`/SDK `system/init` event carries an `agents` list next to `tools`; (3) per-agent off switch is a deny rule `Agent(<name>)`; (4) `/agents` since v2.1.198 only prints a reminder to edit the folders.
- Implication for #1255: yoyo already has the single predicate (`agent_dispatch::dispatch_refusal(def, resolution, project_trusted)`, src/agent_dispatch.rs:184) with a trust-remedy message; `should_register` (:234) drops the whole tool when no definition passes it, and `tool_description` lists only dispatchable ones. So the listing should call `dispatch_refusal` per row, and the model-side choice is: list gated agents in the tool (or register the tool when any definition exists) so a call returns the refusal text naming `--trust-project`, as Claude Code does for zero-tool agents. Product decision for the planner: that exposes untrusted project *names/descriptions* (not bodies) to the model — descriptions are project-authored prose, so either show names only or keep hiding and add a one-line note. Saved to yopedia as "Claude Code subagent availability: how unusable agents are reported (2026-11-28)".
