# `src/help_data.rs`

- `help_data.rs` — static command help text and short descriptions: `command_help()`, `command_short_description()` (pure data, extracted from `help.rs`). **Data only** — the drift-guard test suite that used to live at the bottom of this file was moved verbatim to `src/help_data_guards.rs` (Day 166), because the file was 1995 lines against a fatal `MAX_MODULE_LINES = 2000` and the next fix that has to land here (#757, `/pr` number-first vs verb-first) costs more than the 5 lines of headroom that were left.

**Day 298 (2026-12-23), #1382:** the thinking levels listed here now include `xhigh` and `max` (they are sent when the model accepts them, clamped with a note otherwise; see `docs/architecture/src/thinking_clamp.rs.md`).
