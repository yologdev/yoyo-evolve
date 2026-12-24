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
  - **Limits:** it does not stop the run and does not kill a running command (slice 2 of #1384:
    `on_before_turn` / `TurnDecision::Stop`, a final message, a distinct exit status). Notices only
    ride on tool results, so a long tool-free stretch carries none.
  - **Tests:** unit tests in the module (parse/refuse table, thresholds inclusive at each boundary,
    once-only across clones); `tests/time_budget_request.rs` at the wire against a scripted stub
    (system prompt carries the budget on both requests; a 3s budget with a `sleep 2` tool puts
    exactly one `[time budget]` line on the tool result; no flag → no budget text in any body; bad
    values → exit 2 and zero requests). Positive control, run once as mutate→run→restore: making
    `after_tool` never append turned `a_crossed_threshold_rides_on_the_next_tool_result` red by
    name; restored, 4 passed.
