"""Terminal-Bench 2.x through Harbor (https://github.com/laude-institute/harbor).

Hard, multi-step tasks in a Linux terminal, each in its own container, each with its own checker.
yoyo runs inside the task container (bench/harbor_yoyo_agent.py), so this suite needs Docker, Harbor
(`pip install harbor`) and a static x86_64 Linux build of yoyo (ctx["yoyo_linux_bin"]). The task images
are x86_64 only; on an ARM machine they run emulated and slowly.
"""
import json
import os
import random
import re
import shutil
import subprocess
from pathlib import Path

from yoyo_stats import error_messages, stderr_tail

BENCH_DIR = Path(__file__).resolve().parent.parent
# Harbor's failures that are the machinery's, not the agent's. NonZeroAgentExitCodeError is among them
# because the adapter's command ends with `echo "yoyo exit $?"`: it exits non-zero only when the container
# command itself was killed (exit 255 when Docker's storage went read-only in the 2026-12-14 pilot).
ENV_EXCEPTIONS = {"RuntimeError", "RewardFileNotFoundError", "RewardFileEmptyError", "VerifierTimeoutError",
                  "EnvironmentStartTimeoutError", "DockerException", "DownloadError", "CancelledError",
                  "NonZeroAgentExitCodeError"}


def run(ctx: dict) -> list[dict]:
    s = ctx["settings"]
    harbor = os.environ.get("HARBOR_BIN", "harbor")
    work = Path(ctx["work_dir"])
    tasks_dir = work / "tasks"
    subprocess.run([harbor, "download", s["dataset"], "-o", str(tasks_dir), "--overwrite"], check=True,
                   stdout=subprocess.DEVNULL)
    names = sorted(p.parent.name for p in tasks_dir.rglob("task.toml"))
    if not names:
        raise RuntimeError(f"no tasks found after downloading {s['dataset']}")
    n = int(s.get("sample") or 0)
    if 0 < n < len(names):
        names = sorted(random.Random(ctx["seed"]).sample(names, n))

    env = {**os.environ, "PYTHONPATH": f"{BENCH_DIR}{os.pathsep}{os.environ.get('PYTHONPATH', '')}",
           "YOYO_LINUX_BIN": ctx["yoyo_linux_bin"], "YOYO_MAX_TURNS": str(s.get("max_turns", 150)),
           "YOYO_THINKING": ctx.get("thinking") or "off"}
    base = [harbor, "run", "-d", s["dataset"], "-a", "harbor_yoyo_agent:Yoyo",
            "-m", f"{ctx['provider']}/{ctx['model']}", "-o", str(work / "jobs"),
            "-n", str(s.get("concurrency", 2)), "--skip-credential-checks", "-y", "-q"]
    for k in ("agent_timeout_multiplier", "verifier_timeout_multiplier"):
        if s.get(k):
            base += ["--" + k.replace("_", "-"), str(s[k])]
    # In batches, so the disk can be cleared between them: Harbor's own cleanup (`docker compose down
    # --rmi local`) keeps every image a task pulled, and the first full run (2026-12-20) filled 113 GB in
    # two hours and never reached its last 14 tasks.
    size = int(s.get("batch") or 0)
    batches = [names[i:i + size] for i in range(0, len(names), size)] if size > 0 else [names]
    for old in (work / "jobs").glob("bench*"):
        shutil.rmtree(old, ignore_errors=True)  # a reused work dir must not lend this run an old run's trials
    results, last = [], None
    for i, batch in enumerate(batches):
        print(f"terminal-bench: batch {i + 1} of {len(batches)} ({len(batch)} tasks), {free_gb(work)} GB free", flush=True)
        cmd = base + ["--job-name", f"bench-{i:02d}"]
        for t in batch:
            cmd += ["-i", t]
        # Harbor exits non-zero when trials fail; the trials are read below either way.
        last = subprocess.run(cmd, env=env, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE, text=True)
        results += sorted((work / "jobs" / f"bench-{i:02d}").glob("*/result.json"))
        prune_docker()
    if not results:
        raise RuntimeError(f"harbor run exited {last.returncode} and wrote no trial: {last.stderr.strip()[-600:]}")

    rows, seen = [], set()
    for res in results:
        trial = res.parent
        row = classify(json.loads(res.read_text()), trial)
        if row["task"] not in names:
            raise RuntimeError(f"a trial for {row['task']!r}, which is not one of the tasks asked for")
        seen.add(row["task"])
        rows.append(row)
        dest = Path(ctx["transcripts_dir"]) / row["task"]
        if (trial / "agent").is_dir():
            shutil.copytree(trial / "agent", dest, dirs_exist_ok=True)
        for f in ("verifier/test-stdout.txt", "trial.log"):
            if (trial / f).is_file():
                dest.mkdir(parents=True, exist_ok=True)
                shutil.copy(trial / f, dest / Path(f).name)
    for t in names:
        if t not in seen:
            rows.append({"task": t, "outcome": "env_error", "detail": "no trial result (the run stopped before it)",
                         "cost_usd": None, "turns": None, "seconds": None})
    return rows


def free_gb(path: Path) -> int:
    return shutil.disk_usage(path).free // 2**30


def prune_docker() -> None:
    """Remove every image, volume and build layer no container is using. Only where BENCH_PRUNE_DOCKER=1
    says the machine is the benchmark's own (bench.yml sets it): on anyone's own machine this would delete
    their images, so there the suite leaves Docker alone and the disk is theirs to watch."""
    if os.environ.get("BENCH_PRUNE_DOCKER") != "1":
        return
    for cmd in (["docker", "system", "prune", "-af", "--volumes"], ["docker", "builder", "prune", "-af"]):
        p = subprocess.run(cmd, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE, text=True)
        if p.returncode != 0:
            print(f"WARNING: bench: `{' '.join(cmd)}` exited {p.returncode}: {p.stderr.strip()[-200:]}", flush=True)


def classify(r: dict, trial: Path) -> dict:
    task = r.get("task_name") or trial.name.split("__")[0]
    agent = r.get("agent_result") or {}
    reward = ((r.get("verifier_result") or {}).get("rewards") or {}).get("reward")
    exc = r.get("exception_info") or {}
    exc_type, exc_msg = exc.get("exception_type"), str(exc.get("exception_message") or "")
    err = (trial / "agent" / "yoyo.err").read_text(errors="replace") if (trial / "agent" / "yoyo.err").exists() else ""
    exits = re.findall(r"yoyo exit (\d+)", err)
    yoyo_exit = int(exits[-1]) if exits else None
    turns = (agent.get("metadata") or {}).get("turns")
    msgs = error_messages(trial / "agent" / "yoyo.jsonl")
    secs = None
    if (r.get("agent_execution") or {}).get("started_at") and (r.get("agent_execution") or {}).get("finished_at"):
        from datetime import datetime
        a, b = r["agent_execution"]["started_at"], r["agent_execution"]["finished_at"]
        secs = round((datetime.fromisoformat(b.replace("Z", "+00:00")) - datetime.fromisoformat(a.replace("Z", "+00:00"))).total_seconds())

    # yoyo stopped on its own error before getting anywhere: a harness finding, whatever the checker says.
    # With no errorMessage (a missing key, a panic) the reason is the last line it printed to stderr.
    if yoyo_exit not in (None, 0) and (turns or 0) <= 1:
        outcome, detail = "yoyo_error", (msgs[-1] if msgs else stderr_tail(err) or f"exited {yoyo_exit}, no message")
    elif reward is not None:
        outcome = "solved" if reward >= 1 else "failed"
        detail = "" if outcome == "solved" else ("ran out of time" if exc_type == "AgentTimeoutError" else "the task's checks failed")
        if outcome == "failed" and yoyo_exit not in (None, 0):
            detail = f"yoyo exited {yoyo_exit}: " + (msgs[-1] if msgs else stderr_tail(err))
    elif exc_type == "AgentTimeoutError":
        outcome, detail = "failed", "ran out of time"
    elif exc_type in ENV_EXCEPTIONS or "No space left" in exc_msg or "is not running" in exc_msg:
        known = next((k for k in ("No space left on device", "is not running", "No reward file found") if k in exc_msg), None)
        outcome, detail = "env_error", f"{exc_type}: {known or exc_msg.strip()[:160]}"
    else:
        # Not a failure we know to be the machinery's (yoyo's own install, the adapter): counted, so a new
        # kind of breakage lowers the score where it shows instead of leaving the denominator unseen.
        outcome, detail = "yoyo_error", f"unclassified {exc_type or 'no verdict'}: {exc_msg.strip()[:160]}"
    return {"task": task, "outcome": outcome, "detail": detail[:240], "cost_usd": agent.get("cost_usd"),
            "turns": turns, "seconds": secs}
