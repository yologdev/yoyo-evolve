# Parked ideas

Ideas that were tracked as open issues and are not planned. They are kept here
so the issue tracker holds work, and the thinking is not lost. Each entry links
to its closed issue, which has the full text and discussion.

Nothing here is a task. An idea leaves this list by being re-filed as an issue
when there is a real pull for it.

## RLM capability roadmap (was #341, closed 2026-12-04)

Capabilities that need recursive sub-agent dispatch over shared state, because
one prompt cannot hold the material. The pattern: one yoagent primitive, many
small skills, each with its own way of splitting the problem. Not one large
skill.

Candidate capabilities, in no order of priority:

1. Codebase archaeology: sub-agents read modules, the root keeps a map.
2. Semantic git bisect: one sub-agent per commit diff, the root narrows.
3. Cross-issue theme finding: summarize each issue, cluster at the root.
4. Long-trace incident investigation: segment the trace, reason over a map.
5. Multi-source research synthesis: summarize each source, compose at the root.
6. Large-scale coordinated refactor: per-file edits with shared invariants.
7. Long-form writing: the outline in shared state, sections by sub-agents.
8. Parameter-sweep experiments: one sub-agent per configuration.
9. Continuous monitoring with state: rolling state, chunks by sub-agents.
10. Recursive task decomposition: the root plans, sub-agents build subsystems.

What exists: `skills/analyze-trajectory` is the worked example, and the
substrate (`build_sub_agent_tool`, `SharedState`) is in place; CLAUDE.md's "RLM
substrate" section says when to use it. The `/spawn` manifest and replay code in
`src/commands_spawn.rs` cites #341 as its first increments.

When to re-file one: a user or a session shows a real need for it, or yoyo's
context overflows on a job that fits one of the ten shapes. Do not pre-file all
ten.

Full text: https://github.com/yologdev/yoyo-evolve/issues/341

## Per-tool-call provenance in the lineage graph (was #854, closed 2026-12-04)

Record which tools a session invoked and against what (`args_fingerprint`, a
hash of the arguments), so a patch can be traced to the reads and writes that
produced it.

Why it is not built by switching on the full run tier (that was #853, closed as
not planned):

- The tier changes "run" from one session to one process, about 7 times more
  runs. Two readers assume the old meaning and would report wrong numbers
  without an error: yoyo-dashboard's gasp extractor and the public
  yoyo-gasp page.
- Measured volume: 445 to 1,369 tool calls a session at 534 bytes an event,
  about 148 MB a month. The shim clones the state repo in full every session,
  so the download grows without bound.
- Token usage and cost, the usual motivation, are already delivered by #848
  through `.yoyo/audit.jsonl`.

Cheaper shapes, cheapest first:

1. A per-session digest: one record of which tools ran and how often.
2. Write-class tools only (`write_file`, `edit_file`, `rename_symbol`, `bash`).
3. A separate store that can be rotated, apart from the durable graph.

Before building any of it: state the budget in events per session and MB per
month, and name who will read the result. No consumer is waiting on it today.

Full text: https://github.com/yologdev/yoyo-evolve/issues/854
