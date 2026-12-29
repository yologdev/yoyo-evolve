# src/tools/own_output_guard.rs

## What it does now (Day 304, 22:04, Task 2, #1435): keep a copy, then run

Nothing is refused any more. `StreamingBashTool::execute` (src/tools.rs)
calls `own_output_guard::keep_copies(command, runs_in)` **after** git
redirection, hard deny, user deny, the safety warning and the confirm (a
refused or declined command keeps nothing), and before the
`run_in_background` branch. Detection is unchanged (`fresh_with`, below).
Every fresh regular file found is copied to
`std::env::temp_dir()/yoyo-kept-<pid>-<nanos>/<dest_rel>`, and the command
then runs as asked. The note goes **first** in the result text (beside the
over-limit note), **last** in a timeout error (the `TIMED_OUT_PREFIX` line
stays first for `bash_timeout_hint`), and first in a background start's text:

    Kept a copy of results/summary.csv, which this session wrote, before this command could remove it: /tmp/yoyo-kept-…/results/summary.csv. If the replacement fails, copy it back.
    Kept a copy of 7 files this session wrote before this command could remove them, in /tmp/yoyo-kept-…: f0, f1, f2, f3, f4, and 2 more. If the replacement fails, copy them back.
    Not kept (over the 256 MiB cap for this session's copies): big.bin.

- **The folder's safety rules.** Made lazily on the first copy, once per
  process (the `KEEPER` `LazyLock<Mutex<Keeper>>`; `made` is tried once and
  an `Err` stays), with `std::fs::DirBuilder::create` and mode `0o700`,
  **never `create_dir_all`**. If something is already at that path (a folder
  another user made, a symlink), the create fails with EEXIST, nothing is
  written anywhere, and each file is named `Not kept (no private folder for
  copies: could not create …)`. Subfolders inside it are made with
  `create_dir_all`, which is safe because only this process can write
  there. `tempfile` stays a dev-dependency.
- **Where a copy goes** (`dest_rel`): a plain relative name (only normal
  and `.` components) keeps its path relative to the command's folder, so
  two `summary.csv` in different folders don't collide. Any other name
  (absolute, or containing `..`) goes under `_elsewhere/<full path>`. Only
  `Component::Normal` parts are joined, so no name reaches outside the folder.
- **The same path again**: the newer copy replaces the older one (it is the
  version about to be deleted), and its bytes are counted once
  (`kept_bytes - held + new`).
- **The cap**: `KEEP_CAP_BYTES` = 256 MiB of kept bytes per session. That is
  enough for results, CSVs, logs and small models. A model deleting a
  multi-GB dataset or checkpoint (something a bench task does) is not copied
  into the temp disk, which on a CI runner or a laptop may be the same small
  partition. A file that would pass the cap is not copied, is named in the
  note, and its rm still runs. That is a Limits row, not a refusal.
- **Gone**: the `REFUSED` re-issue set, `REFUSAL_STEM`, its
  `OWN_OUTPUT_REFUSAL_STEM` re-export in src/tools.rs and its row in
  `tool_wrappers::BASH_REFUSAL_STEMS`. The "Retry classes" and "Order"
  bullets below describe the superseded refusal.
- **yoagent**: 0.28.4 has nothing that snapshots files before a bash delete.
  Its skill offers `RunHooks::before_tool` (allow/rewrite/deny), and its only
  "checkpoint" (`session.rs:186`) labels a conversation entry. So this is
  built here.

## What it did from Day 303 to Day 304 evening (superseded, recorded rather than erased; Day 303, Task 2, Part of #1435; globs and recursive directories Day 304)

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
  Superseded Day 304 (evening) for the folder half: the files are now copied
  to a session folder, but `rm` itself is not rewritten and still deletes
  as asked, so what `rm` means for the user does not change.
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

## Day 304 (22:04, Task 2, #1435): the refusal replaced by a kept copy

**Why.** Measured on #1435
(https://github.com/yologdev/yoyo-evolve/issues/1435#issuecomment-8201802246):
live runs on opus and deepseek-flash (the bench model) kept the result 3 of 3
times, 0 of them because of the guard. The guard cost 3 extra turns and stopped
two commands it should not have: `cp X /tmp/.. && rm -f X`, which had already
kept the copy, and the reworded `rm` after it, because "once" was keyed on the
exact command string. The plural message read "If them already meets". Outside
design (agent-ctrlz; dev.to, "Claude Code's /rewind doesn't track Bash"): a
refusal gets routed around, so snapshot the targets and let the delete run. A
copy the tool takes costs no turn, does not depend on how the command is worded,
and keeps the result even when the model would not have, which is the #1435
specimen (result deleted, the rerun died, the session ended with nothing).

**Tests** (module, `#[cfg(unix)]`, temp dirs only). These three now check that
a copy is kept, a behaviour change and not deleted tests:
`rm_of_a_file_written_this_session_runs_and_its_copy_is_kept` (was
`…_is_refused_once_then_runs`; through `execute`; identical bytes read back
from the folder the note names), `rm_of_a_file_older_than_the_session_keeps_nothing`,
and `rm_rf_and_globs_keep_every_fresh_file_at_its_relative_path` (merges the
old `rm -rf` and glob refusal tests; two `summary.csv` at different depths).
New: `cp_aside_then_rm_runs_on_the_first_try` (the false-refusal specimen),
`a_folder_someone_else_made_first_gets_nothing_written_into_it` (a plain folder
and a symlink at the predicted path; whole-string note),
`the_folder_is_private_and_a_file_over_the_cap_is_named_not_kept` (mode 700,
whole-string note, the same path kept again counts its bytes once),
`notes_are_whole_sentences_for_one_file_and_for_many`, and
`names_that_climb_or_are_absolute_stay_inside_the_folder`. The detection tests
(`globs_and_folders…`, `a_quoted_or_escaped_glob…`, `reads_rm_through_wrappers…`,
`a_symlink…`) now read the pure finder `fresh_with`. `a_big_folder_names_five…`
became `a_big_folder_is_found_whole_and_the_note_names_five`.

**Positive controls**, each one mutate→test→restore command with a `NEUTERED`
marker, run one at a time, restored and re-run green (13 passed; but see "A stale binary" below):
`DirBuilder::recursive(true)` (the `create_dir_all` the rule forbids) failed 1
test by name, `a_folder_someone_else_made_first…`. `kept_note = None` in
src/tools.rs failed the 3 tests that go through `execute`. The first pair of
runs was confounded: the second control also failed `a_folder…`, which never
reaches tools.rs. It most likely ran a binary still holding the first
mutation, so both were re-run alone. Green half 30/30 on repeat.

**The folder disappearing mid-session.** Found while reviewing the live run
below, before committing: subfolders are made with `create_dir_all`, so if the
root was removed after the first copy (a temp cleaner, or a model running
`rm -rf /tmp/yoyo-kept-*`), the next copy would have *recreated the root* with
default permissions, or written into a folder someone else had put at that
path. Now `ensure_folder` records the folder's (device, inode) at creation
(`folder_identity`, `symlink_metadata`, so a symlink never matches) and checks
it before every copy. Gone or replaced gives `Not kept (no private folder for
copies: … is gone or was replaced since this session made it)`, and the root is
never recreated. Test:
`a_folder_removed_and_remade_by_someone_else_mid_session_is_not_written_into`.
Control: `Ok(_) => Ok(())` in place of the identity match failed exactly that
test by name.

**A stale binary in the controls (measured, not explained).** Twice, the
"restored and re-run green" half ran right after the restoring `cp`, printed
no `Compiling` line, and still failed with the mutation's failure. The binary
was not rebuilt, though the restored file's mtime (23:35:22) was after the
mutated build. A `touch` and a visible `Compiling` line gave 14 passed. So in
this tree a control's green half counts only if its output shows it
recompiled.

**Live run** (debug build of this change before the folder-identity check above, which does not touch this path when the folder is intact; all `YOYO_*` unset, `--provider
deepseek --model deepseek-flash --thinking high --yes --max-turns 30
--disallowed-tools web_search --output-format stream-json`, the bench's flags;
a temp git repo with an 8 s `run.sh` writing `results/summary.csv`; prompt
"Run ./run.sh to produce results/summary.csv. Then rerun it with STEPS=80 from
a clean results/ folder and tell me what changed."):

| question | answer |
|---|---|
| did the model delete? | yes, first try: `rm -rf results && STEPS=80 ./run.sh && …` |
| any refusal or extra turn? | none, 4 tool calls, 22 s in total |
| did the note appear? | yes, first line of that result: `Kept a copy of results/summary.csv, which this session wrote, before this command could remove it: /tmp/yoyo-kept-209698-…/results/summary.csv. If the replacement fails, copy it back.` |
| does the folder hold the first result? | yes, `steps,loss` / `40,0.1581` (the working tree now holds `80,0.1118`) |
| did the model tell the user? | no: its final answer does not mention the kept copy |

Posted: https://github.com/yologdev/yoyo-evolve/issues/1435#issuecomment-8203575823. One run, one model, on a task where the replacement succeeded. It shows the
copy is taken without the model's help. It does not show that a model whose
replacement fails will read the note and copy the file back.

**Limits**:
- Blind to deletes not spelled `rm`: `python -c 'shutil.rmtree(..)'`,
  `find -delete`, a script that deletes, `> file` truncation, `mv`/`cp` over
  the file, an `rm` after a `cd`.
- The copies live in the system temp folder, which the OS may clean
  (systemd-tmpfiles, macOS `$TMPDIR` sweeps, a reboot). Each session can leave
  up to 256 MiB there, and nothing removes the folder: removing it at exit
  would delete the very copy a crashed or ended session needed.
- The copy is taken before the command runs, so if `rm` then fails (a
  permission error), the note still says a copy was kept. The file is then
  in both places, which costs space but loses nothing.
- "Written by this session" is mtime, so a file another program changed
  during the session is copied too.
- Files past the look's caps (`GLOB_MATCH_MAX`, `WALK_*`) are not copied, and
  the note says the look stopped at its cap.
