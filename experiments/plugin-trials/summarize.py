#!/usr/bin/env python3
"""Summarize plugin trials: one row per fixture x arm x run.

    python3 experiments/plugin-trials/summarize.py [/tmp/plugin-trials] [--texts]

For plugin runs it reads the plugin's record (plugin.jsonl, depth-0 run) and
cross-checks its total output tokens against the event stream yoyo itself
printed (events.jsonl, --output-format stream-json): the sum of usage.output
over assistant messageEnd events. For base runs only the stream is read.
--texts also prints, per plugin run, what the model did after the checker
first passed (tool calls and the first 160 chars of each text), so a reader
can judge whether that output was avoidable or useful.
"""

import glob
import json
import os
import sys


def stream_messages(path):
    msgs = []
    for line in open(path, encoding="utf-8"):
        try:
            d = json.loads(line)
        except ValueError:
            continue
        if d.get("type") == "messageEnd" and (d.get("message") or {}).get("role") == "assistant":
            msgs.append(d["message"])
    return msgs


def describe(msg):
    parts = []
    for b in msg.get("content") or []:
        if b.get("type") == "toolCall":
            a = json.dumps(b.get("arguments"))[:120]
            parts.append(f"[{b.get('name')} {a}]")
        elif b.get("type") == "text" and b.get("text", "").strip():
            parts.append(repr(b["text"].strip()[:160]))
    return " ".join(parts) or "(thinking only)"


def main():
    args = [a for a in sys.argv[1:] if not a.startswith("--")]
    texts = "--texts" in sys.argv
    root = args[0] if args else "/tmp/plugin-trials"
    rows = []
    for d in sorted(glob.glob(os.path.join(root, "*-*-*"))):
        try:
            res = json.load(open(os.path.join(d, "result.json")))
        except (OSError, ValueError):
            continue
        msgs = stream_messages(os.path.join(d, "events.jsonl"))
        stream_total = sum((m.get("usage") or {}).get("output", 0) for m in msgs)
        # Output after the model's first answer with no tool call (its first
        # stop): yoyo's final-check turns, readable in base runs too.
        cum, first_stop = 0, None
        for m in msgs:
            cum += (m.get("usage") or {}).get("output", 0)
            if first_stop is None and m.get("stopReason") == "stop":
                first_stop = cum
        after_stop = stream_total - first_stop if first_stop is not None else 0
        row = dict(res, stream_total=stream_total, messages=len(msgs), stream_after_stop=after_stop)
        rec = None
        p = os.path.join(d, "plugin.jsonl")
        if os.path.exists(p):
            for line in open(p, encoding="utf-8"):
                r = json.loads(line)
                if r.get("depth") == 0:
                    rec = r
        row["rec"] = rec
        rows.append((d, row, msgs))

    print("| fixture | arm | run | out total (plugin / stream) | after first stop (stream) | before satisfied | after | share after | of which final-check turns | checker passed at last stop | final correct (hidden) | checker runs / secs |")
    print("|---|---|---|---|---|---|---|---|---|---|---|---|")
    for d, r, _ in rows:
        rec = r["rec"]
        if rec:
            fs = rec["first_satisfied"]
            fc = rec["after_first_stop"]
            print(f"| {r['fixture']} | {r['arm']} | {r['n']} | {rec['total_output_tokens']} / {r['stream_total']} | {r['stream_after_stop']} | "
                  f"{rec['before_satisfied'] if fs else 'never'} | {rec['after_satisfied']} | {rec['share_after']:.0%} | "
                  f"{fc} | {rec['satisfied_at_last_stop']} | {r['final_correct']} | {rec['check_runs']} / {rec['check_secs']:.2f} |")
        else:
            print(f"| {r['fixture']} | {r['arm']} | {r['n']} | - / {r['stream_total']} | {r['stream_after_stop']} | - | - | - | - | - | {r['final_correct']} | - |")
    if texts:
        for d, r, msgs in rows:
            rec = r["rec"]
            if not rec or not rec["first_satisfied"]:
                continue
            k = rec["first_satisfied"]["message_index"]
            fs_stop = rec["first_stop_output_tokens"]
            print(f"\n## {r['fixture']} {r['arm']} {r['n']}: after satisfied (from message {k}; first stop at {fs_stop} out)")
            for i, m in enumerate(msgs[k:], start=k):
                out = (m.get("usage") or {}).get("output", 0)
                print(f"  m{i} out={out}: {describe(m)}")


if __name__ == "__main__":
    main()
