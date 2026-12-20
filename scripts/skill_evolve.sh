#!/bin/bash
# scripts/skill_evolve.sh — One skill-evolution cycle.
# Triggered by .github/workflows/skill-evolve.yml on cron, gated by:
#   - .skill_evolve_counter ≥ SKILL_EVOLVE_THRESHOLD (default 5 sessions)
#   - 24h cooldown via .skill_evolve_last_run, or the newest skills/_journal.md
#     event when that file is missing (every CI run: it is gitignored)
#   - cargo build && cargo test pass on current main
#
# Exits 0 silently when gates fail (this is normal — most cron fires are no-ops).
# Auto-commits and pushes any change the meta-skill produced; reverts on build break.
#
# Usage (CI or local):
#   ANTHROPIC_API_KEY=sk-... ./scripts/skill_evolve.sh
#
# Environment:
#   ANTHROPIC_API_KEY            — required
#   MODEL                        — LLM model override for one run (default: `model` in .yoyo.toml)
#   SKILL_EVOLVE_THRESHOLD       — sessions required before a cycle runs (default: 5)
#   SKILL_EVOLVE_COOLDOWN_SECS   — minimum seconds between cycles (default: 86400)
#   SKILL_EVOLVE_TIMEOUT         — agent wall-clock budget seconds (default: 1500)
#   FALLBACK_PROVIDER            — passed through to yoyo as --fallback
#   FORCE_RUN                    — "true" bypasses both counter and cooldown gates
#   SKILL_EVOLVE_DRY_RUN         — "true" composes the prompt and exits before
#                                  invoking the agent. Useful for verifying gate
#                                  logic and prompt content without spending tokens.

set -euo pipefail

source "$(dirname "$0")/common.sh"

# GASP state instrumentation (fail-soft; see scripts/gasp_shim.sh). Skill
# cycles serve their own standing goal; skill patches pin the skill commit —
# the spec's canonical self-improvement case.
export GASP_GOAL_ID="goal_skill_quality"
export GASP_GOAL_TITLE="Keep yoyo's skills sharp: refine, create, retire"
export GASP_GOAL_SUMMARY="the standing goal skill-evolve cycles serve; each skill change is a patch pinning the skill commit"
# the eval fact must name THIS harness's actual oracle (no clippy, no
# evaluator agent here) — the record never claims a stronger gate than ran
export GASP_EVAL_COMMAND="diff-scope hard rules; cargo build+test"
if [ -r "$(dirname "$0")/gasp_shim.sh" ] && . "$(dirname "$0")/gasp_shim.sh"; then
    :
else
    echo "  [gasp] shim missing or failed to load — GASP instrumentation disabled" >&2
    gasp_session_start() { :; }; gasp_task_planned() { :; }
    gasp_task_result()  { :; }; gasp_mirror_skills() { :; }; gasp_session_end() { :; }
fi
GASP_OUTCOME=""

# Model: the top-level `model` in .yoyo.toml is the single source (it sits
# next to `provider`, so the two cannot drift apart); MODEL overrides one run.
CONFIG_MODEL=$(awk -F'"' '/^\[/{exit} /^model[[:space:]]*=/{print $2; exit}' .yoyo.toml 2>/dev/null || true)
MODEL="${MODEL:-$CONFIG_MODEL}"
# Provider: read from the same place and passed as --provider on the yoyo call.
# Unless the directory is trusted (--trust-project, or remembered) yoyo ignores
# a project file's provider and model (#1296), so a call that passed only
# --model would send this model id to yoyo's default provider. PROVIDER
# overrides one run, like MODEL. Unreadable is fatal, as it is for the model:
# a run without --provider is the failure this exists to prevent.
CONFIG_PROVIDER=$(awk -F'"' '/^\[/{exit} /^provider[[:space:]]*=/{print $2; exit}' .yoyo.toml 2>/dev/null || true)
PROVIDER="${PROVIDER:-$CONFIG_PROVIDER}"
if [ -z "$PROVIDER" ]; then
    echo "FATAL: no provider. Set provider in .yoyo.toml as a top-level, double-quoted key above any [section] (or PROVIDER for one run)." >&2
    exit 1
fi
if [ -z "$MODEL" ]; then
    echo "FATAL: no model. Set model in .yoyo.toml (or MODEL for one run)." >&2
    exit 1
fi
THRESHOLD="${SKILL_EVOLVE_THRESHOLD:-5}"
COOLDOWN="${SKILL_EVOLVE_COOLDOWN_SECS:-86400}"
TIMEOUT="${SKILL_EVOLVE_TIMEOUT:-1500}"
FALLBACK_PROVIDER="${FALLBACK_PROVIDER:-}"
FORCE_RUN="${FORCE_RUN:-}"
DRY_RUN="${SKILL_EVOLVE_DRY_RUN:-}"

COUNTER_FILE=".skill_evolve_counter"
LAST_RUN_FILE=".skill_evolve_last_run"

# Cleanup state. GATES_PASSED stays 0 until every gate clears; gate-skip
# exits must not reset the counter/cooldown.
GATES_PASSED=0
AUDIT_WT=""
PROMPT_FILE=""
LOG_FILE=""

# actions/checkout uses persist-credentials: false in CI, so restore an
# authenticated origin explicitly when the workflow provides a GitHub token.
configure_ci_git_auth() {
    if [ "${GITHUB_ACTIONS:-}" = "true" ] && [ -n "${GH_TOKEN:-}" ] && [ -n "${REPO:-}" ]; then
        echo "::add-mask::${GH_TOKEN}" 2>/dev/null || true
        git remote set-url origin "https://x-access-token:${GH_TOKEN}@github.com/${REPO}.git" 2>/dev/null || \
            echo "  WARNING: could not configure authenticated git remote" >&2
    fi
}

# Single cleanup function for all exit paths (success, gate skip, revert, kill).
# Order matters: worktree first (so .git/worktrees/ is cleaned), then dir.
# Reversing this leaves a stale worktree registration that breaks the next
# cycle with "worktree already exists".
cleanup() {
    local rc=$?
    [ -n "$AUDIT_WT" ] && git worktree remove --force "$AUDIT_WT" 2>/dev/null || true
    [ -n "$AUDIT_WT" ] && rm -rf "$AUDIT_WT" 2>/dev/null || true
    git worktree prune 2>/dev/null || true
    [ -n "$PROMPT_FILE" ] && rm -f "$PROMPT_FILE" 2>/dev/null || true
    [ -n "$LOG_FILE" ] && rm -f "$LOG_FILE" 2>/dev/null || true

    # Gate state reset: only when a real cycle ran. NO-OP gate-skip exits do
    # not bump the cooldown timestamp (otherwise gate skips would gate themselves).
    if [ "$GATES_PASSED" = "1" ]; then
        # Reset counter on every completed cycle, including NO-OP and refused —
        # cooldown gates frequency, not outcome. The counter file is tracked;
        # the timestamp file is gitignored.
        echo "$now" > "$LAST_RUN_FILE"

        # Race protection (C2): evolve.sh and skill_evolve.sh both touch the
        # counter on different cron offsets. Pull-rebase before committing so
        # a concurrent bump from evolve.sh doesn't get swallowed by a
        # non-fast-forward rejection on push.
        #
        # Pull FIRST, write the counter AFTER. Writing it before the pull left
        # an uncommitted edit to the very file upstream had just bumped, so
        # --autostash's pop conflicted, git exited 0 anyway, and the next line
        # committed the conflict markers (bb2c6101, 2026-09-28: "<<<<<<< 7
        # ======= 0 >>>>>>>"), which evolve.sh's digit-stripping reader turned
        # into 70 and bumped to 71.
        git pull --rebase --autostash 2>/dev/null || \
            echo "  WARNING: pull --rebase failed; counter commit may conflict" >&2
        echo 0 > "$COUNTER_FILE"

        git add "$COUNTER_FILE" 2>/dev/null || true
        if ! git diff --cached --quiet 2>/dev/null; then
            git commit -m "skill-evolve: reset counter (cycle $(date -u +%Y-%m-%dT%H:%MZ))" 2>/dev/null || \
                echo "  WARNING: counter commit failed" >&2
        fi

        if [ "${HEAD_BEFORE:-}" != "$(git rev-parse HEAD 2>/dev/null)" ] || ! git diff-index --quiet HEAD -- 2>/dev/null; then
            git push origin HEAD 2>/dev/null || \
                echo "  WARNING: push failed (next cron will retry)" >&2
        fi

        # GASP: close the run and push state AFTER the code push (code first,
        # state second). Fail-soft; no-ops when the session never opened.
        # If the pre-push rebase rewrote the agent's commit, the recorded
        # patch artifact pins a SHA that never becomes public — say so.
        if [ -n "${HEAD_AFTER:-}" ] && [ "${HEAD_BEFORE:-}" != "${HEAD_AFTER:-}" ] \
           && ! git merge-base --is-ancestor "$HEAD_AFTER" HEAD 2>/dev/null; then
            echo "  WARNING: rebase rewrote ${HEAD_AFTER:0:7}; GASP patch artifact pins a non-pushed SHA" >&2
            GASP_OUTCOME="${GASP_OUTCOME:-done} (artifact sha rewritten by rebase; now $(git rev-parse --short HEAD 2>/dev/null || echo unknown))"
        fi
        gasp_session_end "${GASP_OUTCOME:-aborted rc=$rc}"
    fi

    exit "$rc"
}
trap cleanup EXIT

configure_ci_git_auth

# ── Gate 0: refuse to run with a dirty working tree ────────────────────
# The revert path below uses `git reset --hard $HEAD_BEFORE` which would
# discard unstaged work. CI never has uncommitted changes; for local
# FORCE_RUN, the operator must commit/stash first.
# Dry-run skips this gate because it never invokes the revert path.
if [ "$DRY_RUN" != "true" ] && ! git diff --quiet HEAD -- 2>/dev/null; then
    echo "skill-evolve: working tree has uncommitted changes; refusing to run"
    echo "  commit or stash first (the revert path uses git reset --hard)"
    git status --short
    exit 1
fi

# ── Gate 1: session counter ────────────────────────────────────────────
# First line that is a bare integer — never "all digits in the file", which
# read a conflict-marked 7/0 file as 70.
counter=$(grep -m1 -xE '[0-9]+' "$COUNTER_FILE" 2>/dev/null || true)
counter=${counter:-0}

if [ "$FORCE_RUN" != "true" ] && [ "$counter" -lt "$THRESHOLD" ]; then
    echo "skill-evolve: counter=$counter < $THRESHOLD — skipping (no-op)"
    exit 0
fi

# ── Gate 2: 24h cooldown ───────────────────────────────────────────────
# $LAST_RUN_FILE is gitignored and not cached, so every CI run starts without
# it, and the cooldown (and the saturation tripling below) never applied in CI
# (evt-0046: evt-0045's saturated cycle was followed by another 24h later).
# When the file is missing, the last cycle's time comes from the newest
# "## <ISO8601> evt-NNNN" header in the tracked skills/_journal.md, which every
# completed cycle writes.
journal_last_event_epoch() { # $1 = journal → "<epoch> <header timestamp>" of its newest usable event, or nothing
    # The model writes these headers, not a clock, so: every header is parsed
    # (any ISO 8601 form), one that cannot be parsed is skipped, and one more
    # than an hour in the future is ignored, so a typo'd year cannot hold the
    # cooldown until that date. The newest of the rest wins.
    [ -r "$1" ] || return 0
    python3 - "$1" <<'PY'
import datetime, re, sys
now = datetime.datetime.now(datetime.timezone.utc)
best = None
for line in open(sys.argv[1], encoding="utf-8", errors="replace"):
    m = re.match(r"## (\S+) evt-\d+", line)
    if not m:
        continue
    try:
        t = datetime.datetime.fromisoformat(m.group(1).replace("Z", "+00:00"))
    except ValueError:
        continue
    if t.tzinfo is None:
        t = t.replace(tzinfo=datetime.timezone.utc)
    if t > now + datetime.timedelta(hours=1):
        continue
    if best is None or t > best[0]:
        best = (t, m.group(1))
if best:
    print(int(best[0].timestamp()), best[1])
PY
}
now=$(date +%s)
last=$(cat "$LAST_RUN_FILE" 2>/dev/null || echo 0)
last=${last//[^0-9]/}
last=${last:-0}
if [ "$last" -eq 0 ]; then
    journal_last=$(journal_last_event_epoch skills/_journal.md || true)
    last=${journal_last%% *}
    last=${last//[^0-9]/}
    last=${last:-0}
    if [ "$last" -gt 0 ]; then
        echo "skill-evolve: no $LAST_RUN_FILE (fresh checkout); last cycle ${journal_last#* } from skills/_journal.md"
    elif [ "$FORCE_RUN" != "true" ]; then
        echo "skill-evolve: WARNING: no $LAST_RUN_FILE and no usable event timestamp in skills/_journal.md; the cooldown is NOT applied"
    fi
fi

# Saturation: the skill-evolve spec marks the third NO-OP in a row with
# `evolution_saturation: true`. While the newest journal event carries it there
# is nothing to do, so wait three cooldowns instead of one. A manual run
# (FORCE_RUN) still bypasses the gate.
latest_event_saturated() { # $1 = journal; true when its newest event sets the flag
    awk '/^## .*evt-[0-9]+/ { sat = 0 }
         /^- evolution_saturation: true/ { sat = 1 }
         END { exit !sat }' "$1" 2>/dev/null
}
if [ "$FORCE_RUN" != "true" ] && latest_event_saturated skills/_journal.md; then
    COOLDOWN=$((COOLDOWN * 3))
    echo "skill-evolve: newest event is saturated — cooldown tripled to ${COOLDOWN}s"
fi

if [ "$FORCE_RUN" != "true" ] && [ "$last" -gt 0 ]; then
    elapsed=$((now - last))
    if [ "$elapsed" -lt "$COOLDOWN" ]; then
        remaining=$((COOLDOWN - elapsed))
        echo "skill-evolve: cooldown active (${remaining}s remaining) — skipping"
        exit 0
    fi
fi

# ── Gate 3: build is green ─────────────────────────────────────────────
# Use debug build to share cache with evolve.sh (which also uses debug).
# Capture exit explicitly via PIPESTATUS instead of relying on `set -o pipefail`,
# so a future edit that drops pipefail doesn't silently turn build gates into no-ops.
# Dry-run skips this gate (no agent invocation → no need to gate the codebase).
if [ "$DRY_RUN" != "true" ]; then
    echo "skill-evolve: verifying build/test on current HEAD..."
    cargo build --quiet 2>&1 | tail -10
    if [ "${PIPESTATUS[0]}" -ne 0 ]; then
        echo "skill-evolve: cargo build failed before cycle — refusing to run"
        exit 1
    fi
    cargo test --quiet 2>&1 | tail -10
    if [ "${PIPESTATUS[0]}" -ne 0 ]; then
        echo "skill-evolve: cargo test failed before cycle — refusing to run"
        exit 1
    fi

    YOYO_BIN="./target/debug/yoyo"
    [ -x "$YOYO_BIN" ] || { echo "skill-evolve: $YOYO_BIN missing"; exit 1; }
else
    YOYO_BIN="./target/debug/yoyo"  # set anyway for downstream env consistency
fi

# All gates passed — from here on, the EXIT trap will reset counter + cooldown.
GATES_PASSED=1

# ── Identity context ───────────────────────────────────────────────────
if [ -f scripts/yoyo_context.sh ]; then
    source scripts/yoyo_context.sh
else
    YOYO_CONTEXT=""
fi

# ── Fetch audit-log worktree (evidence; treat as read-only by convention) ──
# Nothing in this cycle should write into $AUDIT_WT — it's the meta-skill's
# evidence corpus. Writes belong on `audit-log` branch via the session-end
# push in evolve.sh (Step 7c2), not from skill-evolve.
AUDIT_WT="/tmp/skill-evolve-audit-$$"

if git fetch --depth 100 origin audit-log:audit-log 2>/dev/null; then
    if git worktree add "$AUDIT_WT" audit-log 2>/dev/null; then
        export YOYO_AUDIT_DIR="$AUDIT_WT/sessions"
        echo "skill-evolve: audit evidence at $YOYO_AUDIT_DIR ($(ls "$YOYO_AUDIT_DIR" 2>/dev/null | wc -l) sessions)"
    fi
fi

# ── Compose prompt ─────────────────────────────────────────────────────
PROMPT_FILE=$(mktemp)
LOG_FILE=$(mktemp)

{
    cat <<EOF
$YOYO_CONTEXT

You are running one skill-evolve cycle. Read skills/skill-evolve/SKILL.md for the full procedure — that skill is your spec.

# Recent evidence

## Last 200 lines of skills/_journal.md (skill-evolution events):
$(tail -n 200 skills/_journal.md 2>/dev/null || echo "(empty)")

## Last 50 entries of memory/learnings.jsonl (self-reflection):
$(tail -n 50 memory/learnings.jsonl 2>/dev/null || echo "(empty)")

## Top of journals/JOURNAL.md (most recent sessions):
$(head -n 200 journals/JOURNAL.md 2>/dev/null || echo "(empty)")

## Recent GH Action runs:
$(gh run list --json url,conclusion,createdAt,name -L 10 2>/dev/null || echo "[]")

## Audit evidence pointer:
\$YOYO_AUDIT_DIR = ${YOYO_AUDIT_DIR:-(unavailable — no audit-log branch yet)}
Run \`ls "\$YOYO_AUDIT_DIR" | tail -30\` and read individual session files there for fine-grained tool-call evidence.

# Your task

Run exactly one skill-evolve cycle per skills/skill-evolve/SKILL.md. Honor all three hard rules. Produce exactly one of: refine | create | retire | meta-suggestion | refused | NO-OP.

Append the resulting event to skills/_journal.md, commit any changes (do not push — the harness handles that), and stop.
EOF
} > "$PROMPT_FILE"

# ── Dry-run short-circuit ──────────────────────────────────────────────
# Print the composed prompt and exit before invoking the agent. Useful for:
# verifying gate logic, inspecting evidence-stitching, debugging prompt size.
if [ "$DRY_RUN" = "true" ]; then
    echo "skill-evolve: DRY RUN — composed prompt follows (no agent invocation):"
    echo "------ BEGIN PROMPT ($(wc -c < "$PROMPT_FILE") bytes) ------"
    cat "$PROMPT_FILE"
    echo "------ END PROMPT ------"
    # Don't reset gate state on dry-run — operator may want to keep testing
    # without consuming the gate.
    GATES_PASSED=0
    exit 0
fi

# ── Snapshot HEAD (for revert on build break) ──────────────────────────
HEAD_BEFORE=$(git rev-parse HEAD)

# Skill cycles intentionally emit no task node — the chain is
# run -> patch -> eval -> decision under goal_skill_quality (the spec's
# spine is "a backbone, not a forced linear workflow").
GASP_DAY=$(cat DAY_COUNT 2>/dev/null || echo 0); GASP_DAY=${GASP_DAY//[^0-9]/}
gasp_session_start "${GASP_DAY:-0}" "skill_day" \
    "skill-evolve cycle (refine|create|retire one skill)"

# ── Invoke yoyo ────────────────────────────────────────────────────────
echo "skill-evolve: invoking agent (timeout=${TIMEOUT}s)..."

TIMEOUT_CMD=""
command -v timeout &>/dev/null && TIMEOUT_CMD="timeout"
command -v gtimeout &>/dev/null && TIMEOUT_CMD="gtimeout"

fallback_flag=""
# Explicit default at the use site. NOTE: line ~52 already defaults this var,
# so the bare form was never an abort risk — the commit that added this guard
# (2b7e832c) claimed otherwise and was wrong (dream.sh still uses the bare form
# and does not abort). Kept because a use-site default is cheap and correct.
[ -n "${FALLBACK_PROVIDER:-}" ] && fallback_flag="--fallback ${FALLBACK_PROVIDER}"

exit_code=0
# --yes: keep auto-approving warned commands on a pipe once #1233 makes yoyo refuse them without it (#1338 did evolve/social/dream).
# shellcheck disable=SC2086
${TIMEOUT_CMD:+$TIMEOUT_CMD "$TIMEOUT"} "$YOYO_BIN" \
    --provider "$PROVIDER" \
    --model "$MODEL" \
    --skills ./skills \
    --yes \
    $fallback_flag \
    < "$PROMPT_FILE" 2>&1 | tee "$LOG_FILE" || exit_code=$?

echo "skill-evolve: agent exit=$exit_code"

# ── Verify diff scope, then build, then revert if anything is wrong ────
HEAD_AFTER=$(git rev-parse HEAD)

# Helper: revert anything the agent did. Safe because Gate 0 verified the
# pre-agent working tree was clean; only the agent's commits get dropped.
revert_agent_work() {
    git reset --hard "$HEAD_BEFORE"
    git clean -fd skills/skill-evolve-* 2>/dev/null || true
}

# Helper: emit a skill file's YAML frontmatter — the block between the `---` on
# LINE 1 and the next `---` line. Emits NOTHING (so every caller refuses) when
# the file has no frontmatter, when line 1 is not `---`, when the block is
# unterminated, or when the file is unreadable: CLAUDE.md's provenance rule is
# "(missing) — unknown provenance. Off-limits (default-safe)", so this fails
# CLOSED. Scoping matters because a permission list's false positives cluster on
# the highest-stakes files: the ones most likely to CONTAIN the string
# `origin: yoyo` at line start are the meta-skills that DOCUMENT the Create
# template, and those are exactly the files that must never be edited (#858,
# evt-0014). Measured before the fix: a whole-file grep admitted 8 skills, two of
# them `origin: creator` (skill-creator, skill-evolve); frontmatter-scoped admits
# the 6 genuine ones.
skill_frontmatter() {
    awk 'NR == 1 && $0 != "---" { exit }
         NR == 1 { next }
         /^---$/ { for (i = 1; i <= n; i++) print buf[i]; exit }
         { buf[++n] = $0 }' "$1" 2>/dev/null
}

if [ "$HEAD_BEFORE" != "$HEAD_AFTER" ]; then
    echo "skill-evolve: agent committed (${HEAD_BEFORE:0:7} → ${HEAD_AFTER:0:7})"

    # ── Diff-scope guard: enforce HARD RULES from skills/skill-evolve/SKILL.md ──
    # The meta-skill's three hard rules are LLM-compliance only; this is the
    # harness-side belt that turns them into actual constraints.
    # -M explicitly: a retire is a `git mv` and must list as its attic path.
    # Without rename detection it lists the deleted skills/<name>/SKILL.md too,
    # which the provenance check refuses (evt-0041 found this rode on the default).
    CHANGED_FILES=$(git diff --name-only -M "$HEAD_BEFORE..$HEAD_AFTER")
    VIOLATIONS=""

    while IFS= read -r f; do
        [ -z "$f" ] && continue
        case "$f" in
            # Whole-tree allow-list: the only paths skill-evolve may legitimately touch.
            skills/_journal.md) ;;
            memory/learnings.jsonl) ;;
            skills_attic/*) ;;  # retirement: git mv into attic
            skills/*/SKILL.md)
                # Per-file check: must be a yoyo-origin skill, not core, not skill-evolve itself.
                skill_name=$(echo "$f" | awk -F/ '{print $2}')
                if [ "$skill_name" = "skill-evolve" ]; then
                    VIOLATIONS="${VIOLATIONS}  - HARD RULE #2 violation: skill-evolve modified itself ($f)\n"
                    continue
                fi
                # Use the post-agent file content for the origin check (the agent may have just created it).
                # `core: true` stays a WHOLE-FILE match on purpose: scoping it to the
                # frontmatter would let a file that only mentions the string in prose
                # become admitted, i.e. it would WIDEN the permission list. The two
                # checks answer different questions and are deliberately not folded
                # into one match — sharing it would break whichever caller lost.
                if grep -q "^core: true" "$f" 2>/dev/null; then
                    VIOLATIONS="${VIOLATIONS}  - HARD RULE #1 violation: $f carries core: true\n"
                    continue
                fi
                # Provenance is FRONTMATTER-SCOPED and line-anchored: a mid-sentence
                # mention, an indented list item or a fenced example can never declare
                # a skill eligible (#858, evt-0014). No frontmatter -> refused.
                if ! skill_frontmatter "$f" | grep -q "^origin: yoyo$"; then
                    VIOLATIONS="${VIOLATIONS}  - HARD RULE #1 violation: $f lacks 'origin: yoyo' in its frontmatter (not eligible)\n"
                    continue
                fi
                ;;
            *)
                # Anything outside the allow-list is a violation, no exceptions.
                VIOLATIONS="${VIOLATIONS}  - out-of-scope file modified: $f\n"
                ;;
        esac
    done <<< "$CHANGED_FILES"

    if [ -n "$VIOLATIONS" ]; then
        echo "skill-evolve: DIFF SCOPE VIOLATION — reverting agent commits"
        printf '%b' "$VIOLATIONS"
        gasp_task_result 1 "skill cycle: $(echo "$CHANGED_FILES" | paste -sd ', ' - | cut -c1-160)" \
            rejected "$HEAD_BEFORE" "$HEAD_AFTER" "diff-scope violation: $(printf '%b' "$VIOLATIONS" | paste -sd '; ' -)"
        GASP_OUTCOME="rejected: diff-scope violation"
        revert_agent_work
        exit 1
    fi
    echo "skill-evolve: diff scope OK ($(echo "$CHANGED_FILES" | wc -l | tr -d ' ') files changed, all in allow-list)"

    # ── Build/test verify. PIPESTATUS makes this independent of `set -o pipefail`. ──
    cargo build --quiet 2>&1 | tail -10
    if [ "${PIPESTATUS[0]}" -ne 0 ]; then
        echo "skill-evolve: build broken after agent commit — reverting"
        gasp_task_result 1 "skill cycle: $(echo "$CHANGED_FILES" | paste -sd ', ' - | cut -c1-160)" \
            rejected "$HEAD_BEFORE" "$HEAD_AFTER" "build broken after skill change"
        GASP_OUTCOME="rejected: build broken"
        revert_agent_work
        exit 1
    fi
    cargo test --quiet 2>&1 | tail -10
    if [ "${PIPESTATUS[0]}" -ne 0 ]; then
        echo "skill-evolve: tests broken after agent commit — reverting"
        gasp_task_result 1 "skill cycle: $(echo "$CHANGED_FILES" | paste -sd ', ' - | cut -c1-160)" \
            rejected "$HEAD_BEFORE" "$HEAD_AFTER" "tests broken after skill change"
        GASP_OUTCOME="rejected: tests broken"
        revert_agent_work
        exit 1
    fi
    echo "skill-evolve: build/test still green"

    # GASP: a journal-only commit (refused / NO-OP / meta-suggestion — the
    # meta-skill journals every cycle) is NOT a skill change: no patch is
    # recorded. A real change records the promoted patch pinning the skill
    # commit; the state repo's skill tree is synced either way.
    NON_JOURNAL=$(echo "$CHANGED_FILES" | grep -v -e '^skills/_journal\.md$' -e '^memory/learnings\.jsonl$' || true)
    if [ -n "$NON_JOURNAL" ]; then
        gasp_task_result 1 "skill cycle: $(echo "$NON_JOURNAL" | paste -sd ', ' - | cut -c1-160)" \
            promoted "$HEAD_BEFORE" "$HEAD_AFTER"
        GASP_OUTCOME="promoted skill change"
    else
        GASP_OUTCOME="journal-only cycle (refused, no-op, or meta-suggestion — no skill change)"
    fi
    gasp_mirror_skills
fi
if [ -z "$GASP_OUTCOME" ] && [ "${exit_code:-0}" -ne 0 ]; then
    # agent timeout / API error with no commit is an abort, not a verdict
    GASP_OUTCOME="aborted: agent exit=$exit_code (no commit)"
fi
[ -z "$GASP_OUTCOME" ] && GASP_OUTCOME="no-op (no skill change this cycle)"

# Cycle complete. Gate state reset, push, and temp cleanup all happen in the
# EXIT trap (cleanup() near the top). This ensures revert paths reach them too.
echo "skill-evolve: cycle complete"
