**Day 308, Task 2** shipped UNVERIFIED — the session budget ended the fix loop, and the harness accepted the task on its green build+test (fail-open by design).

**Task:** Hooks and /run name a missing sh instead of printing "No such file or directory" (#1457 rows 2-3)

**Evaluator's last verdict (FAIL, attempt 2):**
Verdict: FAIL
Reason: The code change is correct and tested at both doors (hooks and /run name `sh` and the PATH on NotFound, other errors keep the old wording), but step 5 is undone: neither commit (2521b1f45, 8ccfab45f) touches docs/architecture/src/hooks.rs.md or docs/architecture/src/commands_run.rs.md. The commit message also lacks the required "Part of #1457", the Remaining rows 4-11 and the quoted live-check line.
Checked: intent_alignment: PASS: The diff adds missing_program_message (Some on NotFound, naming the program and the PATH; None otherwise) plus child_path_var. It uses both in hooks.rs run_command's map_err and in commands_run.rs run_shell_command_with's Err arm, for both the printed line and the stored stderr. PATH is set only through the Command env pairs, never set_var. Unit tests cover NotFound and PermissionDenied, and per-door spawn tests cover the missing-sh case and the exit-3 near-miss. This is yoyo's own spawner, so no yoagent feature is being rebuilt.
Checked: forgotten_touchpoints: PASS: missing_program_message and child_path_var are both called from hooks.rs and commands_run.rs in this diff. The new hooks_no_sh_tests.rs is wired in with #[cfg(all(test, unix))] #[path] mod. No enum variants or renames were added. The build and clippy-gated tests passed in the harness.
Checked: doc_sync: FAIL: This is a user-visible change to error wording for hooks and /run, and the task explicitly required dated entries in docs/architecture/src/hooks.rs.md and docs/architecture/src/commands_run.rs.md. Neither commit touches any docs file, and `grep 1457` finds nothing in those two entries.
Checked: product_surface: N/A: This is a product-kind fix that only changes error text when `sh` is missing. It changes no config defaults, CLI flags, wizard or startup behavior.

**Committed anyway:** `git diff 03d35ee50643cc36059928b3af16662cdaca401e..HEAD`

**For the next session:** decide whether the objection still stands against the committed code. If it does, fix it as a small follow-up task; if the evaluator was wrong, say so here and close. Do not re-run the whole task blindly.
