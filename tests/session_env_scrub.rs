//! Session-env scrub ratchet (#1440, Day 304).
//!
//! Day 303's stream-json row in `tests/sigterm_mid_tool.rs` passed in the
//! evolve session that wrote it and failed everywhere else: the spawned
//! `yoyo` inherited that session's `YOYO_AUDIT=1`. The protection was one
//! hand-copied `env_remove`, and a protection copied per test file is not
//! inherited by the next one. `tests/common/mod.rs`'s `yoyo_command()` removes
//! every `YOYO_*` var by prefix (cargo's own testsuite does the same for
//! `CARGO_*`); `tests/common/pty.rs`'s `yoyo_command()` clears the whole env.
//!
//! The rule: outside `tests/common/`, a non-comment line spelling the
//! binary-path macro for `yoyo` is a spawn that bypasses both helpers. A file
//! with one must be in `GRANDFATHERED`; a grandfathered file that no longer has
//! one (or no longer exists) must leave the list. The list only shrinks.
//!
//! Limits, stated rather than implied: (1) textual — a path built some other
//! way (a `PathBuf` from `target/`, `std::env::current_exe` tricks) is
//! invisible; (2) a grandfathered file may already scrub by hand, or need
//! nothing scrubbed — being listed is "not yet using the helper", not "broken";
//! (3) it scrubs only `YOYO_*`, not provider keys or `HOME`; (4) block comments
//! are not skipped, only `//` lines. This file is skipped by name, since its
//! own needle would otherwise match it.

#[allow(dead_code)] // only `yoyo_command` is used here
mod common;

use std::path::{Path, PathBuf};

/// Built with `concat!` so this file's own source never spells the needle.
const NEEDLE: &str = concat!("env!(\"CARGO_BIN_EXE_", "yoyo\")");

const REMEDY: &str = "use common::yoyo_command() (add `mod common;`) or \
                      pty::yoyo_command(), instead of spawning the binary path directly; see #1440";

/// Files that spawned yoyo by its raw path when this gate landed (Day 304),
/// generated from the real tree, sorted. Remove an entry when its file adopts
/// a helper; never add one without saying why in the commit.
const GRANDFATHERED: &[&str] = &[
    "tests/append_system_prompt_children.rs",
    "tests/append_system_prompt_request.rs",
    "tests/argv_prompt_hidden.rs",
    "tests/audit_env_usage_record.rs",
    "tests/bad_flag_value.rs",
    "tests/bedrock_max_tokens_request.rs",
    "tests/commit_eof.rs",
    "tests/compact_start.rs",
    "tests/config_display_trust.rs",
    "tests/config_fifo.rs",
    "tests/config_loaded_once.rs",
    "tests/flag_value_slot.rs",
    "tests/gasp_cli_run_ordering.rs",
    "tests/git_config_injection.rs",
    "tests/google_max_tokens_request.rs",
    "tests/guessed_limits_note_binary.rs",
    "tests/home_config_shadow.rs",
    "tests/hook_feedback_request.rs",
    "tests/hostile_project_trust.rs",
    "tests/instruction_size.rs",
    "tests/integration.rs",
    "tests/loopback_refused_binary.rs",
    "tests/mcp_early_exit_sigpipe.rs",
    "tests/mcp_env_scrub.rs",
    "tests/mcp_process_group.rs",
    "tests/named_model_required.rs",
    "tests/nested_yes.rs",
    "tests/openai_responses_wire.rs",
    "tests/openrouter_reasoning_request.rs",
    "tests/output_failed_run.rs",
    "tests/print_stdout_contract.rs",
    "tests/project_auto_commit_trust.rs",
    "tests/project_auto_edit_trust.rs",
    "tests/project_auto_watch_trust.rs",
    "tests/project_base_url_trust.rs",
    "tests/provider_429_retry.rs",
    "tests/provider_5xx_retry.rs",
    "tests/provider_key_canary.rs",
    "tests/provider_redirect_canary.rs",
    "tests/provider_stream_idle.rs",
    "tests/refusal_cache_control_request.rs",
    "tests/repl_retry_after_zero_pty.rs",
    "tests/server_window_probe.rs",
    "tests/skills_fence_request.rs",
    "tests/stdout_write_failure.rs",
    "tests/stream_json_drain_bound.rs",
    "tests/stream_json_update_bound.rs",
    "tests/sub_agent_usage_record.rs",
    "tests/thinking_max_request.rs",
    "tests/time_budget_request.rs",
    "tests/tls_ca_env.rs",
    "tests/unattended_warned_command.rs",
    "tests/unknown_flag_refusal.rs",
    "tests/unknown_provider_refusal.rs",
    "tests/unknown_provider_warning_once.rs",
    "tests/window_sized_max_tokens_request.rs",
];

/// True when `src` has a non-comment line spelling the raw binary-path macro.
fn spawns_raw(src: &str) -> bool {
    src.lines()
        .any(|l| !l.trim_start().starts_with("//") && l.contains(NEEDLE))
}

fn rs_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            if path.file_name().is_some_and(|n| n == "common") && dir.ends_with("tests") {
                continue;
            }
            rs_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

/// The pure verdict: `(rel_path, spawns_raw)` rows against a grandfather list.
fn violations(rows: &[(String, bool)], grandfathered: &[&str]) -> Vec<String> {
    let mut v = Vec::new();
    for (rel, raw) in rows {
        let listed = grandfathered.contains(&rel.as_str());
        if *raw && !listed {
            v.push(format!(
                "{rel}: spawns yoyo by its raw path. Remedy: {REMEDY}"
            ));
        } else if !*raw && listed {
            v.push(format!(
                "{rel}: no longer spawns yoyo by its raw path; remove it from GRANDFATHERED \
                 (the list only shrinks)"
            ));
        }
    }
    for g in grandfathered {
        if !rows.iter().any(|(rel, _)| rel == g) {
            v.push(format!(
                "{g}: listed in GRANDFATHERED but does not exist; remove it from GRANDFATHERED"
            ));
        }
    }
    v
}

#[test]
fn every_yoyo_spawning_test_uses_the_scrubbing_helper_or_is_grandfathered() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = Vec::new();
    rs_files(&root.join("tests"), &mut files);
    let mut rows: Vec<(String, bool)> = files
        .iter()
        .map(|p| {
            let rel = p
                .strip_prefix(root)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            (rel, spawns_raw(&std::fs::read_to_string(p).unwrap()))
        })
        .filter(|(rel, _)| rel != "tests/session_env_scrub.rs")
        .collect();
    rows.sort();
    let raw = rows.iter().filter(|(_, r)| *r).count();
    assert!(
        rows.len() > 10,
        "scanned only {} files under tests/ — the walk is broken",
        rows.len()
    );
    let v = violations(&rows, GRANDFATHERED);
    assert!(v.is_empty(), "session-env scrub ratchet:\n{}", v.join("\n"));
    eprintln!(
        "session_env_scrub: {} file(s) scanned, {raw} spawn yoyo by raw path, all grandfathered \
         ({} listed). Limits: textual match; `//` comments only; tests/common/ and this file skipped.",
        rows.len(),
        GRANDFATHERED.len()
    );
}

#[test]
fn verdict_covers_all_three_directions() {
    let rows = vec![
        ("tests/a.rs".to_string(), true),
        ("tests/b.rs".to_string(), false),
        ("tests/c.rs".to_string(), true),
    ];
    // a: unlisted raw spawn; b: listed but clean; gone: listed, missing; c: fine.
    let v = violations(&rows, &["tests/b.rs", "tests/c.rs", "tests/gone.rs"]);
    assert_eq!(v.len(), 3, "{v:#?}");
    assert!(v[0].starts_with("tests/a.rs: spawns") && v[0].contains("#1440"));
    assert!(v[1].starts_with("tests/b.rs: no longer") && v[1].contains("remove it from"));
    assert!(v[2].starts_with("tests/gone.rs: listed") && v[2].contains("does not exist"));
}

#[test]
fn comment_lines_do_not_count_as_spawns() {
    let raw = format!("    let c = std::process::Command::new({NEEDLE});\n");
    assert!(spawns_raw(&raw));
    assert!(!spawns_raw(&format!("//! through `{NEEDLE}`\n")));
    assert!(!spawns_raw(&format!("    // {NEEDLE}\n")));
    assert!(!spawns_raw("let c = common::yoyo_command();\n"));
}

#[test]
fn helper_strips_every_yoyo_var_by_prefix() {
    // Read the helper's effect from the Command itself (get_envs lists removals
    // as `None`), not by spawning: no process-env mutation, no race.
    // A probe var so this test is not vacuous where no YOYO_* is inherited (CI).
    // No other test in this binary reads the process env.
    std::env::set_var("YOYO_SCRUB_PROBE", "1");
    std::env::set_var("NOT_YOYO_SCRUB_PROBE", "1");
    let cmd = common::yoyo_command();
    let removed: Vec<String> = cmd
        .get_envs()
        .filter(|(_, v)| v.is_none())
        .map(|(k, _)| k.to_string_lossy().into_owned())
        .collect();
    for (name, _) in std::env::vars_os() {
        let name = name.to_string_lossy().into_owned();
        if name.starts_with("YOYO_") {
            assert!(removed.contains(&name), "{name} not removed: {removed:?}");
        }
    }
    assert!(
        removed.iter().any(|k| k == "YOYO_SCRUB_PROBE"),
        "{removed:?}"
    );
    assert!(
        removed.iter().all(|k| k.starts_with("YOYO_")),
        "removed a non-YOYO var: {removed:?}"
    );
}
