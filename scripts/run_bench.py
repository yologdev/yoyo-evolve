#!/usr/bin/env python3
"""scripts/run_bench.py — run the outside benchmark named in bench/config.toml and record what happened.

    run_bench.py run [--suite NAME] [--sample N] [--yoyo-bin P] [--yoyo-linux-bin P] [--work DIR]
                     [--transcripts DIR] [--run-url URL]
        runs one suite and writes bench/results/latest.json, adding one line to bench/results/history.jsonl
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
OUTCOMES = ("solved", "failed", "yoyo_error", "env_error")
MAX_BLOCK = 1800  # characters; the block goes into every session's prompt


def load_config(path=CONFIG) -> dict:
    with open(path, "rb") as f:
        return tomllib.load(f)


def load_suite(name: str):
    sys.path.insert(0, str(ROOT / "bench"))
    return importlib.import_module("suites." + name.replace("-", "_"))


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
    except (OSError, subprocess.SubprocessError):
        return None


def cmd_run(args: dict) -> int:
    cfg = load_config()
    suite = args.get("suite") or cfg["suite"]
    settings = dict((cfg.get("suites") or {}).get(suite) or {})
    if args.get("sample") is not None:
        settings["sample"] = int(args["sample"])
    work = Path(args.get("work") or tempfile.mkdtemp(prefix="bench-"))
    transcripts = Path(args.get("transcripts") or work / "transcripts")
    work.mkdir(parents=True, exist_ok=True)
    transcripts.mkdir(parents=True, exist_ok=True)
    today = datetime.date.today()
    ctx = {"provider": cfg["provider"], "model": cfg["model"], "thinking": cfg.get("thinking"), "settings": settings,
           "yoyo_bin": args.get("yoyo_bin"), "yoyo_linux_bin": args.get("yoyo_linux_bin"),
           "work_dir": str(work), "transcripts_dir": str(transcripts),
           "seed": int(today.strftime("%G%V"))}  # one sample per ISO week: a rerun the same week draws the same tasks
    rows = load_suite(suite).run(ctx)
    s = summarize(rows)
    sha = subprocess.run(["git", "-C", str(ROOT), "rev-parse", "--short", "HEAD"], capture_output=True, text=True).stdout.strip()
    result = {"suite": suite, "date": today.isoformat(), "provider": cfg["provider"], "model": cfg["model"],
              "yoyo": yoyo_version(args.get("yoyo_bin") or args.get("yoyo_linux_bin")), "commit": sha or None,
              "settings": settings, "run_url": args.get("run_url"), **s,
              "tasks": sorted(rows, key=lambda r: (OUTCOMES.index(r["outcome"]), r["task"]))}
    RESULTS.mkdir(parents=True, exist_ok=True)
    LATEST.write_text(json.dumps(result, indent=1) + "\n")
    with open(HISTORY, "a") as f:
        f.write(json.dumps({k: result[k] for k in ("date", "suite", "provider", "model", "yoyo", "commit", "counts", "score", "cost_usd", "run_url")}) + "\n")
    c = s["counts"]
    print(f"bench: {suite} {c['solved']}/{s['scored']} solved, {c['yoyo_error']} yoyo errors, {c['env_error']} machine errors, ${s['cost_usd']}")
    return 0


def names(rows, limit):
    out = [r["task"] for r in rows][:limit]
    return ", ".join(out) + (f" and {len(rows) - limit} more" if len(rows) > limit else "")


def render(latest=LATEST, history=HISTORY) -> str:
    try:
        r = json.loads(Path(latest).read_text())
    except (OSError, ValueError):
        return "No outside test has run yet. The harness runs one weekly; bench/config.toml names which."
    c, tasks = r["counts"], r["tasks"]
    pct = f"{round(100 * r['score'])}%" if r.get("score") is not None else "no score"
    lines = [f"Run by the harness, not by you: {r['suite']} on {r['date']}, {r.get('yoyo') or 'yoyo'} with "
             f"{r['provider']}/{r['model']}, a cheaper model than your own, so that what the harness gets wrong shows.",
             f"Solved {c['solved']} of {r['scored']} ({pct})."
             + (f" {c['env_error']} more were stopped by the test machinery and are not counted." if c["env_error"] else "")]
    try:
        past = [json.loads(l) for l in Path(history).read_text().splitlines() if l.strip()]
    except OSError:
        past = []
    past = [p for p in past if p.get("suite") == r["suite"] and p.get("date") != r["date"] and p.get("score") is not None][-3:]
    if past:
        lines.append("Earlier runs: " + ", ".join(f"{round(100 * p['score'])}% ({p['date']})" for p in reversed(past)) + ".")
    errs = [t for t in tasks if t["outcome"] == "yoyo_error"]
    if errs:
        by = {}
        for t in errs:
            by.setdefault(t.get("detail") or "no message", []).append(t)
        for msg, ts in list(by.items())[:3]:
            lines.append(f"Stopped on your own error before doing the work ({len(ts)}: {names(ts, 6)}): \"{msg[:200]}\"")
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
