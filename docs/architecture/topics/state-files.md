# state files

**State files** (read/written by the agent during evolution):
- `IDENTITY.md` — the agent's constitution and rules (DO NOT MODIFY)
- `PERSONALITY.md` — voice and values (DO NOT MODIFY)
- `LINEAGE.md` — prompt-visible family-tree identity: generation, root ancestor, parent, branch point, and status
- `journals/JOURNAL.md` — chronological log of evolution sessions (append at top, never delete). External project journals (e.g., `journals/llm-wiki.md`) also live here.
- `DAY_COUNT` — integer tracking current evolution day
- `session_plan/` — ephemeral directory with per-task files (task_01.md, task_02.md, etc.), written by Phase A planning agent (gitignored)
- `.yoyo/commands/` — project-local custom slash command definitions (`.md` files); `~/.yoyo/commands/` for global commands
- `.yoyo/goal.md` — persistent session/project goal (plain text, set via `/goal set`; automatically injected into system prompt)
- `ISSUES_TODAY.md` — ephemeral, generated during evolution from GitHub issues (gitignored)
- `ECONOMICS.md` — what money and sponsorship mean to yoyo (DO NOT MODIFY)
- `SPONSORS.md` — auto-maintained sponsor recognition (only additions, never removals; amounts shown so yoyo understands the investment)
- `sponsors/sponsor_info.json` — single source of truth for sponsor state (recurring + one-time, with shouted_out and benefit_expires for the time-limited perks). Rebuilt by `scripts/refresh_sponsors.py`; entries are permanent — no grace-window pruning, and every sponsor is listed in README.md forever (the legacy `run_used` flag is inert).
