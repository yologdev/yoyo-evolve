# `src/commands.rs`

- `commands.rs` — slash command dispatch, grouped /help, custom command discovery (loads user-defined `.md` files from `.yoyo/commands/` and `~/.yoyo/commands/`)

**Day 298 (2026-12-23), #1382:** the thinking levels listed here now include `xhigh` and `max` (they are sent when the model accepts them, clamped with a note otherwise; see `docs/architecture/src/thinking_clamp.rs.md`).

**Day 299 (2026-12-24), #1390:** `handle_provider_switch` returns the thinking clamp notes it printed (empty on any refusal) and prints them after "switched to provider" via `AgentConfig::print_thinking_clamp_notes` (see `agent_builder.rs.md`). Test `provider_switch_door_prints_the_thinking_clamp_note`: xhigh → `/provider google` (gemini-3.8-flash) notes; max → deepseek, high → google, off → openrouter and a refused switch print none.
