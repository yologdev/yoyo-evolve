# `src/commands_stash.rs`

- `commands_stash.rs` — conversation stash subsystem: push/pop/list/drop conversation snapshots (extracted from `commands_session.rs`); `/clear` auto-stashes the outgoing conversation as a single `pre-clear` entry (`stash_pre_clear`), restorable via `/rewind` (consuming — one rewind per clear, via `handle_rewind`/`take_pre_clear_entry`) or `/stash pop`
