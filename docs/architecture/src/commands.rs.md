# `src/commands.rs`

- `commands.rs` — slash command dispatch, grouped /help, custom command discovery (loads user-defined `.md` files from `.yoyo/commands/` and `~/.yoyo/commands/`)

**Day 298 (2026-12-23), #1382:** the thinking levels listed here now include `xhigh` and `max` (they are sent when the model accepts them, clamped with a note otherwise; see `docs/architecture/src/thinking_clamp.rs.md`).
