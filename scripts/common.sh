#!/usr/bin/env bash
# common.sh — shared auto-detection for fork-friendly operation.
# Source this from evolve.sh, social.sh, daily_diary.sh, etc.
# Exports: REPO, BOT_LOGIN, BOT_SLUG, BIRTH_DATE
# All variables have sensible defaults for yoyo-evolve; forks override via env.

_COMMON_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
_REPO_ROOT="$(cd "$_COMMON_DIR/.." && pwd)"

# Auto-detect repo from git remote if not set via env
if [ -z "${REPO:-}" ]; then
    REPO=$(git remote get-url origin 2>/dev/null | sed -E 's|.*github\.com[:/]||; s|\.git$||')
fi
if [ -z "${REPO:-}" ]; then
    echo "FATAL: Could not detect REPO from git remote. Set REPO env var." >&2
    exit 1
fi

# Bot identity — detected from GitHub App in CI, defaults for local runs.
# In CI, both BOT_LOGIN and BOT_SLUG are set by the workflow's "Detect bot identity" step.
# These defaults only apply for local runs.
BOT_SLUG="${BOT_SLUG:-yoyo-evolve}"
BOT_LOGIN="${BOT_LOGIN:-${BOT_SLUG}[bot]}"

# Birth date — when the agent was born.
# Existing agents (DAY_COUNT exists): use hardcoded default (2026-02-28 for yoyo).
# New forks (no DAY_COUNT): birth date is today.
# Override: set BIRTH_DATE env var.
if [ -z "${BIRTH_DATE:-}" ]; then
    if [ -f "$_REPO_ROOT/DAY_COUNT" ]; then
        BIRTH_DATE="2026-02-28"
    else
        BIRTH_DATE=$(date +%Y-%m-%d)
    fi
fi

# ── auto_watch off around one yoyo call ──
# .yoyo.toml sets auto_watch = true for the evolve loop. The social and dream
# loops run yoyo in this same checkout, so a turn that edited a file ran
# `cargo clippy && cargo test` there too (synthesize's dream step took 449s on
# 2026-10-26 for this reason; synthesize.yml now turns it off the same way).
# These two wrap the call: off before it, the file restored byte-for-byte
# after, so the post-run scope checks never see .yoyo.toml as changed and
# nothing can commit the edit. Both are fail-soft.
YOYO_WATCH_BACKUP=""
yoyo_watch_off() {
    [ -f .yoyo.toml ] && grep -q '^auto_watch[[:space:]]*=' .yoyo.toml || return 0
    YOYO_WATCH_BACKUP=$(mktemp) || { YOYO_WATCH_BACKUP=""; return 0; }
    cp .yoyo.toml "$YOYO_WATCH_BACKUP" || { rm -f "$YOYO_WATCH_BACKUP"; YOYO_WATCH_BACKUP=""; return 0; }
    sed 's/^auto_watch[[:space:]]*=.*/auto_watch = false/' "$YOYO_WATCH_BACKUP" > .yoyo.toml \
        || cp "$YOYO_WATCH_BACKUP" .yoyo.toml
    echo "  auto_watch off for this run (restored after the agent exits)"
    return 0
}
yoyo_watch_restore() {
    [ -n "$YOYO_WATCH_BACKUP" ] && [ -f "$YOYO_WATCH_BACKUP" ] || return 0
    if cp "$YOYO_WATCH_BACKUP" .yoyo.toml; then
        rm -f "$YOYO_WATCH_BACKUP"
    else
        echo "  WARNING: could not restore .yoyo.toml from $YOYO_WATCH_BACKUP" >&2
    fi
    YOYO_WATCH_BACKUP=""
    return 0
}

# side_journal_feed: sets SIDE_JOURNAL_FEED to the newest entry of each
# journals/*.md other than JOURNAL.md whose heading starts with a date within
# SIDE_JOURNAL_FRESH_DAYS, and SIDE_JOURNAL_QUIET to one factual line for each
# of the rest. Used by the journal prompt in evolve.sh and by social.sh.
#
# Until 2026-12-03 the newest entry of every side journal went into those
# prompts as recent, whatever its age: journals/llm-wiki.md has had no entry
# since 2026-05-04, and JOURNAL.md came to say "llm-wiki ... is still paused"
# 221 times on no evidence (#1239).
#
# What it relies on, and says so when it does not hold:
#   - the newest entry is the FIRST "## " heading (side journals are synced
#     newest-first), and that heading starts with YYYY-MM-DD. The date is read
#     from the heading, not from git: CI clones 50 commits deep, where the
#     oldest commit looks like it touched every file.
#   - a date later than today is not believed (a typo would otherwise be
#     "fresh" for ever).
#   - if the cutoff cannot be computed, nothing is fed and the reason given is
#     that one, not a fault in any journal.
SIDE_JOURNAL_FRESH_DAYS="${SIDE_JOURNAL_FRESH_DAYS:-14}"
side_journal_feed() {
    local ext name entry d cutoff today
    SIDE_JOURNAL_FEED=""; SIDE_JOURNAL_QUIET=""
    today=$(date -u +%F 2>/dev/null || true)
    cutoff=$(date -u -d "$SIDE_JOURNAL_FRESH_DAYS days ago" +%F 2>/dev/null \
        || date -u -v-"${SIDE_JOURNAL_FRESH_DAYS}"d +%F 2>/dev/null || true)
    if [ -z "$cutoff" ] || [ -z "$today" ]; then
        echo "  side journals: could not work out the date $SIDE_JOURNAL_FRESH_DAYS days ago, so none is fed to the prompt this session" >&2
    fi
    for ext in journals/*.md; do
        [ "$ext" = "journals/JOURNAL.md" ] && continue
        [ -s "$ext" ] || continue
        name=$(basename "$ext" .md)
        entry=$(awk '/^## /{if(found)exit; found=1; print; next} found{print}' "$ext")
        d=$(printf '%s\n' "$entry" | sed -nE '1s/^##[[:space:]]+([0-9]{4}-[0-9]{2}-[0-9]{2})([^0-9].*)?$/\1/p')
        if [ -z "$cutoff" ] || [ -z "$today" ]; then
            SIDE_JOURNAL_QUIET="${SIDE_JOURNAL_QUIET}
- ${name}: not checked this session (the date cutoff could not be computed), so nothing about it is known."
        elif [ -z "$entry" ] || [ -z "$d" ]; then
            echo "  side journal $name: no entry whose heading starts with a date; left out of the journal prompt" >&2
            SIDE_JOURNAL_QUIET="${SIDE_JOURNAL_QUIET}
- ${name}: its newest entry has no readable date, so nothing about it is known this session."
        elif [[ "$d" > "$today" ]]; then
            echo "  side journal $name: newest entry is dated $d, which is in the future; not believed, left out of the journal prompt" >&2
            SIDE_JOURNAL_QUIET="${SIDE_JOURNAL_QUIET}
- ${name}: its newest entry carries a date in the future (${d}), so nothing about it is known this session."
        elif [[ "$d" < "$cutoff" ]]; then
            echo "  side journal $name: newest entry is dated $d, older than $SIDE_JOURNAL_FRESH_DAYS days; left out of the journal prompt" >&2
            SIDE_JOURNAL_QUIET="${SIDE_JOURNAL_QUIET}
- ${name}: no entry since ${d}. Whether it is paused, finished, or its sync stopped is not known."
        else
            SIDE_JOURNAL_FEED="${SIDE_JOURNAL_FEED}
--- ${name} (from journals/${name}.md, newest entry dated ${d}) ---
${entry}
"
        fi
    done
}
