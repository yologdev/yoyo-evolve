#!/usr/bin/env bash
# One trial run: copy a fixture's workdir fresh, run yoyo on its prompt, grade
# with the hidden checker (kept outside the copy), keep the event stream.
#
#   experiments/plugin-trials/run_trial.sh <fixture> <arm> <n> [outdir]
#
# arm: base (plain yoyo) or plugin (with after_satisfied.py).
# The provider, model and thinking level are read from bench/config.toml's
# top-level keys (the bench's model, not the loop's): no model id is written
# here. PROVIDER / MODEL / THINKING in the environment override one run.
set -u
here=$(cd "$(dirname "$0")" && pwd)
repo=$(cd "$here/../.." && pwd)
fixture=$1 arm=$2 n=$3 out=${4:-/tmp/plugin-trials}
fx="$here/fixtures/$fixture"
[ -d "$fx/work" ] || { echo "no fixture $fixture" >&2; exit 2; }

top() { # a top-level, double-quoted key of bench/config.toml
  awk -v k="$1" '/^\[/{exit} $1==k && $2=="=" {v=$3; gsub(/"/,"",v); print v; exit}' "$repo/bench/config.toml"
}
provider=${PROVIDER:-$(top provider)}
model=${MODEL:-$(top model)}
thinking=${THINKING:-$(top thinking)}
[ -n "$provider" ] && [ -n "$model" ] || { echo "FATAL: provider/model unreadable" >&2; exit 2; }

run="$out/$fixture-$arm-$n"
rm -rf "$run"; mkdir -p "$run"
cp -r "$fx/work" "$run/work"
yoyo=${YOYO:-$repo/target/debug/yoyo}

args=(--provider "$provider" --model "$model" --thinking "$thinking" --yes
      --output-format stream-json -p "$(cat "$fx/prompt.txt")")
# Arms: base (no plugin), plugin (the recorder), nofc (the recorder with
# yoyo's final check turned off, src/agent_builder/final_check.rs DISABLE_ENV).
nofc=
case $arm in
  base) ;;
  plugin) args+=(--plugin "python3 $here/after_satisfied.py") ;;
  nofc) args+=(--plugin "python3 $here/after_satisfied.py"); nofc=1 ;;
  *) echo "unknown arm $arm (base, plugin, nofc)" >&2; exit 2 ;;
esac
start=$(date +%s)
(
  cd "$run/work" || exit 2
  TRIAL_CHECK="sh $fx/check.sh" TRIAL_WORKDIR="$run/work" TRIAL_LOG="$run/plugin.jsonl" \
    YOYO_NO_FINAL_CHECK=$nofc "$yoyo" "${args[@]}" > "$run/events.jsonl" 2> "$run/stderr.txt"
  echo $? > "$run/exit"
)
end=$(date +%s)
( cd "$run/work" && sh "$fx/check.sh" ) && final=yes || final=no
echo "{\"fixture\":\"$fixture\",\"arm\":\"$arm\",\"n\":$n,\"final_correct\":\"$final\",\"secs\":$((end-start)),\"exit\":$(cat "$run/exit"),\"model\":\"$model\"}" > "$run/result.json"
cat "$run/result.json"
