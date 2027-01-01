#!/usr/bin/env python3
"""A measurement-only yoagent plugin: how much output does the model spend
after the request is already satisfied? (#1455, first Part 2 use of
`--plugin`, #1453.)

It changes nothing. `after_tool` answers `{}` (keep the output), `stop`
answers `accept`, `run/start`/`run/end` answer `{}`. It only records.

Config (environment, because yoyo splits `--plugin "<cmd>"` on whitespace):
  TRIAL_CHECK  a shell command run after every tool call, outside the
               model's view (a fixture's hidden checker). Exit 0 = satisfied.
               Run with cwd = TRIAL_WORKDIR when set, else the plugin's cwd.
  TRIAL_LOG    JSONL output path (one record per run, plus one per event
               kind when TRIAL_RAW is set). Default: after_satisfied.jsonl.
  TRIAL_RAW    if set, also log each raw event (truncated) as
               {"raw_event": ...}, to check the event shape.

Per top-level run it writes one JSON line at `run/end` (and again at close
if `run/end` never came): cumulative output tokens at each assistant
message, the tool-call index and cumulative output tokens at the FIRST
moment TRIAL_CHECK passed, whether it still passed at the last `stop`,
total output tokens, output before vs after the model's first `stop`, and
the checker's total wall time.

Stdlib only. Speaks JSON-RPC 2.0 one message per line on stdin/stdout
(PROTOCOL.md, "Child process"); handles one request at a time.
"""

import json
import os
import subprocess
import sys
import time

CHECK = os.environ.get("TRIAL_CHECK")
WORKDIR = os.environ.get("TRIAL_WORKDIR") or None
LOG = os.environ.get("TRIAL_LOG", "after_satisfied.jsonl")
RAW = bool(os.environ.get("TRIAL_RAW"))

runs = {}  # run_id -> state
written = set()


def log_line(obj):
    with open(LOG, "a", encoding="utf-8") as f:
        f.write(json.dumps(obj) + "\n")


def state(run_id):
    if run_id not in runs:
        runs[run_id] = {
            "run_id": run_id,
            "depth": None,
            "label": None,
            "messages": [],  # per assistant message: cumulative output tokens, tool calls
            "output_tokens": 0,
            "input_tokens": 0,
            "tool_calls": 0,
            "first_satisfied": None,  # {tool_index, output_tokens, message_index}
            "check_runs": 0,
            "check_secs": 0.0,
            "stops": [],  # per stop hook: output tokens so far, stop_reason, continues
            "first_stop_output_tokens": None,
            "satisfied_at_last_stop": None,
            "satisfied_at_start": None,
        }
    return runs[run_id]


def run_check():
    """Run the hidden checker. Returns (passed or None if no checker, secs)."""
    if not CHECK:
        return None, 0.0
    t = time.monotonic()
    try:
        r = subprocess.run(
            CHECK,
            shell=True,
            cwd=WORKDIR,
            stdin=subprocess.DEVNULL,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
            timeout=20,  # the host waits 30 s for after_tool by default
        )
        ok = r.returncode == 0
    except subprocess.TimeoutExpired:
        ok = False
    return ok, time.monotonic() - t


def checked(st):
    ok, secs = run_check()
    if ok is not None:
        st["check_runs"] += 1
        st["check_secs"] += secs
    return ok


def usage_of(message):
    """Output/input tokens of an assistant message in yoagent's JSON form."""
    u = message.get("usage") or {}
    out = u.get("output") or u.get("output_tokens") or u.get("outputTokens") or 0
    inp = u.get("input") or u.get("input_tokens") or u.get("inputTokens") or 0
    return int(out or 0), int(inp or 0)


def tool_calls_of(message):
    n = 0
    for block in message.get("content") or []:
        if isinstance(block, dict) and block.get("type") in ("toolCall", "tool_use", "toolUse"):
            n += 1
    return n


def on_event(params):
    ev = params.get("event") or {}
    st = state(params.get("run_id"))
    if RAW:
        log_line({"raw_event": json.dumps(ev)[:1500]})
    if ev.get("type") != "messageEnd":
        return
    msg = ev.get("message") or {}
    if msg.get("role") != "assistant":
        return
    out, inp = usage_of(msg)
    st["output_tokens"] += out
    st["input_tokens"] += inp
    st["messages"].append(
        {
            "index": len(st["messages"]),
            "output": out,
            "cum_output": st["output_tokens"],
            "tool_calls": tool_calls_of(msg),
            "after_first_stop": st["first_stop_output_tokens"] is not None,
            "after_satisfied": st["first_satisfied"] is not None,
        }
    )


def summary(st):
    total = st["output_tokens"]
    fs = st["first_satisfied"]
    before = fs["output_tokens"] if fs else total
    after_stop = (
        total - st["first_stop_output_tokens"]
        if st["first_stop_output_tokens"] is not None
        else 0
    )
    return dict(
        st,
        total_output_tokens=total,
        before_satisfied=before,
        after_satisfied=total - before if fs else 0,
        share_after=round((total - before) / total, 3) if fs and total else 0.0,
        after_first_stop=after_stop,
    )


def write_run(run_id, outcome):
    if run_id in written or run_id not in runs:
        return
    written.add(run_id)
    rec = summary(runs[run_id])
    rec["outcome"] = outcome
    log_line(rec)


def handle(method, params):
    run_id = params.get("run_id")
    if method == "initialize":
        return {
            "protocol": 1,
            "name": "after-satisfied",
            "version": "0.1",
            "hooks": ["run", "after_tool", "stop", "event"],
            "events": ["messageEnd"] if not RAW else None,
        }
    if method == "run/start":
        st = state(run_id)
        st["depth"] = params.get("depth")
        st["label"] = params.get("label")
        st["satisfied_at_start"] = checked(st)
        if st["satisfied_at_start"]:
            st["first_satisfied"] = {
                "tool_index": 0,
                "output_tokens": 0,
                "message_index": 0,
            }
        return {}
    if method == "after_tool":
        st = state(run_id)
        st["tool_calls"] += 1
        if st["first_satisfied"] is None and checked(st):
            st["first_satisfied"] = {
                "tool_index": st["tool_calls"],
                # Tokens of messages whose messageEnd already arrived. The
                # message that made this call has ended before its tools run.
                "output_tokens": st["output_tokens"],
                "message_index": len(st["messages"]),
            }
        return {}
    if method == "stop":
        st = state(run_id)
        if st["first_stop_output_tokens"] is None:
            st["first_stop_output_tokens"] = st["output_tokens"]
        ok = checked(st)
        st["satisfied_at_last_stop"] = ok
        st["stops"].append(
            {
                "cum_output": st["output_tokens"],
                "stop_reason": params.get("stop_reason"),
                "continues": params.get("continues"),
                "satisfied": ok,
                "answer_chars": len(params.get("answer") or ""),
            }
        )
        return {"decision": "accept"}
    if method == "run/end":
        write_run(run_id, params.get("outcome"))
        return {}
    raise KeyError(method)


def send(obj):
    sys.stdout.write(json.dumps(obj) + "\n")
    sys.stdout.flush()


def main():
    for line in sys.stdin:
        line = line.strip()
        if not line:
            continue
        try:
            msg = json.loads(line)
        except ValueError:
            send({"jsonrpc": "2.0", "id": None, "error": {"code": -32700, "message": "bad json"}})
            continue
        method = msg.get("method")
        params = msg.get("params") or {}
        if "id" not in msg:  # a notification
            if method == "event":
                try:
                    on_event(params)
                except Exception as e:  # never let a record crash the plugin
                    print(f"after_satisfied: event: {e}", file=sys.stderr)
            continue
        if method is None:  # a reply to something we never sent
            continue
        try:
            result = handle(method, params)
            send({"jsonrpc": "2.0", "id": msg["id"], "result": result})
        except KeyError:
            send({"jsonrpc": "2.0", "id": msg["id"],
                  "error": {"code": -32601, "message": f"unknown method {method}"}})
        except Exception as e:
            send({"jsonrpc": "2.0", "id": msg["id"],
                  "error": {"code": -32000, "message": str(e)}})
    # Input closed: write any run whose run/end never came.
    for run_id in list(runs):
        write_run(run_id, "no run/end")


if __name__ == "__main__":
    main()
