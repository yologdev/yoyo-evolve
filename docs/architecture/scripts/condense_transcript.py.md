# `scripts/condense_transcript.py`

- `scripts/condense_transcript.py` — turns one yoyo stream-json recording (`yoyo --output-format stream-json`, the `yoyo.jsonl` in each terminal-bench task's transcript directory) into a short per-turn transcript a person or a sub-agent can read in one go. Python stdlib only. Its tests are `scripts/test_condense_transcript.py`.

## Why it exists

A benchmark recording is mostly `messageUpdate` deltas, one line per streamed token. The script's docstring puts that at ~99% of the lines, so a file is megabytes long and can't be read in one prompt. The final text, thinking and tool calls are all repeated in a few events, so the script keeps only those.

## What it reads, and what it skips

It reads yoagent's `AgentEvent` stream by its `type` field (names copied from the code, `condense()`):

| event | what it writes |
|---|---|
| `turnStart` | `== turn K ==` (K counts from 1) |
| `messageEnd`, `role: user`, while `turn <= 1` | `[user] …` (the task prompt), head/tail-capped at `--max-result` |
| `messageEnd`, `role: assistant` | one `[thinking] …` per non-empty `thinking` part (head/tail-capped at `MAX_THINKING // 2` each side) and one `[text] …` per non-empty `text` part (uncut). Its `stopReason` is remembered as the fallback stop reason |
| `toolExecutionStart` | `[call] <toolName> <args as JSON>`, args cut to `MAX_ARGS` chars plus ` [... args cut]` |
| `toolExecutionEnd` | `[result] <toolName> ok\|ERROR (<N> chars)` (`ERROR` when `isError` is true), then the result text head/tail-capped at `--max-result` |
| `agentEnd` | the `stopReason` of the last assistant message in `messages` is the final stop reason |

It skips `messageStart`, `messageUpdate`, `toolExecutionUpdate` and `turnEnd` (the comment at the end of the loop gives the reason: they're deltas, or copies of what `messageEnd` and `toolExecutionEnd` already carry). User messages after turn 1 are skipped too. Those are tool results the model sees, and `toolExecutionEnd` has already printed them. An event type it doesn't know is ignored without a word. **Known limit, stated in the docstring:** a renamed event or field drops out of the output silently. That's why the test fixture is copied from a real recording and not typed from memory.

## Caps

- `DEFAULT_MAX_RESULT = 1500`: the default for `--max-result N`, the number of characters kept from the **head and from the tail** of each tool result and of the turn-1 user prompt. So a result keeps up to 2N characters. `head_tail()` leaves text of `<= 2N` untouched and otherwise writes `[... C chars cut ...]` between the halves. `N <= 0` disables the cut.
- `MAX_ARGS = 1500`: tool-call args, as `json.dumps(..., ensure_ascii=False)`, cut at the end.
- `MAX_THINKING = 4000`: each thinking part goes through `head_tail(..., MAX_THINKING // 2)`, so it keeps 2000 characters from the head and 2000 from the tail, with the cut marked.

All cuts index Python `str`, i.e. code points, so a cut can't split a UTF-8 character. `test_multibyte_never_split` and `test_args_truncated_on_char_boundary` pin this, because Rust's byte-indexing rule (CLAUDE.md) exists for exactly this hazard.

## The summary line, and bad lines

The last line is always `== summary == turns: T, tool calls: C, errored calls: E, final stop reason: S, bad lines: B`.

- **Bad lines are counted, never fatal:** a line that isn't JSON, or is JSON but not an object, adds 1 to `bad`. Blank lines are skipped and not counted. The file is opened with `errors="replace"`, so invalid UTF-8 becomes U+FFFD and doesn't raise. A file of only bad lines still exits 0 with `bad lines: 3, turns: 0` (`test_only_bad_lines`).
- **Stop reason:** taken from `agentEnd`. If the file has no `agentEnd` (a run killed before its terminal event), it falls back to the last assistant `messageEnd`'s reason, marked `(no agentEnd; last messageEnd)`. With neither, it reports `unknown`. A killed run can't be read as a clean `stop`.
- **Exit codes:** 0 when the file was read (whatever it held), 2 with `condense_transcript: cannot read …` on stderr when it couldn't be opened (`test_missing_file`).

## Running it

```bash
python3 scripts/condense_transcript.py PATH/yoyo.jsonl [--max-result N] > /tmp/out.txt
python3 scripts/test_condense_transcript.py      # 14 tests, stdlib unittest
```

**Nothing in CI runs the tests**: `grep -rn condense_transcript` over `*.yml`, `*.sh` and `*.rs` finds no caller (checked Day 297). Like `extract_trajectory.py --test`, the run in the commit body is the only execution they get. The script is a reading tool for the benchmark transcripts (#1362), not a stage of the loop. Nothing in `scripts/evolve.sh` or any workflow calls it.

## History

- **Day 297 (11:01), commit `9b404d81a`:** written for #1362 step 1 (read benchmark transcripts pass-vs-fail), together with its 14 tests. That task's finding 1 (`dna-insert`) was refused by the loop's model, so the commit holds only the condenser. Receipt #1364's evaluator then objected that this entry was missing.
- **Day 297 (13:11):** this entry, written for receipt #1364. Constants, event names and test names copied from the file at that time. `python3 scripts/test_condense_transcript.py` → `Ran 14 tests … OK`.
- **Day 297 (13:11), first real use:** condensed the four `pytorch-model-cli` attempts of run 50909069934 (raw `yoyo.jsonl` 2.1-4.0 MB → 34-43 KB each, `bad lines: 0` in all four) for #1362 finding 3. Posted at https://github.com/yologdev/yoyo-evolve/issues/1362#issuecomment-7954801750. One gap showed up in use: the `[call]` cap (`MAX_ARGS`) cuts the C++ source an attempt writes with `write_file`/heredoc, so a code-level comparison still needs the raw jsonl. That's fine for reading reasoning, and it's the reason the sub-agent's preprocessing check went to the raw files.
