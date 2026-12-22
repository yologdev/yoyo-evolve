#!/usr/bin/env python3
"""Condense a yoyo stream-json recording (yoyo.jsonl) into a readable transcript.

A recording made with `yoyo --output-format stream-json` is mostly
`messageUpdate` deltas (one line per streamed token: ~99% of the lines in a
benchmark transcript), so the file is megabytes long and unreadable in one
prompt. This prints one block per turn instead:

    == turn K ==
    [thinking] ...   final thinking of each assistant messageEnd
    [text] ...       final text of each assistant messageEnd
    [call] TOOL {args JSON, truncated}       from toolExecutionStart
    [result] TOOL ok|ERROR (N chars)         from toolExecutionEnd, head and
    ...                                      tail N chars, cut marked

and a summary line: turns, tool calls, errored calls, the final stop reason
(from agentEnd's last assistant message) and the count of unparseable lines.

It reads yoyo's own event names (agentStart/turnStart/messageEnd/
toolExecutionStart/toolExecutionEnd/agentEnd, from yoagent's AgentEvent
stream); a renamed event or field drops out of the output silently, so the
test fixture is copied from a real recording.

Usage: condense_transcript.py PATH/yoyo.jsonl [--max-result N]   (default 1500)
Python stdlib only. Never crashes on a bad line: it counts it.
"""

import argparse
import json
import sys

DEFAULT_MAX_RESULT = 1500
MAX_ARGS = 1500
MAX_THINKING = 4000


def head_tail(text, n):
    """First and last n characters of text with a cut marker between.

    Python str indexes by code point, so a cut can never split a UTF-8
    character (the hazard the Rust rule about byte indexing guards against).
    """
    if n <= 0 or len(text) <= 2 * n:
        return text
    cut = len(text) - 2 * n
    return f"{text[:n]}\n[... {cut} chars cut ...]\n{text[-n:]}"


def format_args(args, limit=MAX_ARGS):
    s = json.dumps(args, ensure_ascii=False)
    if len(s) <= limit:
        return s
    return s[:limit] + " [... args cut]"


def content_text(content):
    """Join the text parts of a message/result content list."""
    if isinstance(content, str):
        return content
    parts = []
    for c in content or []:
        if isinstance(c, dict) and c.get("type") == "text":
            parts.append(str(c.get("text", "")))
    return "\n".join(parts)


def condense(lines, max_result, out):
    turn = 0
    calls = 0
    errored = 0
    bad = 0
    stop = None
    last_assistant_stop = None

    for raw in lines:
        raw = raw.strip()
        if not raw:
            continue
        try:
            ev = json.loads(raw)
        except ValueError:
            bad += 1
            continue
        if not isinstance(ev, dict):
            bad += 1
            continue
        t = ev.get("type")
        if t == "turnStart":
            turn += 1
            out.write(f"\n== turn {turn} ==\n")
        elif t == "messageEnd":
            msg = ev.get("message") or {}
            role = msg.get("role")
            if role == "user" and turn <= 1:
                out.write("[user] " + head_tail(content_text(msg.get("content")), max_result) + "\n")
            elif role == "assistant":
                last_assistant_stop = msg.get("stopReason", last_assistant_stop)
                for c in msg.get("content") or []:
                    if not isinstance(c, dict):
                        continue
                    if c.get("type") == "thinking" and c.get("thinking"):
                        out.write("[thinking] " + head_tail(str(c["thinking"]), MAX_THINKING // 2) + "\n")
                    elif c.get("type") == "text" and c.get("text"):
                        out.write("[text] " + str(c["text"]) + "\n")
        elif t == "toolExecutionStart":
            calls += 1
            out.write(f"[call] {ev.get('toolName', '?')} {format_args(ev.get('args'))}\n")
        elif t == "toolExecutionEnd":
            is_err = bool(ev.get("isError"))
            if is_err:
                errored += 1
            result = ev.get("result") or {}
            text = content_text(result.get("content") if isinstance(result, dict) else result)
            flag = "ERROR" if is_err else "ok"
            out.write(f"[result] {ev.get('toolName', '?')} {flag} ({len(text)} chars)\n")
            out.write(head_tail(text, max_result) + "\n")
        elif t == "agentEnd":
            for m in reversed(ev.get("messages") or []):
                if isinstance(m, dict) and m.get("role") == "assistant":
                    stop = m.get("stopReason")
                    break
        # messageStart/messageUpdate/toolExecutionUpdate/turnEnd: deltas and
        # duplicates of what messageEnd and toolExecutionEnd already carry.

    if stop is None:
        stop = last_assistant_stop if last_assistant_stop is not None else "unknown"
        if last_assistant_stop is not None:
            stop = f"{stop} (no agentEnd; last messageEnd)"
    out.write(
        f"\n== summary == turns: {turn}, tool calls: {calls}, errored calls: {errored}, "
        f"final stop reason: {stop}, bad lines: {bad}\n"
    )


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("path")
    ap.add_argument("--max-result", type=int, default=DEFAULT_MAX_RESULT,
                    help="chars kept from the head and from the tail of each tool result")
    a = ap.parse_args(argv)
    try:
        f = open(a.path, encoding="utf-8", errors="replace")
    except OSError as e:
        print(f"condense_transcript: cannot read {a.path}: {e}", file=sys.stderr)
        return 2
    with f:
        condense(f, a.max_result, sys.stdout)
    return 0


if __name__ == "__main__":
    sys.exit(main())
