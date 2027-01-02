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

from yoyo_stats import error_messages, stderr_tail, work_rules

BENCH_DIR = Path(__file__).resolve().parent.parent
# Harbor's failures that are the machinery's, not the agent's. NonZeroAgentExitCodeError is among them
# because the adapter's command ends with `echo "yoyo exit $?"`: it exits non-zero only when the container
# command itself was killed (exit 255 when Docker's storage went read-only in the 2026-12-14 pilot).
ENV_EXCEPTIONS = {"RuntimeError", "RewardFileNotFoundError", "RewardFileEmptyError", "VerifierTimeoutError",
                  "EnvironmentStartTimeoutError", "DockerException", "DownloadError", "CancelledError",
                  "NonZeroAgentExitCodeError",
                  # Raised only inside Verifier.verify() (harbor 0.28.0, harbor/verifier/verifier.py), which
                  # trial/single_step.py runs after _run_agent(): the agent had finished. Harbor's own error
                  # policy (models/trial/error_policy.py) gives these two should_grade=False: infrastructure.
                  # #1349: raman-fitting's docker cp hit ENOSPC there and the row read as yoyo's own error.
                  # Not VerifierOutputParseError: Harbor grades it (should_grade=True), since the checker ran
                  # and wrote a non-numeric reward, which an agent that damaged the environment can cause.
                  "AddTestsDirError", "DownloadVerifierDirError"}
LOW_DISK_GB = 25    # under this before a batch, say so: a batch of large images can take that much
PRUNE_SECS = 900    # a prune that hangs must not hold the job to its time limit


def run(ctx: dict) -> list[dict]:
    s = ctx["settings"]
    # The rules of work (bench/yoyo_stats.py, work_rules): a real boolean, and the text read here, once, before
    # anything is downloaded or started. Inside a trial the same failure would be one "yoyo_error" per attempt
    # and a recorded score of zero; here it ends the run with nothing recorded.
    if not isinstance(s.get("work_rules", False), bool):
        raise ValueError(f"work_rules must be true or false, got {s.get('work_rules')!r}")
    if s.get("work_rules"):
        work_rules()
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
           "YOYO_THINKING": ctx.get("thinking") or "off",  # the suite's own level if it names one (scripts/run_bench.py)
           # The Arena's rules of work in the system prompt of each task (bench/harbor_yoyo_agent.py, work_rules).
           "YOYO_WORK_RULES": "1" if s.get("work_rules") else "0"}
    base = [harbor, "run", "-d", s["dataset"], "-a", "harbor_yoyo_agent:Yoyo",
            "-m", f"{ctx['provider']}/{ctx['model']}", "-o", str(work / "jobs"),
            "-n", str(s.get("concurrency", 2)), "--skip-credential-checks", "-y", "-q"]
    # More than one attempt per task (`attempts`): Harbor runs each task that many times (-k), and each
    # attempt is its own row, "<task> #<n>", so the score is passes over scored attempts.
    attempts = max(1, int(s.get("attempts") or 1))
    if attempts > 1:
        base += ["-k", str(attempts)]
    # A dataset from Harbor's hub ("org/name@tag") names its tasks "org/task", and -i matches that whole
    # name; the registry's ("terminal-bench@2.0") names them bare.
    pattern = "*/{}" if "/" in s["dataset"].split("@")[0] else "{}"
    for k in ("agent_timeout_multiplier", "verifier_timeout_multiplier"):
        if s.get(k):
            base += ["--" + k.replace("_", "-"), str(s[k])]
    # In batches, so the disk can be cleared between them: Harbor's own cleanup (`docker compose down
    # --rmi local`) keeps every image a task pulled, and the first full run (2026-12-20) filled 113 GB in
    # two hours: 14 tasks never started and 4 more were cut off.
    size = int(s.get("batch") or 0)
    batches = [names[i:i + size] for i in range(0, len(names), size)] if size > 0 else [names]
    for old in (work / "jobs").glob("bench*"):
        shutil.rmtree(old, ignore_errors=True)  # a reused work dir must not lend this run an old run's trials
    results, last, why = [], None, {}
    for i, batch in enumerate(batches):
        free = free_gb(work)
        print(f"terminal-bench: batch {i + 1} of {len(batches)} ({len(batch)} tasks), {free} GB free", flush=True)
        if free < LOW_DISK_GB:
            print(f"::warning::bench: {free} GB free before batch {i + 1} of {len(batches)}: the disk may fill inside it", flush=True)
        cmd = base + ["--job-name", f"bench-{i:02d}"]
        for t in batch:
            cmd += ["-i", pattern.format(t)]
        # Harbor exits non-zero when trials fail; the trials are read below either way.
        last = subprocess.run(cmd, env=env, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE, text=True)
        got = sorted((work / "jobs" / f"bench-{i:02d}").glob("*/result.json"))
        results += got
        if len(got) < len(batch) * attempts:
            # Said here and in each missing task's row: only the last batch's stderr outlives the loop, and
            # a batch that fell over between two good ones must not read as "the run stopped".
            tail = " ".join(last.stderr.split())[-300:]
            print(f"::warning::bench: batch {i + 1} of {len(batches)} wrote {len(got)} of {len(batch) * attempts} trials "
                  f"(harbor exited {last.returncode}): {tail or 'nothing on stderr'}", flush=True)
            for t in batch:
                why[t] = f"no trial result (batch {i + 1} of {len(batches)}, harbor exited {last.returncode}: {tail[-120:] or 'nothing on stderr'})"
        prune_docker()
    if not results:
        raise RuntimeError(f"harbor run exited {last.returncode} and wrote no trial: {last.stderr.strip()[-600:]}")

    rows, seen = [], {}
    for res in results:
        trial = res.parent
        try:
            data = json.loads(res.read_text())
        except ValueError as e:
            # A cut-off file (a full disk writes these). Its task gets the "no trial result" row below, and the
            # other batches keep their rows.
            print(f"::warning::bench: unreadable trial result {res.relative_to(work)}: {e}", flush=True)
            continue
        row = classify(data, trial)
        # A trial that ran yoyo says in its log whether the rules were given with the task. It must say what
        # this suite asked for: a run that mixes the two is not one measurement.
        said = rules_said(trial)
        # And at the effort asked: yoyo prints a note when it sends a lower level than --thinking named. A run
        # recorded at one level and made at another is the misreport this record exists to prevent.
        err = trial / "agent" / "yoyo.err"
        low = re.search(r"^note: thinking: (\S+) asked; sent as (\S+)", err.read_text(errors="replace"), re.M) if err.exists() else None
        if low:
            raise RuntimeError(f"{trial.name}: thinking {low.group(1)} was asked and {low.group(2)} was sent; set the level this model accepts")
        if said is not None and said != bool(s.get("work_rules")):
            raise RuntimeError(f"{trial.name}: the rules of work were {'on' if said else 'off'}, where the suite asked for {'on' if s.get('work_rules') else 'off'}")
        task = row["task"].split("/")[-1]
        if task not in names:
            raise RuntimeError(f"a trial for {row['task']!r}, which is not one of the tasks asked for")
        seen[task] = seen.get(task, 0) + 1
        if seen[task] > attempts:
            raise RuntimeError(f"{seen[task]} trials for {task!r}, where {attempts} were asked for")
        row["task"] = task if attempts == 1 else f"{task} #{seen[task]}"
        rows.append(row)
        dest = Path(ctx["transcripts_dir"]) / (task if attempts == 1 else f"{task}-{seen[task]}")
        if (trial / "agent").is_dir():
            shutil.copytree(trial / "agent", dest, dirs_exist_ok=True)
        for f in ("verifier/test-stdout.txt", "trial.log"):
            if (trial / f).is_file():
                dest.mkdir(parents=True, exist_ok=True)
                shutil.copy(trial / f, dest / Path(f).name)
    for t in names:
        for k in range(seen.get(t, 0) + 1, attempts + 1):
            rows.append({"task": t if attempts == 1 else f"{t} #{k}", "outcome": "env_error",
                         "detail": why.get(t, "no trial result (unreadable or missing)")[:240],
                         "cost_usd": None, "turns": None, "seconds": None})
    return rows


def free_gb(path: Path) -> int:
    return shutil.disk_usage(path).free // 2**30


def prune_docker() -> None:
    """Remove everything in Docker that no running container uses: stopped containers, images, volumes,
    networks, build layers. Only where BENCH_PRUNE_DOCKER=1 says the machine is the benchmark's own
    (bench.yml sets it): on anyone's own machine this would delete their images, so there the suite leaves
    Docker alone and the disk is theirs to watch. A prune that fails is a warning and the run goes on: the
    trials already written are worth more than stopping, and the next batch's free-space line shows the cost."""
    if os.environ.get("BENCH_PRUNE_DOCKER") != "1":
        return
    for cmd in (["docker", "system", "prune", "-af", "--volumes"], ["docker", "builder", "prune", "-af"]):
        try:
            p = subprocess.run(cmd, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE, text=True, timeout=PRUNE_SECS)
            failed = f"exited {p.returncode}: {p.stderr.strip()[-200:]}" if p.returncode != 0 else ""
        except (OSError, subprocess.TimeoutExpired) as e:
            failed = f"{type(e).__name__}: {e}"
        if failed:
            print(f"::warning::bench: `{' '.join(cmd)}` {failed}", flush=True)


def rules_said(trial: Path) -> bool | None:
    """Whether this trial's log says the rules of work were on. None when yoyo never ran in it."""
    err = trial / "agent" / "yoyo.err"
    text = err.read_text(errors="replace") if err.exists() else ""
    if not re.search(r"^yoyo exit \d+", text, re.M):
        return None
    said = re.findall(r"^arena rules: (on|off)$", text, re.M)
    if not said:
        raise RuntimeError(f"{trial.name}: yoyo ran, but its log does not say whether the rules of work were on")
    return said[-1] == "on"


def classify(r: dict, trial: Path) -> dict:
    task = r.get("task_name") or trial.name.split("__")[0]
    agent = r.get("agent_result") or {}
    reward = ((r.get("verifier_result") or {}).get("rewards") or {}).get("reward")
    exc = r.get("exception_info") or {}
    exc_type, exc_msg = exc.get("exception_type"), str(exc.get("exception_message") or "")
    # Harbor wraps the real failure (`raise DownloadVerifierDirError("Failed to download ...") from e`), so
    # the message is a fixed string; the cause is in exception_traceback (ExceptionInfo.from_exception,
    # models/trial/result.py, harbor 0.28.0: traceback.format_exception, which prints the chained cause).
    # Docker's ENOSPC text is lower-case ("no space left on device"), so the match ignores case. The phrase
    # occurs nowhere in harbor 0.28.0's source, so a traceback carries it only inside a message.
    exc_all = (exc_msg + "\n" + str(exc.get("exception_traceback") or "")).lower()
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
    elif exc_type in ENV_EXCEPTIONS or "no space left" in exc_all or "is not running" in exc_msg:
        # Only the disk phrase is read from the traceback: the other two also occur in Harbor's own source
        # lines (docker.py, verifier.py), which a traceback prints, so there they would match on code, not cause.
        known = "No space left on device" if "no space left" in exc_all else next(
            (k for k in ("is not running", "No reward file found") if k in exc_msg), None)
        outcome, detail = "env_error", f"{exc_type}: {known or exc_msg.strip()[:160]}"
    else:
        # Not a failure we know to be the machinery's (yoyo's own install, the adapter): counted, so a new
        # kind of breakage lowers the score where it shows instead of leaving the denominator unseen.
        outcome, detail = "yoyo_error", f"unclassified {exc_type or 'no verdict'}: {exc_msg.strip()[:160]}"
    return {"task": task, "outcome": outcome, "detail": detail[:240], "cost_usd": agent.get("cost_usd"),
            "turns": turns, "seconds": secs}
