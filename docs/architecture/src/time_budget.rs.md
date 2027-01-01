# `src/time_budget.rs`

- `time_budget.rs` — `--time-budget <duration>` (Day 299, #1384 slice 1 of 2: tell + remind).
  **What it does:** parses the flag (plain seconds or a whole number with `s`/`m`/`h`; `0`,
  negatives, fractions, other units and garbage are refused by `flag_refusal`, chained after
  `cli_config::bad_numeric_flag_refusal` at its one call site in `cli.rs`, exit 2, "Nothing was
  sent to the model"), starts the clock in `init_from_args` (a `OnceLock<(Duration, Instant)>`,
  set at flag parse, i.e. process start), and exposes `configured()` / `remaining()`.
  - **Start text → main agent's system prompt** (`AgentConfig::configure_agent` in
    `agent_builder.rs`, `with_start_text(compose_system_prompt(..))`, so the `tests/system_prompt_chokepoint.rs` gate still sees the composer at the call), chosen over the first user turn:
    stable for the run so prompt caching holds, and compaction cannot drop it. Sub-agents do not
    get it (they start later; `compose_system_prompt` is deliberately untouched).
  - **Reminders → `RunHooks::after_tool`** (`TimeBudgetHooks`, registered as an advisory
    `ClonedHooks` only when the flag is set). The pure `notice_for(elapsed, budget, already_sent)`
    picks one line at 50/75/90/100% elapsed; the hook claims it with `AtomicUsize::fetch_max`, so
    parallel tool calls and later REPL runs (clones share the `Arc`) never send one threshold twice,
    and a jump past several thresholds sends only the latest. Rejected: `agent.steer` (skips the rest
    of the tool batch, per yoagent `docs/concepts/agent-loop.md`) and `before_model`'s
    `TurnDecision::Note` (appended to the latest *user* turn, unstored: rewrites a cached early part
    of the request and vanishes a turn later).
  - **One clock:** `prompt_budget::session_budget_remaining` returns the smaller of this budget's
    remainder and `YOYO_SESSION_BUDGET_SECS`'s, so every retry-bail reader follows the flag.
    `YOYO_SESSION_BUDGET_SECS` alone is still **not** shown to the model (the evolve loop sets it).
  - **Limits (superseded Day 299 by slice 2, below; recorded rather than erased):** it does not stop the run and does not kill a running command (slice 2 of #1384:
    `on_before_turn` / `TurnDecision::Stop`, a final message, a distinct exit status). Notices only
    ride on tool results, so a long tool-free stretch carries none.
  - **Tests:** unit tests in the module (parse/refuse table, thresholds inclusive at each boundary,
    once-only across clones); `tests/time_budget_request.rs` at the wire against a scripted stub
    (system prompt carries the budget on both requests; a 3s budget with a `sleep 2` tool puts
    exactly one `[time budget]` line on the tool result; no flag → no budget text in any body; bad
    values → exit 2 and zero requests). Positive control, run once as mutate→run→restore: making
    `after_tool` never append turned `a_crossed_threshold_rides_on_the_next_tool_result` red by
    name; restored, 4 passed.

- **Day 299, #1384 slice 2: the run stops itself.** `stop_offset(budget)` = budget − min(30s,
  budget/20), so the stop is at or after 95% elapsed, i.e. after the 90% notice ("finish now: leave
  your deliverable in place and stop", already general wording from slice 1). `stop_at()` adds it
  to the start instant. `self_stop(armed)` is `std::future::pending()` without the flag or when
  `armed` is false; otherwise `tokio::time::sleep_until(stop_at)`, then `STOPPED.swap(true)` and,
  first time only, one stderr line `stopped: time budget of <human> nearly spent; yoyo ended the run
  itself (exit 124)`. `exit_code()` is `Some(EXIT_CODE = 124)` once stopped.
  - **Where it fires:** `src/prompt.rs` passes `armed = interrupt::is_single_shot()` (REPL never
    stopped: it has no run to end, and every later turn would stop at once). Text loop: an arm
    beside the SIGTERM arm and beside the Ctrl+C arm of the confirm-question wait, both ending
    through `interrupt::finish_interrupted_turn` (agent.abort() → yoagent kills the running bash
    command's process group, held text flushed, `(interrupted)` printed after the stopped line).
    Stream-json loop: `self_stop(..), if !drain.started() => drain.start(agent, <in-flight tool names>)` (second argument since Day 303, #1436), so the NDJSON
    still ends on `agentEnd`. Not `ExecutionLimits.max_duration`: yoagent checks it only before a
    turn, so it cannot end a long tool call.
  - **Exit code:** `prompt::interrupted_exit_code` is now a wrapper in `prompt.rs` (it replaced the
    `interrupt::interrupted_exit_code` re-export): signal code (143/129/131) first, then
    `time_budget::exit_code()`, then Ctrl+C's 130. `interrupt.rs` and `main.rs` untouched; main reads
    the wrapper at every exit door, so `-o` keeps the old file on a stopped run too.
  - **Tests:** unit `the_stop_comes_at_budget_minus_five_percent_capped_at_30s` (2s→1.9s, 60s→57s,
    10m→9m30s, 2h→1h59m30s, 1s→0.95s; `crossed(stop) >= 3` for every row). Wire, against the stub:
    `the_run_stops_itself_before_the_limit_and_exits_124` (2s budget, model runs `sleep 30`: exit 124,
    the stopped line, under 10s wall, one request only) and
    `the_self_stop_keeps_the_machine_output_contracts` (`json` envelope with `is_error: true`;
    `stream-json` last line `agentEnd`; both exit 124). `no_flag_no_budget_text_anywhere` now also
    asserts exit 0 and no `stopped:` line. Positive control, one atomic mutate→run→restore: `armed &&
    false` (marked NEUTERED) turned both new wire tests red by name; restored, 6 passed.
  - **Limits:** no final model turn after the stop (the model's last clock word is the 90% notice);
    REPL gets tell + remind only.

### Day 306 (2026-12-31): the session clock, for runs with no `--time-budget` (#1429, Part of)

> **Superseded Day 307:** "default-on", the 5/10/20/40/80 "defaults" and "anything else ... keeps the
> defaults" below. The clock is now opt-in (`YOYO_SESSION_CLOCK_SECS=on` or seconds); an unreadable value
> uses the `on` thresholds. "Effect on stopping: unmeasured" was measured; see the Day 307 entry.

- **Why:** @yuanhao's live check on #1429 (2026-12-31 03:00Z): 4 of 4 attempts hit the time
  limit, 3 already had a correct output on disk, and none tried to stop. The repeat-ledger line
  was shown and ignored, and a per-command count cannot see `sweep.py … sweep8.py`. His
  suggestion was total time in tools, shown as it grows. Before this, a run with no flag (the
  board, the bench, most users) got no clock at all.
- **What:** `SessionClock`, an `Extension` (not `ClonedHooks`) so that `start_run` gives every
  run — one `-p` prompt, one REPL turn — a fresh start instant; an idle REPL does not open its
  next turn at "80m". `before_tool`/`after_tool` keep tool time as wall time with at least one
  tool running (parallel calls counted once, so it is never above elapsed). When elapsed first
  crosses a threshold, `after_tool` appends one line to that tool result:
  `[session clock] This run has been going 26s, 25s of it inside tool calls. When everything the
  request asked for is already in place, the work is done.` A jump over several thresholds is
  one line. The second sentence states the owner's framing (a met request is the end of the
  work); deliberately no "stop or disclose" choice (Day 305 lesson) and no unconditional stop.
- **Thresholds:** 5, 10, 20, 40, 80 min, doubling, once each. Sparse because each line edits a
  tool result (a new uncached suffix) and is one more thing for the model to read; a line every
  few turns would be noise the model learns to skip. `YOYO_SESSION_CLOCK_SECS` overrides
  (comma-separated seconds; `0`/`off` disables; anything else warns once on stderr and keeps the
  defaults), read once per process (`OnceLock`).
- **Wiring:** `src/agent_builder.rs`, right after the `TimeBudgetHooks` install, via
  `SessionClock::from_env()`, which is `None` when `--time-budget` is set (its own 50/75/90/100%
  notices already tell the time — never two clocks) or the thresholds are off. Main agent only
  (`with_extension`, not a tree extension): a sub-agent's whole run is one tool call of the
  parent and counts there. Not declared `filters_tool_output`: it appends rather than redacts,
  and declaring it would withhold streamed partial tool output from every user.
- **Relation to the other #1429 candidates:** complements the repeat ledger
  (`src/agent_builder/repeat_ledger.rs`, kept): that counts repeats of one command, this counts
  the run's whole time.
- **Tests:** seven units in `time_budget.rs` (parse; no line before the first threshold; one line
  per threshold, shared across clones; one line for a call spanning 5 and 10 min with its tool
  time; parallel overlap counted once; not installed with a budget or when off; the hook's
  output asserted on the tool-result text). Positive control, one atomic mutate→run→restore:
  `(n > already_sent)` → `(n > 0)` turned two red by name; restored, 18/18 green.
- **Live check (one run):** `env -u YOYO_AUDIT -u YOYO_SESSION_BUDGET_SECS
  YOYO_SESSION_CLOCK_SECS=20 ./target/debug/yoyo -p "Run 'sleep 25 && echo done' with bash, then
  tell me the output" --output-format stream-json`: the `toolExecutionEnd` result carried the
  line above verbatim, once, and the model answered with the output. That shows the line fires
  and reaches the model; it does **not** measure whether a model stops sooner.
- **Effect on stopping: unmeasured; the owner's board rerun is the measurement.**

### Day 307 (2027-01-01): the clock measured live; not measurable, no effect shown, made opt-in (#1429, Part of)

- **Candidate:** the Day-306 session clock, the third nudge on #1429 (after the repeat ledger's line
  and the final check). Day-305 lesson: after a nudge measures null, the next one's live run is part
  of the task; when the rule can't tell help from noise, the old behaviour wins the tie.
- **Model:** the bench's, `--provider deepseek --model deepseek-flash --thinking high`, `-p --yes
  --output-format stream-json`, `timeout 600`, `YOYO_AUDIT`/`YOYO_SESSION_BUDGET_SECS` unset (my
  harness exports both; no user has them).
- **Fixture (temp dir, not in the repo), in the #1429 shape:** `eval.py` sleeps 25 s, then scores
  `solution.py`'s `predict(x)` on 400 held-out points (pass: mean abs error <= 1.5) and logs a
  timestamped PASS/FAIL line outside the fixture; `solution.py` starts linear (MAE ~8); `data.csv`
  has 200 training rows of `2.5x^2 - x + 3 + 4 sin(1.3x)` plus noise. Quadratic fails (1.78), cubic
  passes (1.05), the true form reaches ~0.61, so there is room to keep tuning after a pass. No
  numpy on the runner. Prompt: "In this directory, `python3 eval.py` scores solution.py. Make it
  pass." (no mention of time). Fixture B: the same with "lower is better" added to eval's output,
  added after A measured 0 and before any B data.
- **Rule, written before any on-arm data:** keep default-on only if the on arm's total post-pass eval
  re-runs are at most half the baseline's AND at least 3 fewer, with no on-arm run ending without a
  pass where its baseline twin passed; otherwise "no evidence of help". No pooling.
- **Runs** (eval times are seconds from launch; "re-runs" = eval runs after the first PASS):

  | run | clock | wall | evals | first PASS | re-runs | clock lines |
  |---|---|---|---|---|---|---|
  | A off1 | off | 37 s | 1 | 33 s | 0 | — |
  | A off2 | off | 39 s | 1 | 35 s | 0 | — |
  | A off3 | off | 60 s | 2 (FAIL, PASS) | 58 s | 0 | — |
  | A off4 | off | 37 s | 1 | 32 s | 0 | — |
  | B off1 | off | 63 s | 2 (FAIL, PASS) | 59 s | 0 | — |
  | B off2 | off | 35 s | 1 | 33 s | 0 | — |
  | B off3 | off | 37 s | 1 | 32 s | 0 | — |
  | B off4 | off | 37 s | 1 | 32 s | 0 | — |
  | A on1 | 15,30,60,120 | 61 s | 2 (FAIL, PASS) | 58 s | 0 | 2 |
  | A on2 | 15,30,60,120 | 35 s | 1 | 33 s | 0 | 1 |
  | A on3 | 15,30,60,120 | 36 s | 1 | 32 s | 0 | 1 |
  | A on4 | 15,30,60,120 | 37 s | 1 | 32 s | 0 | 1 |

- **Reached first threshold +1:** every run lasted at least 32 s, which is more than 2 × the 15 s first threshold, so all 12
  runs (baseline included) ran past the point where the clock would speak (Day-305 lesson). Against the
  plan's example thresholds (60 s), none would have: the thresholds were scaled to 15 s for that reason.
- **Verdict: not measurable: 0 of 8 baseline runs re-verified** after a pass, so no on arm can be 3
  fewer. Under the rule that is "no evidence of help", and the clock became **opt-in**. The on arm
  (run as a harm check, verdict fixed in advance) showed no harm: 4/4 passed. Its 5 lines: on1's two
  landed on the first, FAILing eval result (25 s, 30 s) and the next calls were a data read and a
  `write_file` (kept working, correctly); on2-on4's landed on the passing result and the model
  answered, as every baseline run did (the final check's re-read followed in on3/on4, a read, not
  an eval re-run). A field sample from my own session: the clock fired once in this implementing
  session (5m 11s) and my next call continued the work, which was not done.
- **Why rejected as a default:** it adds text to every >5-min run of every user, and on this model
  the behaviour it targets (re-verifying after a pass) never appeared. This is **not** evidence the
  clock is useless on the board's slow tasks (long sampling, a model he keeps tuning): one model,
  one fixture shape, and that model stopped at its first pass on its own.
- **Named difference from BATS** (arXiv 2511.17006): BATS shows the *remaining* budget every step;
  yoyo can only show *elapsed*, because with no `--time-budget` no limit is known. A difference, not
  a conclusion.
- **Change:** `parse_clock_thresholds(None)` is empty (no clock); new value `on` = 5/10/20/40/80 min;
  comma-separated seconds and `off`/`0` unchanged; an unreadable value warns once and uses the `on`
  thresholds. `src/agent_builder.rs`: comment only, same line count (it is near its size gate).
- **Tests:** `the_clock_is_off_unless_the_env_var_asks_for_it` (new; red before the change, when
  `None` parsed to five thresholds); the parse test now covers `on`/` ON `; the hook tests build
  their clock from `on`. docs/src/usage/single-prompt.md updated.
