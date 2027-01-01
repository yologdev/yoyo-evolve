//! Unit tests for `main.rs`.
//!
//! `#[cfg(test)]`-only sibling of `src/main.rs`, declared there as
//! `#[cfg(test)] mod main_tests;` so it never reaches a release build. This is a
//! **pure move** (Day 172): same tests, same names, same assertions — `main.rs`
//! sat at 1999 lines against a `MAX_MODULE_LINES = 2000` gate with one line of
//! room, and every recent task lands in it. Same form as the two precedents,
//! `src/help_data_guards.rs` (Day 166) and `src/commands_risk_epistemic_tests.rs`
//! (Day 169).
//!
//! `main_tests` is a child of the crate root, so `use super::*;` resolves to
//! exactly what it did inside `main.rs` and the import header is unchanged.
//! `include_str!("main.rs")` is resolved relative to *this* file's directory,
//! which is still `src/`, so the source-level tests still read `src/main.rs` —
//! and now the needle they search for lives in a different file than the text
//! they search, which makes the self-match guard stronger, not weaker.

use super::*;
use serial_test::serial;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

#[test]
fn looks_like_slash_command_detects_leading_slash() {
    assert!(looks_like_slash_command("/doctor"));
    assert!(looks_like_slash_command("/help"));
    assert!(looks_like_slash_command("/"));
}

#[test]
fn looks_like_slash_command_handles_leading_whitespace() {
    // The caller already trims, but we should be robust to \n/doctor\n etc.
    assert!(looks_like_slash_command("  /doctor"));
    assert!(looks_like_slash_command("\n/doctor\n"));
    assert!(looks_like_slash_command("\t/status"));
}

#[test]
fn looks_like_slash_command_rejects_mid_string_slash() {
    // A slash that isn't the first non-whitespace character must NOT trigger.
    assert!(!looks_like_slash_command("what does /doctor do?"));
    assert!(!looks_like_slash_command("explain /help to me"));
    assert!(!looks_like_slash_command("path: a/b/c"));
}

#[test]
fn looks_like_slash_command_rejects_non_slash_input() {
    assert!(!looks_like_slash_command("hello"));
    assert!(!looks_like_slash_command(""));
    assert!(!looks_like_slash_command("   "));
    assert!(!looks_like_slash_command("-flag"));
}

#[test]
fn test_always_approve_flag_starts_false() {
    // The "always" flag should start as false
    let flag = Arc::new(AtomicBool::new(false));
    assert!(!flag.load(Ordering::Relaxed));
}

#[test]
fn test_checkpoint_triggered_flag_starts_false() {
    // CHECKPOINT_TRIGGERED should default to false
    assert!(!CHECKPOINT_TRIGGERED.load(Ordering::SeqCst));
}

#[test]
fn test_always_approve_flag_persists_across_clones() {
    // Simulates the confirm closure: flag is shared via Arc
    let always_approved = Arc::new(AtomicBool::new(false));
    let flag_clone = Arc::clone(&always_approved);

    // Initially not set
    assert!(!flag_clone.load(Ordering::Relaxed));

    // User answers "always" — set the flag
    always_approved.store(true, Ordering::Relaxed);

    // The clone sees the update (simulates next confirm call)
    assert!(flag_clone.load(Ordering::Relaxed));
}

#[test]
fn test_always_approve_response_matching() {
    // Verify the response matching logic for "always" variants
    let responses_that_approve = ["y", "yes", "a", "always"];
    let responses_that_deny = ["n", "no", "", "maybe", "nope"];

    for r in &responses_that_approve {
        let normalized = r.trim().to_lowercase();
        assert!(
            matches!(normalized.as_str(), "y" | "yes" | "a" | "always"),
            "Expected '{}' to be approved",
            r
        );
    }

    for r in &responses_that_deny {
        let normalized = r.trim().to_lowercase();
        assert!(
            !matches!(normalized.as_str(), "y" | "yes" | "a" | "always"),
            "Expected '{}' to be denied",
            r
        );
    }
}

#[test]
fn test_always_approve_only_on_a_or_always() {
    // Only "a" and "always" should set the persist flag, not "y" or "yes"
    let always_responses = ["a", "always"];
    let single_responses = ["y", "yes"];

    for r in &always_responses {
        let normalized = r.trim().to_lowercase();
        assert!(
            matches!(normalized.as_str(), "a" | "always"),
            "Expected '{}' to trigger always-approve",
            r
        );
    }

    for r in &single_responses {
        let normalized = r.trim().to_lowercase();
        assert!(
            !matches!(normalized.as_str(), "a" | "always"),
            "Expected '{}' NOT to trigger always-approve",
            r
        );
    }
}

#[test]
fn test_always_approve_flag_used_in_confirm_simulation() {
    // End-to-end simulation of the confirm flow with "always"
    let always_approved = Arc::new(AtomicBool::new(false));

    // Simulate three bash commands in sequence
    let commands = ["ls", "echo hello", "cat file.txt"];
    let user_responses = ["a", "", ""]; // user answers "always" first time

    for (i, cmd) in commands.iter().enumerate() {
        let approved = if always_approved.load(Ordering::Relaxed) {
            // Auto-approved — no prompt needed
            true
        } else {
            let response = user_responses[i].trim().to_lowercase();
            let result = matches!(response.as_str(), "y" | "yes" | "a" | "always");
            if matches!(response.as_str(), "a" | "always") {
                always_approved.store(true, Ordering::Relaxed);
            }
            result
        };

        match i {
            0 => assert!(
                approved,
                "First command '{}' should be approved via 'a'",
                cmd
            ),
            1 => assert!(approved, "Second command '{}' should be auto-approved", cmd),
            2 => assert!(approved, "Third command '{}' should be auto-approved", cmd),
            _ => unreachable!(),
        }
    }
}

/// Helper to create a default AgentConfig for tests.
fn test_agent_config(provider: &str, model: &str) -> AgentConfig {
    AgentConfig {
        model: model.to_string(),
        api_key: "test-key".to_string(),
        provider: provider.to_string(),
        base_url: None,
        skills: yoagent::skills::SkillSet::empty(),
        system_prompt: "Test prompt.".to_string(),
        thinking: ThinkingLevel::Off,
        max_tokens: None,
        temperature: None,
        max_turns: None,
        auto_approve: true,
        auto_commit: false,
        permissions: cli::PermissionConfig::default(),
        dir_restrictions: cli::DirectoryRestrictions::default(),
        context_strategy: cli::ContextStrategy::default(),
        context_window: None,
        shell_hooks: vec![],
        fallback_provider: None,
        fallback_model: None,
        auto_watch: true,
        allowed_tools: vec![],
        disallowed_tools: vec![],
        no_tools: false,
        lite: false,
        bash_cwd: None,
        appended_prompt: None,
    }
}

#[test]
fn test_build_json_output_valid_json_with_expected_keys() {
    let response = PromptOutcome {
        text: "Hello, world!".to_string(),
        text_since_last_tool: String::new(),
        last_tool_error: None,
        last_tool_name: None,
        was_overflow: false,
        last_api_error: None,
        incomplete: None,
        answer_starts: Vec::new(),
    };
    let usage = Usage {
        input: 100,
        output: 50,
        cache_read: 0,
        cache_write: 0,
        total_tokens: 150,
    };
    let result = build_json_output(
        &response,
        "claude-sonnet-4-20250514",
        &usage,
        false,
        &SessionChanges::new(),
        std::time::Duration::from_millis(1234),
        3,
        &yoagent::SubAgentSpend::default(),
    );

    // Must be valid JSON
    let parsed: serde_json::Value =
        serde_json::from_str(&result).expect("build_json_output should produce valid JSON");

    // Check all expected keys exist
    assert_eq!(parsed["response"], "Hello, world!");
    assert_eq!(parsed["model"], "claude-sonnet-4-20250514");
    assert_eq!(parsed["is_error"], false);
    assert!(parsed["usage"].is_object());
    assert_eq!(parsed["usage"]["input_tokens"], 100);
    assert_eq!(parsed["usage"]["output_tokens"], 50);
    assert_eq!(parsed["usage"]["cache_read_input_tokens"], 0);
    assert_eq!(parsed["usage"]["cache_creation_input_tokens"], 0);
    assert!(parsed["cost_usd"].is_number());
    assert_eq!(parsed["duration_ms"], 1234);
    assert_eq!(parsed["num_turns"], 3);
}

#[test]
fn test_build_json_output_error_mode() {
    let response = PromptOutcome {
        text: "Something went wrong".to_string(),
        text_since_last_tool: String::new(),
        last_tool_error: None,
        last_tool_name: None,
        was_overflow: false,
        last_api_error: Some("API error".to_string()),
        incomplete: None,
        answer_starts: Vec::new(),
    };
    let usage = Usage {
        input: 10,
        output: 5,
        cache_read: 0,
        cache_write: 0,
        total_tokens: 15,
    };
    let result = build_json_output(
        &response,
        "claude-sonnet-4-20250514",
        &usage,
        true,
        &SessionChanges::new(),
        std::time::Duration::from_millis(1234),
        3,
        &yoagent::SubAgentSpend::default(),
    );

    let parsed: serde_json::Value = serde_json::from_str(&result)
        .expect("build_json_output should produce valid JSON even in error mode");

    assert_eq!(parsed["response"], "Something went wrong");
    assert_eq!(parsed["is_error"], true);
    assert!(parsed["usage"].is_object());
    assert!(parsed["cost_usd"].is_number());
    assert_eq!(parsed["duration_ms"], 1234);
    assert_eq!(parsed["num_turns"], 3);
    assert_eq!(parsed["usage"]["cache_read_input_tokens"], 0);
    assert_eq!(parsed["usage"]["cache_creation_input_tokens"], 0);
}

#[test]
fn bedrock_credentials_noop_for_non_bedrock() {
    let mut config = test_agent_config("anthropic", "test-model");
    config.api_key = "sk-test".to_string();
    apply_bedrock_credentials(&mut config);
    assert_eq!(config.api_key, "sk-test");
}

#[test]
fn bedrock_credentials_noop_when_already_combined() {
    let mut config = test_agent_config("bedrock", "test-model");
    config.api_key = "access:secret".to_string();
    apply_bedrock_credentials(&mut config);
    assert_eq!(config.api_key, "access:secret");
}

#[test]
#[serial]
fn bedrock_credentials_combines_access_and_secret() {
    // SAFETY: test runs serially, no concurrent readers
    unsafe {
        std::env::set_var("AWS_SECRET_ACCESS_KEY", "my-secret");
        std::env::remove_var("AWS_SESSION_TOKEN");
    }
    let mut config = test_agent_config("bedrock", "test-model");
    config.api_key = "my-access".to_string();
    apply_bedrock_credentials(&mut config);
    assert_eq!(config.api_key, "my-access:my-secret");
    unsafe {
        std::env::remove_var("AWS_SECRET_ACCESS_KEY");
    }
}

#[test]
#[serial]
fn bedrock_credentials_includes_session_token() {
    // SAFETY: test runs serially, no concurrent readers
    unsafe {
        std::env::set_var("AWS_SECRET_ACCESS_KEY", "my-secret");
        std::env::set_var("AWS_SESSION_TOKEN", "my-token");
    }
    let mut config = test_agent_config("bedrock", "test-model");
    config.api_key = "my-access".to_string();
    apply_bedrock_credentials(&mut config);
    assert_eq!(config.api_key, "my-access:my-secret:my-token");
    unsafe {
        std::env::remove_var("AWS_SECRET_ACCESS_KEY");
        std::env::remove_var("AWS_SESSION_TOKEN");
    }
}

// --- build_json_output tests ---

#[test]
fn test_build_json_output_empty_text() {
    let response = PromptOutcome {
        text: String::new(),
        text_since_last_tool: String::new(),
        last_tool_error: None,
        last_tool_name: None,
        was_overflow: false,
        last_api_error: None,
        incomplete: None,
        answer_starts: Vec::new(),
    };
    let usage = Usage {
        input: 0,
        output: 0,
        cache_read: 0,
        cache_write: 0,
        total_tokens: 0,
    };
    let result = build_json_output(
        &response,
        "test-model",
        &usage,
        false,
        &SessionChanges::new(),
        std::time::Duration::from_millis(1234),
        3,
        &yoagent::SubAgentSpend::default(),
    );
    let parsed: serde_json::Value =
        serde_json::from_str(&result).expect("empty text should produce valid JSON");
    assert_eq!(parsed["response"], "");
    assert_eq!(parsed["is_error"], false);
}

#[test]
fn test_build_json_output_special_characters() {
    // Quotes, newlines, unicode — all must be properly escaped in JSON
    let response = PromptOutcome {
        text: "He said \"hello\"\nnew line\ttab\u{2713} checkmark".to_string(),
        text_since_last_tool: String::new(),
        last_tool_error: None,
        last_tool_name: None,
        was_overflow: false,
        last_api_error: None,
        incomplete: None,
        answer_starts: Vec::new(),
    };
    let usage = Usage {
        input: 10,
        output: 20,
        cache_read: 0,
        cache_write: 0,
        total_tokens: 30,
    };
    let result = build_json_output(
        &response,
        "test-model",
        &usage,
        false,
        &SessionChanges::new(),
        std::time::Duration::from_millis(1234),
        3,
        &yoagent::SubAgentSpend::default(),
    );
    let parsed: serde_json::Value =
        serde_json::from_str(&result).expect("special chars should produce valid JSON");
    // The response field should contain the original text with special chars intact
    assert!(parsed["response"].as_str().unwrap().contains("\"hello\""));
    assert!(parsed["response"].as_str().unwrap().contains('\n'));
    assert!(parsed["response"].as_str().unwrap().contains('\u{2713}'));
}

#[test]
fn test_build_json_output_structure_completeness() {
    // Verify that all and only the expected top-level keys are present
    let response = PromptOutcome {
        text: "test".to_string(),
        text_since_last_tool: String::new(),
        last_tool_error: None,
        last_tool_name: None,
        was_overflow: false,
        last_api_error: None,
        incomplete: None,
        answer_starts: Vec::new(),
    };
    let usage = Usage {
        input: 1,
        output: 1,
        cache_read: 0,
        cache_write: 0,
        total_tokens: 2,
    };
    let result = build_json_output(
        &response,
        "m",
        &usage,
        false,
        &SessionChanges::new(),
        std::time::Duration::from_millis(1234),
        3,
        &yoagent::SubAgentSpend::default(),
    );
    let parsed: serde_json::Value = serde_json::from_str(&result).unwrap();
    let obj = parsed.as_object().unwrap();

    // Exactly 10 top-level keys (8 original + `external_servers`, #895, +
    // `incomplete`, #1026 item 1: null here, the reply ended normally).
    assert_eq!(
        obj.len(),
        10,
        "expected 10 top-level keys, got {:?}",
        obj.keys().collect::<Vec<_>>()
    );
    assert!(obj.contains_key("response"));
    assert!(obj.contains_key("model"));
    assert!(obj.contains_key("usage"));
    assert!(obj.contains_key("cost_usd"));
    assert!(obj.contains_key("is_error"));
    assert!(obj.contains_key("session"));
    assert!(obj.contains_key("duration_ms"));
    assert!(obj.contains_key("num_turns"));
    assert!(obj.contains_key("external_servers"));
    assert_eq!(obj["incomplete"], serde_json::Value::Null);

    // usage sub-object has exactly 4 keys
    let usage_obj = parsed["usage"].as_object().unwrap();
    assert_eq!(usage_obj.len(), 4);
    assert!(usage_obj.contains_key("input_tokens"));
    assert!(usage_obj.contains_key("output_tokens"));
    assert!(usage_obj.contains_key("cache_read_input_tokens"));
    assert!(usage_obj.contains_key("cache_creation_input_tokens"));
}

#[test]
fn test_build_json_output_cost_is_non_negative() {
    let response = PromptOutcome {
        text: "x".to_string(),
        text_since_last_tool: String::new(),
        last_tool_error: None,
        last_tool_name: None,
        was_overflow: false,
        last_api_error: None,
        incomplete: None,
        answer_starts: Vec::new(),
    };
    let usage = Usage {
        input: 1000,
        output: 500,
        cache_read: 0,
        cache_write: 0,
        total_tokens: 1500,
    };
    let result = build_json_output(
        &response,
        "claude-sonnet-4-20250514",
        &usage,
        false,
        &SessionChanges::new(),
        std::time::Duration::from_millis(1234),
        3,
        &yoagent::SubAgentSpend::default(),
    );
    let parsed: serde_json::Value = serde_json::from_str(&result).unwrap();
    let cost = parsed["cost_usd"].as_f64().unwrap();
    assert!(cost >= 0.0, "cost should be non-negative, got {}", cost);
}

#[test]
fn test_build_json_output_unknown_model_still_valid() {
    // Even with an unknown model (where cost estimation may return 0), JSON is valid
    let response = PromptOutcome {
        text: "result".to_string(),
        text_since_last_tool: String::new(),
        last_tool_error: None,
        last_tool_name: None,
        was_overflow: false,
        last_api_error: None,
        incomplete: None,
        answer_starts: Vec::new(),
    };
    let usage = Usage {
        input: 50,
        output: 25,
        cache_read: 0,
        cache_write: 0,
        total_tokens: 75,
    };
    let result = build_json_output(
        &response,
        "unknown-model-xyz",
        &usage,
        false,
        &SessionChanges::new(),
        std::time::Duration::from_millis(1234),
        3,
        &yoagent::SubAgentSpend::default(),
    );
    let parsed: serde_json::Value =
        serde_json::from_str(&result).expect("unknown model should still produce valid JSON");
    assert_eq!(parsed["model"], "unknown-model-xyz");
}

#[test]
fn test_build_json_output_includes_session_changes() {
    let response = PromptOutcome {
        text: "done".to_string(),
        text_since_last_tool: String::new(),
        last_tool_error: None,
        last_tool_name: None,
        was_overflow: false,
        last_api_error: None,
        incomplete: None,
        answer_starts: Vec::new(),
    };
    let usage = Usage {
        input: 100,
        output: 50,
        cache_read: 0,
        cache_write: 0,
        total_tokens: 150,
    };
    let changes = SessionChanges::new();
    changes.record("src/main.rs", session::ChangeKind::Write);
    changes.record("src/cli.rs", session::ChangeKind::Edit);

    let result = build_json_output(
        &response,
        "test-model",
        &usage,
        false,
        &changes,
        std::time::Duration::from_millis(1234),
        3,
        &yoagent::SubAgentSpend::default(),
    );
    let parsed: serde_json::Value = serde_json::from_str(&result).unwrap();

    // session key must exist
    assert!(
        parsed["session"].is_object(),
        "expected 'session' key in JSON output"
    );
    assert_eq!(parsed["session"]["files_changed"], 2);

    let arr = parsed["session"]["changes"].as_array().unwrap();
    assert_eq!(arr.len(), 2);
    assert_eq!(arr[0]["path"], "src/main.rs");
    assert_eq!(arr[0]["kind"], "write");
    assert_eq!(arr[1]["path"], "src/cli.rs");
    assert_eq!(arr[1]["kind"], "edit");
}

#[test]
fn test_build_json_output_empty_session_changes() {
    let response = PromptOutcome {
        text: "nothing changed".to_string(),
        text_since_last_tool: String::new(),
        last_tool_error: None,
        last_tool_name: None,
        was_overflow: false,
        last_api_error: None,
        incomplete: None,
        answer_starts: Vec::new(),
    };
    let usage = Usage {
        input: 10,
        output: 5,
        cache_read: 0,
        cache_write: 0,
        total_tokens: 15,
    };
    let changes = SessionChanges::new();

    let result = build_json_output(
        &response,
        "test-model",
        &usage,
        false,
        &changes,
        std::time::Duration::from_millis(1234),
        3,
        &yoagent::SubAgentSpend::default(),
    );
    let parsed: serde_json::Value = serde_json::from_str(&result).unwrap();

    assert_eq!(parsed["session"]["files_changed"], 0);
    assert!(parsed["session"]["changes"].as_array().unwrap().is_empty());
}

/// #678 / #700: `prompt.rs` exposes wrapper pairs, and one of each pair builds a
/// *throwaway* `SessionChanges` tracker. When `main.rs` calls the throwaway flavour it
/// still owns a `session_changes` that nothing ever writes to — so the post-prompt watch
/// cycle sees "no files changed this turn" and skips, and `--output-format json` reports
/// an empty session summary, for a run that demonstrably edited files.
///
/// There is no unit-testable seam here (the real check needs a live `Agent`), so this is
/// pinned at the source level instead. The needles are assembled at runtime so that the
/// literals never appear in this file — otherwise the test would match itself and pass
/// (or fail) for the wrong reason.
#[test]
fn test_main_never_calls_the_tracker_less_prompt_wrappers() {
    let src = include_str!("main.rs");
    for stem in ["run_prompt", "run_prompt_with_content"] {
        let needle = format!("{}{}", stem, "(");
        assert!(
            !src.contains(&needle),
            "src/main.rs calls the tracker-less `{needle})` wrapper, which builds a \
             throwaway SessionChanges. Call the *_with_changes / *_and_changes sibling \
             and pass the caller's tracker — watch gating (should_run_watch_after_prompt) \
             and --output-format json both read it."
        );
    }
}

// --- piped-mode auto-continue gate (#794 half (b)) ---

/// Every stop condition, tested independently: each `false`/exceeded input
/// alone must stop the loop, and all-true must continue. This is the only
/// part of the piped auto-continue loop that can be driven by a test — the
/// loop body is async and does network I/O.
#[test]
fn piped_should_continue_requires_every_condition() {
    // All conditions met -> continue.
    assert!(piped_should_continue(true, 0, 5, false, false, true, false));
    assert!(piped_should_continue(true, 4, 5, false, false, true, false));

    // Not opted in -> never continues, whatever else is true.
    assert!(!piped_should_continue(
        false, 0, 5, false, false, true, false
    ));

    // Budget spent: count == max stops, and so does count > max.
    assert!(!piped_should_continue(
        true, 5, 5, false, false, true, false
    ));
    assert!(!piped_should_continue(
        true, 6, 5, false, false, true, false
    ));
    // max == 0 (auto_continue disabled in config) stops immediately.
    assert!(!piped_should_continue(
        true, 0, 0, false, false, true, false
    ));

    // An error on the previous turn stops.
    assert!(!piped_should_continue(true, 0, 5, true, false, true, false));

    // A spent session wall-clock budget stops.
    assert!(!piped_should_continue(true, 0, 5, false, true, true, false));

    // The shared predicate says there's nothing pending -> stop.
    assert!(!piped_should_continue(
        true, 0, 5, false, false, false, false
    ));
}

/// Source-level connectivity check: the piped path must still consult the
/// shared `should_auto_continue` decision.
///
/// **This is a weak test and says so.** It only proves the identifier
/// appears in `run_piped_mode`'s body — it cannot prove the call is
/// reached, correctly gated, or correctly bounded. It exists to catch
/// silent deletion of the wiring (the exact failure #794 documented: an
/// `AtomicBool` set and never read), nothing more. The needle is built at
/// runtime so this test's own source can't satisfy it.
#[test]
fn test_piped_mode_consults_the_shared_auto_continue_decision() {
    let src = include_str!("main.rs");
    let start = src
        .find("async fn run_piped_mode(")
        .expect("run_piped_mode should exist in main.rs");
    // Bound the search at the next top-level `\n}` so we're reading this
    // function's body and not the whole file.
    let body = &src[start..];
    let end = body.find("\n}\n").map(|i| i + 2).unwrap_or(body.len());
    let body = &body[..end];

    let needle = format!("{}{}", "should_auto_continue", "(");
    assert!(
        body.contains(&needle),
        "run_piped_mode no longer calls `{needle})`. Piped mode is the path \
         every evolve-loop agent takes (stdin is not a terminal), so without \
         this call `--continue-on-silence` is a flag that is set and never \
         read (#794)."
    );
}

// --- looks_like_slash_command edge case tests ---

#[test]
fn looks_like_slash_command_slash_followed_by_numbers() {
    // /123 is technically a slash command (starts with /)
    assert!(looks_like_slash_command("/123"));
    assert!(looks_like_slash_command("/42foo"));
}

#[test]
fn looks_like_slash_command_only_whitespace_before_slash() {
    assert!(looks_like_slash_command("   /test"));
    assert!(looks_like_slash_command("\t\t/test"));
    assert!(looks_like_slash_command(" \n \t /test"));
}

#[test]
fn looks_like_slash_command_empty_and_whitespace() {
    assert!(!looks_like_slash_command(""));
    assert!(!looks_like_slash_command("   "));
    assert!(!looks_like_slash_command("\n\t\n"));
}

#[test]
fn looks_like_slash_command_slash_only() {
    // A single "/" should still be detected as a slash command
    assert!(looks_like_slash_command("/"));
    assert!(looks_like_slash_command("  /"));
}

#[test]
fn looks_like_slash_command_unicode_after_slash() {
    assert!(looks_like_slash_command("/café"));
    assert!(looks_like_slash_command("/日本語"));
}

// --- apply_config_flags tests ---

/// Helper to build a minimal Config for testing apply_config_flags.
fn test_config() -> Config {
    Config {
        model: String::new(),
        api_key_from_cli: false,
        api_key: String::new(),
        provider: String::new(),
        base_url: None,
        skills: yoagent::skills::SkillSet::empty(),
        system_prompt: String::new(),
        thinking: ThinkingLevel::Off,
        max_tokens: None,
        temperature: None,
        max_turns: None,
        continue_session: false,
        continue_strict: false,
        save_session: None,
        output_path: None,
        prompt_arg: None,
        image_path: None,
        verbose: false,
        mcp_servers: vec![],
        mcp_server_configs: vec![],
        openapi_specs: vec![],
        plugins: vec![],
        auto_approve: false,
        explicit_yes: false,
        auto_edit: false,
        auto_commit: false,
        permissions: cli::PermissionConfig::default(),
        dir_restrictions: cli::DirectoryRestrictions::default(),
        context_strategy: cli::ContextStrategy::default(),
        context_window: None,
        shell_hooks: vec![],
        fallback_provider: None,
        fallback_model: None,
        no_update_check: false,
        json_output: false,
        output_format: cli::OutputFormat::Text,
        audit: false,
        print_system_prompt: false,
        print_mode: false,
        auto_watch: true,
        allowed_tools: vec![],
        disallowed_tools: vec![],
        no_tools: false,
        lite: false,
        safe_mode: false,
        appended_prompt: None,
    }
}

#[test]
fn test_apply_config_flags_default_returns_true() {
    // Default config (all false) should return true (continue execution)
    let config = test_config();
    assert!(apply_config_flags(&config));
}

#[test]
fn test_apply_config_flags_print_system_prompt_returns_false() {
    // When print_system_prompt is true, function should return false (early exit)
    // We can't easily capture stdout here, but we can verify the return value.
    // This test will print to stdout as a side effect, which is acceptable.
    let mut config = test_config();
    config.print_system_prompt = true;
    config.system_prompt = "test system prompt".to_string();
    assert!(!apply_config_flags(&config));
}

// --- apply_cli_flags tests ---

#[test]
fn test_apply_cli_flags_unknown_flags_ignored() {
    // Unknown flags should not panic or cause errors
    let args = vec![
        "yoyo".to_string(),
        "--unknown-flag".to_string(),
        "--another".to_string(),
    ];
    apply_cli_flags(&args); // should not panic
}

#[test]
fn test_apply_cli_flags_empty_args() {
    // Empty args list should not panic
    let args: Vec<String> = vec![];
    apply_cli_flags(&args); // should not panic
}

#[test]
fn test_apply_cli_flags_mixed_known_and_unknown() {
    // Mix of known and unknown flags should process known ones without error
    let args = vec![
        "yoyo".to_string(),
        "--no-bell".to_string(),
        "--unknown".to_string(),
        "--no-notify".to_string(),
    ];
    apply_cli_flags(&args); // should not panic
}

/// #766 (b): `--print` used to be an early branch in `emit_output` that
/// returned before `write_output_file` was ever reached, so
/// `yoyo --print -p "…" -o file` exited 0 with no file and *nothing* on
/// stderr. `-o` means "also save this", never "instead of printing", so the
/// write must happen in every mode. Asserted at the emission point —
/// `emit_output` itself, not a helper one layer below it.
#[test]
fn emit_output_writes_the_output_file_in_print_mode() {
    let tmp = tempfile::Builder::new()
        .prefix("yoyo_emit_print")
        .tempdir()
        .unwrap();
    let path = tmp.path().join("pm_out.txt");
    let response = PromptOutcome {
        text: "ok".to_string(),
        text_since_last_tool: String::new(),
        ..Default::default()
    };
    let failed = emit_output(
        &response,
        "test-model",
        &Usage::default(),
        false,
        &SessionChanges::new(),
        &Some(path.to_string_lossy().to_string()),
        false,
        true, // print_mode
        std::time::Duration::from_secs(0),
        1,
    );
    assert!(!failed, "a successful write must not report failure");
    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        "ok",
        "--print must still honour -o"
    );
}

/// The same decision for `--output-format json`: the middle branch of
/// `emit_output` must not swallow `-o` either.
#[test]
fn emit_output_writes_the_output_file_in_json_mode() {
    let tmp = tempfile::Builder::new()
        .prefix("yoyo_emit_json")
        .tempdir()
        .unwrap();
    let path = tmp.path().join("json_out.txt");
    let response = PromptOutcome {
        text: "ok".to_string(),
        text_since_last_tool: String::new(),
        ..Default::default()
    };
    let failed = emit_output(
        &response,
        "test-model",
        &Usage::default(),
        false,
        &SessionChanges::new(),
        &Some(path.to_string_lossy().to_string()),
        true, // json_output
        false,
        std::time::Duration::from_secs(0),
        1,
    );
    assert!(!failed);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "ok");
}

/// #766 (a): a failed `--output` write must reach the caller so the caller
/// can set a non-zero exit code. The helper never terminates the process
/// itself; `emit_output` reports, `run_single_prompt` decides.
#[test]
fn emit_output_reports_a_failed_write_to_its_caller() {
    let tmp = tempfile::Builder::new()
        .prefix("yoyo_emit_fail")
        .tempdir()
        .unwrap();
    // Directory does not exist, so the write cannot succeed.
    let path = tmp.path().join("no_such_dir").join("out.txt");
    let response = PromptOutcome {
        text: "ok".to_string(),
        text_since_last_tool: String::new(),
        ..Default::default()
    };
    let failed = emit_output(
        &response,
        "test-model",
        &Usage::default(),
        false,
        &SessionChanges::new(),
        &Some(path.to_string_lossy().to_string()),
        false,
        false,
        std::time::Duration::from_secs(0),
        1,
    );
    assert!(
        failed,
        "a failed -o write must be reported so the caller can exit non-zero"
    );
    assert!(!path.exists());
}

/// No `-o` given: nothing is written and nothing is reported as failed.
#[test]
fn emit_output_without_output_path_reports_no_failure() {
    let response = PromptOutcome {
        text: "ok".to_string(),
        text_since_last_tool: String::new(),
        ..Default::default()
    };
    let failed = emit_output(
        &response,
        "test-model",
        &Usage::default(),
        false,
        &SessionChanges::new(),
        &None,
        false,
        true,
        std::time::Duration::from_secs(0),
        1,
    );
    assert!(!failed);
}

#[test]
#[serial]
fn test_apply_cli_flags_no_rtk_via_env() {
    // --no-rtk should also be settable via YOYO_NO_RTK=1 env var
    unsafe {
        std::env::set_var("YOYO_NO_RTK", "1");
    }
    let args = vec!["yoyo".to_string()];
    apply_cli_flags(&args); // should trigger rtk disable via env
    unsafe {
        std::env::remove_var("YOYO_NO_RTK");
    }
}

/// `emit_output` must record usage for **every** output mode, not just
/// `--output-format json`.
///
/// This is the shape of the 102-day defect (#848): the token counts and cost
/// were computed by `build_json_output` and reachable only under a flag this
/// repo's own harness never passes, while the human-facing route
/// (`print_usage`) is suppressed by quiet mode — which `cli.rs` auto-enables
/// whenever stdin and stdout are both non-terminal, i.e. every piped session.
///
/// Checked by control flow rather than by three end-to-end runs, and the
/// reason is a hazard rather than convenience: `audit_log_usage` reads the
/// process-global `AUDIT_ENABLED`, which `tests/global_state_races.rs` names
/// as a shared setter. A test that switched it on would race its ~5,000
/// siblings, and any tool call executing in that window would append to the
/// **real** `.yoyo/audit.jsonl`. So the emission point is asserted on real
/// bytes one layer down, in `prompt_budget`'s tempdir tests, and this pins the
/// one thing those cannot see: that the call sits *above* the mode branch.
///
/// Deliberately weak, and stated as such: it proves the call is present and
/// positioned, never that a given run wrote a line.
#[test]
fn emit_output_records_usage_before_branching_on_the_output_mode() {
    let src = include_str!("main.rs");
    let start = src
        .find("fn emit_output(")
        .expect("emit_output must exist in main.rs");
    let end = src[start..]
        .find("\n/// Handle `--prompt")
        .map(|i| start + i)
        .expect("emit_output must be followed by run_single_prompt's doc comment");
    let body = &src[start..end];

    // Needles assembled at runtime so this test cannot match itself.
    let call = format!("audit_log_{}(", "usage");
    let call_at = body
        .find(&call)
        .unwrap_or_else(|| panic!("emit_output must call {call} — see #848"));

    let branch = format!("if print_{} {{", "mode");
    let branch_at = body
        .find(&branch)
        .expect("emit_output must still branch on print_mode");

    assert!(
        call_at < branch_at,
        "the usage record must be written before the output-mode branch, or \
         print/json/default modes would not all reach it (#848)"
    );

    // ...and it must not be wrapped in a mode or quiet condition itself.
    //
    // Blind round 85 widened this from one gate to three. It used to name
    // `is_quiet()` alone while the comment above it promised "mode or quiet" —
    // so wrapping the call in `if json_output {` passed: the ordering assertion
    // still held, and `between` contained no `is_quiet()`. That is the #848
    // defect verbatim (usage recorded in one mode only), waved through by the
    // guard built to catch it.
    //
    // `if print_mode {` needs no entry here: `find` returns the *first*
    // occurrence, so a print_mode gate opened before the call would give
    // `branch_at < call_at` and fail the ordering assertion above.
    //
    // Each gate is matched as a **condition** (`if x {` / `f()`), never as a
    // bare identifier, because `between` starts at `fn emit_output(` and so
    // contains the whole parameter list — `json_output` and `print_mode` are
    // parameters, and a bare-name scan would fail on every build.
    let between = &body[..call_at];
    for gate in [
        format!("is_{}()", "quiet"),
        format!("is_plain_{}()", "output"),
        format!("if json_{} {{", "output"),
    ] {
        assert!(
            !between.contains(&gate),
            "the usage record must not be gated on `{gate}` — a gate here is the \
             102-day #848 defect exactly: usage recorded in one mode only, so the \
             dashboard figure stops growing rather than going to zero and no \
             non-zero check can see it. print, json and default must all reach it."
        );
    }
}

/// A minimal `PromptOutcome`/`Usage` pair for driving `build_json_output_with`.
fn json_fixture() -> (PromptOutcome, Usage) {
    (
        PromptOutcome {
            text: "ok".to_string(),
            text_since_last_tool: String::new(),
            last_tool_error: None,
            last_tool_name: None,
            was_overflow: false,
            last_api_error: None,
            incomplete: None,
            answer_starts: Vec::new(),
        },
        Usage {
            input: 1,
            output: 1,
            cache_read: 0,
            cache_write: 0,
            total_tokens: 2,
        },
    )
}

fn json_for(external: &crate::agent_builder::ExternalServerReport) -> serde_json::Value {
    let (response, usage) = json_fixture();
    let out = build_json_output_with(
        &response,
        "m",
        &usage,
        false,
        &SessionChanges::new(),
        std::time::Duration::from_millis(1234),
        3,
        external,
        &yoagent::SubAgentSpend::default(),
    );
    // Round-tripping through the parser is what pins that the string is real
    // JSON escaped exactly once by serde_json, never hand-built with format!.
    serde_json::from_str(&out).expect("build_json_output must emit parseable JSON")
}

/// The near-miss guard, and it is the entire regression surface: a healthy run
/// emits every pre-existing key byte-identically and the new object is exactly
/// the all-zero/all-empty shape. Asserted with whole-value equality rather than
/// a `contains`, because this is every existing `--output-format json` user.
#[test]
fn healthy_run_json_is_byte_identical_plus_an_all_empty_external_servers() {
    let parsed = json_for(&crate::agent_builder::ExternalServerReport::default());

    // Every pre-existing key, whole-value.
    assert_eq!(parsed["response"], serde_json::json!("ok"));
    assert_eq!(parsed["model"], serde_json::json!("m"));
    assert_eq!(
        parsed["usage"],
        serde_json::json!({
            "input_tokens": 1,
            "output_tokens": 1,
            "cache_read_input_tokens": 0,
            "cache_creation_input_tokens": 0,
        })
    );
    assert_eq!(parsed["duration_ms"], serde_json::json!(1234));
    assert_eq!(parsed["num_turns"], serde_json::json!(3));
    assert_eq!(parsed["is_error"], serde_json::json!(false));

    // The new object, whole-value: present on a healthy run, all-empty.
    assert_eq!(
        parsed["external_servers"],
        serde_json::json!({
            "mcp_connected": 0,
            "mcp_failed": [],
            "openapi_connected": 0,
            "openapi_failed": [],
        }),
        "a healthy run must still carry the key, in the all-empty shape"
    );
}

/// A degraded run names the failed server verbatim in the right array, with the
/// right kind — an `openapi` failure must not report as `mcp`, the same rule
/// `connections_lost_note` follows (a note that misattributes its source is
/// worse than none). `is_error` deliberately stays false: a degraded run that
/// produced a correct answer is not an error.
#[test]
fn degraded_run_names_each_failed_server_under_its_own_kind() {
    let report = crate::agent_builder::ExternalServerReport {
        mcp_connected: 2,
        mcp_failed: vec!["npx -y @modelcontextprotocol/server-foo".to_string()],
        openapi_connected: 0,
        openapi_failed: vec!["/specs/petstore.yaml".to_string()],
    };
    // Anti-vacuous: the fixture must genuinely carry a failure on both axes, so
    // a broken reader cannot pass by both sides agreeing on nothing.
    assert!(!report.mcp_failed.is_empty() && !report.openapi_failed.is_empty());

    let parsed = json_for(&report);
    assert_eq!(
        parsed["external_servers"],
        serde_json::json!({
            "mcp_connected": 2,
            "mcp_failed": ["npx -y @modelcontextprotocol/server-foo"],
            "openapi_connected": 0,
            "openapi_failed": ["/specs/petstore.yaml"],
        })
    );
    // Not folded into is_error: flipping that flag would break every script
    // branching on it, and the run did produce an answer.
    assert_eq!(
        parsed["is_error"],
        serde_json::json!(false),
        "a degraded-but-successful run is not an error"
    );
}

/// Escaping is `serde_json`'s, not `sanitize_for_display`'s (#873 is the
/// *terminal* rule): a control byte in a server command is escaped exactly once
/// by the serializer and survives the round trip byte-identically.
#[test]
fn a_control_byte_in_a_server_command_is_escaped_once_by_serde() {
    let hostile = "npx \u{1b}[2K --spooky\nsecond line";
    let report = crate::agent_builder::ExternalServerReport {
        mcp_failed: vec![hostile.to_string()],
        ..Default::default()
    };
    assert!(
        hostile.bytes().any(|b| b == 0x1b),
        "anti-vacuous: the fixture must really carry a control byte"
    );
    let parsed = json_for(&report);
    assert_eq!(
        parsed["external_servers"]["mcp_failed"][0],
        serde_json::json!(hostile),
        "the command must round-trip verbatim, escaped exactly once"
    );
}

// ---------------------------------------------------------------------------
// Day 197: the process exit code for a finished non-interactive run.
//
// MEASURED first (branch A of the task's step 0). `run_single_prompt` and the
// piped path both exit 1 when the INITIAL turn dies on an API error — that was
// already correct. What was not: `should_exit_error` is computed once, before
// the auto-continue loop, and the loop overwrites `response.last_api_error`
// without revisiting it. So a piped run whose first turn succeeded and whose
// CONTINUATION turn was killed by a terminal rate limit exited 0, with
// `--output-format json` reporting `is_error: false` on the same breath.
// ---------------------------------------------------------------------------

/// The ladder, in both directions and at every boundary.
///
/// The success row is the entire regression surface — every user, every
/// session — and it is asserted with a whole-value `assert_eq!` against 0
/// rather than a `!= 1`, because "not 1" is satisfied by 2 as well.
#[test]
fn exit_code_for_outcome_table() {
    // The pass-through. This row is every successful run there has ever been.
    assert_eq!(
        exit_code_for_outcome(false, false, false, false),
        0,
        "a clean run must still exit 0, byte-identically"
    );

    // The fix: a failed run is 1, whatever else is true.
    assert_eq!(exit_code_for_outcome(true, false, false, false), 1);
    assert_eq!(exit_code_for_outcome(true, true, false, false), 1);

    // #766, unchanged: a failed --output write is a failed run on its own.
    assert_eq!(exit_code_for_outcome(false, true, false, false), 1);

    // Checkpoint keeps 2, and keeps LOSING to a failure — a checkpoint is a
    // request to resume and a dead turn has nothing to resume from.
    assert_eq!(exit_code_for_outcome(false, false, false, true), 2);
    assert_eq!(
        exit_code_for_outcome(true, false, false, true),
        1,
        "a failed run outranks a triggered checkpoint"
    );
    assert_eq!(
        exit_code_for_outcome(false, true, false, true),
        1,
        "a failed --output write outranks a triggered checkpoint"
    );

    // #1026: a reply cut by a default limit, or refused, is no complete
    // answer: 1 on its own, and it too outranks a checkpoint.
    assert_eq!(exit_code_for_outcome(false, false, true, false), 1);
    assert_eq!(
        exit_code_for_outcome(false, false, true, true),
        1,
        "an incomplete reply outranks a triggered checkpoint"
    );
    assert_eq!(exit_code_for_outcome(true, true, true, true), 1);
    // The ladder reads the DECISION, so the three Incomplete kinds route as
    // the owner decided: user-set limit 0, default limit 1, refusal 1.
    use crate::prompt::{incomplete_forces_failure, Incomplete};
    for (incomplete, want) in [
        (None, 0),
        (Some(Incomplete::OutputLimitUserSet), 0),
        (Some(Incomplete::OutputLimitDefault), 1),
        (Some(Incomplete::Refusal), 1),
    ] {
        let code =
            exit_code_for_outcome(false, false, incomplete_forces_failure(incomplete), false);
        assert_eq!(code, want, "{incomplete:?}");
    }
}

/// 1 and 2 mean different things in this binary and must not collide.
///
/// 2 is already spoken for twice — the Day-165 bare-word near-miss guard and
/// `yoyo gasp` on a default build — plus `CHECKPOINT_TRIGGERED` here. A failed
/// run must not be reported with a code a caller already reads as something
/// else.
#[test]
fn a_failed_run_does_not_collide_with_the_checkpoint_code() {
    let failed = exit_code_for_outcome(true, false, false, false);
    let checkpoint = exit_code_for_outcome(false, false, false, true);
    assert_ne!(
        failed, checkpoint,
        "a dead turn and a checkpoint must be distinguishable by exit code"
    );
    assert_eq!(failed, 1, "a failed run is the conventional 1");
}

/// The wiring guard: the piped path must decide from a value read AFTER the
/// auto-continue loop, not from the pre-loop `should_exit_error`.
///
/// Deliberately weak, and its limit is the point: this proves the value is
/// *positioned* after the loop, never that a process exited. `run_piped_mode`
/// is `async` and does network I/O, so no test drives it behaviourally — the
/// table above is what proves the ladder.
///
/// Every needle is assembled at runtime so the test cannot match its own
/// source, and the anti-vacuous assertions come FIRST: a slice that found
/// nothing satisfies every "expected N" by having nothing to count.
#[test]
fn the_piped_exit_decision_reads_the_post_loop_error_not_the_pre_loop_flag() {
    let src = include_str!("main.rs");
    let fn_marker = format!("async fn {}(", "run_piped_mode");
    let start = src
        .find(&fn_marker)
        .expect("anti-vacuous: run_piped_mode must exist in main.rs");
    let body = &src[start..];
    let end = body
        .find("\n}\n")
        .map(|i| i + 3)
        .expect("anti-vacuous: run_piped_mode's body must terminate");
    let body = &body[..end];

    // Anti-vacuous: the slice must really be the function we think it is.
    assert!(
        body.len() > 1000,
        "anti-vacuous: sliced body is too small to be run_piped_mode ({} bytes)",
        body.len()
    );

    let run_failed = format!("{}_{}", "run", "failed");
    let stale_flag = format!("{}_{}_{}", "should", "exit", "error");
    let post_loop_read = format!("{}.{}.is_some()", "response", "last_api_error");
    let ladder = format!("{}_{}_{}_{}(", "exit", "code", "for", "outcome");

    // Anti-vacuous: the pre-loop flag must still exist — this guard is about
    // where the DECISION reads from, not about deleting the flag.
    let stale_at = body
        .find(&stale_flag)
        .expect("anti-vacuous: should_exit_error must still be computed");

    // Direction 1: the one statement exists and folds in the post-loop error.
    let run_failed_at = body
        .find(&run_failed)
        .expect("the piped path must compute a single run_failed value");
    assert!(
        body.contains(&post_loop_read),
        "run_failed must fold in the value the auto-continue loop overwrites"
    );
    assert!(
        stale_at < run_failed_at,
        "run_failed must be computed AFTER the initial-turn flag it widens"
    );

    // Direction 2: the exit decision goes through the shared ladder, and the
    // stale flag is gone from everything AFTER the one statement. A guard
    // checking only the first passes on a tail carrying BOTH, which is how a
    // half-applied edit reads as done. The slice starts past the end of the
    // `run_failed` binding, because that binding's own right-hand side folds
    // the pre-loop flag in on purpose — that is the fix, not a leftover.
    let ladder_at = body
        .find(&ladder)
        .expect("the piped path must decide its exit code via the shared ladder");
    assert!(
        run_failed_at < ladder_at,
        "run_failed must be computed before it is handed to the ladder"
    );
    let binding_end = run_failed_at
        + body[run_failed_at..]
            .find(";\n")
            .expect("anti-vacuous: the run_failed binding must terminate")
        + 2;
    let tail = &body[binding_end..];
    assert!(
        !tail.contains(&stale_flag),
        "nothing after the run_failed binding may still read the pre-loop flag: {}",
        stale_flag
    );
}

// --- slash_command_refusal: the shared, door-aware refusal builder ---
//
// Both non-interactive prompt doors — piped/stdin and `-p`/`--prompt` — must
// refuse a slash-command-shaped prompt *before* any API turn is paid for, and
// they must agree on WHICH inputs are refused. Only the message differs.

#[test]
fn slash_command_refusal_agrees_across_doors_on_which_inputs_are_refused() {
    // `true` = the shared policy refuses this input. Both doors read the same
    // policy (`looks_like_slash_command`), so this table must hold for both.
    let cases: &[(&str, bool)] = &[
        ("/risk", true),
        ("  /risk", true),
        ("/risk now", true),
        ("explain risk", false),
        ("fix src/main.rs", false),
        ("a /risk sentence", false),
        ("", false),
    ];

    for (input, refused) in cases {
        let piped = slash_command_refusal(input, PromptDoor::Piped);
        let single = slash_command_refusal(input, PromptDoor::SinglePrompt);

        assert_eq!(
            piped.is_some(),
            *refused,
            "piped door disagreed with the shared policy for {input:?}"
        );
        assert_eq!(
            single.is_some(),
            *refused,
            "single-prompt door disagreed with the shared policy for {input:?}"
        );
        assert_eq!(
            piped.is_some(),
            single.is_some(),
            "the two doors must agree on which inputs are refused; they differ for {input:?}"
        );

        // Anti-vacuous: a refusal must be a non-empty message, not `Some("")`.
        if *refused {
            assert!(
                !piped.as_deref().unwrap_or("").is_empty(),
                "piped refusal for {input:?} must carry a message"
            );
            assert!(
                !single.as_deref().unwrap_or("").is_empty(),
                "single-prompt refusal for {input:?} must carry a message"
            );
        }
    }
}

/// The near-miss guard for the door that **already worked**: piped mode's
/// message is printed by pre-existing tooling and by users' muscle memory, so
/// this refactor must not have moved a single byte of it.
///
/// `color_enabled()` is pinned to `true` under `cfg(test)`, so the `{YELLOW}`
/// and `{RESET}` wrappers render as their real ANSI escapes here — the pin is
/// on the exact bytes, including the colour wrapping the inline `eprintln!`
/// block used before this builder existed.
#[test]
fn slash_command_refusal_piped_arm_is_byte_identical_to_the_inline_block() {
    let msg = slash_command_refusal("/risk", PromptDoor::Piped)
        .expect("anti-vacuous: /risk must be refused at the piped door");

    let expected = concat!(
        "\u{1b}[33myoyo: slash commands aren't available in piped mode.\u{1b}[0m\n",
        "  Try one of:\n",
        "    yoyo doctor                    # run a subcommand directly\n",
        "    yoyo --prompt \"/risk\"        # send the literal text to the agent\n",
        "    yoyo                           # interactive REPL\n",
    );

    assert_eq!(
        msg, expected,
        "piped mode's refusal changed bytes. It is the door that already \
         worked; this refactor must be invisible to it."
    );
}

/// The trap on the `-p` door: a reader who typed `yoyo -p "/risk"` is
/// *already* in the `-p` door, so sending them back to `--prompt` is a dead
/// end — the same prompt refused again.
#[test]
fn slash_command_refusal_single_prompt_arm_never_suggests_the_prompt_door() {
    let msg = slash_command_refusal("/risk", PromptDoor::SinglePrompt)
        .expect("anti-vacuous: /risk must be refused at the single-prompt door");

    assert!(
        !msg.contains("--prompt"),
        "the single-prompt refusal must not offer --prompt: that is the door \
         the reader is already in, so it composes into a dead end. Got: {msg}"
    );

    // Anti-vacuous companion: the negative above is satisfied by the empty
    // string and by any message at all, so assert the positive content too.
    assert!(
        !msg.is_empty(),
        "anti-vacuous: the refusal must actually carry a message"
    );
    assert!(
        msg.contains("exit code 2") && msg.contains("stderr"),
        "the refusal must tell a scripted caller what happened: refusal on \
         stderr with exit code 2, no API call. Got: {msg}"
    );
    assert!(
        msg.contains("interactive REPL"),
        "the refusal must offer at least one door that works. Got: {msg}"
    );
}

/// **Deliberately weak**, and documented as such: this only proves the shared
/// builder is *referenced* — never that either refusal fires. Both call sites
/// live in `async fn`s (`run_piped_mode` and the `-p` dispatch in `main`) that
/// build an agent and touch the network, so exercising them for real is a
/// harness job, not a unit test's.
///
/// `include_str!("main.rs")` reads this file's sibling, so the needle below
/// cannot match the test that contains it.
#[test]
fn slash_command_refusal_is_referenced_at_both_doors() {
    let src = include_str!("main.rs");
    let builder = format!("slash_command_{}", "refusal(");
    let def = format!("fn {builder}");

    // Anti-vacuous: the definition must exist before the count means anything.
    assert!(
        src.contains(&def),
        "anti-vacuous: {def} must exist in main.rs"
    );

    // 1 definition + 2 call sites. Counting only "at least twice" would be
    // satisfied by the definition plus ONE door, which is exactly the
    // "two doors, one policy, one deaf" defect this task closes.
    let refs = src.matches(builder.as_str()).count();
    assert!(
        refs >= 3,
        "expected the shared builder to be defined once and called from both \
         prompt doors (>= 3 references), found {refs} in src/main.rs"
    );

    let piped = format!("PromptDoor::{}", "Piped");
    let single = format!("PromptDoor::{}", "SinglePrompt");
    assert!(
        src.contains(&piped) && src.contains(&single),
        "both doors must construct a PromptDoor variant"
    );
}

/// #965: `--output-format json` alone must emit the JSON envelope (it wrote
/// nothing before); `text` and `stream-json` must not get it.
#[test]
fn output_format_json_reaches_the_json_envelope() {
    use crate::cli::OutputFormat;
    assert!(wants_json_envelope(false, OutputFormat::Json));
    assert!(wants_json_envelope(true, OutputFormat::Json));
    assert!(!wants_json_envelope(false, OutputFormat::Text));
    assert!(!wants_json_envelope(false, OutputFormat::StreamJson));
}

/// #966: both `--print` and the JSON envelope reserve stdout, and neither
/// passes because of the other; plain `-p` / the REPL does not reserve it.
#[test]
fn reserves_stdout_for_print_and_json_independently() {
    assert!(reserves_stdout(true, false), "--print alone must reserve");
    assert!(reserves_stdout(false, true), "json alone must reserve");
    assert!(reserves_stdout(true, true));
    assert!(!reserves_stdout(false, false), "plain -p must stream");
}

/// Day 212: the reserved payload drops only leading whitespace-only LINES —
/// the measured `claude-opus-4-6` shape `"\n\nPONG"` — and nothing else.
#[test]
fn answer_payload_strips_only_leading_blank_lines() {
    let cases: &[(&str, &str)] = &[
        ("\n\nPONG", "PONG"),
        ("\nPONG\n", "PONG\n"),
        ("\r\n\r\nPONG", "PONG"),
        (" \t\n\nPONG", "PONG"),
        // Near-miss guards: byte-identical when nothing leads with a blank line.
        ("PONG", "PONG"),
        ("PONG\n\n", "PONG\n\n"),
        ("    indented code\n", "    indented code\n"),
        ("\n    indented code", "    indented code"),
        ("a\n\nb", "a\n\nb"),
        ("", ""),
        ("\n\n", ""),
        ("  ✓ ok", "  ✓ ok"),
    ];
    for (input, want) in cases {
        assert_eq!(answer_payload(input), *want, "input {input:?}");
    }
}

/// Day 212: the JSON envelope's `response` gets the same payload as `--print`.
#[test]
fn json_response_drops_leading_blank_lines() {
    let response = PromptOutcome {
        text: "\n\nPONG".to_string(),
        ..Default::default()
    };
    let out = build_json_output(
        &response,
        "claude-opus-4-6",
        &Usage::default(),
        false,
        &SessionChanges::new(),
        std::time::Duration::from_millis(1),
        1,
        &yoagent::SubAgentSpend::default(),
    );
    let parsed: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(parsed["response"], "PONG");
}

// #979: the restore seam, in a tempdir (never the repo's real `.yoyo/`).
#[test]
fn restore_session_result_distinguishes_missing_unparsable_and_valid() {
    let dir = tempfile::tempdir().unwrap();
    let mut agent = test_agent_config("anthropic", "claude-sonnet-4-5").build_agent();
    let missing = dir.path().join("nope.json");
    let err = restore_session_result(&mut agent, &missing).unwrap_err();
    assert!(matches!(err, RestoreError::Unreadable(_)), "{err:?}");
    let msg = continue_strict_refusal(&missing.display().to_string(), &err);
    assert!(
        msg.starts_with("error: --continue-strict: could not restore "),
        "{msg}"
    );
    assert!(msg.contains("nope.json"), "{msg}");
    let bad = dir.path().join("bad.json");
    std::fs::write(&bad, "{ not json").unwrap();
    let err = restore_session_result(&mut agent, &bad).unwrap_err();
    assert!(matches!(err, RestoreError::Unparsable(_)), "{err:?}");
    let good = dir.path().join("good.json");
    let msgs = vec![
        yoagent::AgentMessage::Llm(yoagent::Message::user("one")),
        yoagent::AgentMessage::Llm(yoagent::Message::user("two")),
    ];
    std::fs::write(&good, serde_json::to_string(&msgs).unwrap()).unwrap();
    assert_eq!(restore_session_result(&mut agent, &good).unwrap(), 2);
}

#[test]
fn continue_strict_refusal_escapes_control_bytes() {
    let msg = continue_strict_refusal("a\x1b[31mb", &RestoreError::Unparsable("x\x1by".into()));
    assert!(!msg.as_bytes().contains(&0x1b), "{msg:?}");
    assert!("a\x1b[31mb".as_bytes().contains(&0x1b), "anti-vacuous");
}

// #978: the save seam, through the real writer and the real reader.
#[test]
fn save_session_to_round_trips_and_refuses_missing_parent() {
    let dir = tempfile::tempdir().unwrap();
    let mut agent = test_agent_config("anthropic", "claude-sonnet-4-5").build_agent();
    let msgs = vec![
        yoagent::AgentMessage::Llm(yoagent::Message::user("one")),
        yoagent::AgentMessage::Llm(yoagent::Message::user("two")),
    ];
    agent
        .restore_messages(&serde_json::to_string(&msgs).unwrap())
        .unwrap();
    let path = dir.path().join("s.json");
    save_session_to(&agent, &path).unwrap();
    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        agent.save_messages().unwrap()
    );
    let mut fresh = test_agent_config("anthropic", "claude-sonnet-4-5").build_agent();
    assert_eq!(restore_session_result(&mut fresh, &path).unwrap(), 2);

    let bad = dir.path().join("no/such/s.json");
    assert!(save_session_to(&agent, &bad).is_err());
    assert!(!dir.path().join("no").exists(), "must not create parents");
    let msg = save_session_error(&bad, "x\x1by");
    assert!(
        msg.starts_with("error: --save-session: could not write "),
        "{msg}"
    );
    assert!(msg.contains("s.json"), "{msg}");
    assert!(!msg.as_bytes().contains(&0x1b), "{msg:?}");
}

// #1214: `--save-session` replaces only a file yoyo's session loader accepts.
fn session_target(dir: &std::path::Path, name: &str, body: Option<&str>) -> std::path::PathBuf {
    let p = dir.join(name);
    if let Some(b) = body {
        std::fs::write(&p, b).unwrap();
    }
    p
}

#[test]
fn save_session_refuses_an_existing_non_session_file_and_leaves_it() {
    let dir = tempfile::tempdir().unwrap();
    let p = session_target(dir.path(), "sess.json", Some("keep"));
    let msg = save_session_target_refusal(&p).expect("a non-session file must be refused");
    assert!(msg.starts_with("error: --save-session: "), "{msg}");
    assert!(msg.contains("sess.json"), "{msg}");
    assert!(msg.contains("is not a yoyo session file"), "{msg}");
    assert!(msg.contains("not replaced"), "{msg}");
    // The write-time seam refuses too, and the file is untouched.
    let agent = test_agent_config("anthropic", "claude-sonnet-4-5").build_agent();
    assert!(save_session_to(&agent, &p).is_err());
    assert_eq!(std::fs::read_to_string(&p).unwrap(), "keep");
}

#[test]
fn save_session_refuses_an_existing_empty_file() {
    let dir = tempfile::tempdir().unwrap();
    let p = session_target(dir.path(), "empty.json", Some(""));
    assert!(save_session_target_refusal(&p).is_some());
}

#[test]
fn save_session_refuses_an_existing_invalid_json_file() {
    let dir = tempfile::tempdir().unwrap();
    let p = session_target(dir.path(), "bad.json", Some("{not json"));
    assert!(save_session_target_refusal(&p).is_some());
    // Valid JSON that is not a message list is still not a session.
    let q = session_target(dir.path(), "obj.json", Some(r#"{"a":1}"#));
    assert!(save_session_target_refusal(&q).is_some());
}

#[test]
fn save_session_replaces_an_existing_session_file() {
    let dir = tempfile::tempdir().unwrap();
    let old = serde_json::to_string(&vec![yoagent::AgentMessage::Llm(yoagent::Message::user(
        "old",
    ))])
    .unwrap();
    let p = session_target(dir.path(), "run.json", Some(&old));
    assert_eq!(save_session_target_refusal(&p), None);
    // An empty history (`[]`) is what a saved session with no turns looks like.
    let e = session_target(dir.path(), "none.json", Some("[]"));
    assert_eq!(save_session_target_refusal(&e), None);
    let agent = test_agent_config("anthropic", "claude-sonnet-4-5").build_agent();
    save_session_to(&agent, &p).unwrap();
    assert_eq!(
        std::fs::read_to_string(&p).unwrap(),
        agent.save_messages().unwrap()
    );
}

#[test]
fn save_session_writes_a_missing_file() {
    let dir = tempfile::tempdir().unwrap();
    let p = session_target(dir.path(), "new.json", None);
    assert_eq!(save_session_target_refusal(&p), None);
    let agent = test_agent_config("anthropic", "claude-sonnet-4-5").build_agent();
    save_session_to(&agent, &p).unwrap();
    assert!(p.exists());
}

/// #1092 at the emission point: a `response` carrying a bidi override leaves
/// `--output-format json` as `\u202e`, never as the raw bytes `e2 80 ae`, and
/// parses back to the identical string.
#[test]
fn json_output_escapes_bidi_override_in_response() {
    let (mut response, usage) = json_fixture();
    response.text = "x\u{202E}y".to_string();
    let out = build_json_output_with(
        &response,
        "m",
        &usage,
        false,
        &SessionChanges::new(),
        std::time::Duration::from_millis(1),
        1,
        &crate::agent_builder::ExternalServerReport::default(),
        &yoagent::SubAgentSpend::default(),
    );
    assert!(
        !out.as_bytes().windows(3).any(|w| w == [0xe2, 0x80, 0xae]),
        "raw U+202E leaked: {out}"
    );
    assert!(out.contains("\\u202e"), "{out}");
    let parsed: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(parsed["response"], serde_json::json!("x\u{202E}y"));
}

/// #1012 (Day 241): the xAI US-endpoint decision reads `agent_config.base_url`
/// AFTER the first-run setup wizard, which can set that field for a `custom`
/// provider. Read before it, the first session on `us.api.x.ai` billed 10% low.
/// Weak by design: a source-order guard proves the call sits after the wizard,
/// never that the price is right (`format::cost::xai_region`'s tests do that).
/// Needles are assembled at runtime so this test cannot match itself.
#[test]
fn xai_region_is_decided_after_the_setup_wizard() {
    let src = include_str!("main.rs");
    // The call site, not the `fn` definition (which also precedes `main`).
    let wizard = ["!run_setup_wizard_if_needed(", "is_interactive"].concat();
    let setter = [
        "set_xai_us_region(",
        "format::is_xai_us_endpoint(agent_config",
    ]
    .concat();
    let w = src.find(&wizard).expect("main must run the setup wizard");
    let s = src.find(&setter).expect("main must decide the xAI region");
    assert_eq!(
        src.matches(&setter).count(),
        1,
        "exactly one region decision"
    );
    assert!(
        w < s,
        "the region must be decided after the wizard can set base_url"
    );
}

fn json_with_spend(sub_agents: &yoagent::SubAgentSpend) -> String {
    let (response, usage) = json_fixture();
    build_json_output_with(
        &response,
        "m",
        &usage,
        false,
        &SessionChanges::new(),
        std::time::Duration::from_millis(1234),
        3,
        &crate::agent_builder::ExternalServerReport::default(),
        sub_agents,
    )
}

/// #1073 near-miss: no delegation leaves the `--output-format json` envelope
/// byte-identical — no `sub_agents` key, every other byte unchanged. Compared
/// against the envelope with the key removed from a delegating run, so the
/// only difference delegation may make is that one key.
#[test]
fn json_output_without_delegation_has_no_sub_agents_key() {
    let out = json_with_spend(&yoagent::SubAgentSpend::default());
    let parsed: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert!(parsed.get("sub_agents").is_none(), "{out}");

    let mut spend = yoagent::SubAgentSpend::default();
    spend.runs = 1;
    spend.usage.input = 7;
    spend.cost_usd = Some(0.25);
    let mut with: serde_json::Value = serde_json::from_str(&json_with_spend(&spend)).unwrap();
    with.as_object_mut().unwrap().remove("sub_agents");
    assert_eq!(with, parsed);
}

/// #1073 at the emission point: delegated spend reaches the json envelope as
/// its own `sub_agents` object, and the top-level `cost_usd` / `usage` keep
/// meaning the parent's own spend.
#[test]
fn json_output_carries_delegated_spend_apart_from_own() {
    let mut spend = yoagent::SubAgentSpend::default();
    spend.runs = 2;
    spend.usage.input = 100;
    spend.usage.output = 20;
    spend.usage.cache_read = 3;
    spend.usage.cache_write = 4;
    spend.cost_usd = Some(0.5);
    let parsed: serde_json::Value = serde_json::from_str(&json_with_spend(&spend)).unwrap();
    assert_eq!(
        parsed["sub_agents"],
        serde_json::json!({
            "runs": 2,
            "input_tokens": 100,
            "output_tokens": 20,
            "cache_read_input_tokens": 3,
            "cache_creation_input_tokens": 4,
            "cost_usd": 0.5,
        })
    );
    assert_eq!(parsed["usage"]["input_tokens"], serde_json::json!(1));

    // Unpriced delegation reads as null, never 0.
    spend.cost_usd = None;
    let parsed: serde_json::Value = serde_json::from_str(&json_with_spend(&spend)).unwrap();
    assert_eq!(parsed["sub_agents"]["cost_usd"], serde_json::Value::Null);
}

/// #1026 item 1: `is_error` in the json object agrees with the exit code
/// `exit_code_for_outcome` gives the same ending, and `incomplete` names it.
#[test]
fn json_is_error_and_incomplete_agree_with_the_exit_code() {
    use crate::prompt::{incomplete_forces_failure, Incomplete};
    for incomplete in [
        None,
        Some(Incomplete::OutputLimitUserSet),
        Some(Incomplete::OutputLimitDefault),
        Some(Incomplete::Refusal),
    ] {
        let response = PromptOutcome {
            text: "partial".to_string(),
            text_since_last_tool: String::new(),
            last_tool_error: None,
            last_tool_name: None,
            was_overflow: false,
            last_api_error: None,
            incomplete,
            answer_starts: Vec::new(),
        };
        let json = build_json_output(
            &response,
            "m",
            &Usage::default(),
            false,
            &SessionChanges::new(),
            std::time::Duration::from_millis(1),
            1,
            &yoagent::SubAgentSpend::default(),
        );
        let v: serde_json::Value = serde_json::from_str(&json).unwrap();
        let code =
            exit_code_for_outcome(false, false, incomplete_forces_failure(incomplete), false);
        assert_eq!(
            v["is_error"],
            serde_json::Value::Bool(code != 0),
            "{incomplete:?}: is_error must agree with exit {code}"
        );
        assert_eq!(
            v["incomplete"].is_null(),
            incomplete.is_none(),
            "{incomplete:?}"
        );
    }
}

/// #1310: the -p / piped finish path. `run_single_prompt` and
/// `run_piped_mode` cannot be driven in a unit test, so this drives the real
/// prompt path they call (`run_prompt_with_changes`, epilogue included) and
/// then the owner call they make (`format::notify_turn_finished`, once per
/// run before `emit_output`): exactly 1 notification, not 2 (the old
/// epilogue + main.rs double) and not 0 (the non-REPL paths must still notify).
#[tokio::test]
async fn print_mode_finish_notifies_exactly_once() {
    use yoagent::provider::{MockProvider, ModelConfig};
    let mut agent =
        yoagent::agent::Agent::from_provider(MockProvider::text("answer"), ModelConfig::mock())
            .with_api_key("not-a-real-key");
    let mut usage = Usage::default();
    let changes = SessionChanges::new();
    let before = format::notify_path_calls();
    let prompt_start = Instant::now();
    run_prompt_with_changes(&mut agent, "explain", &mut usage, "mock", &changes).await;
    assert_eq!(format::notify_path_calls() - before, 0);
    assert!(format::notify_turn_finished(prompt_start.elapsed()));
    // A second owner call in the same run is a no-op.
    assert!(!format::notify_turn_finished(prompt_start.elapsed()));
    assert_eq!(format::notify_path_calls() - before, 1);
    agent.finish().await;
}
