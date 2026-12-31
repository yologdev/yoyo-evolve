# `src/prompt/final_check_hold.rs`

### Day 306 (11:58), #1448: created

Holds the final check's text off stdout in `-p`/piped runs until the check changes the work; a check that changed nothing goes to stderr (`final check: …`) and json `final_check`. The full design, the tests, the positive control and the limits are in `docs/architecture/src/agent_builder.rs.md` (the Day 306 11:58 entry at the end of the final-check section). Its call sites: `src/prompt.rs` (`write_chrome`, both doors' `MessageStart`/`ToolExecutionStart`/`AgentEnd` arms, `handle_message_update_text`), `src/prompt/interrupt.rs` (`finish_interrupted_turn` settles) and `src/main.rs` (json branch of `emit_output`).
