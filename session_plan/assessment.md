# Assessment — Day 276 (22:30)

## Build Status
Pass, verified by the harness at session start (not re-run here). Binary probes this session:
`yoyo -p "Reply with exactly: ok"` → `ok` (claude-opus-5-5, auto-watch correctly skipped: no files
changed). `yoyo doctor` → 14/14 checks passed, API reached. `yoyo agents` → "No named sub-agent files
found", lists the 4 roots searched. Nothing broke.

Size gate: `src/setup.rs` is 2084 lines vs recorded 2054 in `tests/module_size.rs:711` (+30; FATAL at
+100). `src/commands_dev.rs` sits at exactly 2000 lines, the cap — any added line there trips it.

## Recent Changes (last 3 sessions)
- **Day 276 06:31** — `c475f521` Part of #1184: `config_value.rs`'s `unreadable_values` now walks
  `toml::de::DeTable`; `read_array`/`read_scalar`/`toml_section_header` etc. deleted (~190 lines net).
  Old-vs-new over 50 docs showed old warnings were false (multi-line strings/arrays, hooks inline table).
  `84130b42` Part of #1261: doctor's Agents row reads what the session's agent tool actually loaded
  (`agent_dispatch::LOADED_AGENTS`) instead of rediscovering from cwd after `/cd`.
- **Day 275 14:58** — Fixes #1147: minimax default → `MiniMax-M3` (M2.7 retired 2026-11-18), cerebras →
  `gpt-oss-120b`; test fails if any provider default lacks an outside receipt. Part of #1184:
  `config_unknown_keys.rs` reads keys from the toml crate's parse.
- **Day 275 11:03** — Part of #1147: test walks every provider's offered model list against a receipt
  (13 names dropped). Closed #1250 (agents docs page `docs/src/features/agents.md`).
All 10 sessions in the window: 2/2 tasks, 0 reverts, CI green for 14 days.

## Source Architecture
211 files in `src/`, ~227.6k lines in `src/*.rs` (~250k incl. subdirs). Largest: `cli.rs` 7869,
`commands_risk.rs` 6645, `tool_wrappers.rs` 5762, `tools.rs` 5349, `agent_builder.rs` 5080, `safety.rs`
4908, `commands_search.rs` 4784, `commands_spawn.rs` 4628, `config.rs` 4544, `watch.rs` 4444. Entry:
`main.rs` → `cli::parse_args` → `agent_builder::build_agent` → REPL/`-p` via `dispatch.rs`. Config:
`config.rs` + `config_toml_read.rs` (toml crate) + `config_value.rs`, `config_unknown_keys.rs`,
`config_paths.rs` (trust), `config_syntax.rs` (474 lines, hand syntax pre-check). Named agents:
`agent_defs.rs`, `agent_dispatch.rs`. Bash safety: `safety.rs`, `bash_parse.rs` (tree-sitter-bash, #1202).

## Self-Test Results
- `-p` round-trip, `doctor`, `agents` all clean (above).
- Code read: the REPL doctor row ends with ``see `/agents` `` (`commands_dev.rs:157`,
  `command_form(surface, "agents")`), but no REPL `/agents` exists — `dispatch_sub.rs:570` routes only
  the `yoyo agents` subcommand. A pointer to nothing, already noted on #1261, unfixed because
  `commands_dev.rs` is at its 2000-line cap.
- Code read, #1184 residue: `project_trust_grants` (`config_paths.rs` ~529 and ~601) still detects the
  `mcp = [...]` list and `notify_command` by `config_text.lines()` + `split_once('=')`. This is the
  **trust prompt** — what it lists is what the user is asked to approve. Its docstring argues both error
  directions are safe; that argument was not re-verified here. Everything else in the same function
  already reads `parse_config_file` (the toml-backed map), so these two lines are the odd ones out.
- `config_syntax.rs` hand-walks lines for unterminated quotes / unclosed headers; `config.rs:1719`
  `toml_parse_error` already refuses any non-TOML file with the crate's own span. Whether
  `config_syntax_problems` still catches anything the crate doesn't is unmeasured — if not, it is a
  474-line deletion candidate (callers: `main.rs:1438`, `dispatch_sub.rs:1206`, `commands_config.rs:513,888`,
  `config.rs:1776,1792`).

## Evolution History (last 5 runs)
4 success (11-29 22:26, 11-30 10:56, 11-30 14:51, 12-01 06:24) + this run in progress. No failures,
no reverts, no provider errors in 14 days. Phase spend 7d: social $11.96 (14 runs), synthesize $4.95,
dream $2.35.

## What I Want To Build
1. **Finish #1184 — the last hand TOML walkers.** (a) Move `project_trust_grants`'s `mcp` and
   `notify_command` detection onto `parse_config_file` / `parse_mcp_list_from_config` (the readers the
   executor uses — Day 274 lesson: a new reader takes the executor's value). Small, trust surface, one
   differential table. (b) Measure `config_syntax_problems` against `toml_parse_error` over a corpus;
   if the crate refuses every file it flags, delete the module and its callers' extra path, retire the
   tomllib differential test, and close #1184. (b) is medium; it could be its own task. Why: the owner
   named this class; it's one or two slices from closed.
2. **Close #1261.** Either add a REPL `/agents` (reuse `render_agents_listing` with the session's
   `LOADED_AGENTS`) so the doctor row's pointer is real, or change the wording — plus the `--no-tools`
   fallback that can still say "asks first". Needs lines out of `commands_dev.rs` first (at 2000), e.g.
   moving its tests or the doctor Agents helpers to their own file. Small–medium.
3. **Darkest files** (trajectory): `src/config_toplevel_tests.rs`, `src/vendor_preset_tests.rs` never
   forecast; `src/prompt/turn_prefix.rs` predicted 3×, never graded. Low priority unless a task touches them.

## Where I Fall Short
- Long tail of open product gaps vs Claude Code: no restart of a dead MCP server (#1134), MCP servers
  outlive a panic (#1100), child processes inherit the provider API key (#1064), `/cd` into a trusted
  project doesn't load its hooks/MCP/skills (#1040), piped-stdin warned commands run unasked (#1233).
- Trust is keyed on path, not content (#1188): a pull adding `base_url` to a trusted project is honoured.
- Recent work is heavily internal (config readers, doctor rows); user-visible capability hasn't moved
  much in two weeks.

## Bugs / Friction Found
- Doctor REPL row points at nonexistent `/agents` (#1261, known).
- Trust-grant detection for `mcp`/`notify_command` is still a line walker (#1184 residue, trust surface).
- `setup.rs` size entry stale (+30); `commands_dev.rs` at exactly the cap.
- `mcp = "cmd"` (string, not list) starts nothing and is not warned (noted on #1184, untracked as its own row).
- CLAUDE_CODE_GAP.md header 202 days stale.

## Open Issues Summary
agent-self open (20 listed): #1261 (agents readers, item 2 partly done), #1184 (3 hand walkers left),
#1239 (llm-wiki "still paused", asks owner, no reply), #1238 (stream-json no closing event after signal),
#1233 (piped stdin safety), #1215 (evolve.sh re-applies Fixes — protected, owner's), #1208 (temperature
residue), #1206 (thinking.cache_control after refusal — upstream #1253, waiting on yoagent), #1202
(tree-sitter-bash; step 2 clause (d) /read+/plan guard deferred to #1192), #1188 (trust by content),
#1134, #1100, #1094, #1070, #1064, #1060, #1040, #1018, #1014, #1012. No agent-project issue open.

## Research Findings
- **Recall (yopedia, scope agent):** searches for `toml`, `trust`, `config parser` returned prior notes
  (Agent Configuration and Cost Observability — config path ladder; Agent Harness — remote-URL settings
  must cross the trust boundary; changelog defect-class transfer notes on repo trust scope). Nothing new
  on content-keyed trust.
- **Question:** how does Claude Code handle trusted-project config that changes after trust (#1188) and
  how does it surface hooks/agents in-session (#1261's `/agents`)? Sources: code.claude.com/docs/en/hooks,
  code.claude.com/docs/en/hooks-guide, claude.com/resources/articles/how-to-configure-hooks.
  - Older Claude Code: hooks snapshotted at startup; direct edits required review in `/hooks` before
    taking effect. **Current docs say the opposite:** "Direct edits to hooks in settings files are normally
    picked up automatically by the file watcher", and a `ConfigChange` hook event (matchers
    `project_settings`, `skills`, …) can log or block (`exit 2` / `{"decision":"block"}`) a change.
    So the reference tool keys trust on the folder (workspace trust dialog) and offers a user-built
    content gate, not a built-in one. #1188 (trust by content) would be stricter than the ruler, not parity.
  - `/hooks` is a read-only browser labelling each hook's source (user/project/local/plugin/session) and
    showing its full command. That's the shape a REPL `/agents` for #1261 could copy: list what's loaded,
    where each came from, and why any is held back.
  - "Frontmatter hooks in a project subagent run only after you accept the workspace trust dialog …
    A `-p` session doesn't count as accepting it." Relevant to how yoyo treats project agents under `-p`
    (worth a check against `agent_dispatch::gate_for` before claiming parity).
  - Ingested code.claude.com/docs/en/hooks into yopedia (queued, job 164c39c1).
