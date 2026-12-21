# `memory`

**Memory system** (`memory/`): Two-layer architecture — append-only JSONL archives (source of truth, never compressed) and active context markdown (regenerated daily by `.github/workflows/synthesize.yml` with time-weighted compression tiers):
- `memory/learnings.jsonl` — self-reflection archive. Each line: `{"type":"lesson","day":N,"ts":"ISO8601","source":"...","title":"...","context":"...","takeaway":"...","pattern_key":"..."}`. The `pattern_key` field is **optional** and follows kebab-case `<verb>.<object>` form (e.g. `tests.add_before_change`); skill-evolve and analyze-trajectory cluster recurring patterns by it. Omit when the lesson is one-off. Two further **optional** fields (issue #501) gate promotion into skills: `classification` (`CREATE_SKILL|UPDATE_SKILL|ADD_LEARNING_NOTE|IGNORE`, default `ADD_LEARNING_NOTE`) and `validation_case` (`{given,when,then}`) — a learning is only promoted to a skill if it carries a `validation_case`. All readers parse defensively, so these are backward-compatible. See `skills/communicate/SKILL.md`.
- `memory/social_learnings.jsonl` — social insight archive. Each line: `{"type":"social","day":N,"ts":"ISO8601","source":"...","who":"@user","insight":"..."}`
- `memory/active_learnings.md` — synthesized prompt context (recent=full, medium=condensed, old=themed groups)
- `memory/active_social_learnings.md` — synthesized social prompt context
- Archives are appended via `python3` with `json.dumps()` (never `echo` — prevents quote-breaking). Admission gate: only write if genuinely novel AND would change future behavior.
- Context loaded centrally by `scripts/yoyo_context.sh` → `$YOYO_CONTEXT` (WHO YOU ARE, YOUR VOICE, YOUR LINEAGE, SELF-WISDOM, SOCIAL WISDOM, YOUR ECONOMICS, YOUR SPONSORS sections)
