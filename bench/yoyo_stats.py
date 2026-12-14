"""Reading yoyo's stream-json transcript (--output-format stream-json): shared by the suites, no imports
beyond the standard library, so a suite that does not use Harbor need not install it."""
import ast
import json
import re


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
    """Every errorMessage yoyo reported, oldest first."""
    try:
        return re.findall(r'"errorMessage":"((?:[^"\\]|\\.)*)"', open(path, errors="replace").read())
    except OSError:
        return []
