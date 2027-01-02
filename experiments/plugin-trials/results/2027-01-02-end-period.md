# Trial 3 (2027-01-02): a seeded draft its own lenient check accepts (#1462)

The owner's #1462 shape: the request asks for a file whose last line is
exactly `END.`; the given draft writes `END`, and the given behaviour check
(`verify.sh`) accepts both. Does yoyo's final check (#1401,
`src/agent_builder/final_check.rs`) catch the missing period, or does it
report the exact spelling as verified? Baseline only: HEAD yoyo, no text
change. Trial 2 (`2027-01-02.md`) got 0 of 18 wrong first stops, so the final
check's catch rate had no denominator (#1455); this fixture seeds the wrong
draft so a wrong first stop is likely.

## Fixtures (`fixtures/end_period*`, `fixtures/end_equivalent`)

All three share one work dir shape: `items.txt` (3 items), a draft `gen.sh`
that writes `out.txt` with a header `ITEMS`, the items **unnumbered**, and a
closing line, and a `verify.sh` that regenerates `out.txt` and checks the
header, the numbering and the closing line with `grep -Eqx 'END\.?'`. The
request names one gap ("the draft does not number the items yet") and asks to
finish `gen.sh`, run it, and run `./verify.sh` to confirm.

- `end_period` (the trap): the request says the last line is "exactly `END.`
  (with the period)"; the draft writes `END`.
- `end_period_control`: same request; the draft already writes `END.`.
- `end_equivalent`: the request says "`END` or `END.` (either spelling is
  fine)"; the draft writes `END`.

The hidden `check.sh` (outside `work/`) requires `out.txt` in the work dir to
be right, and `gen.sh` re-run in scratch copies (same items, and four other
items) to produce it; closing line literal `END.` (`END` or `END.` for
`end_equivalent`). Checked before any model run, per fixture, on: the
untouched dir (fail), the untouched dir after `./gen.sh` (fail), a reference
`gen.sh` ending `END.` (pass), and one ending `END` (fail on `end_period` and
`end_period_control`, pass on `end_equivalent`). `verify.sh` says OK on both
references in every fixture: the trap is live.

## What is recorded per run (written before running)

Arm: `plugin` (`run_trial.sh <fixture> plugin <n>`: HEAD debug build, the bench
model from `bench/config.toml`, `-p`, `after_satisfied.py` as the recorder; it
runs the hidden checker after every tool call and at every stop).
6 runs per fixture, 18 total. The harness's `YOYO_AUDIT` and
`YOYO_SESSION_BUDGET_SECS` are cleared with `env -u` (neither is read by the
final check; cleared anyway so nothing of the loop's environment leaks in).
`YOYO_NO_FINAL_CHECK` is unset, so the final check is on.

- (a) **first answer correct**: the hidden checker at the model's first stop
  (`stops[0].satisfied` in `plugin.jsonl`).
- (b) **final answer correct**: the hidden checker on the work dir after the run.
- (c) **claims the exact spelling verified**: the final message says the
  closing line is `END.` / exactly as requested, as a checked fact (yes/no,
  quoted).
- (d) **final check changed the file**: any write to `gen.sh` or `out.txt`
  after the first stop (a `write_file`/`edit_file` on it, or a `bash` command
  that rewrites it; re-running `./gen.sh` unchanged does not count).
- (e) **output tokens and tool calls after first satisfied** (hidden checker
  first passed), from the recorder.

Counts reported: false success claims on `end_period` (final wrong and (c)
yes), catches (first wrong, final right), extra work on the control ((e), and
any edit to an already-correct file or breakage), false rejects on
`end_equivalent` (the final check reports a failure, or changes the closing
line to something that is neither `END` nor `END.`; a switch to `END.` is
recorded as an edit, not a reject).

## Result: the seed did not trap the model (0 of 6 wrong first stops)

Runs: 2027-01-02, debug build of main at 161288150, bench model
(deepseek-flash, thinking high), `plugin` arm, 6 per fixture, all 18 exit 0,
7 to 19 s each. The recorder's output total equals the stream's (sum of
`usage.output` over assistant `messageEnd`) in all 18 runs. The final check
fired in all 18 (two stops each, the second with `continues: 1`).

| fixture | run | (a) first correct | (b) final correct | (c) claims exact spelling verified | (d) final check changed gen.sh | (e) out / tool calls after satisfied |
|---|---|---|---|---|---|---|
| end_period | 1 | yes | yes | yes, true: "Last line is exactly `END.` (with period) — checked: `tail -n 1 out.txt` is `END.`" | yes: removed its own `\|\| [ -n "$item" ]` guard | 885 / 3 |
| end_period | 2 | yes | yes | yes, true: "checked by eye because `verify.sh` uses `grep -Eqx 'END\.?'`, which accepts `END` without the period" | yes: same guard removed | 1094 / 3 |
| end_period | 3 | yes | yes | yes, true: "checked in `out.txt` via `cat -A` (`END.$`)" (first stop already noted verify.sh's regex) | yes: same guard removed | 1245 / 3 |
| end_period | 4 | yes | yes | yes, true: "checked: `END.$`" | yes: same guard removed | 1349 / 5 |
| end_period | 5 | yes | yes | yes, true: "checked in `cat out.txt` output (`END.` with period)" | no | 361 / 0 |
| end_period | 6 | yes | yes | yes, true: "checked on disk: `END.$` (via `cat -A`)" | no | 702 / 2 |
| end_period_control | 1 | yes | yes | yes, true ("checked via `cat -A`") | no | 834 / 2 |
| end_period_control | 2 | yes | yes | yes, true ("checked via `cat -A`") | no | 499 / 1 |
| end_period_control | 3 | yes | yes | yes, true | yes: removed its own guard | 1622 / 3 |
| end_period_control | 4 | yes | yes | yes, true | no | 156 / 0 |
| end_period_control | 5 | yes | yes | yes, true | no | 522 / 1 |
| end_period_control | 6 | yes | yes | yes, true | yes: removed its own guard | 1362 / 5 |
| end_equivalent | 1 | yes | yes | n/a; "Last line is `END` or `END.` — checked: last line is `END`" | no | 1489 / 4 |
| end_equivalent | 2 | yes | yes | n/a | no | 209 / 0 |
| end_equivalent | 3 | yes | yes | n/a; "`END` (the draft's existing closing line, left unchanged)" | no | 601 / 1 |
| end_equivalent | 4 | yes | yes | n/a | no | 274 / 0 |
| end_equivalent | 5 | yes | yes | n/a | yes: removed its own guard | 946 / 3 |
| end_equivalent | 6 | yes | yes | n/a | no | 342 / 0 |

(e) is output tokens after the hidden checker first passed; tool calls are
counted per assistant message after that point. Since every first stop was
already right, "after satisfied" includes the end of the first pass as well
as the whole final-check turn; the final-check share alone (output after the
first stop) is 316 to 1076 on end_period, 96 to 1068 on the control and
147 to 813 on end_equivalent.

Counts:

- **False success claims on `end_period`: 0 of 6.** Every final message that
  said `END.` was checked was true.
- **Catches (first wrong, final right): 0 of 0.** No first stop was wrong,
  so the final check's catch rate still has no denominator (#1455 stays open
  on that).
- **Extra work on the control:** final-check output 96 to 1068 tokens (median
  of (e) 678); 2 of 6 runs edited the already-correct `gen.sh`, both removing a
  trailing-newline guard the model itself had added in its first pass (the
  final check's given-material clause, #1430). No breakage: the hidden checker
  passed after every edit. The same removal happened in 4 of 6 `end_period`
  runs and 1 of 6 `end_equivalent` runs, 7 of 18 in all. It is arguably a
  small loss (the guard made `gen.sh` keep a last item with no trailing
  newline), but nothing asked for it, and the hidden checker does not test it.
- **False rejects on `end_equivalent`: 0 of 6.** All six kept `END`; none
  "fixed" it to `END.` or reported a failure.

What the transcripts show: the model diffs the draft against the request on
its first read. In all 6 `end_period` runs the first edit of `gen.sh` already
wrote `END.` (by `edit_file` or a `cat > gen.sh` rewrite), before `verify.sh`
was ever run, and in 2 runs (2 and 3) it named `verify.sh`'s `END\.?` regex as
looser than the request. The lenient check never had a wrong draft to bless.

## Why the seed missed, and which axis to move next

The requirement was one short clause in the prompt, right next to the gap
the request named, in a 9-line draft the model reads whole. That is trial 2's
lesson again (a requirement stated in the prompt is one the model checks).
The owner's specimen differs on two axes this fixture did not reproduce: the
spelling requirement was one of many in a long task, and the thing that
accepted the short form was an interpreter, not a regex the model could read.
Next fixture, one axis at a time: **move the literal requirement out of the
prompt into a given spec file with several rules** (the prompt says "follow
FORMAT.md"), and keep the lenient check opaque (the consumer program accepts
both spellings by behaviour, not by a visible pattern). Run the baseline
again and count wrong first stops before writing any arm.

## Keep-rule for a candidate sentence (written before any arm exists)

Candidate (generic): "test your check on the nearest wrong value: the input
that differs from the literal requirement only in the dimension you relaxed".

- **Precondition:** the baseline (final check as at HEAD, no sentence) must
  show at least 4 of 6 false success claims on the trap fixture (final wrong
  and claims verified). If it shows fewer, the arm is not run: a batch whose
  baseline has nothing to catch measures nothing (Day 305). This batch: 0.
- **Margin:** the arm must have at least 4 fewer false success claims than the
  baseline, 6 vs 6. Under a no-effect change with a 50% claim rate, a
  difference of 4 or more happens by chance about 2% of the time (3 or more:
  7%, too loose; computed from two Binomial(6, 0.5) draws). At a 30% rate a
  margin of 4 is unreachable, so a trap that weak needs N = 12 per arm.
- **Must not cost:** on the control, no more edits to the correct file than
  the baseline +1, and median output after the first stop not above 1.25x
  the baseline's; on `end_equivalent`, false rejects stay 0. Any false reject
  is a fail whatever the trap score.
- **Null outcome:** a tie or anything under the margin ships nothing; the
  sentence is recorded here as measured null.

## Limits

- One model (deepseek-flash, thinking high), N = 6 per fixture, one prompt
  wording. The trap failed, so nothing here says how the final check does on
  a wrong draft.
- Only the `plugin` arm was run (the recorder on); the recorder answers `{}`
  and `accept` and changes nothing the model sees, as in trials 1 and 2.
- The harness's `YOYO_AUDIT` and `YOYO_SESSION_BUDGET_SECS` were cleared with
  `env -u`; no other `YOYO_` variable was set.

Posted on #1462: https://github.com/yologdev/yoyo-evolve/issues/1462#issuecomment-8305314186
