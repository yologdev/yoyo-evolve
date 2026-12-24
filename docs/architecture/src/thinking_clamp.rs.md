# `src/thinking_clamp.rs`

**Day 298 (2026-12-23), #1382 (created).** The thinking level yoyo actually puts on the wire, per model, and the one-line note when it is not the level asked.

- `effective_thinking_level(&ModelConfig, asked) -> (ThinkingLevel, Option<String>)`: only `XHigh` and `Max` are ever changed; every lower level (and the default `Off`) returns as asked with no note, so those requests build the same body as before.
  - **Anthropic adaptive** (`mc.anthropic` absent or `adaptive_thinking`): yoagent 0.28.3 passes `xhigh`/`max` through unclamped ("the crate has no per-model effort table"). `anthropic_ladder(id)` from Anthropic's Effort docs (read 2026-12-23): Claude >= 4.7 both; 4.6 and any `mythos` id `max` but not `xhigh` (xhigh -> high); below 4.6 high only. The version parse mirrors yoagent's private `claude_version` (provider/model.rs: `claude-` prefix, leading-digit tokens, minor at most two digits, a suffix on the major ends the version) so the ladder agrees with yoagent's adaptive/legacy split. An id without the `claude-` prefix (a proxy's own name) returns `None` and is sent as asked. **Delete trigger: upstream ask #1387**; when yoagent declares a per-model effort ceiling, read it as the OpenAI arm does.
  - **Anthropic legacy budget mode** (yoagent's choice for ids below 4.6): sent as asked; 16,384/30,720 budget tokens, and yoagent raises `max_tokens` past the budget. So the `HighOnly` row is reached only by an adaptive config yoyo does not build; it is kept so the ladder is total.
  - **OpenAI-compatible** (Completions, Responses, Azure): ceiling READ from the built `compat.max_reasoning_effort` (default `High`), never copied. Completions without `supports_reasoning_effort` sends no effort and is untouched; `supports_thinking_control` (DeepSeek) is low/high/max, so xhigh -> high.
  - **Gemini** (both protocols): high is the top; **Bedrock** and unknown protocols: as asked.
- `clamp_note(provider, model, base_url, asked)`: the note via `create_model_config`, for `cli::thinking_not_sent_as_asked_notes` (startup and `/think`).
- Consumer of the level: `agent_builder::configure_agent`.

Tests: unit rows in the module (ladder incl. `[1m]` suffix and date near-misses, built-ceiling reads, DeepSeek, Gemini, lower levels untouched across arms); wire rows in `tests/thinking_max_request.rs`. Positive control (Day 298): with the function neutered to "as asked", 3 of 6 wire tests failed by name; restored in the same command, 6/6 green.

Limit: a fallback-provider switch clamps (it rebuilds through `configure_agent`) but prints no note.
