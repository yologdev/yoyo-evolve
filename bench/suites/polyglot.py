"""Aider's polyglot benchmark: 225 Exercism exercises in C++, Go, Java, JavaScript, Python and Rust.

yoyo gets one exercise in a clean directory (the instructions, the files to change, the test command) and
works until it stops. Then every file except the solution files is put back from the clean copy (so an
edited test cannot count) and the original tests, un-skipped, run once: that is the verdict. yoyo may run
the tests while it works, so this is not Aider's two-attempt protocol and the score is not comparable to
Aider's leaderboard.

Saturated for yoyo on 2026-12-14 (225 of 225 on DeepSeek V4.1 Flash). Kept as a cheap regression check.
Runs on the host, not in containers: it needs python3 + pytest, go, cargo, node + npm, a JDK, and g++,
cmake, make with Boost (date_time) for C++, all of which a hosted Ubuntu runner has or apt-installs.
"""
import json
import os
import random
import re
import shutil
import subprocess
import sys
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
from yoyo_stats import agent_end_stats, error_messages, stderr_tail  # noqa: E402

LANGS = ["cpp", "go", "java", "javascript", "python", "rust"]
CMD = {
    "python": f"{sys.executable} -m pytest -q",
    "go": "go test ./...",
    "rust": "cargo test -- --include-ignored",
    "javascript": "npx jest ./*",
    "java": "./gradlew test --console=plain -q",
    "cpp": "rm -rf build && mkdir build && cd build && cmake -DEXERCISM_RUN_ALL_TESTS=1 .. >/dev/null && make",
}
YOYO_SECS, TEST_SECS = 900, 600
# What each language's tests need. A missing toolchain is the machine's failure, not yoyo's: those
# exercises are reported as env_error without running yoyo.
NEEDS = {
    "python": f"{sys.executable} -m pytest --version",
    "go": "go version",
    "rust": "cargo --version",
    "javascript": "node --version && npm --version",
    "java": "java -version",
    "cpp": "cmake --version && make --version && c++ --version && printf '#include <boost/date_time/posix_time/posix_time.hpp>\\nint main(){}' | c++ -x c++ -fsyntax-only -",
}


def missing_toolchains() -> dict:
    out = {}
    for lang, cmd in NEEDS.items():
        p = subprocess.run(cmd, shell=True, capture_output=True, text=True)
        if p.returncode != 0:
            out[lang] = (p.stderr or p.stdout).strip().splitlines()[-1:] or ["not found"]
    return out


def run(ctx: dict) -> list[dict]:
    s, work = ctx["settings"], Path(ctx["work_dir"])
    src = work / "polyglot"
    if not src.exists():
        subprocess.run(["git", "clone", "-q", s["repo"], str(src)], check=True)
    subprocess.run(["git", "-C", str(src), "checkout", "-q", s["commit"]], check=True)
    rnd, todo = random.Random(ctx["seed"]), []
    for lang in LANGS:
        names = sorted(os.listdir(src / lang / "exercises" / "practice"))
        n = int(s.get("sample") or 0)
        todo += [(lang, x) for x in (rnd.sample(names, n) if 0 < n < len(names) else names)]
    missing = missing_toolchains()
    skipped = [{"task": f"{l}/{n}", "outcome": "env_error", "detail": f"no {l} toolchain here: {missing[l][0][:160]}",
                "cost_usd": None, "turns": None, "seconds": None} for l, n in todo if l in missing]
    todo = [(l, n) for l, n in todo if l not in missing]
    deps = work / "jsdeps"
    if any(l == "javascript" for l, _ in todo) and not (deps / "node_modules").exists():
        deps.mkdir(parents=True, exist_ok=True)
        shutil.copy(src / "javascript" / "exercises" / "practice" / todo_js(todo) / "package.json", deps / "package.json")
        subprocess.run("npm install --silent --no-audit --no-fund", shell=True, cwd=deps, check=True)
    with ThreadPoolExecutor(int(s.get("concurrency", 2))) as ex:
        return skipped + list(ex.map(lambda x: one(ctx, src, deps, *x), todo))


def todo_js(todo):
    return next((n for l, n in todo if l == "javascript"), "affine-cipher")


def unskip(lang, path):
    t = path.read_text()
    if lang == "javascript":
        t = re.sub(r"\bxtest\(", "test(", t); t = re.sub(r"\bxit\(", "it(", t)
    if lang == "java":
        t = re.sub(r"^\s*@Disabled(\(.*\))?\s*$\n", "", t, flags=re.M)
    path.write_text(t)


def tests(lang, d):
    try:
        p = subprocess.run(CMD[lang], shell=True, cwd=d, capture_output=True, text=True, timeout=TEST_SECS)
        return p.returncode == 0, p.stdout + p.stderr
    except subprocess.TimeoutExpired:
        return False, "TEST TIMEOUT"


def restore(orig: Path, d: Path, solution: list[str]) -> None:
    """Make d the clean exercise plus yoyo's solution files and nothing else: every other file put back as it
    was (new mtimes, so no build tool reuses a stale result) and every file yoyo added removed, since a new
    conftest.py or *_test.go could decide the verdict. Build output is removed too; the tests rebuild it."""
    for root, dirs, files in os.walk(d):
        if "node_modules" in dirs:
            dirs.remove("node_modules")  # the shared install, linked in
        for f in files:
            rel = os.path.relpath(os.path.join(root, f), d)
            if rel not in solution and not (orig / rel).exists():
                os.remove(os.path.join(root, f))
    for root, _, files in os.walk(orig):
        for f in files:
            rel = os.path.relpath(os.path.join(root, f), orig)
            if rel in solution:
                continue
            os.makedirs(os.path.dirname(d / rel), exist_ok=True)
            shutil.copy(os.path.join(root, f), d / rel)


def one(ctx, src, deps, lang, name):
    task = f"{lang}/{name}"
    ex_dir = src / lang / "exercises" / "practice" / name
    d = Path(ctx["work_dir"]) / "ex" / f"{lang}__{name}"
    orig = d.with_name(d.name + ".orig")
    for x in (d, orig):
        shutil.rmtree(x, ignore_errors=True)
    shutil.copytree(ex_dir, d, ignore=shutil.ignore_patterns(".meta", ".approaches", ".articles"))
    cfg = json.loads((ex_dir / ".meta" / "config.json").read_text())["files"]
    for t in cfg["test"]:
        unskip(lang, d / t)
    shutil.copytree(d, orig)
    if lang == "javascript":
        os.symlink(deps / "node_modules", d / "node_modules")
    docs = "".join((d / ".docs" / f).read_text() + "\n\n" for f in ("introduction.md", "instructions.md", "instructions.append.md")
                   if (d / ".docs" / f).exists())
    prompt = (f"{docs}####\n\nUse the above instructions to modify the supplied files: {', '.join(cfg['solution'])}\n"
              "Don't change the names of existing functions or classes, as they may be referenced from other code like unit tests, etc.\n"
              "Only use standard libraries, don't suggest installing any packages.\n"
              f"Don't modify the test files. You can run the tests with: {CMD[lang]}")
    out = Path(ctx["transcripts_dir"]) / f"{lang}__{name}"
    out.mkdir(parents=True, exist_ok=True)
    env = {**os.environ, "YOYO_NO_UPDATE_CHECK": "1", "YOYO_NO_NOTIFY": "1", "YOYO_NO_BELL": "1", "NO_COLOR": "1"}
    with open(out / "yoyo.jsonl", "w") as so, open(out / "yoyo.err", "w") as se:
        try:
            code = subprocess.run([ctx["yoyo_bin"], "--provider", ctx["provider"], "--model", ctx["model"],
                                   "--thinking", ctx.get("thinking") or "off", "--yes",
                                   "--max-turns", str(ctx["settings"].get("max_turns", 40)), "--disallowed-tools", "web_search",
                                   "--output-format", "stream-json", "--no-update-check", "-p", prompt],
                                  cwd=d, env=env, stdout=so, stderr=se, stdin=subprocess.DEVNULL, timeout=YOYO_SECS).returncode
        except subprocess.TimeoutExpired:
            code = "timeout"
    restore(orig, d, cfg["solution"])
    ok, test_out = tests(lang, d)
    (out / "tests.txt").write_text(test_out[-20000:])
    stats = agent_end_stats(out / "yoyo.jsonl")
    msgs = error_messages(out / "yoyo.jsonl")
    turns = stats.get("turns") if stats else None
    if code not in (0, "timeout") and (turns or 0) <= 1:
        err = (out / "yoyo.err").read_text(errors="replace")
        outcome, detail = "yoyo_error", (msgs[-1] if msgs else stderr_tail(err) or f"exited {code}, no message")
    else:
        outcome = "solved" if ok else "failed"
        detail = "" if ok else ("ran out of time" if code == "timeout" else "the exercise's tests failed")
    shutil.rmtree(orig, ignore_errors=True)
    return {"task": task, "outcome": outcome, "detail": detail[:240], "cost_usd": stats.get("costUsd") if stats else None,
            "turns": turns, "seconds": None}

