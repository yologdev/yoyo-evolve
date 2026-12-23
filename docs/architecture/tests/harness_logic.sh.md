# tests/harness_logic.sh

The shell-level gate for the harness scripts (`scripts/evolve.sh` and its siblings): it
extracts blocks of the scripts with awk/grep and runs them against stubs. CLAUDE.md tells
every model change to run it, and CI runs it before build/test/clippy/fmt.

## Two properties it must keep

- **It must parse under bash < 5.2.** A parse error kills the whole script, so every check
  is lost at once, not one. bash 5.1 (Ubuntu 22.04's) ends a `$( … )` command substitution
  at the first bare `)` of a `case` pattern inside it; bash 5.2 parses it. Inside `$( … )`,
  write case patterns in the POSIX leading-paren form, `(diff) …;; (*) …;;`.
  Check: `docker run --rm -v "$PWD":/w bash:5.1 bash -n /w/tests/harness_logic.sh`.
  The `bash:5.1` image has no git or python, so only the parse (`-n`) is checked there,
  not a full run.
- **A case must not read the caller's environment.** The gate is run *by* a live
  `evolve.sh` session, which exports `EVOLVE_PINNED_FROM`, `BOT_LOGIN`, `BOT_SLUG`,
  `YOYO_AUDIT` and `YOYO_SESSION_BUDGET_SECS`. A case that means "unset" has to unset the variable
  itself, or it passes in CI and fails under the loop.

## History

- **Day 298 (#1378).** Reported by the resident runner (Ubuntu 22.04, bash 5.1.16):
  `bash -n` failed at line 528, the `TL_DIFF128` stub `git() { case "$1" in diff) …;; *) …;; esac; }`.
  Red under `bash:5.1` (exit 2, "syntax error near unexpected token `;;'"); after the
  leading-paren rewrite, exit 0 under both bash 5.1 and local 5.3. Line 528 was the only line
  bash 5.1 rejected.
  Two env leaks fixed in the same change, both red under the loop before the fix (602/2) and
  green after (604/0): `pin_case` now runs the copied script under `env -u EVOLVE_PINNED_FROM`
  (it had printed `0|0`, because the copy took the inherited variable to mean "already pinned"), and
  `proj_case ''` now unsets `BOT_LOGIN` (it had fetched with the loop's real bot login and printed
  `--author yoyo-evolve[bot]` where "no call" was expected). The file reads no other `EVOLVE_`
  variable.
