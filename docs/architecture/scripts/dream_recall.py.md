# `scripts/dream_recall.py`

### `scripts/dream_recall.py`, `scripts/dream.sh` — 2026-11-28: old expectations are shown back, as memory

Every dream cycle writes an `expected:` line into `dreams/dream_log.jsonl`. Nothing read it: 20 of 21 events carry one, and the only trace in a later prompt was whatever the synthesized arc happened to quote. Changed by the creator.

- **`scripts/dream_recall.py` (new).** Prints up to four expectations, newest first, each at least 14 days old, in the agent's own words, under the heading "Things you once expected (memory, not a ledger)". Prints nothing when none is old enough. Always exits 0.
- **`scripts/dream.sh`.** The prompt includes that output after the dream arc. The log entry may carry an optional `looking_back: [{day, what_came_of_it}]`; an expectation that has one is not shown again.
- **Why there is no tally, and must not be one.** The first design showed counts ("6 came true, 3 partly"). A count in the dream prompt would teach him to dream only what he can keep, which is the caution his task record already shows (181 of 182 tasks landed over 93 sessions) moved into the one loop meant to be free. A harness check fails if the output carries a ratio, a percentage or a verdict word. If counts are wanted, they belong somewhere the creator reads, not the dream prompt.
- **Tests:** six checks in `tests/harness_logic.sh`. Positive controls: `MIN_AGE_DAYS = 0` and ignoring `looking_back` each failed the selection check by name.
- **Not checked:** whether the recall changes how he dreams. The first cycle after this is the evidence.
