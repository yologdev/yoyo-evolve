//! Tests for `src/commands_config.rs`, moved verbatim from its inline `mod tests` (Day 273)
//! so the file sits under the 2000-line module cap.

use super::*;
use crate::commands::{is_unknown_command, KNOWN_COMMANDS};
use crate::config_secret::is_secret_key;
use serial_test::serial;
use std::collections::HashMap;
use std::path::PathBuf;

/// Deliberately **weak** source-level guard for the two vocabularies #886
/// slice 2 reads from `dispatch_near_miss`. It proves only that each const
/// still *names* a quoted `match` arm inside the handler it claims to mirror
/// — never that the multi-token guard fires, which the dispatch module's own
/// test owns. Needles are built at runtime so it cannot match itself.
#[test]
fn arg_vocabularies_name_real_match_arms_in_their_handlers() {
    let src = include_str!("commands_config.rs");
    for (const_name, marker, vocabulary) in [
        ("TEACH_ARGS", "fn handle_teach(", TEACH_ARGS),
        ("ARCHITECT_ARGS", "fn handle_architect(", ARCHITECT_ARGS),
    ] {
        assert!(
            !vocabulary.is_empty(),
            "{const_name} is empty — its gate can never fire"
        );
        let start = src
            .find(marker)
            .unwrap_or_else(|| panic!("{marker} is gone"));
        // The handler body ends at the next top-level close.
        let body = &src[start..start + src[start..].find("\n}\n").unwrap_or(0)];
        for &word in vocabulary {
            let arm = format!("\"{word}\" =>"); // the literal arm, not this source
            assert!(
                body.contains(&arm),
                "{const_name} names {word:?} but {marker} has no {arm} arm"
            );
        }
    }
}

#[test]
fn test_format_config_masks_secret_values() {
    let mut config = HashMap::new();
    let raw_key = "sk-ant-super-secret-do-not-leak-12345";
    config.insert("anthropic_api_key".to_string(), raw_key.to_string());
    config.insert("model".to_string(), "claude-sonnet-4-6".to_string());

    let path = PathBuf::from("/fake/path/.yoyo.toml");
    let out = format_config_output(&config, Some(&path));

    // The raw secret value must never appear in the output.
    assert!(
        !out.contains(raw_key),
        "raw secret leaked into /config show output:\n{out}"
    );
    // The mask must appear so the user can see the key exists.
    assert!(
        out.contains("***"),
        "expected masked placeholder in output:\n{out}"
    );
    // Non-secret keys should be visible as-is.
    assert!(
        out.contains("claude-sonnet-4-6"),
        "non-secret value should be visible:\n{out}"
    );
    // The loaded path should be named.
    assert!(
        out.contains("/fake/path/.yoyo.toml"),
        "loaded config path should be shown:\n{out}"
    );
}

#[test]
fn test_format_config_no_file_loaded() {
    let config: HashMap<String, String> = HashMap::new();
    let out = format_config_output(&config, None);

    // Must say something clear about the no-config case.
    assert!(
        out.to_lowercase().contains("no config file loaded"),
        "expected 'no config file loaded' message, got:\n{out}"
    );
    // Must not crash and must not print stale path markers.
    assert!(
        !out.contains("Loaded config:"),
        "should not claim a config was loaded:\n{out}"
    );
}

#[test]
fn test_is_secret_key_matches_common_patterns() {
    // Positive — all of these should be masked.
    assert!(is_secret_key("anthropic_api_key"));
    assert!(is_secret_key("API_KEY"));
    assert!(is_secret_key("openai_token"));
    assert!(is_secret_key("client_secret"));
    assert!(is_secret_key("db_password"));
    assert!(is_secret_key("AccessToken"));

    // Negative — ordinary config keys should pass through.
    assert!(!is_secret_key("model"));
    assert!(!is_secret_key("provider"));
    assert!(!is_secret_key("thinking"));
    assert!(!is_secret_key("temperature"));
}

// === /config show: the read-side door of the precedence ladder (Day 179) ===
//
// Asserted at the EMISSION POINT — `config_show_output` is the exact string
// `handle_config_show` prints — not at `skipped_config_sources` one layer
// below. Fabricated paths only: no filesystem, no `set_current_dir` (#780),
// no env redirection, so these need no `#[serial]`.

#[test]
fn config_show_names_the_config_file_it_skipped() {
    let mut config = HashMap::new();
    config.insert("model".to_string(), "claude-opus-5".to_string());
    let project = PathBuf::from("/repo/.yoyo.toml");
    let home = PathBuf::from("/home/me/.yoyo.toml");
    let chain = vec![project.clone(), home.clone()];

    let out = config_show_output(&config, Some(&project), &chain, false);

    // The whole point: the path a user has to go edit is named verbatim.
    assert!(
        out.contains("/home/me/.yoyo.toml"),
        "the skipped config file must be named verbatim:\n{out}"
    );
    // ...and it must say the file is not read, with the mechanism, so the
    // user learns WHY their setting does nothing.
    assert!(
        out.contains("not read"),
        "the block must say the file was not read:\n{out}"
    );
    assert!(
        out.contains("First match wins") && out.contains("not merged"),
        "the note must state the first-wins/no-merging mechanism:\n{out}"
    );
    // The loaded file is still named, unchanged.
    assert!(
        out.contains("Loaded config: /repo/.yoyo.toml"),
        "the loaded file must still be reported:\n{out}"
    );
}

#[test]
fn config_show_with_one_config_file_prints_no_skipped_block() {
    // Near-miss guard: a discriminator tested only on the side that fires
    // is vacuous green. This is ~every user, and it is the regression risk.
    let mut config = HashMap::new();
    config.insert("model".to_string(), "claude-opus-5".to_string());
    let home = PathBuf::from("/home/me/.yoyo.toml");
    let chain = vec![home.clone()];

    let with_chain = config_show_output(&config, Some(&home), &chain, false);
    assert!(
        !with_chain.contains("Also present"),
        "one config file must produce no skipped-sources block:\n{with_chain}"
    );
    // Stronger than "no block": byte-identical to the pre-Day-179 output.
    assert_eq!(
        with_chain,
        format_config_output(&config, Some(&home)),
        "single-config output must be byte-identical to the old renderer"
    );
}

#[test]
fn config_show_with_no_config_loaded_prints_no_skipped_block() {
    // No winner → nothing was skipped, and nothing panics on the empty chain.
    let config: HashMap<String, String> = HashMap::new();
    let out = config_show_output(&config, None, &[], false);
    assert!(
        !out.contains("Also present"),
        "no loaded config must produce no skipped-sources block:\n{out}"
    );
    assert_eq!(out, format_config_output(&config, None));
}

#[test]
fn skipped_sources_note_is_glyph_free_under_plain_output() {
    let home = PathBuf::from("/home/me/.yoyo.toml");
    let project = PathBuf::from("/repo/.yoyo.toml");
    let skipped = vec![home];

    let plain = skipped_sources_note(&skipped, &project, true)
        .expect("a non-empty skipped list must produce a note");
    assert!(
        !plain.contains('•') && !plain.contains('—'),
        "plain output must carry neither bullets nor em dashes:\n{plain}"
    );
    assert!(
        plain.contains("/home/me/.yoyo.toml"),
        "plain output must still name the path:\n{plain}"
    );

    let fancy = skipped_sources_note(&skipped, &project, false)
        .expect("a non-empty skipped list must produce a note");
    assert!(fancy.contains('•'), "non-plain output keeps its bullet");

    // Empty slice → None, in both modes. This is what `config_show_output`
    // relies on to stay byte-identical for single-config users.
    assert!(skipped_sources_note(&[], &project, false).is_none());
    assert!(skipped_sources_note(&[], &project, true).is_none());
}

#[test]
fn test_format_config_sorts_keys_deterministically() {
    let mut config = HashMap::new();
    config.insert("zebra".to_string(), "z".to_string());
    config.insert("alpha".to_string(), "a".to_string());
    config.insert("mike".to_string(), "m".to_string());
    let path = PathBuf::from(".yoyo.toml");
    let out = format_config_output(&config, Some(&path));

    let alpha_pos = out.find("alpha").expect("alpha should appear");
    let mike_pos = out.find("mike").expect("mike should appear");
    let zebra_pos = out.find("zebra").expect("zebra should appear");
    assert!(
        alpha_pos < mike_pos && mike_pos < zebra_pos,
        "keys should be sorted alphabetically:\n{out}"
    );
}

#[test]
fn test_hooks_command_recognized() {
    assert!(!is_unknown_command("/hooks"));
    assert!(
        KNOWN_COMMANDS.contains(&"/hooks"),
        "/hooks should be in KNOWN_COMMANDS"
    );
}

#[test]
fn test_handle_hooks_empty() {
    // Should not panic with empty hooks
    handle_hooks(&[]);
}

#[test]
fn test_handle_hooks_with_hooks() {
    use crate::hooks::{HookPhase, ShellHook};
    let hooks = vec![
        ShellHook {
            name: "pre:bash".to_string(),
            phase: HookPhase::Pre,
            tool_pattern: "bash".to_string(),
            command: "echo before".to_string(),
        },
        ShellHook {
            name: "post:*".to_string(),
            phase: HookPhase::Post,
            tool_pattern: "*".to_string(),
            command: "echo after".to_string(),
        },
    ];
    // Should not panic with hooks present
    handle_hooks(&hooks);
}

#[test]
#[serial]
fn test_teach_mode_default_off() {
    // Reset to known state (tests may run in any order)
    set_teach_mode(false);
    assert!(!is_teach_mode());
}

#[test]
#[serial]
fn test_teach_mode_toggle() {
    set_teach_mode(false);
    assert!(!is_teach_mode());
    set_teach_mode(true);
    assert!(is_teach_mode());
    set_teach_mode(false);
    assert!(!is_teach_mode());
}

#[test]
fn test_teach_known_command() {
    assert!(KNOWN_COMMANDS.contains(&"/teach"));
}

#[test]
fn test_teach_mode_prompt_not_empty() {
    assert!(!TEACH_MODE_PROMPT.is_empty());
    assert!(TEACH_MODE_PROMPT.contains("TEACH MODE"));
}

#[test]
fn test_teach_in_help_text() {
    let text = crate::help::help_text();
    assert!(
        text.contains("/teach"),
        "help text should list the /teach command"
    );
}

#[test]
fn test_teach_command_help_exists() {
    let help = crate::help::command_help("teach");
    assert!(help.is_some(), "/help teach should have detailed help");
    let help_text = help.unwrap();
    assert!(help_text.contains("teach mode"));
}

#[test]
fn test_teach_short_description_exists() {
    let desc = crate::help::command_short_description("teach");
    assert!(desc.is_some(), "teach should have a short description");
}

#[test]
fn test_mcp_in_known_commands() {
    assert!(
        KNOWN_COMMANDS.contains(&"/mcp"),
        "/mcp should be in KNOWN_COMMANDS"
    );
}

#[test]
fn test_mcp_short_description_exists() {
    let desc = crate::help::command_short_description("mcp");
    assert!(desc.is_some(), "mcp should have a short description");
}

#[test]
fn test_handle_mcp_no_servers() {
    // Should not panic with empty server lists
    handle_mcp("/mcp", &[], &[], 0);
    handle_mcp("/mcp list", &[], &[], 0);
    handle_mcp("/mcp help", &[], &[], 0);
}

#[test]
fn test_handle_mcp_with_configs() {
    use crate::cli::McpServerConfig;
    let configs = vec![McpServerConfig {
        name: "filesystem".to_string(),
        command: "npx".to_string(),
        args: vec![
            "-y".to_string(),
            "@modelcontextprotocol/server-filesystem".to_string(),
        ],
        env: vec![],
    }];
    // Should not panic
    handle_mcp("/mcp", &[], &configs, 0);
    handle_mcp("/mcp list", &[], &configs, 1);
}

#[test]
fn test_handle_mcp_unknown_subcommand() {
    // Should not panic on unknown subcommand
    handle_mcp("/mcp foobar", &[], &[], 0);
}

// --- Regression: stale "coming soon" string and server-filesystem as
// --- primary example (Day 40). MCP protocol support shipped on Day 39;
// --- anything in /mcp help or /mcp list that still says "coming soon"
// --- is an outright lie to the user, and recommending server-filesystem
// --- as the first example sends them straight into the collision guard.

#[test]
fn test_mcp_help_text_no_coming_soon() {
    let help = mcp_help_text();
    assert!(
        !help.contains("coming soon"),
        "/mcp help must not claim MCP support is 'coming soon' — it shipped Day 39.\nGot:\n{help}"
    );
}

#[test]
fn test_mcp_not_connected_message_no_coming_soon() {
    let msg = mcp_not_connected_message(2);
    assert!(
        !msg.contains("coming soon"),
        "/mcp list 'not connected' message must not say 'coming soon'.\nGot:\n{msg}"
    );
    // Positive assertion: the replacement must actually explain WHY.
    assert!(
        msg.contains("collision") || msg.contains("collide"),
        "not-connected message should mention the collision guard as a likely cause.\nGot:\n{msg}"
    );
}

#[test]
fn test_mcp_help_primary_example_is_not_filesystem() {
    // The help text may still MENTION server-filesystem (annotated with
    // the collision warning), but the primary example — the first
    // [mcp_servers.X] block — must not be filesystem, because the
    // Day 39 collision guard refuses to connect to it.
    let help = mcp_help_text();
    let first_block_start = help
        .find("[mcp_servers.")
        .expect("help text should contain at least one [mcp_servers.X] example");
    // The first example block should not contain "server-filesystem"
    // before the next blank line. Slice from first block to end and
    // look only at the first ~5 lines.
    let tail = &help[first_block_start..];
    let first_block: String = tail.lines().take(5).collect::<Vec<_>>().join("\n");
    assert!(
        !first_block.contains("server-filesystem"),
        "primary /mcp help example must not be server-filesystem \
         (it collides with read_file/write_file and only connects under a prefix).\nFirst block:\n{first_block}"
    );
}

#[test]
fn test_mcp_help_says_colliding_server_is_prefixed_not_skipped() {
    // #1041: a colliding server now connects under `<prefix>__`. The help
    // must not tell users it is skipped wholesale, which would steer them
    // away from the flagship filesystem server for no reason.
    let help = mcp_help_text();
    assert!(help.contains("fs__read_file"), "{help}");
    assert!(!help.contains("yoyo skips any"), "{help}");
    let msg = mcp_not_connected_message(1);
    assert!(!msg.contains("skipped at startup"), "{msg}");
    assert!(msg.contains("prefix"), "{msg}");
}

#[test]
fn test_mcp_help_mentions_collision_warning() {
    // If we leave server-filesystem in the help text at all, it must
    // be annotated with the collision warning so users know why it
    // won't work.
    let help = mcp_help_text();
    if help.contains("server-filesystem") {
        assert!(
            help.contains("collide") || help.contains("skipped"),
            "if server-filesystem is mentioned in /mcp help it must be \
             annotated with the collision warning.\nGot:\n{help}"
        );
    }
}

#[test]

fn test_permissions_command_recognized() {
    assert!(!is_unknown_command("/permissions"));
    assert!(
        KNOWN_COMMANDS.contains(&"/permissions"),
        "/permissions should be in KNOWN_COMMANDS"
    );
}

#[test]
fn test_handle_permissions_defaults() {
    // No permissions, no dir restrictions, auto_approve off
    let perms = crate::cli::PermissionConfig::default();
    let dirs = crate::cli::DirectoryRestrictions::default();
    handle_permissions(false, &perms, &dirs);
}

#[test]
fn test_handle_permissions_auto_approve() {
    let perms = crate::cli::PermissionConfig::default();
    let dirs = crate::cli::DirectoryRestrictions::default();
    handle_permissions(true, &perms, &dirs);
}

#[test]
fn test_handle_permissions_with_patterns() {
    let perms = crate::cli::PermissionConfig {
        allow: vec!["cargo *".to_string(), "git *".to_string()],
        deny: vec!["rm -rf *".to_string()],
    };
    let dirs = crate::cli::DirectoryRestrictions::default();
    handle_permissions(false, &perms, &dirs);
}

#[test]
fn test_handle_permissions_with_dir_restrictions() {
    let perms = crate::cli::PermissionConfig::default();
    let dirs = crate::cli::DirectoryRestrictions {
        allow: vec!["/home/user/project".to_string()],
        deny: vec!["/etc".to_string(), "/usr".to_string()],
    };
    handle_permissions(false, &perms, &dirs);
}

#[test]
fn test_handle_permissions_fully_configured() {
    let perms = crate::cli::PermissionConfig {
        allow: vec!["cargo *".to_string()],
        deny: vec!["rm *".to_string()],
    };
    let dirs = crate::cli::DirectoryRestrictions {
        allow: vec!["/project".to_string()],
        deny: vec!["/secret".to_string()],
    };
    handle_permissions(true, &perms, &dirs);
}

#[test]
fn test_resolve_config_edit_path_prefers_project_config() {
    // When .yoyo.toml exists in the root dir, it should be returned
    let tmp = std::env::temp_dir().join("yoyo_test_config_edit");
    let _ = std::fs::create_dir_all(&tmp);
    let project_config = tmp.join(".yoyo.toml");
    std::fs::write(&project_config, "# test config\n").unwrap();

    let result = resolve_config_edit_path_in(&tmp);
    assert!(result.is_some(), "should return a path");
    let path = result.unwrap();
    assert_eq!(
        path,
        tmp.join(".yoyo.toml"),
        "should prefer project-level config"
    );

    // Clean up
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn test_resolve_config_edit_path_falls_back_to_user_config() {
    // When no project-level .yoyo.toml exists, we fall back to a home-level
    // path. Which one depends on what exists on this machine (#733), so the
    // env-dependent assertion here is deliberately weak — the exact
    // precedence is pinned env-free by
    // `test_resolve_config_edit_path_from_fixtures`.
    let tmp = std::env::temp_dir().join("yoyo_test_config_edit_fallback");
    let _ = std::fs::create_dir_all(&tmp);
    // Make sure there's no .yoyo.toml
    let _ = std::fs::remove_file(tmp.join(".yoyo.toml"));

    let result = resolve_config_edit_path_in(&tmp);
    // As long as HOME is set, we should get a path
    if std::env::var("HOME").is_ok() {
        assert!(result.is_some(), "should return a home-level config path");
        let path = result.unwrap();
        let home = crate::cli::home_config_path();
        let xdg = crate::cli::user_config_path();
        assert!(
            Some(path.clone()) == home || Some(path.clone()) == xdg,
            "should point at one of the two home-level config paths, got: {}",
            path.display()
        );
    }

    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn test_resolve_config_edit_path_from_fixtures() {
    use std::path::{Path, PathBuf};
    let project = Path::new("/repo/.yoyo.toml");
    let home = Path::new("/home/u/.yoyo.toml");
    let xdg = Path::new("/home/u/.config/yoyo/config.toml");

    // (project, home, xdg, home_default, expected, label)
    type Case<'a> = (
        Option<&'a Path>,
        Option<&'a Path>,
        Option<&'a Path>,
        Option<&'a Path>,
        Option<PathBuf>,
        &'a str,
    );
    let p = Some(project);
    let h = Some(home);
    let x = Some(xdg);
    let cases: &[Case] = &[
        (
            p,
            h,
            x,
            h,
            Some(project.into()),
            "project-level wins over all",
        ),
        (None, h, None, h, Some(home.into()), "home-only"),
        (
            None,
            None,
            x,
            h,
            Some(xdg.into()),
            "xdg-only (wizard machine)",
        ),
        (
            None,
            h,
            x,
            h,
            Some(home.into()),
            "home beats xdg — loader order",
        ),
        (
            None,
            None,
            None,
            h,
            Some(home.into()),
            "none exist — --global dest",
        ),
        (
            None,
            None,
            None,
            None,
            None,
            "no home at all — None, no panic",
        ),
    ];

    for (p, h, x, d, expected, label) in cases {
        assert_eq!(
            resolve_config_edit_path_from(*p, *h, *x, *d),
            *expected,
            "{label}"
        );
    }
}

#[test]
fn test_config_edit_default_agrees_with_global_set_destination() {
    // The user-facing promise of #733, asserted at the emission point:
    // when no config file exists, `/config edit` opens exactly the file
    // `/config set --global` would create. Both halves call
    // `home_config_path()` here so they cannot drift.
    let home_default = crate::cli::home_config_path();
    let resolved = resolve_config_edit_path_from(None, None, None, home_default.as_deref());
    assert_eq!(
        resolved, home_default,
        "config edit fallback must be byte-equal to the --global write target"
    );

    if let Some(expected) = home_default {
        // And that target really is what write_config_value picks for
        // --global: it writes to `home_config_path()`, so a temp-file write
        // through the same helper round-trips at that exact path.
        assert!(
            expected.ends_with(".yoyo.toml"),
            "global writes land on ~/.yoyo.toml, got {}",
            expected.display()
        );
    }
}

// --- /config set argument parsing tests ---

#[test]
fn test_parse_config_set_args_basic() {
    let (key, value, global) =
        parse_config_set_args("/config set model claude-sonnet-4-6").unwrap();
    assert_eq!(key, "model");
    assert_eq!(value, "claude-sonnet-4-6");
    assert!(!global);
}

#[test]
fn test_parse_config_set_args_with_global() {
    let (key, value, global) =
        parse_config_set_args("/config set model claude-opus-4-6 --global").unwrap();
    assert_eq!(key, "model");
    assert_eq!(value, "claude-opus-4-6");
    assert!(global);
}

#[test]
fn test_parse_config_set_args_numeric() {
    let (key, value, _) = parse_config_set_args("/config set max_tokens 8192").unwrap();
    assert_eq!(key, "max_tokens");
    assert_eq!(value, "8192");
}

#[test]
fn test_parse_config_set_args_empty() {
    assert!(parse_config_set_args("/config set").is_err());
    assert!(parse_config_set_args("/config set ").is_err());
}

#[test]
fn test_parse_config_set_args_missing_value() {
    assert!(parse_config_set_args("/config set model").is_err());
}

#[test]
fn test_parse_config_set_args_global_only_no_value() {
    // "/config set model --global" — --global is filtered out, no value remains
    assert!(parse_config_set_args("/config set model --global").is_err());
}

#[test]
fn test_parse_config_set_args_strips_one_quote_layer() {
    // #732: shell-style quotes arrived attached and landed in the file as
    // `notify_command = ""notify-send done""`.
    let cases = [
        (
            r#"/config set notify_command "notify-send done""#,
            "notify-send done",
        ),
        (
            "/config set notify_command 'notify-send done'",
            "notify-send done",
        ),
        (
            "/config set notify_command notify-send done",
            "notify-send done",
        ),
        // Unbalanced: leave it alone, half 1 escapes it.
        (r#"/config set k "unbalanced"#, r#""unbalanced"#),
        (r#"/config set k unbalanced""#, r#"unbalanced""#),
        // Exactly one layer — inner quotes survive.
        (r#"/config set k ""double"""#, r#""double""#),
        (r#"/config set k "a"b""#, r#"a"b"#),
        // Mismatched delimiters are not a layer.
        (r#"/config set k "mixed'"#, r#""mixed'"#),
        // Empty quoted value.
        (r#"/config set k """#, ""),
        // A lone quote is 1 char: not a layer, must not panic.
        (r#"/config set k ""#, "\""),
        // Multi-byte first char: never byte-index (#250).
        ("/config set k → x", "→ x"),
        ("/config set k \"→ x\"", "→ x"),
    ];
    for (input, expected) in cases {
        let (_, value, _) = parse_config_set_args(input).unwrap();
        assert_eq!(value, expected, "input: {input}");
    }
}

#[test]
fn test_parse_config_set_args_quoted_value_survives_to_toml() {
    // End-to-end on the promise: what the user typed is what the file
    // holds, and what the reader gives back.
    let (key, value, _) =
        parse_config_set_args(r#"/config set notify_command "notify-send \"done\"""#).unwrap();
    let line = crate::config::set_toml_key("", &key, &value).unwrap();
    let parsed = crate::config::parse_config_file(&line);
    assert_eq!(parsed.get("notify_command"), Some(&value));
}

// --- architect mode tests ---

#[test]
#[serial]
fn test_default_editor_model_defaults_to_main_model() {
    // No explicit override → editor is the main model, never inferred (#542)
    set_editor_model(None);
    assert_eq!(default_editor_model("claude-opus-4-6"), "claude-opus-4-6");
    assert_eq!(default_editor_model("gpt-4o"), "gpt-4o");
    assert_eq!(
        default_editor_model("anthropic.claude-sonnet-4-6"),
        "anthropic.claude-sonnet-4-6"
    );
}

#[test]
#[serial]
fn test_default_editor_model_explicit_override_wins() {
    set_editor_model(Some("my-cheap-editor".to_string()));
    // Returned regardless of the current model
    assert_eq!(default_editor_model("claude-opus-4-6"), "my-cheap-editor");
    assert_eq!(default_editor_model("gpt-4o"), "my-cheap-editor");
    // Clean up global state
    set_editor_model(None);
}

#[test]
#[serial]
fn test_architect_parse_two_tokens_sets_both_models() {
    set_architect_mode(false, None);
    set_editor_model(None);

    // Simulate `/architect claude-opus-4-6 claude-haiku-4-5`
    handle_architect("/architect claude-opus-4-6 claude-haiku-4-5");
    assert!(is_architect_mode());
    assert_eq!(architect_model().as_deref(), Some("claude-opus-4-6"));
    assert_eq!(editor_model().as_deref(), Some("claude-haiku-4-5"));

    // Clean up
    set_architect_mode(false, None);
    set_editor_model(None);
}

#[test]
#[serial]
fn test_architect_parse_one_token_leaves_editor_unset() {
    set_architect_mode(false, None);
    // Pre-set an editor to verify the one-token form clears it
    set_editor_model(Some("stale-editor".to_string()));

    handle_architect("/architect claude-opus-4-6");
    assert!(is_architect_mode());
    assert_eq!(architect_model().as_deref(), Some("claude-opus-4-6"));
    assert_eq!(editor_model(), None);

    // Clean up
    set_architect_mode(false, None);
    set_editor_model(None);
}

#[test]
#[serial]
fn test_architect_toggle_on_off() {
    // Start from a known state
    set_architect_mode(false, None);
    assert!(!is_architect_mode());

    // Toggle on
    set_architect_mode(true, None);
    assert!(is_architect_mode());

    // Toggle off
    set_architect_mode(false, None);
    assert!(!is_architect_mode());
}

#[test]
#[serial]
fn test_architect_parse_sets_model() {
    // Reset state
    set_architect_mode(false, None);

    // Simulate `/architect claude-sonnet-4-20250514`
    handle_architect("/architect claude-sonnet-4-20250514");
    assert!(is_architect_mode());
    assert_eq!(
        architect_model().as_deref(),
        Some("claude-sonnet-4-20250514")
    );

    // Clean up
    set_architect_mode(false, None);
}

#[test]
#[serial]
fn test_read_mode_default_off() {
    set_read_mode(false);
    assert!(!is_read_mode());
}

#[test]
#[serial]
fn test_read_mode_set_and_check() {
    set_read_mode(false);
    assert!(!is_read_mode());
    set_read_mode(true);
    assert!(is_read_mode());
    set_read_mode(false);
    assert!(!is_read_mode());
}

/// #1396: `/config set thinking off` is an ask, so a later
/// `/provider openrouter` prints the same "off asked" note as startup's
/// `--thinking off --provider openrouter`. Drives the runtime half
/// (`apply_config_to_runtime`, reached only after the value validated and
/// was written) so no config file is touched; fresh thread per row, since
/// the was-asked bit is thread-local in a test binary.
#[test]
fn config_set_thinking_records_the_ask_so_openrouter_says_off_asked() {
    let run = |key: &'static str, value: &'static str| {
        std::thread::spawn(move || {
            let mut cfg = crate::AgentConfig {
                model: "claude-opus-5-5".to_string(),
                api_key: "test-key".to_string(),
                provider: "anthropic".to_string(),
                base_url: None,
                skills: yoagent::skills::SkillSet::empty(),
                system_prompt: "Test.".to_string(),
                thinking: ThinkingLevel::Off,
                max_tokens: None,
                temperature: None,
                max_turns: None,
                auto_approve: true,
                auto_commit: false,
                permissions: crate::cli::PermissionConfig::default(),
                dir_restrictions: crate::cli::DirectoryRestrictions::default(),
                context_strategy: crate::cli::ContextStrategy::default(),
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
            };
            let mut agent = cfg.build_agent();
            apply_config_to_runtime(key, value, &mut cfg, &mut agent);
            let asked = crate::thinking_clamp::thinking_was_asked();
            let notes = crate::commands::handle_provider_switch("openrouter", &mut cfg, &mut agent);
            (notes, asked)
        })
        .join()
        .unwrap()
    };
    // `none` is the canonical form `validate_config_value` stores for off.
    assert_eq!(
        run("thinking", "none"),
        (
            vec!["thinking: off asked; OpenRouter gets no reasoning field, \
                  so the model's default applies"
                .to_string()],
            true
        )
    );
    // Near-miss: another key applied at runtime asks no thinking level.
    assert_eq!(run("max_turns", "5"), (vec![], false));
}

/// #1399: drive the real `/config set` path (parse, validate, write into a
/// temp file, `apply_config_to_runtime`) with the start-up `notify_osc` value
/// `file_value`, then one wait. Returns the OSC 9 sequences that wait sent.
/// On its own thread: the override, the stand-ins and the sent record are
/// thread-local in a test binary, so nothing leaks into another test.
fn config_set_notify_osc_then_wait(file_value: bool, typed: &'static str) -> Vec<String> {
    std::thread::spawn(move || {
        use crate::format::notify_wait as nw;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        std::fs::write(&path, format!("notify_osc = {file_value}\n")).unwrap();
        let mut cfg = crate::AgentConfig {
            model: "claude-opus-5-5".to_string(),
            api_key: "test-key".to_string(),
            provider: "anthropic".to_string(),
            base_url: None,
            skills: yoagent::skills::SkillSet::empty(),
            system_prompt: "Test.".to_string(),
            thinking: ThinkingLevel::Off,
            max_tokens: None,
            temperature: None,
            max_turns: None,
            auto_approve: true,
            auto_commit: false,
            permissions: crate::cli::PermissionConfig::default(),
            dir_restrictions: crate::cli::DirectoryRestrictions::default(),
            context_strategy: crate::cli::ContextStrategy::default(),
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
        };
        let mut agent = cfg.build_agent();
        // The start-up snapshot, as the file said it.
        nw::set_osc_standin(file_value);
        nw::set_terminal_standin(true);
        let p = path.clone();
        handle_config_set_with(
            &format!("/config set notify_osc {typed}"),
            &mut cfg,
            &mut agent,
            move |k, v, _| crate::config::write_config_value_to(k, v, &p),
        );
        // The write really happened (the file is the container, #1399's
        // complaint was that it was the only thing that changed).
        let written = std::fs::read_to_string(&path).unwrap();
        let want = if crate::config::config_flag(
            &std::collections::HashMap::from([("k".to_string(), typed.to_string())]),
            "k",
            false,
        ) {
            "notify_osc = true"
        } else {
            "notify_osc = false"
        };
        assert!(written.contains(want), "{written:?}");
        nw::take_osc_sent();
        nw::backdate_turn_start(std::time::Duration::from_secs(60));
        nw::notify_waiting_for_user("Which branch?");
        nw::take_fired_waits();
        nw::take_osc_sent()
    })
    .join()
    .unwrap()
}

#[test]
fn config_set_notify_osc_true_sends_exactly_one_osc9_this_session() {
    // Start-up value off; the user types it on mid-session.
    let sent = config_set_notify_osc_then_wait(false, "true");
    // `--no-notify` / YOYO_NO_NOTIFY is a process-wide switch another test
    // may have set; it turns OSC 9 off too, by design.
    if crate::format::notify_enabled() {
        assert_eq!(
            sent,
            vec!["\x1b]9;yoyo is waiting: Which branch?\x1b\\".to_string()]
        );
    } else {
        assert!(sent.is_empty(), "{sent:?}");
    }
}

#[test]
fn config_set_notify_osc_false_over_a_true_file_sends_none() {
    // Near-miss: start-up value on; typed `false` or `off` turns it off now.
    for typed in ["false", "off"] {
        let sent = config_set_notify_osc_then_wait(true, typed);
        assert!(sent.is_empty(), "{typed}: {sent:?}");
    }
}
