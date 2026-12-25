# `src/prompt/answers.rs`

### Day 300 (11:21), #1401 residue: created

Where one answer of a run ends and the next begins. `note_answer_boundary` (called from both prompt loops' `MessageStart` arms in `src/prompt.rs` when `is_user_message` holds) records `collected_text.len()` when the current answer already holds non-whitespace text. `PromptOutcome::answers()`, `separated_text()` and `append_turn()` read those offsets for `src/main.rs`'s json envelope (`response` / `earlier_responses`), `--print`, `-o` and the auto-continue join. The full design, the yoagent event it keys on (`inject_pending`'s `MessageStart` for the `on_stop` continue message) and its limits are in `docs/architecture/src/prompt.rs.md` (Day 300 entry); the process tests are listed in `docs/architecture/src/main.rs.md`.
