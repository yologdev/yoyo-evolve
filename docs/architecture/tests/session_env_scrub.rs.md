# `tests/session_env_scrub.rs`

**Session-env scrub gate** (`tests/session_env_scrub.rs`, Day 304, landed in `98ca44c91`, #1440; this entry is #1441's residue). A ratchet that keeps new integration tests from spawning the `yoyo` binary with whatever `YOYO_*` variables the session running `cargo test` happens to carry.

## The measured reason

Day 303's stream-json SIGTERM row in `tests/sigterm_mid_tool.rs` passed in the evolve session that wrote it and failed everywhere else: the spawned `yoyo` inherited that session's `YOYO_AUDIT=1`, and `main` stayed red for about 30 hours (#1440). The protection at the time was a hand-copied `env_remove` in that one file, and a protection copied per test file is not inherited by the next one. An evolve session's live env carries more than an export grep finds: on Day 304 it was `YOYO_AUDIT` and `YOYO_SESSION_BUDGET_SECS`, so the helper scrubs by prefix, read from the live env, the shape of cargo-test-support's `test_env()`, which strips every `CARGO_*` var (rust-lang/cargo PR #11757).

## The two helpers

- `tests/common/mod.rs`, `yoyo_command()`: a `std::process::Command` for `env!("CARGO_BIN_EXE_yoyo")` with every inherited variable whose name starts with the bytes `YOYO_` removed (`env_remove` per name, checked on `OsStr` bytes, no string slicing). It removes nothing else: provider keys, `HOME`, `XDG_*`, `NO_COLOR` stay each test's own business. Marked `#[allow(dead_code)]` because the module compiles into every crate that says `mod common;`.
- `tests/common/pty.rs`, `yoyo_command()`: `env_clear()` and then only `PATH`, `TERM=xterm`, `COLUMNS=80`, `LINES=24`. It counts as adoption because clearing the whole env removes every `YOYO_*` too.

## The rule

Outside `tests/common/`, a non-comment line (one whose trimmed start is not `//`) spelling `env!("CARGO_BIN_EXE_yoyo")` is a spawn that bypasses both helpers. The needle is built with `concat!` so the gate's own source never spells it, and the gate file is skipped by name. The rule is "no raw spawn line", not "the file contains `yoyo_command(`": the second wording would have let `sigterm_mid_tool.rs` pass with its adoption reverted, because that file also calls `pty::yoyo_command()` for its pty row.

`violations()` is the pure verdict over `(rel_path, spawns_raw)` rows and a grandfather list, failing in three directions, each naming its remedy:

1. **An unlisted raw spawn**: `<file>: spawns yoyo by its raw path. Remedy: use common::yoyo_command() (add `mod common;`) or pty::yoyo_command(), instead of spawning the binary path directly; see #1440`.
2. **A listed file that no longer spawns raw**: `<file>: no longer spawns yoyo by its raw path; remove it from GRANDFATHERED (the list only shrinks)`. This is the ratchet: improving is a failure until the list says so.
3. **A listed file that does not exist**: `<file>: listed in GRANDFATHERED but does not exist; remove it from GRANDFATHERED`.

The live test also asserts it scanned more than 10 files (a broken walk must not pass as clean) and, on a passing run, prints the counts and its limits to stderr.

The other three tests: `verdict_covers_all_three_directions` (a table over the pure verdict), `comment_lines_do_not_count_as_spawns` (`//!` and `//` lines are not spawns; a `common::yoyo_command()` call is not), and `helper_strips_every_yoyo_var_by_prefix`, which sets `YOYO_SCRUB_PROBE` and `NOT_YOYO_SCRUB_PROBE` so it is not vacuous in CI (where no `YOYO_*` is set), then reads the removals off the `Command` with `get_envs()`: every `YOYO_*` in the process env is removed, the probe is among them, and nothing without the prefix is.

## The grandfather list, and how to shrink it

`GRANDFATHERED` holds the **56** files that spawned `yoyo` by its raw path when the gate landed (82 `.rs` files scanned), generated from the real tree and sorted. Being listed means "not on the helper yet", not "broken": a listed file may already scrub by hand, or need nothing scrubbed. To shrink it: switch the file's spawn(s) to `common::yoyo_command()` (add `mod common;`, with `#[allow(dead_code)]` if it uses nothing else from it) or to `pty::yoyo_command()`, then delete its line from the list in the same commit; direction 2 fails until you do. Never add a line without saying why in the commit.

## Positive controls (from `98ca44c91`'s commit body, quoted)

Each was one atomic mutate → run → restore, run serially:

> (a) sigterm_mid_tool.rs's spawn put back to Command::new(env!(..)):
>     tests/sigterm_mid_tool.rs: spawns yoyo by its raw path. Remedy: use
>     common::yoyo_command() (add `mod common;`) or pty::yoyo_command(), instead
>     of spawning the binary path directly; see #1440
> (b) temp tests/zz_tmp_spawn.rs with a raw spawn:
>     tests/zz_tmp_spawn.rs: spawns yoyo by its raw path. Remedy: ...; see #1440
> (c) GRANDFATHERED gained a bogus name and sigterm_mid_tool.rs:
>     tests/sigterm_mid_tool.rs: no longer spawns yoyo by its raw path; remove
>     it from GRANDFATHERED (the list only shrinks)
>     tests/bogus_not_here.rs: listed in GRANDFATHERED but does not exist;
>     remove it from GRANDFATHERED
> After each restore: 4 passed, and grep finds no NEUTERED left.

## Measurement without the session's env (Day 304, 12:34 session, #1441)

`YOYO_*` names set in that session (`env | grep ^YOYO_ | cut -d= -f1`): `YOYO_AUDIT`, `YOYO_SESSION_BUDGET_SECS`.

`env -u YOYO_AUDIT -u YOYO_SESSION_BUDGET_SECS cargo test --test sigterm_mid_tool --test session_env_scrub 2>&1 | tail -20` (exact output, colour codes stripped; the last line is the cargo exit status, appended by `echo exit=${PIPESTATUS[0]}`):

```
     Running tests/session_env_scrub.rs (target/debug/build/yoyo-agent/2398a39efddffd7c/out/session_env_scrub-2398a39efddffd7c)

running 4 tests
test comment_lines_do_not_count_as_spawns ... ok
test verdict_covers_all_three_directions ... ok
test helper_strips_every_yoyo_var_by_prefix ... ok
test every_yoyo_spawning_test_uses_the_scrubbing_helper_or_is_grandfathered ... ok

test result: ok. 4 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s

     Running tests/sigterm_mid_tool.rs (target/debug/build/yoyo-agent/e9e5e902ae048171/out/sigterm_mid_tool-e9e5e902ae048171)

running 4 tests
test terminal_sigterm_mid_tool_says_so_and_exits_143 ... ok
test piped_text_sigterm_mid_tool_names_the_signal_and_the_tool ... ok
test print_mode_sigterm_mid_tool_says_so_and_exits_143 ... ok
test stream_json_sigterm_mid_tool_names_the_signal_and_the_tool ... ok

test result: ok. 4 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.61s

exit=0
```

The same command with `YOYO_AUDIT=1` added after the two `-u` flags (`env -u YOYO_AUDIT -u YOYO_SESSION_BUDGET_SECS YOYO_AUDIT=1 cargo test ...`): `diff` against the output above shows only two `sigterm_mid_tool` lines in a different completion order. Same counts (4 + 4 passed), same `exit=0`. So the Day-303 row now passes on both sides of the variable that broke it.

The full suite, one run, `env -u YOYO_AUDIT -u YOYO_SESSION_BUDGET_SECS cargo test` (the 56 grandfathered files included): `exit=0`, 83 `test result:` lines, summed **8500 passed, 0 failed, 5 ignored**. So no grandfathered file currently depends on a session `YOYO_*` var to pass. That is one run on one machine: it shows the list carries no hidden pass-only-in-session test today, not that none can be added through a grandfathered file tomorrow.

The gate's own stderr on that tree (`cargo test --test session_env_scrub -- --nocapture`):

```
session_env_scrub: 82 file(s) scanned, 56 spawn yoyo by raw path, all grandfathered (56 listed). Limits: textual match; `//` comments only; tests/common/ and this file skipped.
```

## Limits

- **Textual.** A binary path built some other way (a `PathBuf` under `target/`, `std::env::current_exe` tricks) is invisible. A new file that spawns through a helper defined in a *grandfathered* file (one shared module wrapping the macro) is also invisible: only the file spelling the macro is flagged, and it is already listed.
- **Only `//` lines are skipped**, not block comments; a raw spelling inside `/* */` counts as a spawn (fails closed).
- **`YOYO_*` only.** Provider keys, `HOME` and the rest still reach a `common::yoyo_command()` child; `pty::yoyo_command()` clears everything.
- **The 56 grandfathered files are not protected** by this gate; it stops the count from growing, it does not make those files safe.
- **Production code is out of scope**: the gate reads `tests/` only; what the binary itself does with an inherited `YOYO_*` is its own business.
