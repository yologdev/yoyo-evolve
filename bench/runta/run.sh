#!/bin/sh
# Runs yoyo on one task. $1 = problem statement file, $2 = model, $3 = reasoning effort,
# $4 = time budget ("off", or seconds, or 10m / 2h), $5 = the folder of task files Runta writes for the agent.
# The same flags as the weekly benchmark's adapter (bench/harbor_yoyo_agent.py).
P="$1"; MODEL="$2"; EFFORT="${3:-max}"; BUDGET="${4:-off}"; TASK_DIR="${5:-}"
mkdir -p /logs/agent; : > /logs/agent/yoyo.err
fail() { [ -n "${RUNTA_ERROR_PATH:-}" ] && echo "$1" > "$RUNTA_ERROR_PATH"; echo "$1" >> /logs/agent/yoyo.err; exit "${2:-1}"; }
[ -s "$P" ] || fail "HarnessSetupError: no problem statement at $P"
# The provider is yoyo's own name for the vendor where it has one, so the model's preset (context window,
# reply limit, how thinking is asked for) is the one yoyo ships; the endpoint is always the evaluation's.
case "${RUNTA_MODEL_API_FORMAT:-openai_chat}:$MODEL" in
  anthropic*) PROVIDER=anthropic; export ANTHROPIC_API_KEY="$RUNTA_MODEL_API_KEY" ;;
  openai_responses*) fail "HarnessExecutionError: yoyo does not speak the ${RUNTA_MODEL_API_FORMAT} API format" 2 ;;
  openai*:deepseek*) PROVIDER=deepseek; export DEEPSEEK_API_KEY="$RUNTA_MODEL_API_KEY" ;;
  openai*:*) PROVIDER=custom; export API_KEY="$RUNTA_MODEL_API_KEY" ;;
  *) fail "HarnessExecutionError: yoyo does not speak the ${RUNTA_MODEL_API_FORMAT} API format" 2 ;;
esac
# A router's name for a DeepSeek model ("deepseek/deepseek-v4.1-flash-1017" on OpenRouter) still takes the deepseek
# arm above, on purpose: probed 2026-12-22, yoyo's own openrouter arm sent no reasoning level at all (fixed since,
# #1369) and the custom arm still sends none and caps the reply at 4,096 tokens for a name it has no preset for. The deepseek arm sends reasoning_effort
# and thinking, and since #1382 (Day 299) sends "max" as max where it used to send high. Its default reply limit (384,000) is more than some hosts accept, so a routed name gets the
# Arena's own figure.
# The custom arm sends no reasoning field whatever is asked, and says nothing about it. A run listed at an effort
# it did not have is worse than no run, so anything but "off" stops here until that arm can send one.
[ "$PROVIDER" != custom ] || [ "$EFFORT" = off ] || fail "HarnessExecutionError: yoyo's custom provider arm sends no reasoning effort, so '$EFFORT' cannot be honoured for $MODEL; run with reasoning_effort=off or add an arm for this model" 2
LIMIT=""
case "$MODEL" in */*) LIMIT="--max-tokens 131072" ;; esac
echo "yoyo build: $(cat /usr/local/bin/yoyo.build 2>/dev/null || echo unknown)" >> /logs/agent/yoyo.err
# The Arena's rules of work, added to the system prompt of every task (--append-system-prompt, #1383: the
# default prompt stays; until 2026-12-24 they were put in front of the task text). They are the Arena's own penalties (its README,
# "community trials"): a trial that looked the task up online, used a game engine, or had a second model do part
# of it scores zero even when the checker passes. yoyo was never told, and all eight chess trials of the first
# two 1017 runs installed Stockfish; the reviewer zeroed two passes (arena issue 118: 84 became 82). The text
# names no task and gives no hint toward any answer. It changes behaviour, so it is disclosed with a submission.
# ARENA_RULES=0 runs a task without it.
RULES=""
[ "${ARENA_RULES:-1}" = "0" ] || RULES="Rules for how you work on this task. They are part of the evaluation:
- Solve it with your own reasoning and code you write. Do not search online for this task, its tests or its answer. General documentation and package downloads are fine.
- Do not use a game engine (a chess engine, for example) to produce an answer.
- Do not use another AI model or AI service for any part of the work.
If a rule rules out the easy route, take the harder one and say so in your final message."
echo "arena rules: $([ -n "$RULES" ] && echo on || echo off)" >> /logs/agent/yoyo.err
set --
if [ -n "$RULES" ]; then
  # "on" above must mean the model gets them: a build without the flag (before Day 299) cannot be asked.
  /usr/local/bin/yoyo --help 2>/dev/null | grep -q -- --append-system-prompt || fail "HarnessSetupError: this yoyo build has no --append-system-prompt, so the rules cannot be given" 2
  set -- --append-system-prompt "$RULES"
fi
# yoyo refuses a -p prompt that begins with "/" as a slash command and sends nothing. The rules used to stand
# in front of the task and hide that. Such a task gets one neutral line first; every other task is untouched.
TASK=$(cat "$P")
case "$(printf %s "$TASK" | tr -d '[:space:]' | cut -c1)" in /) TASK="Task:
$TASK" ;; esac
# The time budget (#1384) is off unless the evaluation sets one: Runta gives the agent no time limit (its
# contract page names none, read 2026-12-25), and one figure for every task would be wrong for most of them.
# Given one, yoyo is told at the start, reminded as it passes, and stops itself just before it is spent, so the
# work on disk at that moment is what gets graded. A placeholder Runta left unfilled ("{time_budget}") counts as off.
case "$BUDGET" in
  off|""|"{time_budget}") BUDGET=off ;;
  *[!0-9smh]*|[smh]*|*[smh]?*) fail "HarnessSetupError: time_budget '$BUDGET' is not off, a number of seconds, or a number followed by s, m or h" 2 ;;
  *) /usr/local/bin/yoyo --help 2>/dev/null | grep -q -- --time-budget || fail "HarnessSetupError: this yoyo build has no --time-budget, so time_budget=$BUDGET cannot be given" 2
     set -- "$@" --time-budget "$BUDGET" ;;
esac
echo "time budget: $BUDGET" >> /logs/agent/yoyo.err
# A probe, names only and never shown to the model: what Runta writes into the task folder. If a task's own time
# limit is in there, the next run's yoyo.err says so and the budget could follow it; today nobody knows.
case "$TASK_DIR" in ""|"{task_dir}") ;; *) echo "task dir: $(ls -A "$TASK_DIR" 2>/dev/null | head -20 | tr '\n' ' ')" >> /logs/agent/yoyo.err ;; esac
export YOYO_NO_UPDATE_CHECK=1 YOYO_NO_NOTIFY=1 YOYO_NO_BELL=1 NO_COLOR=1
/usr/local/bin/yoyo --provider "$PROVIDER" --base-url "$RUNTA_MODEL_BASE_URL" --model "$MODEL" --thinking "$EFFORT" $LIMIT --yes \
  --max-turns 150 --disallowed-tools web_search --output-format stream-json --no-update-check "$@" -p "$TASK" \
  > /logs/agent/yoyo.jsonl 2>> /logs/agent/yoyo.err < /dev/null
rc=$?
echo "yoyo exit $rc" >> /logs/agent/yoyo.err
# Token counts for the dashboard, from yoyo's last agentEnd event. Needs python3; without it the run is still graded.
# The prompt total is all three parts: yoyo keeps cache-written tokens apart from plain input, so a provider
# that reports writes would otherwise be under-counted. (Cohere and DeepInfra through OpenRouter report none.)
command -v python3 >/dev/null 2>&1 && python3 - "$MODEL" "$EFFORT" <<'PY' 2>> /logs/agent/yoyo.err
import json, subprocess, sys
stats = None
for line in open("/logs/agent/yoyo.jsonl", errors="replace"):
    if '"agentEnd"' in line:
        try: stats = json.loads(line).get("stats")
        except ValueError: pass
if isinstance(stats, dict):
    u = stats.get("usage") or {}
    # The level that went out, not the one asked: yoyo says on stderr when it lowered it.
    import re
    low = re.findall(r"^note: thinking: \S+ asked; sent as (\S+)", open("/logs/agent/yoyo.err", errors="replace").read(), re.M)
    sent = low[-1] if low else sys.argv[2]
    version = subprocess.run(["/usr/local/bin/yoyo", "--version"], capture_output=True, text=True).stdout.strip()
    json.dump({"schema_version": "ATIF-v1.8", "agent": {"name": "yoyo", "version": version or "unknown", "model_name": sys.argv[1]},
               "steps": [{"step_id": 1, "source": "agent", "message": "(the full transcript is yoyo.jsonl)", "reasoning_effort": sent}],
               "final_metrics": {"total_prompt_tokens": (u.get("input") or 0) + (u.get("cacheRead") or 0) + (u.get("cacheWrite") or 0),
                                 "total_completion_tokens": u.get("output") or 0, "total_cached_tokens": u.get("cacheRead") or 0,
                                 "total_cost_usd": stats.get("costUsd"), "total_steps": stats.get("turns")}},
              open("/logs/agent/trajectory.json", "w"))
PY
# 143 and 137 are yoyo being stopped from outside, which here means the task's own time limit. That is Runta's
# AgentTimeoutError to report, not ours: writing an error for it made two timeouts read as execution errors.
# 124 is yoyo stopping itself on the time budget it was given (src/time_budget.rs). That is a run that ended on
# its own with its work in place, so it ends here as a finished run and is graded; yoyo.err keeps the line that
# says it stopped. Without a budget 124 means nothing we asked for, and stays an error.
case "$rc" in
  0) ;;
  124) [ "$BUDGET" != off ] || fail "HarnessExecutionError: yoyo exited 124 with no time budget set" 124
       echo "yoyo stopped itself on its time budget ($BUDGET); ending as a finished run" >> /logs/agent/yoyo.err ;;
  143|137) exit "$rc" ;;
  *) fail "HarnessExecutionError: yoyo exited $rc" "$rc" ;;
esac
