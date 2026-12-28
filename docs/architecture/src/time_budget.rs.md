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
