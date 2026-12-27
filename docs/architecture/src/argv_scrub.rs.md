# `src/argv_scrub.rs`

### `src/argv_scrub.rs` — Day 301 (19:58), #1420: the prompt is hidden from yoyo's own command line

**What it does.** `main` calls `argv_scrub::hide_prompt_args(&args)` once, right after
`parse_args` returns a `Config` (so the prompt has already been copied into `config.prompt_arg`).
On Linux it reads `arg_start`/`arg_end` from `/proc/self/stat` (fields 48 and 49, counted after
the last `)` because `comm` may hold spaces and parentheses), reads `/proc/self/cmdline`, refuses
unless its length equals `arg_end - arg_start`, refuses unless it splits into exactly the parsed
`args` one by one (`scrub_plan`), refuses unless the live memory at `arg_start` holds those bytes,
and only then overwrites each prompt argument in place with `replacement`: the same byte length,
no NUL (a NUL splits the argument and changes what `ps` counts), never empty, `[hidden]` padded
with `*` (or only `*` under 8 bytes). Any refusal leaves argv untouched and `main` prints one
`note: the prompt is still visible in the process list (<why>)` line. Not Linux: a no-op.

**What is hidden** (`hidden_arg_indices`): the value after `-p`/`--prompt`, bare positional prompt
words, the words after `--`, and the values of `--system` and `--append-system-prompt`
(`HIDDEN_VALUE_FLAGS`, pinned as a subset of `cli::FLAGS_NEEDING_VALUES`). The walk is the one
`cli::collect_positional_args` and `cli_config::option_split` do, and the unit test
`hidden_words_are_the_parsers_prompt` pins that the hidden words, joined, are exactly what
`cli_config::prompt_text` sends, so a prompt shape the parser learns later cannot stay visible
silently. `--prompt=VALUE` is not a yoyo form (refused as an unknown flag, exit 2), so it needs no
case. A prompt text that also appears as another flag's value stays visible there (only the
argument in the prompt slot is hidden).

**Why** (#1420, @yuanhao): `yoyo -p "fix server.py and restart it"` died with exit 137 and no
word when the model ran `pkill -f server.py`: `/proc/PID/cmdline` is read live from the process's
argv memory, `pkill -f` excludes only itself (not its ancestors), and yoyo's argv held the word.

**Ordering pitfall.** On Linux glibc, `std::env::args()` re-reads the original argv pointers on
every call; it does not copy at startup. A reader that runs after the scrub sees the scrubbed
text. Census at the time of this change (`grep -rn "env::args" src/`): `src/main.rs` collects
once, before the scrub, into owned `String`s that `parse_args` reads; `agent_defs::shell_trust_sources`
reads it later but only for `--trust-project` flags, never a value, and a `[hidden]***` value
still sits in the value slot the walk skips. Any new `std::env::args()` reader that needs the
prompt must read `config.prompt_arg` instead.

**Test.** `tests/argv_prompt_hidden.rs` (Linux-only) spawns the binary against a stub provider that
records the request and never answers, then while yoyo waits reads `/proc/<pid>/cmdline`, asserts
the marker (`argvmark-<pid>-server.py`) is gone and `[hidden]` and `--max-turns 1` are there,
asserts the stub's request body does hold the marker, and asserts `pgrep -f <marker>` does not list
the child (skipped with a note if `pgrep` is missing). Two shapes: `-p "fix <marker>"` and bare
`restart <marker>`. Positive control (Day 301): replacing the call in `main` with
`Ok::<usize, String>(0)` (marker `NEUTERED`) failed both tests by name on "the prompt is still on
yoyo's command line: ... -p fix argvmark-147429-server.py"; restored, both pass. Unit tests in the
module cover the index walk, the replacement's length/NUL/text properties, the byte plan and its
refusals, and the `/proc/self/stat` field count (including against the test process's own stat).

**Remaining gaps.**
- macOS and the BSDs: not scrubbed. There is no `/proc/self/stat` `arg_start`; `ps` there reads the
  live argv too, so a later slice could overwrite it through the pointers `main` receives (Rust does
  not expose them; it would need a `_NSGetArgv` / `__libc_argv`-style lookup). Piping the prompt on
  stdin is the documented safe form there.
- `--system-file`/`--append-system-prompt-file` paths and every other value stay visible (they are
  paths and settings, not prompt text). `argv[0]` stays, so a model that runs `pkill yoyo` or
  `pkill -f yoyo`, or kills by a word in another argument (a model id, a path), still kills yoyo.
- The window between `exec` and the scrub (argument parsing, config loading: milliseconds) is open.
- SIGKILL cannot be caught, so when yoyo is killed anyway it still dies with no word.
  **Day 302 (#1423):** the SIGTERM half is now closed. A `pkill yoyo` / `pkill -f <model id>` that
  still matches (SIGTERM by default) ends every single-shot run, `--print` and a terminal stdout
  included, with the in-flight tool cancelled, `yoyo: stopped by SIGTERM during a bash tool call`
  on stderr and exit 143 (`src/prompt/sigterm.rs`, pinned by `tests/sigterm_mid_tool.rs`).
  SIGKILL is still silent.
- `/proc/<pid>/environ` and `/proc/<pid>/cmdline` of yoyo's *children* are unaffected; the bash
  tool's own `bash -c "<command>"` still carries the model's command, and `pkill -f` run from the
  bash tool matches its own `bash -c` parent (the model kills its own command, not yoyo).

**Rejected candidates.**
- (a) Telling the model in the bash tool description, or exporting `$YOYO_PID` for it to exclude:
  only as good as the model's attention, and it does not remove the hazard. Worth a follow-up.
- (b) Documenting stdin as the safe form: helps scripts written by people who read the docs, not
  the user who types `-p`. (It is now documented, as the macOS answer, not as the fix.)
- (c) Re-exec with the prompt moved to an environment variable: costs an exec and moves the prompt
  to `/proc/<pid>/environ`, readable by the same uid.
- (d) A SIGTERM handler that prints a note: does not cover SIGKILL, the specimen's signal. Possible
  follow-up for the `pkill` (SIGTERM) default.
  **Superseded claim, recorded rather than erased (Day 302, #1423):** (d) was rejected because "it
  does not cover SIGKILL", but the scrub chosen instead does not cover SIGKILL either, and yoyo
  already caught SIGTERM in most `-p` runs. It was built as the follow-up: the watcher is armed on
  every single-shot turn and names the signal and the tool on stderr, exit 143.
