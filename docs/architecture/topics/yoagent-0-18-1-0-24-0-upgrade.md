# yoagent 0 18 1 0 24 0 upgrade

## yoagent 0.18.1 → 0.24.0 upgrade (Day 218, #987)

Compile fixes: `ModelConfig.cost` is `Option<CostConfig>` since 0.19, so `src/format/cost.rs` now reads it with `if let Some(..)`. An **unpriced preset falls through to yoyo's own table and is never priced at $0**. `thinking_level_name` (`src/commands.rs`) gained `XHigh`/`Max` arms and the `_` arm that `#[non_exhaustive]` forces. The MiniMax default base URL now follows yoagent's `api.minimax.io` (test updated); overriding it would fork a dependency default. Bedrock signing should start working per yoagent 0.22, unverified here (no credentials).

Version-claim markers, each re-read against the 0.24.0 source before being bumped:
- `CLAUDE.md` thinking bullet: **superseded**. yoagent now has `XHigh`/`Max`, but yoyo still folds `max` → `High` (`src/cli.rs:613`, `src/config.rs:1404`). Mapping `max` → `Max` is a cost decision and is out of scope.
- `src/tools.rs` #881 seam: citations moved, and the finding-3 note is superseded in place for `ToolSource`/`with_tool_source`. See the note at the marker.
- `src/prompt.rs` ProviderError Display: still true; citations moved (`provider/traits.rs:253-268`, `agent_loop.rs:1404/1452`).
- `src/format/cost.rs` (×2), `src/gasp.rs` (×2), `src/tool_wrappers.rs` (×3): re-read and bumped. Details are in the diff at each marker.
- ARCHITECTURE.md (×4, sub-agent seam and failure annotation): re-read and bumped. A cancelled child is a failed tool call (0.23 changelog). The behaviour audit is #988.
