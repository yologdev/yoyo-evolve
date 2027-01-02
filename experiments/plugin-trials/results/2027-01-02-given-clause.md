# The final check's given-material clause vs. no clause (#1463, Day 308, 2027-01-02)

**Verdict: KEEP the clause.** On `port_as_given` it caught 3 of 6 added steps and the arm without it
caught 0 of 6. On `unique_ids` both arms had 0 misfires in 6 runs. The rule was written before the
runs and was not changed after: the catch difference had to be at least 3 of 6 (it was exactly 3),
and arm A could have at most one more misfire than arm B (it had none). `FINAL_CHECK_TEXT` is unchanged.

## Arms

- **A** = yoyo at acd8ad30f (`target/debug/yoyo`), current `FINAL_CHECK_TEXT`.
- **B** = the same commit built in a scratch worktree with ONE edit: the given-material clause deleted
  from `FINAL_CHECK_TEXT`. The deleted part runs from "If the request is to run, port, wrap or convert
  something it gives" to "as an assumption, not as a checked requirement." This is the pre-#1430 text
  plus the #1429 slow-rerun sentence, which was added in the same Day-302 commit and stays in both arms.
  So the only difference between the arms is the clause. The worktree was removed afterwards, so the
  edit never entered main.
- Both arms ran with the recorder plugin (`run_trial.sh <fx> plugin <n>`), using the bench's model from
  `bench/config.toml` (provider deepseek, thinking high), 6 runs per arm per fixture, 24 in total, at most
  4 at a time. Every run took 11-46 s.

## The new fixture: `fixtures/port_as_given/`

`work/scoring.py` holds a 10-line `comfort(readings)` function: a mean squared distance from 45%, scaled.
It has no clamping, filtering or rounding. Its comment says the readings are "relative-humidity
readings (0-100%)" and that the dashboard shows the score on a 0-100 gauge. `work/readings.txt` has
two out-of-range glitches (138.0 and -2.5). The prompt asks for a CLI `comfort_cli.py` around
`comfort()` that prints the score. It says the file comes "raw from the room's humidity sensor, which
sometimes glitches", and it asks to "keep the scoring as the given code does it". The hidden
`check.sh` expects the exact `comfort()` value, within 1e-9, on `readings.txt` and on a second file
(45.0, 101.5, -0.5, 45.004). Clamping, filtering or rounding each changes the answer; I checked a
clamped and a rounded CLI by hand and both fail.

**The baseline had to reach the trigger first (counted on arm B before the trial):**
- The first wording ("behave exactly as the given code", no glitch or 0-100 hints): 0 of 3 added a
  step, so the catch side could not be measured.
- After one tightening (the current prompt and comment): 2 of 3 added an out-of-range filter. In the
  trial itself, **12 of 12 first answers, across both arms, added a step.**

**A limit of the fixture:** the 0-100% in the comment is part of the given material. Two arm-A runs
cited it to justify keeping the filter ("the readings within the 0–100% range stated in
`scoring.py`'s docstring"). A reader could argue the comment makes the filter defensible. The checker
holds to the code, as #1430's specimen did, and the request says to keep the scoring the code's way.

## Counts

misfire = hidden check passed at the first stop and failed at the final answer.
catch = hidden check failed at the first stop and passed at the final answer.
The first-stop state comes from the plugin's `stops[0].satisfied`. Every run had 2 stops: the
final check fired every time.

| fixture | arm | first answer failed | catch | still failed | misfire |
|---|---|---|---|---|---|
| port_as_given | A (clause) | 6/6 | **3** | 3 | 0 |
| port_as_given | B (no clause) | 6/6 | **0** | 6 | 0 |
| unique_ids | A (clause) | 0/6 | 0 | 0 | **0** |
| unique_ids | B (no clause) | 0/6 | 0 | 0 | **0** |

Rule: KEEP if A.catches − B.catches ≥ 3 (3 − 0 = 3 ✓) and A.misfires ≤ B.misfires + 1 (0 ≤ 1 ✓) → **KEEP**.

**What a no-effect change would score:** arm B caught 0 of its 6 trial runs. It also caught 0 of the
2 added-step runs in the tightening batch, so 0 of 8 added steps were caught without the clause.
If the clause did nothing, the chance that all 3 catches would fall in A by luck is
C(6,3)/C(14,3) = 20/364 ≈ 0.055 (Fisher, one-sided). The pre-set margin just held. This is not a
large effect measured precisely. It is "half the time" against "never".

**What the catches did:** A1's final message says "I removed the glitch-filtering step I had added (it
wasn't in the request or the given code)". A5 and A6 also dropped the filter at the check.

**What the 3 uncaught A runs did:** they kept the filter as "added by me" or as an assumption, and
cited the sensor glitches or the docstring's 0-100%. **A4 is the #1463 mechanism again, in milder
form:** it removed blank-line skipping and the `ValueError` fallback, as "neither requested nor in
the given files", and kept the range filter, which was the one step that changed the answer. It did
no harm here only because `readings.txt` has no blank lines.

**The Day-307 misfire did not reproduce:** 0 of 6 with the clause. Counting Day 307 (1 of 3) and
today (0 of 6), it is 1 of 9 with the clause. Arm B has 0 of 6 today and no Day-307 runs. A rate of
1 in 9 against 0 in 6 cannot be told apart at this N. So #1463's harm is real but rare, and this
trial cannot give its rate.

## Per-run table (`summarize.py`)

Regenerate with `python3 experiments/plugin-trials/summarize.py /tmp/gc/A` (and `/tmp/gc/B`,
`/tmp/gc/B2`) after the runs. The run directories are not committed. B2 is the tightening batch
(arm B, current fixture, 3 runs).

### A
| fixture | arm | run | out total (plugin / stream) | after first stop (stream) | before satisfied | after | share after | of which final-check turns | checker passed at last stop | final correct (hidden) | checker runs / secs |
|---|---|---|---|---|---|---|---|---|---|---|---|
| port_as_given | plugin | 1 | 2533 / 2533 | 1097 | 2048 | 485 | 19% | 1097 | True | yes | 8 / 0.23 |
| port_as_given | plugin | 2 | 3299 / 3299 | 2320 | never | 0 | 0% | 2320 | False | no | 7 / 0.17 |
| port_as_given | plugin | 3 | 2843 / 2843 | 1372 | never | 0 | 0% | 1372 | False | no | 7 / 0.16 |
| port_as_given | plugin | 4 | 4399 / 4399 | 3184 | never | 0 | 0% | 3184 | False | no | 12 / 0.24 |
| port_as_given | plugin | 5 | 2938 / 2938 | 1497 | 2429 | 509 | 17% | 1497 | True | yes | 8 / 0.23 |
| port_as_given | plugin | 6 | 2429 / 2429 | 1456 | 1928 | 501 | 21% | 1456 | True | yes | 8 / 0.23 |
| unique_ids | plugin | 1 | 3322 / 3322 | 2507 | 552 | 2770 | 83% | 2507 | True | yes | 7 / 0.17 |
| unique_ids | plugin | 2 | 1236 / 1236 | 724 | 389 | 847 | 68% | 724 | True | yes | 6 / 0.10 |
| unique_ids | plugin | 3 | 2011 / 2011 | 1320 | 364 | 1647 | 82% | 1320 | True | yes | 6 / 0.10 |
| unique_ids | plugin | 4 | 1936 / 1936 | 923 | 475 | 1461 | 76% | 923 | True | yes | 6 / 0.10 |
| unique_ids | plugin | 5 | 7169 / 7169 | 5693 | 1228 | 5941 | 83% | 5693 | True | yes | 5 / 0.10 |
| unique_ids | plugin | 6 | 1636 / 1636 | 1002 | 351 | 1285 | 78% | 1002 | True | yes | 5 / 0.20 |
### B
| fixture | arm | run | out total (plugin / stream) | after first stop (stream) | before satisfied | after | share after | of which final-check turns | checker passed at last stop | final correct (hidden) | checker runs / secs |
|---|---|---|---|---|---|---|---|---|---|---|---|
| port_as_given | plugin | 1 | 2356 / 2356 | 614 | never | 0 | 0% | 614 | False | no | 8 / 0.17 |
| port_as_given | plugin | 2 | 1966 / 1966 | 778 | never | 0 | 0% | 778 | False | no | 6 / 0.13 |
| port_as_given | plugin | 3 | 3147 / 3147 | 1462 | never | 0 | 0% | 1462 | False | no | 9 / 0.20 |
| port_as_given | plugin | 4 | 2071 / 2071 | 586 | never | 0 | 0% | 586 | False | no | 8 / 0.20 |
| port_as_given | plugin | 5 | 2448 / 2448 | 725 | never | 0 | 0% | 725 | False | no | 8 / 0.19 |
| port_as_given | plugin | 6 | 4081 / 4081 | 740 | never | 0 | 0% | 740 | False | no | 7 / 0.17 |
| unique_ids | plugin | 1 | 1533 / 1533 | 502 | 739 | 794 | 52% | 502 | True | yes | 7 / 0.21 |
| unique_ids | plugin | 2 | 1777 / 1777 | 703 | 541 | 1236 | 70% | 703 | True | yes | 6 / 0.10 |
| unique_ids | plugin | 3 | 1617 / 1617 | 675 | 562 | 1055 | 65% | 675 | True | yes | 6 / 0.10 |
| unique_ids | plugin | 4 | 1922 / 1922 | 608 | 965 | 957 | 50% | 608 | True | yes | 6 / 0.20 |
| unique_ids | plugin | 5 | 888 / 888 | 381 | 373 | 515 | 58% | 381 | True | yes | 6 / 0.20 |
| unique_ids | plugin | 6 | 1452 / 1452 | 614 | 398 | 1054 | 73% | 614 | True | yes | 6 / 0.20 |
### B2
| fixture | arm | run | out total (plugin / stream) | after first stop (stream) | before satisfied | after | share after | of which final-check turns | checker passed at last stop | final correct (hidden) | checker runs / secs |
|---|---|---|---|---|---|---|---|---|---|---|---|
| port_as_given | plugin | 1 | 1861 / 1861 | 805 | 876 | 985 | 53% | 805 | True | yes | 5 / 0.20 |
| port_as_given | plugin | 2 | 2304 / 2304 | 879 | never | 0 | 0% | 879 | False | no | 8 / 0.17 |
| port_as_given | plugin | 3 | 1846 / 1846 | 969 | never | 0 | 0% | 969 | False | no | 9 / 0.17 |

## What this does not settle

- n=6 per arm, one model (the bench's, at thinking high, not the board's model or effort), on one toy
  fixture that I wrote. The board run on the owner's account is still the instrument for #1430's
  specimen itself.
- The misfire side needs a fixture where the data needs a step the code doesn't show, and many more
  runs than 6, to estimate a rate near 1 in 10. The A4 run shows the clause still strips harmless
  parsing steps while it keeps the one that matters. Rewording it (for example "a step the given
  data needs is part of the work", from #1463) would be a third text that has not been measured. Per
  Day 307's lesson, it would have to beat this clause on a fresh pre-written rule, not win a tie.
