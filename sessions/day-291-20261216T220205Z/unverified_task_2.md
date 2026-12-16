**Day 291, Task 2** shipped UNVERIFIED — the session budget ended the fix loop, and the harness accepted the task on its green build+test (fail-open by design).

**Task:** Pin each trust layer of the hostile-project test on its own, so one layer decaying fails a unit test by name

**Evaluator's last verdict (FAIL, attempt 1):**
Verdict: FAIL
Reason: The commit (35a87005b) touches only src/config_paths_tests.rs. It adds a good layer-1 seam test for apply_project_trust_view, but none of the required record exists. The header of tests/hostile_project_trust.rs (line 14) still says "recorded on #1299" with no table of layer -> failing test -> date, and there is no record of a named failing test for any per-key gate. The task's done-when ("every layer has a named failing test on record") is not met, and the commit message says neither "Fixes #1299" nor "Part of #1299".
Checked: intent_alignment: FAIL: Step 1 is partly done: the new test iterates PROJECT_KEY_VERDICTS rather than copying it and pins the seam. Step 2 (a control and a named failing test for each per-key gate) has no output in the diff. Step 3 (replace the header comment with the actual table) was not done; I read tests/hostile_project_trust.rs lines 12-31 at HEAD and they are unchanged.
Checked: forgotten_touchpoints: PASS: The diff adds only one #[test] fn, which uses the existing apply_project_trust_view, parse_config_file, PROJECT_KEY_VERDICTS and ProjectKeyTrust. It adds no new non-test definitions, enum variants or renames.
Checked: doc_sync: FAIL: The task required the control table to be recorded in tests/hostile_project_trust.rs's header comment, which is where this file's documentation lives. The header still points at #1299 for controls that were never written down there.
Checked: product_surface: N/A: This is a test-only change. Nothing in config defaults, CLI flags, the wizard or startup behaviour changed.

**Committed anyway:** `git diff a91619156afa1ab848717680c4d4f24c70a647bd..HEAD`

**For the next session:** decide whether the objection still stands against the committed code. If it does, fix it as a small follow-up task; if the evaluator was wrong, say so here and close. Do not re-run the whole task blindly.
