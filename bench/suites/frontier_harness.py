"""FrontierHarness Eval's 25-task set (https://frontierharness.org, "Arena" rules), through Harbor.

The same tasks for every coding agent, several attempts each, so the published numbers of other agents on
the same model are something to stand yoyo's next to. The tasks are Terminal-Bench tasks in a Harbor hub
dataset, so this is the Terminal-Bench suite with another dataset and `attempts` in its settings.

Not an official result: the board takes runs made on its sponsor's sandboxes, through its model proxy. This
one runs in Docker on a GitHub runner with bench/config.toml's provider and model, at the suite's own
thinking level (the board's reference setting, max) and with the board's rules of work. Run by hand (bench.yml, suite = frontier-harness); the weekly run stays on bench/config.toml's
`suite`.
"""
from suites import terminal_bench


def run(ctx: dict) -> list[dict]:
    return terminal_bench.run(ctx)
