"""Reading yoyo's stream-json transcript (--output-format stream-json): shared by the suites, no imports
beyond the standard library, so a suite that does not use Harbor need not install it."""
import ast
import json
import re

# Which environment variable holds each provider's key (yoyo's own lookup, src/cli.rs).
KEY_VARS = {"anthropic": "ANTHROPIC_API_KEY", "deepseek": "DEEPSEEK_API_KEY", "openrouter": "OPENROUTER_API_KEY",
            "openai": "OPENAI_API_KEY", "google": "GOOGLE_API_KEY"}


def key_var(provider: str) -> str:
    return KEY_VARS.get(provider, provider.upper() + "_API_KEY")


def agent_end_stats(path) -> dict | None:
    """The stats of yoyo's agentEnd event (usage, turns, costUsd), or None."""
    try:
        lines = open(path, errors="replace").read().splitlines()
    except OSError:
        return None
    stats = None
    for line in lines:
        if '"agentEnd"' in line:
            try:
                stats = json.loads(line).get("stats")
            except ValueError:
                continue
    if isinstance(stats, str):
        try:
            stats = ast.literal_eval(stats)
        except (ValueError, SyntaxError):
            return None
    return stats or None


def error_messages(path) -> list[str]:
    """Every errorMessage yoyo reported, oldest first, JSON escapes decoded."""
    try:
        raw = re.findall(r'"errorMessage":"((?:[^"\\]|\\.)*)"', open(path, errors="replace").read())
    except OSError:
        return []
    out = []
    for m in raw:
        try:
            out.append(json.loads(f'"{m}"'))
        except ValueError:
            out.append(m)
    return out


def stderr_tail(text: str) -> str:
    """The last line yoyo printed to stderr, skipping the harness's own lines."""
    lines = [l.strip() for l in text.splitlines() if l.strip() and not l.startswith(("yoyo exit", "bench:", "arena rules:"))]
    return lines[-1] if lines else ""


def work_rules() -> str:
    """The Arena's rules of work, as the Runta launcher states them: one text, read from bench/runta/run.sh.

    The Arena scores a trial zero when it looked the task up online, used a game engine, or had a second
    model do part of the work, even when the checker passes (its README, "community trials"). The Runta
    launcher adds those rules to the system prompt of every task; a suite with `work_rules = true` does the same here,
    so its number and a listed number measure the same thing. Read from that file and not copied, because
    the Gist holds run.sh alone and two copies would drift. Missing or unreadable is an error, not "no
    rules": a run that silently dropped them would be scored against runs that had them.
    """
    from pathlib import Path
    text = (Path(__file__).parent / "runta" / "run.sh").read_text(encoding="utf-8")
    m = re.search(r'RULES="(Rules for how you work[^"]*final message\.)"\n', text)
    if not m or any(c in m.group(1) for c in "$`\\"):
        raise ValueError("bench/runta/run.sh no longer holds the rules text in the form this reads")
    return m.group(1)
