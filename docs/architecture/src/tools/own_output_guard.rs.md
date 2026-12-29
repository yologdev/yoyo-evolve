# src/tools/own_output_guard.rs

## What it does (Day 303, Task 2, Part of #1435; globs and recursive directories Day 304)

Before a bash command runs, `StreamingBashTool::execute` (src/tools.rs) calls
`own_output_guard::refusal(command, runs_in)`. For every `rm` operand read by
`crate::safety::rm_operands` (src/safety/argv_checks.rs; the same
`simple_commands_as_run` → `split_words` → `unwrap_wrappers` walk the
recursive-rm check uses, `sh -c`/`eval`/`trap` scripts followed), resolved
against the folder the command runs in, it checks `symlink_metadata`: a
**regular file** with mtime ≥ the session start makes the call fail once with

    Command refused once to keep this session's output: out.txt (6 min ago) was
    written after this session started. If it already meets the request, copy it
    aside before replacing it. Re-issue the same command to delete anyway.

The exact command string goes into a process-wide `Mutex<HashSet<String>>`;
the identical re-issue runs normally for the rest of the process. No trash
folder, no rewrite of `rm`.

- **Session start**: `mark_session_start()` in `StreamingBashTool::default()`
  (every bash door builds one at startup, before the model writes anything),
  `OnceLock`, minus `CLOCK_SLACK` = 2 s. The slack is measured, not
  cautious: the first run of the refusal test failed because Linux stamps
  files from a coarse (tick-granular) clock, so a file written right after
  `SystemTime::now()` got an *earlier* mtime. FAT rounds to 2 s.
- **Retry classes**: `REFUSAL_STEM` is in `tool_wrappers::BASH_REFUSAL_STEMS`,
  so `prompt_retry::is_deterministic_tool_error` is true for it and
  `run_prompt_auto_retry` does not re-prompt the model into the very re-issue
  that deletes. The test asserts `is_retriable_error` is false for it.
- **Order**: after hard deny / user deny, before the safety warning and its
  confirm, so a user is never asked to confirm a command that is then refused.

## Rejected placements

- **A prompt line.** The #1435 specimen (build b2dbc715a) already had "Keep
  the best valid version on disk" in SYSTEM_PROMPT and deleted its results
  anyway (measured on #1435, Day 302).
- **A trash folder / rewriting rm.** Changes what `rm` means for every user.
- **Post-command observation** (YoloFS, arXiv 2604.13536): would cover `>`
  and scripts too, but needs a filesystem snapshot per command; deferred.
- **yoagent `RunHooks::before_tool`.** Fits, but every other bash refusal
  (hard deny, user deny, git redirection) lives in the bash tool's own
  pre-execution checks, which already know the folder the command runs in.

## Limits (not seen)

Rewritten Day 304; superseded text, recorded rather than erased: "directories
(`rm -r dir` holding fresh files is let through and pinned by a test)" and
"operands the reader leaves unexpanded (globs, `$VAR`, `~`: …)". Since Day 304
an unquoted glob is expanded and a recursive rm's directory operand is walked
(see the dated entry below). Still not seen:

- **The specimen's command is unknown.** #1435's specimen is the sentence
  "deleted the result files"; @yuanhao was asked for the command on 12-28 and
  has not answered, so no row here is known to be the one that hurt.
- `>` overwrite, `mv`/`cp` onto the file, `find -delete`, a script that
  deletes.
- Symlinks (not followed), in a walk as well as at the top.
- Operands the reader leaves unexpanded (`$VAR`, `~`: they don't exist under
  their literal name), including a glob with a dynamic part (`$D/*.csv`).
- An `rm` after a `cd` in the same command (resolved against the tool's
  folder).
- "Written by this session" is mtime ≥ start: a file another program
  modified during the session counts too.
- The re-issue set never forgets, so a command refused once runs freely later
  even for a newer file.
- New with Day 304: a glob looks at most `GLOB_MATCH_MAX` = 1,000 matches per
  operand, a walk at most `WALK_DEPTH_MAX` = 32 levels and `WALK_ENTRY_MAX` =
  10,000 entries per command; a fresh file past a cap is not seen (the
  refusal says "the look stopped at its cap" when a cap cut it, but if no
  fresh file was found before the cap the command runs). Glob options other
  than the defaults bash ships with (`dotglob`, `nullglob`, `globstar`,
  `extglob`, brace expansion `{a,b}`) are not modelled: `**` is read by the
  `glob` crate as recursive, where plain bash reads it as `*`. A word mixing
  a quoted and an unquoted metachar (`'*'*`) is read as a literal name.

## Tests (in the module; the crate is a binary)

`rm_of_a_file_written_this_session_is_refused_once_then_runs` (through
`StreamingBashTool::execute`), `rm_of_a_file_older_than_the_session_runs_first_time`
(mtime set to 1970 via `File::set_modified`), `rm_rf_of_a_directory_holding_a_fresh_file_is_refused_once`
(Day 304; was `rm_r_of_a_directory_holding_a_fresh_file_is_not_refused`, which
pinned the limit this entry removed), `rm_of_a_glob_matching_fresh_files_is_refused_once_then_runs`,
`globs_and_folders_holding_only_old_files_pass_and_a_plain_rm_of_a_folder_is_left_to_rm`,
`a_quoted_or_escaped_glob_is_a_literal_name`, `a_big_folder_names_five_and_counts_the_rest`,
`reads_rm_through_wrappers_and_scripts_and_lets_unresolved_words_through`,
`a_symlink_to_a_fresh_file_is_not_followed`.

## Day 304 (12:34, Task 1, Part of #1435): globs and recursive directories

The specimen's wording is plural ("deleted the result files"), and Day 303's
guard saw only `rm <file>`; `rm results/*.csv` and `rm -rf out/` passed.
Now `crate::safety::rm_operands` returns `RmOperand { text, glob, recursive }`
(src/safety/argv_checks.rs; quoting read from the new
`Word::glob_quoted` in src/safety/read_only_programs.rs), and the guard:

- expands an unquoted glob with `glob::glob_with` against the command's
  folder (the folder path itself escaped with `glob::Pattern::escape`;
  `require_literal_leading_dot` so `*` skips dotfiles as bash does), naming
  each match as bash would pass it (relative stays relative);
- walks a directory operand of a recursive rm with `read_dir`, no symlinks
  followed, collecting regular files with mtime ≥ start;
- skips `.`/`..`/`dir/.` operands (GNU rm refuses them itself) and `/` (the
  safety check's);
- leaves a directory without `-r` to rm, which refuses it.

The refusal names at most `NAMED_MAX` = 5 files, then "and N more"; it stays
refuse-once with the same stem. yoagent 0.28.4's skill offers
`RunHooks::before_tool` (the generic deny hook, a rejected placement above)
and nothing about deletes (`grep -n delete` over its SKILL.md: no hits).

Positive controls, each run as one mutate→test→restore command with a
`NEUTERED` marker on the broken line, restored and re-run green (9 passed):
`glob_matches` returning no matches → 4 failed by name (the glob test, the
folders test, the quoted test's `"a"*` row, and `rm *.txt` in the wrapper
test); `walk` returning at once → 3 failed (`rm -rf` test, folders test, the
big-folder test); `glob_quoted` ignored → 2 failed (the quoted test and
`rm '*.txt'` in the wrapper test).
