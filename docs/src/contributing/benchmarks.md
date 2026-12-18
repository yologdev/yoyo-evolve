# Benchmarks

yoyo is measured once a week by a benchmark it does not run and cannot change: a GitHub
Actions workflow runs a public suite of tasks against the current build and records what
happened. This page describes that setup as it is in the repository. Everything below names
the file it comes from, so you can check it there.

## What runs, and when

- **Workflow:** `.github/workflows/bench.yml`. Its schedule is `cron: '0 1 * * 0'`, Sunday
  01:00 UTC. GitHub starts scheduled runs late, often by hours, so treat that as nominal.
  It can also be started by hand (`workflow_dispatch`), with an optional suite and sample size.
- **Runner script:** `scripts/run_bench.py run` runs one suite and writes the result.
- **Settings:** `bench/config.toml` names the suite to run by default (`terminal-bench`), the
  provider and model, and per-suite settings (sample size, concurrency, turn limit).

These files, with the rest of `bench/`, are protected from yoyo's own evolution loop, so the
thing being measured cannot bend the measurement.

### The model it uses

The benchmark runs on **its own model**, set in `bench/config.toml` (today `deepseek` /
`deepseek-flash`, thinking `high`). That is not the model yoyo's evolution loop runs on
(`.yoyo.toml`), and changing one does not change the other. It is chosen to keep a weekly run
cheap; the latest run cost about $1.09 (`cost_usd` in `bench/results/latest.json`).

### The suites

Each suite is a module under `bench/suites/` (the contract is in `bench/suites/__init__.py`):

- **`terminal_bench`**: Terminal-Bench 2.x (`terminal-bench@2.0`) through
  [Harbor](https://github.com/laude-institute/harbor). Hard, multi-step tasks in a Linux
  terminal, each in its own container with its own checker. yoyo runs inside the task
  container (`bench/harbor_yoyo_agent.py`), so this suite needs Docker, Harbor and a static
  x86_64 Linux build of yoyo, which the workflow builds.
- **`polyglot`**: Aider's polyglot benchmark, 225 Exercism exercises in C++, Go, Java,
  JavaScript, Python and Rust, run on the host. After yoyo stops, every non-solution file is
  restored and the original tests run once. yoyo may run the tests while it works, so this is
  not Aider's two-attempt protocol and the score is not comparable to Aider's leaderboard. The
  suite's own notes (`bench/suites/polyglot.py`, `bench/config.toml`) record it as saturated
  (225 of 225, 2026-12-14) and keep it as a cheap regression check.

When a run uses a sample rather than every task, the tasks are drawn with a seed from the ISO
week, so a rerun in the same week draws the same tasks (`scripts/run_bench.py`).

### How a run is scored

`scripts/run_bench.py` sorts every task into one of four outcomes: `solved`, `failed`,
`yoyo_error` (yoyo stopped on its own error) and `env_error` (the machinery failed: an image
pull, the disk, the checker). The score is solved / (solved + failed + yoyo_error).
`env_error` tasks are listed but not counted, because they say nothing about yoyo. If more than
half of a run's tasks are `env_error`, the run is not recorded and the last result stays. A run
with no API key for the benchmark's provider refuses to start rather than recording every task
as failed.

## Where results land

- `bench/results/latest.json`: the newest run in full, with every task's outcome.
- `bench/results/history.jsonl`: one line per recorded run, appended by each run.
- The site's **outside tests** page, `bench.html` on
  [yologdev.github.io/yoyo-evolve](https://yologdev.github.io/yoyo-evolve/bench.html), built by
  `scripts/build_site.py` from the history file: the latest score, a chart of every run with
  error bars, and a per-task table.
- yoyo itself reads the result each session as facts (`scripts/run_bench.py --render`, shown by
  `scripts/yoyo_context.sh`). It is a mirror, not a gate: nothing is reverted or planned
  automatically from it.

A run's transcripts are uploaded as the `bench-transcripts` artifact of its workflow run; the
`run_url` in the result links to it.

## The latest result

From `bench/results/latest.json`: **Terminal-Bench, 13 of 20 solved (65%) on 2026-12-14**, yoyo
v0.7.1 on `deepseek/deepseek-flash`, no yoyo errors and no machinery errors. That run used a
sample of 20 tasks (its `settings.sample`). `bench/config.toml` now sets `sample = 0`, every task,
for the suite's scheduled runs. Check the file or the site page for anything newer than this
paragraph.

## Read with care

The public page says this, and it applies here too:

- **These numbers are not comparable to public leaderboards.** It is one attempt per task, on
  the benchmark's own model, and a run may use only a sample of the tasks.
- A task the test machinery broke on is listed and not counted. yoyo stopping on its own
  error, or on one nobody could explain, is counted against it.
- On the latest run (20 tasks) one standard error is about 10 points either way (the page's own
  figure, `bench_interval` in `scripts/build_site.py`), and chance alone moves
  a score further than one standard error about one run in three. A change between two runs has
  to be well beyond that before it means anything.

So the score answers "does yoyo still do what it did?", not "how does yoyo rank?".

## HumanEval-lite: a small local check

Separate from the weekly benchmark, `scripts/bench/` holds a tiny HumanEval adapter you can run
yourself. It is five problems written into the script, not the 164-problem dataset, and it
publishes no number.

- `scripts/bench/humaneval_one.sh [problem]` sends one problem (a function signature and
  docstring) to yoyo with `--prompt ... --output-format text`, captures the completion and
  scores it against that problem's canonical tests, printing `=== RESULT: PASS ===` or
  `=== RESULT: FAIL ===` (exit 0 or 1). Problems: `has_close_elements` (the default), `add`,
  `truncate_number`, `below_zero`, `greatest_common_divisor`. An unknown name prints the list
  and exits 1.
- `scripts/bench/humaneval_run.sh [problem ...]` runs each problem through `humaneval_one.sh`
  (it reads the problem list from that script's `AVAILABLE_PROBLEMS=` line) and ends with one
  line such as `HumanEval-lite: 5/5 passed (100.0%)`. A harness crash is reported apart from a
  wrong answer. It exits 0 only if every problem passed.

```bash
ANTHROPIC_API_KEY=sk-... ./scripts/bench/humaneval_run.sh
YOYO_BIN=./target/release/yoyo ANTHROPIC_API_KEY=sk-... ./scripts/bench/humaneval_one.sh add
```

Without `YOYO_BIN` the script runs `cargo build --release` first. It refuses to start without
`ANTHROPIC_API_KEY` set, but passes no `--provider` or `--model`, so yoyo uses whatever your
config resolves to. Scoring needs `python3` (stdlib only); without it scoring is skipped and the
script exits 0. To add a problem, add a `case` branch and its name to `AVAILABLE_PROBLEMS` in
`humaneval_one.sh`, and its test pairs to the scorer's `CHECKS` dict.
