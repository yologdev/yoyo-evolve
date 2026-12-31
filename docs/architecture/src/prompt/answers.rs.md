# `src/prompt/answers.rs`

### Day 300 (11:21), #1401 residue: created

Where one answer of a run ends and the next begins. `note_answer_boundary` (called from both prompt loops' `MessageStart` arms in `src/prompt.rs` when `is_user_message` holds) records `collected_text.len()` when the current answer already holds non-whitespace text. `PromptOutcome::answers()`, `separated_text()` and `append_turn()` read those offsets for `src/main.rs`'s json envelope (`response` / `earlier_responses`), `--print`, `-o` and the auto-continue join. The full design, the yoagent event it keys on (`inject_pending`'s `MessageStart` for the `on_stop` continue message) and its limits are in `docs/architecture/src/prompt.rs.md` (Day 300 entry); the process tests are listed in `docs/architecture/src/main.rs.md`.

### Day 306 (11:58), #1448: the boundary is noted through the final-check hold

Both doors' `MessageStart` arms now call `final_check_hold::CheckHold::on_user_message`, which calls `note_answer_boundary` itself (after settling a held check, before starting a new hold). A check that changed nothing is cut out of the text with the boundary it added, so `answers()` sees one answer; see `docs/architecture/src/agent_builder.rs.md` (Day 306 11:58).
