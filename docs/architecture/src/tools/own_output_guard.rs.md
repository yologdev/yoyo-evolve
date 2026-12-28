# src/tools/own_output_guard.rs

## What it does (Day 303, Task 2, Part of #1435)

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

`>` overwrite, `mv`/`cp` onto the file, `find -delete`, a script that
deletes, directories (`rm -r dir` holding fresh files is let through and
pinned by a test), symlinks (not followed), operands the reader leaves
unexpanded (globs, `$VAR`, `~`: they don't exist under their literal name),
an `rm` after a `cd` in the same command (resolved against the tool's
folder). "Written by this session" is mtime ≥ start: a file another program
modified during the session counts too. The re-issue set never forgets, so a
command refused once runs freely later even for a newer file.

## Tests (in the module; the crate is a binary)

`rm_of_a_file_written_this_session_is_refused_once_then_runs` (through
`StreamingBashTool::execute`), `rm_of_a_file_older_than_the_session_runs_first_time`
(mtime set to 1970 via `File::set_modified`), `rm_r_of_a_directory_holding_a_fresh_file_is_not_refused`,
`reads_rm_through_wrappers_and_scripts_and_lets_unresolved_words_through`,
`a_symlink_to_a_fresh_file_is_not_followed`.
