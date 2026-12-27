# `src/prompt/stream_json_update.rs`

## Day 302 (16:14) — stream-json tool updates carry a bounded tail (Fixes #1432)

**What it does.** `bound_update(event)` is applied to every event the stream-json loop writes
(`emit_agent_event` in `src/prompt.rs`). For a `ToolExecutionUpdate` with a text block over
`UPDATE_TEXT_CAP_BYTES` (8 KB) it returns a clone whose text blocks keep only their last 8 KB, cut
forward to a char boundary (`is_char_boundary`; no byte slicing inside a character), and adds
`"tailOnly": true, "omittedBytes": N` to `partialResult.details` (N = bytes dropped, summed over
blocks). Existing detail fields (bash's `"streaming": true`, a sub-agent's `"sub_agent"`) are kept;
`null` details become an object; a non-object value would be kept under `"value"`. Every other
event, and an update within the cap, is returned `Cow::Borrowed`, so its bytes are unchanged.

**Measurement that started it.** terminal-bench run 52070916754, task dna-assembly: `yoyo.jsonl` was
417 MB. `StreamingBashTool::emit_update` (src/tools.rs) sends the **cumulative** output (capped at
its 256 KB `max_output_bytes`) every 20 lines or 500 ms; the emit wrote it verbatim: 1,624 updates,
~1,300 of them ~265 KB.

**Why 8 KB.** An update is live progress, not the record. 8 KB is roughly the last 100-200 lines of
terminal output, more than a progress pane shows, and `toolExecutionEnd` still carries the result
the model saw. At the measured 1,624 updates the worst case is ~13 MB.

**Consumer census** (`grep -rn "ToolExecutionUpdate\|toolExecutionUpdate" src/ scripts/ bench/ docs/`,
plus yoagent's own emitters), one verdict each:
- TTY text path, `handle_tool_execution_update` (src/prompt.rs, the text loop's arm): needs the
  cumulative text to draw its tail; it reads the raw event from the channel, never the bounded one.
  Unchanged, and so is `emit_update` in src/tools.rs.
- stream-json emit, `emit_agent_event` (src/prompt.rs): **the fixed site.** The stream loop's own
  bookkeeping `match &event` reads the raw event, not the bounded copy.
- `src/prompt/retry_safe_pipe.rs`: used by the text loop only; passes updates through to the
  handler above and writes no NDJSON. Unaffected.
- yoagent `SubAgentTool` forwarding (`sub_agent.rs`): forwards a child's text deltas and
  `[sub-agent calling tool: X]` as updates (details `{"sub_agent": ...}`), not the child's bash
  updates; these are small and are cut only if one delta exceeds 8 KB.
- `scripts/condense_transcript.py`: skips `toolExecutionUpdate` entirely. Unaffected.
- bench readers of `yoyo.jsonl` (`agent_end_stats`, `error_messages`; protected files): read
  `agentEnd` and errors. Unaffected; the file just shrinks.
- `scripts/test_condense_transcript.py`: a fixture line proving the condenser skips updates.
  Unaffected (it never reads the text).
- `docs/src/architecture.md` (Entry layer paragraph): says `StreamingBashTool` emits updates through
  `on_update` so partial output shows live. Still true (the tool and the TTY are unchanged); the
  stream-json tail is documented in `docs/src/usage/piped-mode.md`.

**Measured after, in the integration test** (`tests/stream_json_update_bound.rs`, a stub provider
whose one bash call runs `seq 1 20000`, ~109 KB over 1,001 updates): stdout 9,455,662 bytes with the
cap; 61,784,439 bytes with the cap neutered (same command, same stub). 908 of 1,001 updates cut.

**Tests.** Unit (in the module): short update byte-identical and borrowed; exactly-cap not cut; long
ASCII → exact tail ≤ cap with marker and other fields kept; `✓` × 1000 at caps 95..=101 → valid
UTF-8, ≤ cap, `omittedBytes` exact; `null` details → marker object; no marker when not cut;
`toolExecutionEnd` untouched even when large. Integration:
`stream_json_tool_updates_are_bounded_tails` asserts every bash update line ≤ 8 KB + 4 KB envelope
slack, at least one update cut and marked (anti-vacuous), and `toolExecutionEnd` still has the
output's first lines (`\n1\n2\n3\n`) and last (`20000`), with no marker. **Positive control, one
atomic command:** `bound_update` at `usize::MAX` failed the test by name ("a toolExecutionUpdate line
is 12372 bytes, over the 8192-byte cap + slack"); restored → green.

**Not done.** No delta mode (an update is still "the last 8 KB so far", not "what is new"), and the
update frequency is unchanged, so count still matters: 1,624 × 8 KB ≈ 13 MB for the measured run.
The cap is per text block, not per event. This change does not explain that run's exit 137; that
cause is undetermined.
