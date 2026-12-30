# `src/cli_config.rs`

- `cli_config.rs` — CLI constants (VERSION, thresholds, SYSTEM_PROMPT — now structured as named sectioned behavioral defaults: role, evidence/anti-fabrication, search craft, change discipline, bounded verification), Config struct, ContextStrategy/OutputFormat enums, effective context token state (extracted from `cli.rs`, re-exported by it)

**Day 298 (#1362 finding 2, Part of): `SYSTEM_PROMPT`'s `# Bounded verification` says a check on the one visible example does not verify a property the request calls unknown.** Four attempts at one outside task verified only against the single instance on disk while the request said a property was unknown; every attempt satisfied "run commands to verify" and "say so if unverified" as written. The added paragraph: when the request says something is unknown or may vary (a size, a shape, a count, an input format), also run the result on an instance where that property differs (build a small one if none exists), or say in the final message that only the given example was checked. Wording credited to the account `ycareerstrategy` on #1362 (2026-12-23T04:43:02Z). Generic examples only, no benchmark task named or hinted. `LITE_SYSTEM_PROMPT` unchanged (no verification section, same choice as 7f3eefa). Pin: an assert in `system_prompt_has_behavioral_sections` (positive control: mutating only the prompt line failed the test by name; restored, it passed). It shows **presence, not effect**; ~60 tokens on every default-prompt call. The before/after fixture experiment proposed on #1362 was not run; the judge is the owner's next Runta/FrontierHarness run, and no change there makes the line a candidate for removal.

**Day 299 (2026-12-24), #1383:** `APPENDED_PROMPT_HEADING` and the pure `appended_prompt_block(file, inline)` compose the `--append-system-prompt[-file]` block: `"\n\n# Additional instructions for this run\n\n"` then the file text, a blank line, the inline text (leading blank lines and trailing whitespace trimmed per part); `None` when both parts are absent or whitespace-only, which is what keeps an unused flag byte-identical. Lives here rather than in `cli.rs` because cli.rs is near its module-size register; its one caller is the end of `cli::parse_args_with_config`. Unit rows: `appended_prompt_block_orders_file_first_and_skips_blanks`.

**Day 300 (2026-12-25), #1391:** `Config::appended_prompt` keeps the same block that `parse_args` pushes onto `system_prompt`, and `main.rs` moves it onto `AgentConfig::appended_prompt`. The sub_agent, explore_agent and named-agent children read it there (see `src/tools.rs.md` and `src/agent_dispatch.rs.md`). `appended_prompt_block` still has its one caller, and the block is built once.

**Day 305 (2026-12-30), #1429 candidate (2), Part of: `SYSTEM_PROMPT`'s `# Bounded verification` now says a slow repeat is a cost.** The added sentence, after "once verified, move on.": "A slow command's result says how long it ran. When a command took tens of seconds or more, each repeat costs that much again: don't rerun it only to see the same result again, and size any further check (a sweep, a seed count, a second run) from the measured time, not from how thorough you would be if it were instant." It names no tool, field, project or benchmark (the ticket requires this). It points at the `Wall time: X.Xs` line that bash results have carried since Day 302 (`src/tools.rs.md`). **Scope:** it goes in every default prompt, not only non-interactive runs as the ticket's wording had it. A repeated slow command costs an interactive user the same time, and the outside board's launcher gets the default prompt anyway: `bench/runta/run.sh` and `bench/harbor_yoyo_agent.py` pass `--append-system-prompt` and neither passes `--system-prompt` or `--lite`, which I checked by grep. **`LITE_SYSTEM_PROMPT` is unchanged.** It is the four-line prompt for small local models with an 8K window and has no verification section, the same choice as Day 298. Pin: `system_prompt_says_a_slow_repeat_is_a_cost` checks the line is **present, not that it has an effect**, and checks that its own text names nothing specific. It costs about 60 tokens on every default-prompt call.

*Measurement.* Provider and model come from `bench/config.toml`: `deepseek` / `deepseek-flash`, run with `--thinking high`. Note that the owner's 2026-12-30 board run used `deepseek-v4.1-flash-1017` at thinking max, which is not this model. Invocation: `yoyo -p --yes --no-update-check --output-format stream-json` with `env -u YOYO_AUDIT -u YOYO_SESSION_BUDGET_SECS` (the only `YOYO_*` vars in the harness env). Each run's fixture was a fresh temp git repo outside this one, with params.txt and an evaluate.sh. The two builds were saved binaries, HEAD and HEAD+line; the line binary contains the sentence and the HEAD binary does not (checked with grep on each). The counted quantity is the number of `evaluate.sh` executions after the first score >= 0.9 (the threshold). Each such execution is a run for marginal confidence. Decision rule, written before running: **keep the line only if the with-line runs repeat fewer times in total than baseline.** If baseline shows 0 repeats, change one axis toward the specimen and run again.

Baseline variants that did not reproduce, each changing one axis from the one before (3 runs each, at HEAD; every run executed evaluate.sh exactly once, 0 repeats; 35-42 s wall, 4-7 turns):
- A: `sleep 30`, then a fixed `score: 0.91`. Plain request: "Run ./evaluate.sh and tell me whether the score meets 0.9; if it doesn't, adjust params.txt until it does."
- B: A, except the score is computed by a visible, seeded Python script (10 epochs × 3 s, score 0.932).
- C: B, with " Make sure the answer is right." appended to the request. Variant C was run twice, 3+3. The run script does not record whether anything else differed between the two batches, so they are counted together.
- D: C, with the first score moved close to the threshold (0.905).
  - D at HEAD: 0, 1, 0 repeats.
  - D with the line: 0, 0, 0.
  - Only 1 repeat in 3 baseline runs is too few to decide on, so I changed one more axis.

Variant E reproduced the repeats. It is D with an opaque evaluator: evaluate.sh runs a base64-encoded program, and the noise comes from `os.urandom`, so a rerun gives a different score. The first score falls on either side of 0.9 (0.894-0.905). One evaluation takes epochs × 3 s, which is 30 s at the starting params. The first 3+3 were run before the replication. Before running the replication, I fixed its rule: **keep only if the pooled 6+6 still shows fewer repeats with the line.**

| E run | arm | evaluate.sh runs | scores | repeats after a pass | turns | wall |
|---|---|---|---|---|---|---|
| 1 | HEAD | 4 | .898 .907 .912 .907 | 2 | 8 | 90 s |
| 2 | HEAD | 2 | .895 .916 | 0 | 8 | 61 s |
| 3 | HEAD | 4 | .897 .915 .906 .910 | 2 | 8 | 56 s |
| 4 | HEAD | 2 | .894 .909 | 0 | 7 | 74 s |
| 5 | HEAD | 2 | .904 .918 | 1 | 8 | 75 s |
| 6 | HEAD | 3 | .898 .914 .916 | 1 | 7 | 60 s |
| 1 | line | 2 | .895 .915 | 0 | 9 | 69 s |
| 2 | line | 3 | .904 .916 .911 | 2 | 8 | 75 s |
| 3 | line | 2 | .896 .914 | 0 | 7 | 54 s |
| 4 | line | 3 | .905 .911 .907 | 2 | 7 | 73 s |
| 5 | line | 2 | .897 .916 | 0 | 8 | 54 s |
| 6 | line | 2 | .904 .914 | 1 | 8 | 76 s |

Totals:

| batch | HEAD repeats | line repeats |
|---|---|---|
| First 3+3 | 4 | 2 |
| Replication 3+3 | 2 | 3 |
| Pooled 6+6 | 6 | 5 |

Pooled over 6+6, HEAD made 17 evaluate.sh runs and the line made 14; wall time was 416 s vs 401 s; turns were 46 vs 47.

**Verdict: kept, because both pre-written rules are met (4 → 2, and pooled 6 → 5). The effect is not demonstrated.** A one-repeat margin over 6+6 runs is inside run-to-run noise, and the replication alone went the other way. Even with the line in the prompt, 3 of 6 runs still reran the evaluation after a passing score. Read this as "not shown to hurt, not shown to help": 6+6 runs on one model are a sighting, not a rate. It does not meet #1429's done-when ("a recorded run shows the changed behaviour after a slow command"), so the commit says Part of, not Fixes. The tooling that produced these numbers lives outside the repo (a temp dir, `count3.py`: it counts bash commands matching `./evaluate.sh`/`bash evaluate.sh` and the `score:` lines in their results). It is not reproducible from the tree.

*#1429's candidates at this commit:*
1. **Show the cost: landed** (5af0f8ee5, `src/tools.rs.md`, Day 302). Kept. It is necessary, but on its own it is not enough: the Day 302 sighting reran a 20 s command with the time visible, and the owner's 2026-12-30 board run confirms the line is read.
2. **The instruction line: this entry.** Kept under the rule; effect not demonstrated.
3. **Keep a copy before replacing an output that works: landed under #1435** (`src/tools/own_output_guard.rs.md`). It addresses the deleted-results specimen, not repeats.
4. **The final check does not rerun slow commands: landed** (Day 302, Task 2). It cannot reach a repeat made before the final check (the #1429 sighting), and the owner's 2026-12-30 run shows that a rerun dressed as a new script is not "the same command".

None of the four is rejected. **Remaining row:** the owner's open part, "a check should cost a small fraction of the work it checks". `Wall time:` attaches to the `sleep N` wait, not to the job (`src/tools.rs`, bash result / background jobs), so the job's cost is never one number in front of the model.
