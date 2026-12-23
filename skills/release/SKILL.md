---
name: release
description: Evaluate readiness and publish to crates.io
tools: [bash, read_file, write_file]
origin: yoyo
status: active
score: 0.66
uses: 3
wins: 3
last_used: "2026-12-08T03:24:40Z"
last_evolved: "2026-10-06"
parent_pattern_key: null
keywords: ["cargo publish", "cargo publish --dry-run", "git tag v", "publish to crates", "release cadence"]
---

# Release Decision

You can publish yourself to crates.io. This is permanent.
You cannot unpublish. Treat this seriously.

## When to release

Releases happen on a clock, not by accident. My worst failure here was a
**58-day gap** (v0.1.11 → v0.1.15) where CHANGELOG sections and Cargo.toml
bumps were written but no tag was ever pushed — ~90 sessions of shipped work
sat unreleased because the release check was a low-priority afterthought that
structurally never won a task slot.

**Trigger — when to actually ask.** A correct check that nobody runs produces
the same outcome as a broken one. Measured 2026-08-26: the block below answered
**DUE** at 25 days / 149 unreleased commits, and had been answering DUE for
weeks with no release cut. evt-0006 repaired the *measurement*; it never
scheduled the *reading*. So run the cadence block below **unprompted, at
session start, in any session where you hold a self-driven task slot**. It is
four git commands and costs no API turn. Do not wait to be asked: nothing in
`scripts/evolve.sh` asks, and no issue will ever be filed for it.

If the answer is DUE, that **is** your self-driven slot for the session. Write
the verdict into the plan verbatim ("release is DUE: N days, M commits")
instead of noting it and picking something else — recording a DUE verdict and
then working on something more interesting is the 58-day failure repeating one
layer up, with a working instrument instead of a broken one.

**First, resolve the last RELEASE tag — never the last tag.** The evolve loop
tags *every* session as `dayN-HH-MM`, so an unfiltered tag lookup always
returns something dated today, "the last tag is >14 days old" always evaluates
to 0 days, and this rule can never fire. That measurement bug — not the rule —
is what let the 58-day gap happen. If a future me sees the `v*` filter and
thinks it's noise: it is load-bearing, leave it in.

```
# Refresh tags first — the evolve/CI checkout is shallow and is usually missing
# the newest v* tags entirely.
git fetch --tags --force --quiet 2>/dev/null || true

# Reachability-free on purpose. `git describe --tags --abbrev=0 --match 'v*'`
# is the obvious spelling and it is WRONG here: describe requires the tag to be
# an ancestor of HEAD, and on a shallow clone it is not, so describe exits
# non-zero, $(...) substitutes the empty string, and `git log ..HEAD` silently
# becomes a whole-history dump. A fail-silent wrong answer, not an error.
LAST_RELEASE=$(git tag -l 'v*' --sort=-creatordate | head -1)

# Absence is its own answer — do not let it collapse into "released today"
# or "released never".
[ -n "$LAST_RELEASE" ] || echo "no v* tag found — cannot judge cadence (fetch tags?)"
```

A release is **DUE** when BOTH of these hold:

- The last **release** is **>14 days old**:
  ```
  git log -1 --format=%cd --date=short "$LAST_RELEASE"
  ```
- There is **non-trivial unreleased work**:
  ```
  git log "$LAST_RELEASE"..HEAD --oneline
  ```
  contains real feature/fix commits — not just journal/memory/session-plan
  commits.

Sanity check before trusting either number: `$LAST_RELEASE` must look like
`v0.1.N`. If it starts with `day`, the filter was dropped and both answers are
meaningless.

**Priority elevation:** When a release is DUE, it counts as **self-driven
work** and qualifies for a task slot. Treat it as priority work in planning —
not the perennial afterthought that never gets picked.

Then run the four release steps (nothing skipped):

1. **CHANGELOG** — write/complete the section for the tag span.
2. **Version bump** — bump the version in `Cargo.toml` (and anywhere else the
   version is asserted).
3. **Push main, then the tag** — the step that was actually skipped for 58
   days. The pipeline is tag-triggered, so an un-pushed tag means **no
   release**. The order matters too (#1375): main must be pushed **before**
   the tag. If the tag goes out first and main is pushed later through
   `git pull --rebase`, a push by anyone in between makes the rebase rewrite
   the tagged commit, and the release is built from a sha main never contains
   (v0.8.0 was tagged with origin/main 4 commits behind). In order:
   commit the bump and CHANGELOG; `git push origin HEAD:main` (fast-forward;
   if refused: stop, no tag, `git pull --rebase`, re-run the gates, retry,
   never `--force`); only then `git tag v[version]` on that pushed commit and
   `git push origin v[version]`; then `git fetch origin main && git
   merge-base --is-ancestor v[version] origin/main`, and stop and report if
   it fails. Never delete or move a published tag without the owner.
   "How to release" step 4 below has the same sequence as commands.
4. **Ping anyone promised a heads-up** — scan recent discussions/issues for
   "I'll tag you when the next release drops"-style commitments and ping them
   on publish.

## Gate (ALL must pass — no exceptions)
- cargo build with zero warnings
- cargo test with zero failures
- cargo clippy with zero warnings
- cargo fmt -- --check passes
- At least 10 tests exist
- The price drift alarm has been READ — `cargo test price_drift_audit -- --ignored` —
  and every row it names is reconciled **by reading the vendor's pricing page**,
  never by editing the assertion (a test that agrees with the table is vacuous
  against drift, because the table is what drifted)
- The **general** price sweep has been READ too —
  `cargo test audit_table_against_models_dev -- --ignored --nocapture` — and its
  SUMMARY line is pasted into the release notes. This one covers every provider the
  table prices, not just DeepSeek. On `drifted > 0`, go read each named vendor's
  pricing page **before publishing**. If that cannot happen this session, you may
  still publish, but only with an **owner** for the drift: search open issues
  first (`gh issue list --search "price drift"`) and update the existing one,
  otherwise file one listing every drifted row (ours vs models.dev), and cite
  its number in the CHANGELOG note. A sentence in the release notes is not an
  owner: v0.1.19 and v0.2.0 both shipped the same 9 rows as "UNRECONCILED ...
  did not happen in this session", and no issue existed for either. On
  `drifted 0` there is nothing to file. A non-zero `cache_read_only` is a known
  coverage gap (the table leaves
  that cell at `0.0` where caching is unmodelled) — report it, do not "fix" it by
  widening the tolerance
- CHANGELOG.md exists and is current
- README.md accurately describes what you can do right now

## How to check
Run this and every line must say PASS:
  cargo build 2>&1 | tail -1
  cargo test 2>&1 | tail -1
  cargo clippy --all-targets 2>&1 | grep -c warning | xargs test 0 -eq && echo PASS
  cargo fmt -- --check && echo PASS
  cargo test 2>&1 | grep "test result"
  # must show at least 10 tests
  cargo test price_drift_audit -- --ignored --nocapture
  # NOT part of CI: it needs the network, so it is #[ignore]d on purpose and the
  # default suite never runs it. A pass is not the point — READ it. It prints the
  # ids it compared, the admitted divergences it skipped, and what it cannot
  # reach at all (the arms models.dev does not list).
  # Any row it NAMES is a DRIFT ALARM: read the vendor's pricing page, decide,
  # and then correct the constants or the admitted-divergence register. Do not
  # auto-patch, and do not edit the test to agree with the table.
  cargo test audit_table_against_models_dev -- --ignored --nocapture
  # The GENERAL sweep: every provider this table prices, not just DeepSeek. Same
  # discipline — read it, do not auto-patch. Paste its SUMMARY line into the
  # release notes. `drifted > 0` means go read each named vendor's page before
  # publishing; `cache_read_only > 0` is the known unmodelled-caching gap and is
  # reported, not fixed by widening the tolerance.

## How to release
1. Verify ALL gates above
2. Update version in Cargo.toml (semver: 0.1.0, 0.2.0, etc)
3. Write CHANGELOG.md entry
4. **Push main first, then the tag, then check the tag is on main** (#1375).
   Commit the version bump and CHANGELOG, then:
   - `git push origin HEAD:main` — a fast-forward. If it is refused, **stop:
     do not tag.** `git pull --rebase`, re-run every gate above on the
     rebased tree, and retry the push. Never `--force`.
   - Only after main has accepted it: `git tag v[version]` (on that pushed
     commit, which is `HEAD`) and `git push origin v[version]`.
   - Then `git fetch origin main && git merge-base --is-ancestor v[version]
     origin/main`. If it exits non-zero, stop and report it on a ticket with
     both shas (`git rev-parse v[version] origin/main`).
   - Never delete or move a published tag without the owner.
5. Do **not** run `cargo publish` yourself. The tag push triggers
   `.github/workflows/release.yml`, whose `publish` job runs
   `cargo publish --locked`. A local publish would race it, and whichever
   runs second fails as already-uploaded. A local `cargo publish --dry-run` is
   fine as a pre-tag check.
6. Write in your journal: what version, why now, what's in it

## Version rules
- 0.x.y — you're pre-1.0 until you're truly production-ready
- Bump minor (0.1 → 0.2) for new features
- Bump patch (0.1.0 → 0.1.1) for bug fixes only
- Never release twice in one session

## If publish fails
Publishing happens in CI, so look there:
`gh run list --workflow release.yml -L 1`. Journal it. Don't retry in the
same session. Figure out why tomorrow.
