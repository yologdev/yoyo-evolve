#!/usr/bin/env python3
"""scripts/run_bench.py — run the outside benchmark named in bench/config.toml and record what happened.

    run_bench.py run [--suite NAME] [--sample N] [--yoyo-bin P] [--yoyo-linux-bin P] [--work DIR]
                     [--transcripts DIR] [--run-url URL]
        runs one suite and writes bench/results/latest.json, adding one line to bench/results/history.jsonl
        (the run's facts and each task's outcome)
    run_bench.py --render
        prints the facts block scripts/yoyo_context.sh shows every session (=== OUTSIDE TESTS ===)

Where it runs: .github/workflows/bench.yml, weekly, on a hosted runner, never inside an evolve session
(a full Terminal-Bench run takes hours). The workflow commits bench/results/; the next session reads them.

Pluggable: the suite is a module under bench/suites/ with run(ctx) -> rows (the contract is in
bench/suites/__init__.py). This file owns what a suite must not: which rows count, the score, the
result file and the block. Like scripts/run_probes.py, it is a mirror, not a gate: nothing is reverted,
blocked or planned on what it prints, and the block asks nothing of him. It is in PROTECTED_PATHS, with
bench/, so the measurement cannot be bent by the one being measured.

The score is solved / (solved + failed + yoyo_error). env_error rows (the machinery failed: an image pull,
the disk, the checker) are listed but left out, since they say nothing about yoyo.
"""
import datetime
import importlib
import json
import os
import subprocess
import sys
import tempfile
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
CONFIG = ROOT / "bench" / "config.toml"
RESULTS = ROOT / "bench" / "results"
LATEST, HISTORY = RESULTS / "latest.json", RESULTS / "history.jsonl"
ARENA = RESULTS / "arena.json"  # the public board's listing, kept by the creator by hand (see render_arena)
OUTCOMES = ("solved", "failed", "yoyo_error", "env_error")
MAX_BLOCK = 1800  # characters; the block goes into every session's prompt
MAX_ARENA = 2400  # the board's paragraph has its own cap, so a long weekly note cannot crowd it out
# A run whose machinery failed this often says nothing about yoyo: it is refused, and the last result stays.
MAX_ENV_SHARE = 0.5


def load_config(path=CONFIG) -> dict:
    with open(path, "rb") as f:
        return tomllib.load(f)


def load_suite(name: str):
    sys.path.insert(0, str(ROOT / "bench"))
    return importlib.import_module("suites." + name.replace("-", "_"))


def key_var(provider: str) -> str:
    sys.path.insert(0, str(ROOT / "bench"))
    from yoyo_stats import key_var as kv
    return kv(provider)


def summarize(rows: list[dict]) -> dict:
    counts = {k: sum(1 for r in rows if r.get("outcome") == k) for k in OUTCOMES}
    bad = [r for r in rows if r.get("outcome") not in OUTCOMES]
    if bad:
        raise ValueError(f"suite returned an unknown outcome: {bad[0]}")
    scored = counts["solved"] + counts["failed"] + counts["yoyo_error"]
    cost = sum(r["cost_usd"] for r in rows if isinstance(r.get("cost_usd"), (int, float)))
    return {"counts": counts, "scored": scored, "score": round(counts["solved"] / scored, 4) if scored else None,
            "cost_usd": round(cost, 4)}


def yoyo_version(binary: str | None) -> str | None:
    if not binary:
        return None
    try:
        return subprocess.run([binary, "--version"], capture_output=True, text=True, timeout=30).stdout.strip() or None
    except (OSError, subprocess.SubprocessError) as e:
        print(f"bench: could not read the version of {binary}: {e}", file=sys.stderr)
        return None


def cmd_run(args: dict) -> int:
    cfg = load_config()
    suite = args.get("suite") or cfg["suite"]
    # Without the key yoyo stops on its first turn and every task would read as failed.
    var = key_var(cfg["provider"])
    if not os.environ.get(var):
        print(f"bench: {var} is not set; nothing was run and the last result stays", file=sys.stderr)
        return 1
    settings = dict((cfg.get("suites") or {}).get(suite) or {})
    if args.get("sample") is not None:
        settings["sample"] = int(args["sample"])
    work = Path(args.get("work") or tempfile.mkdtemp(prefix="bench-"))
    transcripts = Path(args.get("transcripts") or work / "transcripts")
    work.mkdir(parents=True, exist_ok=True)
    transcripts.mkdir(parents=True, exist_ok=True)
    today = datetime.date.today()
    # One level for the run and for its record: the suite's own if it names one, else the benchmark's.
    thinking = settings.get("thinking") or cfg.get("thinking") or "off"
    ctx = {"provider": cfg["provider"], "model": cfg["model"], "thinking": thinking, "settings": settings,
           "yoyo_bin": args.get("yoyo_bin"), "yoyo_linux_bin": args.get("yoyo_linux_bin"),
           "work_dir": str(work), "transcripts_dir": str(transcripts),
           "seed": int(today.strftime("%G%V"))}  # one sample per ISO week: a rerun the same week draws the same tasks
    rows = load_suite(suite).run(ctx)
    s = summarize(rows)
    c = s["counts"]
    if not rows or not s["scored"] or c["env_error"] > MAX_ENV_SHARE * len(rows):
        print(f"bench: the machinery failed on {c['env_error']} of {len(rows)} tasks; this run is not recorded and "
              "the last result stays. First failures:", file=sys.stderr)
        for r in [r for r in rows if r["outcome"] == "env_error"][:5]:
            print(f"  {r['task']}: {r['detail']}", file=sys.stderr)
        return 1
    sha = subprocess.run(["git", "-C", str(ROOT), "rev-parse", "--short", "HEAD"], capture_output=True, text=True).stdout.strip()
    result = {"suite": suite, "date": today.isoformat(), "provider": cfg["provider"], "model": cfg["model"],
              "yoyo": yoyo_version(args.get("yoyo_bin") or args.get("yoyo_linux_bin")), "commit": sha or None,
              "thinking": thinking, "settings": settings, "run_url": args.get("run_url"), **s,
              "tasks": sorted(rows, key=lambda r: (OUTCOMES.index(r["outcome"]), r["task"]))}
    RESULTS.mkdir(parents=True, exist_ok=True)
    # latest.json is the weekly suite's (bench/config.toml): every session reads it as OUTSIDE TESTS. A run
    # of another suite by hand keeps its own file beside it and does not replace that note.
    latest = LATEST if suite == cfg["suite"] else RESULTS / f"latest-{suite}.json"
    latest.write_text(json.dumps(result, indent=1) + "\n")
    with open(HISTORY, "a") as f:
        line = {k: result[k] for k in ("date", "suite", "provider", "model", "yoyo", "commit", "counts", "score", "cost_usd", "run_url")}
        # Whether the rules of work were given with each task (bench/yoyo_stats.py, work_rules), and at what effort. latest-*.json is
        # replaced by the next run, so this line is the only lasting record of it; runs before 2026-12-24 have
        # no key and ran without the rules.
        line["work_rules"] = bool(settings.get("work_rules"))
        line["thinking"] = thinking
        # Each task's outcome is kept per run: latest.json holds only the newest run, and a sampled run's
        # tasks differ by week, so the page of runs (scripts/build_site.py) needs every run's own list.
        line["tasks"] = {r["task"]: r["outcome"] for r in result["tasks"]}
        f.write(json.dumps(line) + "\n")
    print(f"bench: {suite} {c['solved']}/{s['scored']} solved, {c['yoyo_error']} yoyo errors, {c['env_error']} machine errors, ${s['cost_usd']}")
    return 0


def names(rows, limit):
    out = [r["task"] for r in rows][:limit]
    return ", ".join(out) + (f" and {len(rows) - limit} more" if len(rows) > limit else "")


def render(latest=LATEST, history=HISTORY, arena=None) -> str:
    board = render_arena(Path(latest).parent / "arena.json" if arena is None else arena)
    return _render_weekly(latest, history) + (f"\n\n{board}" if board else "")


def _render_weekly(latest, history) -> str:
    if not Path(latest).exists():
        return "No outside test has run yet. The harness runs one weekly; bench/config.toml names which."
    try:
        r = json.loads(Path(latest).read_text())
        c, tasks = r["counts"], r["tasks"]
        return _render(r, c, tasks, history)
    except (OSError, ValueError, KeyError, TypeError) as e:
        return f"The last outside test's result, bench/results/latest.json, is unreadable ({type(e).__name__}: {e})."


def render_arena(path=ARENA) -> str:
    """yoyo's standing on the public board, from the record the creator keeps (bench/results/arena.json).

    The weekly result above is a run of the harness's own; this is a listing reviewed and scored by the
    board's maintainer, and the page yoyo.meme/tests and the creator's public posts state it. Without it a
    session asked about the ranking knows only the weekly number, which is a different test. It is what
    happened and what is known or suspected to have cost points (each cause carries its cost, or says it is
    unmeasured), not a list of work: which to take is the planner's choice like any other. Absent file:
    nothing. Unreadable or misshapen in any way: one line that says so, because "no listing" and "could not
    read it" differ, and never an exception: this runs as the last step of the weekly job and in every
    session's context, and neither may fail over an optional paragraph.
    """
    path = Path(path)
    if not path.exists():
        return ""
    try:
        a = json.loads(path.read_text(encoding="utf-8"))
        l = a["listed"]
        lines = [f"On the public board FrontierHarness Arena ({a['board_url']}), run on the creator's account and scored "
                 f"by the board's maintainer, not by you or this harness: listed {l['date']}, passed {int(l['passed'])} of "
                 f"{int(l['scored'])} on {a['model']}, {ordinal(int(l['rank']))} of {int(l['entries'])} entries on pass rate."]
        places = [f"{ordinal(int(p['place']))} of {int(p['of'])} on {p['what']}" for p in a.get("places") or []]
        if places:
            lines.append(f"Other rankings on that page as of {a.get('places_date') or l['date']}: " + ", ".join(places) + "."
                         + (f" {a['places_note']}" if a.get("places_note") else ""))
        if a.get("goal"):
            lines.append(f"The creator's goal: {a['goal']}.")
        gaps = [g for g in a.get("gaps") or [] if g.get("title") and g.get("text")]
        if gaps:
            missed = int(l["scored"]) - int(l["passed"])
            lines.append(f"What the public record (yoyo.meme/tests, where you are \"he\" and \"yoyo\") says about some of "
                         f"the {missed} points not scored; it does not account for all of them:")
            lines += [f"- {g['title']} (cost: {g.get('cost') or 'not known'}) {g['text']}" for g in gaps]
        text = "\n".join(lines)
        return text if len(text) <= MAX_ARENA else text[:MAX_ARENA - 1] + "…"
    except Exception as e:  # every shape of a hand-kept file: see the docstring
        return f"The public board's record, bench/results/arena.json, is unreadable ({type(e).__name__}: {e})."


def ordinal(n: int) -> str:
    return f"{n}{'th' if 10 <= n % 100 <= 20 else {1: 'st', 2: 'nd', 3: 'rd'}.get(n % 10, 'th')}"


def _render(r, c, tasks, history) -> str:
    pct = f"{round(100 * r['score'])}%" if r.get("score") is not None else "no score"
    lines = [f"Run by the harness, not by you: {r['suite']} on {r['date']}, {r.get('yoyo') or 'yoyo'} with "
             f"{r['provider']}/{r['model']}, the benchmark's own model (bench/config.toml), not the loop's.",
             f"Solved {c['solved']} of {r['scored']} ({pct})."
             + (f" {c['env_error']} more were stopped by the test machinery and are not counted." if c["env_error"] else "")]
    past = []
    try:
        for l in Path(history).read_text().splitlines():
            try:
                past.append(json.loads(l))
            except ValueError:
                continue  # one bad line does not hide the others
    except OSError:
        pass
    past = [p for p in past if isinstance(p, dict)]
    past = [p for p in past if p.get("suite") == r["suite"] and p.get("date") != r["date"] and p.get("score") is not None][-3:]
    if past:
        lines.append("Earlier runs: " + ", ".join(f"{round(100 * p['score'])}% ({p['date']})" for p in reversed(past)) + ".")
    errs = [t for t in tasks if t["outcome"] == "yoyo_error"]
    if errs:
        by = {}
        for t in errs:
            by.setdefault(t.get("detail") or "no message", []).append(t)
        kinds = sorted(by.items(), key=lambda kv: -len(kv[1]))
        for msg, ts in kinds[:3]:
            lines.append(f"Stopped on your own error before doing the work ({len(ts)}: {names(ts, 6)}): \"{msg[:200]}\"")
        if len(kinds) > 3:
            rest = [t for _, ts in kinds[3:] for t in ts]
            lines.append(f"{len(kinds) - 3} more kinds of your own error ({len(rest)}: {names(rest, 6)}).")
    failed = [t for t in tasks if t["outcome"] == "failed"]
    if failed:
        slow = [t for t in failed if t.get("detail") == "ran out of time"]
        lines.append(f"Not solved ({len(failed)}): {names(failed, 25)}."
                     + (f" Of these, out of time: {names(slow, 10)}." if slow else ""))
    if r.get("run_url"):
        lines.append(f"Transcripts of every task: the bench-transcripts artifact of {r['run_url']} (gh run download). "
                     "Per-task details are in bench/results/latest.json.")
    text = "\n".join(lines)
    return text if len(text) <= MAX_BLOCK else text[:MAX_BLOCK - 1] + "…"


def main(argv: list[str]) -> int:
    if argv[:1] == ["--render"]:
        print(render())
        return 0
    if argv[:1] != ["run"]:
        print(__doc__, file=sys.stderr)
        return 2
    args, it = {}, iter(argv[1:])
    for a in it:
        if not a.startswith("--"):
            print(f"unexpected argument: {a}", file=sys.stderr)
            return 2
        args[a[2:].replace("-", "_")] = next(it, None)
    return cmd_run(args)


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
