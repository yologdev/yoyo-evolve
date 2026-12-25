use super::*;

// ── resolve_cd_target tests ──

#[test]
fn test_resolve_cd_absolute_path() {
    let tmp = tempfile::TempDir::new().unwrap();
    let current = std::path::Path::new("/somewhere/else");
    let result = resolve_cd_target_with_home(current, tmp.path().to_str().unwrap(), None);
    assert_eq!(result.unwrap(), tmp.path().canonicalize().unwrap());
}

#[test]
fn test_resolve_cd_relative_path() {
    let tmp = tempfile::TempDir::new().unwrap();
    let sub = tmp.path().join("sub");
    std::fs::create_dir(&sub).unwrap();
    let result = resolve_cd_target_with_home(tmp.path(), "sub", None);
    assert_eq!(result.unwrap(), sub.canonicalize().unwrap());
}

#[test]
fn test_resolve_cd_relative_parent() {
    let tmp = tempfile::TempDir::new().unwrap();
    let sub = tmp.path().join("sub");
    std::fs::create_dir(&sub).unwrap();
    // `..` from the subdir resolves (and canonicalizes) back to the tempdir
    let result = resolve_cd_target_with_home(&sub, "..", None);
    assert_eq!(result.unwrap(), tmp.path().canonicalize().unwrap());
}

#[test]
fn test_resolve_cd_tilde_expansion() {
    let tmp = tempfile::TempDir::new().unwrap();
    let current = std::path::Path::new("/somewhere/else");
    // Bare `~` resolves to the provided home
    let result = resolve_cd_target_with_home(current, "~", Some(tmp.path()));
    assert_eq!(result.unwrap(), tmp.path().canonicalize().unwrap());
    // `~/sub` joins under home
    let sub = tmp.path().join("sub");
    std::fs::create_dir(&sub).unwrap();
    let result = resolve_cd_target_with_home(current, "~/sub", Some(tmp.path()));
    assert_eq!(result.unwrap(), sub.canonicalize().unwrap());
}

#[test]
fn test_resolve_cd_tilde_prefix_not_expanded() {
    // A leading `~` that is neither bare `~` nor `~/...` (e.g. `~user`)
    // must NOT be home-expanded — it's a literal path component. This is
    // the near-miss to the tilde-expansion cases above: it proves the
    // expansion stays silent on its innocent neighbor, not just that it
    // fires on `~` and `~/`.
    let tmp = tempfile::TempDir::new().unwrap();
    // Create a directory literally named `~alice` under a known root.
    let literal = tmp.path().join("~alice");
    std::fs::create_dir(&literal).unwrap();
    // Resolve it relative to the temp dir; if `~alice` were wrongly
    // expanded via `home`, the join would target home/alice instead and
    // fail to exist. Pass a bogus home to make an accidental expansion
    // resolve somewhere that does not contain the literal dir.
    let bogus_home = std::path::Path::new("/nonexistent_home_xyz");
    let result = resolve_cd_target_with_home(tmp.path(), "~alice", Some(bogus_home));
    assert_eq!(result.unwrap(), literal.canonicalize().unwrap());
}

#[test]
fn test_resolve_cd_tilde_without_home() {
    let current = std::path::Path::new("/somewhere");
    let err = resolve_cd_target_with_home(current, "~", None).unwrap_err();
    assert!(err.contains("$HOME"), "error should mention $HOME: {err}");
    let err = resolve_cd_target_with_home(current, "~/sub", None).unwrap_err();
    assert!(err.contains("$HOME"), "error should mention $HOME: {err}");
}

#[test]
fn test_resolve_cd_nonexistent_path() {
    let tmp = tempfile::TempDir::new().unwrap();
    let err = resolve_cd_target_with_home(tmp.path(), "no_such_dir_xyz", None).unwrap_err();
    assert!(
        err.contains("no such directory"),
        "error should say 'no such directory': {err}"
    );
}

#[test]
fn test_resolve_cd_target_is_a_file() {
    let tmp = tempfile::TempDir::new().unwrap();
    let file = tmp.path().join("file.txt");
    std::fs::write(&file, "hello").unwrap();
    let err = resolve_cd_target_with_home(tmp.path(), "file.txt", None).unwrap_err();
    assert!(
        err.contains("not a directory"),
        "error should say 'not a directory': {err}"
    );
}

#[test]
fn test_resolve_cd_empty_arg() {
    let tmp = tempfile::TempDir::new().unwrap();
    let err = resolve_cd_target_with_home(tmp.path(), "  ", None).unwrap_err();
    assert!(err.contains("usage"), "error should show usage: {err}");
}

#[test]
fn test_resolve_cd_target_reads_home_env() {
    // The public wrapper only differs by reading $HOME; verify it agrees
    // with the inner variant on a path that needs no expansion.
    let tmp = tempfile::TempDir::new().unwrap();
    let arg = tmp.path().to_str().unwrap();
    assert_eq!(
        resolve_cd_target(std::path::Path::new("/"), arg).unwrap(),
        tmp.path().canonicalize().unwrap()
    );
}

// ── /cd routing tests ──

#[test]
fn test_route_cd() {
    assert_eq!(route_command("/cd"), CommandRoute::Cd);
    assert_eq!(route_command("/cd /tmp"), CommandRoute::Cd);
    assert_eq!(route_command("/cd ~/projects"), CommandRoute::Cd);
    assert_eq!(route_command("/cd .."), CommandRoute::Cd);
}

#[test]
fn test_route_quit() {
    assert_eq!(route_command("/quit"), CommandRoute::Quit);
    assert_eq!(route_command("/exit"), CommandRoute::Quit);
}

#[test]
fn test_route_help() {
    assert_eq!(route_command("/help"), CommandRoute::Help);
    assert_eq!(route_command("/help commands"), CommandRoute::Help);
    assert_eq!(route_command("/help model"), CommandRoute::Help);
}

#[test]
fn test_route_not_a_command() {
    assert_eq!(route_command("hello world"), CommandRoute::NotACommand);
    assert_eq!(route_command(""), CommandRoute::NotACommand);
    assert_eq!(route_command("some text here"), CommandRoute::NotACommand);
}

#[test]
fn test_route_unknown_slash() {
    assert_eq!(route_command("/nonexistent"), CommandRoute::UnknownSlash);
    assert_eq!(route_command("/foobar arg"), CommandRoute::UnknownSlash);
    assert_eq!(route_command("/xyz"), CommandRoute::UnknownSlash);
}

#[test]
fn test_route_info_commands() {
    assert_eq!(route_command("/version"), CommandRoute::Version);
    assert_eq!(route_command("/status"), CommandRoute::Status);
    assert_eq!(route_command("/tokens"), CommandRoute::Tokens);
    assert_eq!(route_command("/cost"), CommandRoute::Cost);
    assert_eq!(route_command("/profile"), CommandRoute::Profile);
}

#[test]
fn test_route_trailing_whitespace() {
    // A stray trailing space on a no-arg exact-match command must still
    // route correctly — users type trailing spaces constantly. Before the
    // trim_end() fix these fell through to route_command_prefix (which has
    // no "status"/"version"/... entry) and returned UnknownSlash.
    assert_eq!(route_command("/status "), CommandRoute::Status);
    assert_eq!(route_command("/version "), CommandRoute::Version);
    assert_eq!(route_command("/doctor  "), CommandRoute::Doctor);
    // Argument-bearing exact matches must also tolerate a trailing space.
    assert_eq!(route_command("/tokens detail "), CommandRoute::Tokens);
    // The `/clear!` force variant must survive trimming.
    assert_eq!(route_command("/clear! "), CommandRoute::ClearForce);
    // A genuine typo + trailing space must STILL be UnknownSlash so the
    // "did you mean" suggestion path fires.
    assert_eq!(route_command("/staus "), CommandRoute::UnknownSlash);
    // A leading space means it isn't a command at all — preserve that.
    assert_eq!(route_command(" /status"), CommandRoute::NotACommand);
    // Prefix commands with args keep working (their args come from
    // split_whitespace, which already ignores trailing spaces).
    assert_eq!(route_command("/grep foo "), CommandRoute::Grep);
}

#[test]
fn test_route_model() {
    assert_eq!(route_command("/model"), CommandRoute::Model);
    assert_eq!(route_command("/model sonnet"), CommandRoute::Model);
    assert_eq!(route_command("/model list"), CommandRoute::Model);
    assert_eq!(route_command("/model info gpt-4o"), CommandRoute::Model);
}

#[test]
fn test_route_provider() {
    assert_eq!(route_command("/provider"), CommandRoute::Provider);
    assert_eq!(route_command("/provider openai"), CommandRoute::Provider);
}

#[test]
fn test_route_think() {
    assert_eq!(route_command("/think"), CommandRoute::Think);
    assert_eq!(route_command("/think high"), CommandRoute::Think);
}

#[test]
fn test_route_clear() {
    assert_eq!(route_command("/clear"), CommandRoute::Clear);
    assert_eq!(route_command("/clear!"), CommandRoute::ClearForce);
}

#[test]
fn test_route_session_commands() {
    assert_eq!(route_command("/save"), CommandRoute::Save);
    assert_eq!(route_command("/save mysession"), CommandRoute::Save);
    assert_eq!(route_command("/load"), CommandRoute::Load);
    assert_eq!(route_command("/resume 2"), CommandRoute::Resume);
    assert_eq!(route_command("/load mysession"), CommandRoute::Load);
    assert_eq!(route_command("/stash"), CommandRoute::Stash);
    assert_eq!(route_command("/stash push"), CommandRoute::Stash);
    assert_eq!(route_command("/fork"), CommandRoute::Fork);
    assert_eq!(route_command("/fork create name"), CommandRoute::Fork);
    assert_eq!(route_command("/checkpoint"), CommandRoute::Checkpoint);
    assert_eq!(route_command("/checkpoint save"), CommandRoute::Checkpoint);
}

#[test]
fn test_route_git_commands() {
    assert_eq!(route_command("/diff"), CommandRoute::Diff);
    assert_eq!(route_command("/diff --staged"), CommandRoute::Diff);
    assert_eq!(route_command("/blame"), CommandRoute::Blame);
    assert_eq!(route_command("/blame src/main.rs"), CommandRoute::Blame);
    assert_eq!(route_command("/undo"), CommandRoute::Undo);
    assert_eq!(route_command("/undo file.rs"), CommandRoute::Undo);
    assert_eq!(route_command("/commit"), CommandRoute::Commit);
    assert_eq!(route_command("/commit fix typo"), CommandRoute::Commit);
    assert_eq!(route_command("/pr"), CommandRoute::Pr);
    assert_eq!(route_command("/pr create"), CommandRoute::Pr);
    assert_eq!(route_command("/git"), CommandRoute::Git);
    assert_eq!(route_command("/git log"), CommandRoute::Git);
}

#[test]
fn test_with_args_routes_to_test_not_unknown() {
    // #745: the completion table advertises `/test [args...]`, but only the
    // bare `/test` was an exact match and route_command_prefix had no arm —
    // so `/test --lib` was reported as an unknown command.
    for input in ["/test --lib", "/test my_test_name", "/test -- --nocapture"] {
        assert_eq!(
            route_command(input),
            CommandRoute::Test,
            "{input} must route to Test, not 404"
        );
    }
    // Bare form is unchanged.
    assert_eq!(route_command("/test"), CommandRoute::Test);
}

#[test]
fn test_route_lint_and_test() {
    assert_eq!(route_command("/test"), CommandRoute::Test);
    assert_eq!(route_command("/lint"), CommandRoute::Lint);
    assert_eq!(route_command("/lint strict"), CommandRoute::Lint);
    assert_eq!(route_command("/lint fix"), CommandRoute::LintFix);
    assert_eq!(route_command("/fix"), CommandRoute::Fix);
}

#[test]
fn test_route_search_and_nav() {
    assert_eq!(route_command("/find"), CommandRoute::Find);
    assert_eq!(route_command("/find main.rs"), CommandRoute::Find);
    assert_eq!(route_command("/grep"), CommandRoute::Grep);
    assert_eq!(route_command("/grep pattern"), CommandRoute::Grep);
    assert_eq!(route_command("/search"), CommandRoute::Search);
    assert_eq!(route_command("/search term"), CommandRoute::Search);
    assert_eq!(route_command("/index"), CommandRoute::Index);
    assert_eq!(route_command("/map"), CommandRoute::Map);
    assert_eq!(route_command("/map src/"), CommandRoute::Map);
    assert_eq!(route_command("/outline"), CommandRoute::Outline);
    assert_eq!(route_command("/outline src/main.rs"), CommandRoute::Outline);
    assert_eq!(route_command("/tree"), CommandRoute::Tree);
    assert_eq!(route_command("/tree src/"), CommandRoute::Tree);
}

#[test]
fn test_route_config_subcommands() {
    assert_eq!(route_command("/config"), CommandRoute::Config);
    assert_eq!(route_command("/config show"), CommandRoute::ConfigShow);
    assert_eq!(route_command("/config show all"), CommandRoute::ConfigShow);
    assert_eq!(route_command("/config edit"), CommandRoute::ConfigEdit);
    assert_eq!(
        route_command("/config edit global"),
        CommandRoute::ConfigEdit
    );
    assert_eq!(
        route_command("/config set model gpt-4o"),
        CommandRoute::ConfigSet
    );
    assert_eq!(route_command("/config get"), CommandRoute::ConfigGet);
    assert_eq!(route_command("/config get model"), CommandRoute::ConfigGet);
}

#[test]
fn test_route_file_commands() {
    assert_eq!(route_command("/add"), CommandRoute::Add);
    assert_eq!(route_command("/add file.rs"), CommandRoute::Add);
    assert_eq!(route_command("/web"), CommandRoute::Web);
    assert_eq!(route_command("/web https://example.com"), CommandRoute::Web);
    assert_eq!(route_command("/apply"), CommandRoute::Apply);
    assert_eq!(route_command("/apply patch.diff"), CommandRoute::Apply);
    assert_eq!(route_command("/copy"), CommandRoute::Copy);
    assert_eq!(route_command("/copy code"), CommandRoute::Copy);
    assert_eq!(route_command("/open"), CommandRoute::Open);
    assert_eq!(route_command("/open file.rs"), CommandRoute::Open);
}

#[test]
fn test_route_refactor_commands() {
    assert_eq!(route_command("/rename"), CommandRoute::Rename);
    assert_eq!(route_command("/rename old new"), CommandRoute::Rename);
    assert_eq!(route_command("/extract"), CommandRoute::Extract);
    assert_eq!(route_command("/extract fn helper"), CommandRoute::Extract);
    assert_eq!(route_command("/move"), CommandRoute::Move);
    assert_eq!(route_command("/move method impl"), CommandRoute::Move);
    assert_eq!(route_command("/refactor"), CommandRoute::Refactor);
    assert_eq!(route_command("/refactor inline"), CommandRoute::Refactor);
}

#[test]
fn test_route_memory_commands() {
    assert_eq!(route_command("/remember"), CommandRoute::Remember);
    assert_eq!(route_command("/remember something"), CommandRoute::Remember);
    assert_eq!(route_command("/memories"), CommandRoute::Memories);
    assert_eq!(route_command("/memories search"), CommandRoute::Memories);
    assert_eq!(route_command("/forget"), CommandRoute::Forget);
    assert_eq!(route_command("/forget 1"), CommandRoute::Forget);
}

#[test]
fn test_route_conversation_commands() {
    assert_eq!(route_command("/extended"), CommandRoute::Extended);
    assert_eq!(
        route_command("/extended prompt here"),
        CommandRoute::Extended
    );
    assert_eq!(route_command("/side"), CommandRoute::Side);
    assert_eq!(route_command("/side question"), CommandRoute::Side);
    assert_eq!(route_command("/quick"), CommandRoute::Quick);
    assert_eq!(route_command("/quick ask"), CommandRoute::Quick);
}

#[test]
fn test_route_misc_commands() {
    assert_eq!(route_command("/run"), CommandRoute::Run);
    assert_eq!(route_command("/run ls -la"), CommandRoute::Run);
    assert_eq!(route_command("!ls"), CommandRoute::Run);
    assert_eq!(route_command("!echo hello"), CommandRoute::Run);
    assert_eq!(route_command("/update"), CommandRoute::Update);
    assert_eq!(route_command("/doctor"), CommandRoute::Doctor);
    assert_eq!(route_command("/health"), CommandRoute::Health);
    assert_eq!(route_command("/compact"), CommandRoute::Compact);
    assert_eq!(route_command("/compact 5"), CommandRoute::Compact);
    assert_eq!(route_command("/compact all"), CommandRoute::Compact);
    assert_eq!(route_command("/retry"), CommandRoute::Retry);
    assert_eq!(route_command("/explain"), CommandRoute::Explain);
    assert_eq!(route_command("/explain function"), CommandRoute::Explain);
}

#[test]
fn test_route_workflow_commands() {
    assert_eq!(route_command("/watch"), CommandRoute::Watch);
    assert_eq!(route_command("/watch set cargo test"), CommandRoute::Watch);
    assert_eq!(route_command("/loop"), CommandRoute::Loop);
    assert_eq!(route_command("/loop 5 do stuff"), CommandRoute::Loop);
    assert_eq!(route_command("/spawn"), CommandRoute::Spawn);
    assert_eq!(route_command("/spawn task here"), CommandRoute::Spawn);
    assert_eq!(route_command("/todo"), CommandRoute::Todo);
    assert_eq!(route_command("/todo add task"), CommandRoute::Todo);
    assert_eq!(route_command("/bg"), CommandRoute::Bg);
    assert_eq!(route_command("/bg list"), CommandRoute::Bg);
    assert_eq!(route_command("/goal"), CommandRoute::Goal);
    assert_eq!(route_command("/goal set something"), CommandRoute::Goal);
    assert_eq!(route_command("/plan"), CommandRoute::Plan);
    assert_eq!(route_command("/plan create"), CommandRoute::Plan);
    assert_eq!(route_command("/skill"), CommandRoute::Skill);
    assert_eq!(route_command("/skill list"), CommandRoute::Skill);
}

#[test]
fn test_route_display_commands() {
    assert_eq!(route_command("/changelog"), CommandRoute::Changelog);
    assert_eq!(route_command("/changelog 5"), CommandRoute::Changelog);
    assert_eq!(route_command("/evolution"), CommandRoute::Evolution);
    assert_eq!(route_command("/evolution 3"), CommandRoute::Evolution);
    assert_eq!(route_command("/history"), CommandRoute::History);
    assert_eq!(route_command("/history detail"), CommandRoute::History);
    assert_eq!(route_command("/marks"), CommandRoute::Marks);
    assert_eq!(route_command("/changes"), CommandRoute::Changes);
    assert_eq!(route_command("/changes summary"), CommandRoute::Changes);
    assert_eq!(route_command("/export"), CommandRoute::Export);
    assert_eq!(route_command("/export output.md"), CommandRoute::Export);
}

#[test]
fn test_route_navigation_marks() {
    assert_eq!(route_command("/mark"), CommandRoute::Mark);
    assert_eq!(route_command("/mark name"), CommandRoute::Mark);
    assert_eq!(route_command("/jump"), CommandRoute::Jump);
    assert_eq!(route_command("/jump name"), CommandRoute::Jump);
}

#[test]
fn test_route_bang_prefix_not_bare() {
    // Bare `!` is not a command
    assert_eq!(route_command("!"), CommandRoute::NotACommand);
}

#[test]
fn test_route_remaining_commands() {
    assert_eq!(route_command("/hooks"), CommandRoute::Hooks);
    assert_eq!(route_command("/permissions"), CommandRoute::Permissions);
    assert_eq!(route_command("/teach"), CommandRoute::Teach);
    assert_eq!(route_command("/teach on"), CommandRoute::Teach);
    assert_eq!(route_command("/architect"), CommandRoute::Architect);
    assert_eq!(route_command("/architect on"), CommandRoute::Architect);
    assert_eq!(route_command("/mcp"), CommandRoute::Mcp);
    assert_eq!(route_command("/mcp list"), CommandRoute::Mcp);
    assert_eq!(route_command("/ast"), CommandRoute::Ast);
    assert_eq!(route_command("/ast pattern"), CommandRoute::Ast);
    assert_eq!(route_command("/context"), CommandRoute::Context);
    assert_eq!(route_command("/context show"), CommandRoute::Context);
    assert_eq!(route_command("/init"), CommandRoute::Init);
    assert_eq!(route_command("/docs"), CommandRoute::Docs);
    assert_eq!(route_command("/docs search"), CommandRoute::Docs);
    assert_eq!(route_command("/review"), CommandRoute::Review);
    assert_eq!(route_command("/review main"), CommandRoute::Review);
}

// --- New tests: edge cases and expanded coverage ---

#[test]
fn test_route_case_sensitive() {
    // Commands are case-sensitive — uppercase variants should not match
    assert_eq!(route_command("/HELP"), CommandRoute::UnknownSlash);
    assert_eq!(route_command("/Help"), CommandRoute::UnknownSlash);
    assert_eq!(route_command("/QUIT"), CommandRoute::UnknownSlash);
    assert_eq!(route_command("/Quit"), CommandRoute::UnknownSlash);
    assert_eq!(route_command("/VERSION"), CommandRoute::UnknownSlash);
    assert_eq!(route_command("/Model"), CommandRoute::UnknownSlash);
    assert_eq!(route_command("/DIFF"), CommandRoute::UnknownSlash);
}

#[test]
fn test_route_empty_and_whitespace_inputs() {
    // Empty string is not a command
    assert_eq!(route_command(""), CommandRoute::NotACommand);
    // Whitespace-only is not a command
    assert_eq!(route_command("   "), CommandRoute::NotACommand);
    assert_eq!(route_command("\t"), CommandRoute::NotACommand);
    // Bare slash routes through prefix path — no command after /
    assert_eq!(route_command("/"), CommandRoute::UnknownSlash);
}

#[test]
fn test_route_trailing_whitespace_exact_match() {
    // Trailing whitespace is now trimmed before exact-matching, so no-arg
    // exact-match commands route correctly even with a stray trailing space
    // (previously these fell through to the prefix table and became
    // UnknownSlash — a bug users hit constantly).
    assert_eq!(route_command("/quit "), CommandRoute::Quit);
    assert_eq!(route_command("/version "), CommandRoute::Version);
    assert_eq!(route_command("/cost "), CommandRoute::Cost);
    // Commands that ARE in the prefix table still route correctly with trailing space.
    assert_eq!(route_command("/diff "), CommandRoute::Diff);
    assert_eq!(route_command("/model "), CommandRoute::Model);
    assert_eq!(route_command("/grep "), CommandRoute::Grep);
}

#[test]
fn test_route_leading_whitespace_not_command() {
    // Leading whitespace means it doesn't start with '/' or '!'
    assert_eq!(route_command(" /help"), CommandRoute::NotACommand);
    assert_eq!(route_command("  /quit"), CommandRoute::NotACommand);
    assert_eq!(route_command(" !ls"), CommandRoute::NotACommand);
}

#[test]
fn test_route_map_vs_mark_vs_marks_no_collision() {
    // /map, /mark, /marks are distinct commands — ensure no prefix collision
    assert_eq!(route_command("/map"), CommandRoute::Map);
    assert_eq!(route_command("/map src/"), CommandRoute::Map);
    assert_eq!(route_command("/mark"), CommandRoute::Mark);
    assert_eq!(route_command("/mark checkpoint1"), CommandRoute::Mark);
    assert_eq!(route_command("/marks"), CommandRoute::Marks);
}

#[test]
fn test_route_find_vs_fix_vs_fork_no_collision() {
    // /find, /fix, /fork are distinct first-words — no prefix confusion
    assert_eq!(route_command("/find"), CommandRoute::Find);
    assert_eq!(route_command("/find file.rs"), CommandRoute::Find);
    assert_eq!(route_command("/fix"), CommandRoute::Fix);
    assert_eq!(route_command("/fork"), CommandRoute::Fork);
    assert_eq!(route_command("/fork create mybranch"), CommandRoute::Fork);
}

#[test]
fn test_route_bang_prefix_variations() {
    // `!cmd` routes to Run
    assert_eq!(route_command("!ls"), CommandRoute::Run);
    assert_eq!(route_command("!echo hello world"), CommandRoute::Run);
    assert_eq!(route_command("!cat /etc/hosts"), CommandRoute::Run);
    // Bare `!` is NOT a command (len == 1)
    assert_eq!(route_command("!"), CommandRoute::NotACommand);
    // `!!` is a valid bang command (len > 1)
    assert_eq!(route_command("!!"), CommandRoute::Run);
}

#[test]
fn test_route_lint_fix_exact_vs_prefix() {
    // "/lint fix" is an exact match in route_command's first arm
    assert_eq!(route_command("/lint fix"), CommandRoute::LintFix);
    // "/lint" alone falls to prefix routing -> Lint
    assert_eq!(route_command("/lint"), CommandRoute::Lint);
    // "/lint strict" falls to prefix routing -> Lint (not LintFix)
    assert_eq!(route_command("/lint strict"), CommandRoute::Lint);
    // "/lint fixme" — first word is "lint", not exact "lint fix"
    assert_eq!(route_command("/lint fixme"), CommandRoute::Lint);
    // "/lint fix --all" — starts with "lint fix" in prefix check
    // This goes through prefix routing since no exact match for "/lint fix --all"
    assert_eq!(route_command("/lint fix --all"), CommandRoute::Lint);
}

#[test]
fn test_route_config_subcommand_priority() {
    // Config subcommand routing has specific ordering:
    // /config show must match before /config set
    assert_eq!(route_command("/config show"), CommandRoute::ConfigShow);
    assert_eq!(route_command("/config show all"), CommandRoute::ConfigShow);
    assert_eq!(route_command("/config set"), CommandRoute::ConfigSet);
    assert_eq!(
        route_command("/config set key val"),
        CommandRoute::ConfigSet
    );
    assert_eq!(route_command("/config edit"), CommandRoute::ConfigEdit);
    assert_eq!(
        route_command("/config edit global"),
        CommandRoute::ConfigEdit
    );
    assert_eq!(route_command("/config get"), CommandRoute::ConfigGet);
    assert_eq!(route_command("/config get key"), CommandRoute::ConfigGet);
    // /config alone (no subcommand) is an exact match -> Config
    assert_eq!(route_command("/config"), CommandRoute::Config);
    // /config with unknown subcommand: "config" is not in prefix table,
    // so it falls through to UnknownSlash
    assert_eq!(route_command("/config unknown"), CommandRoute::UnknownSlash);
}

#[test]
fn test_route_unknown_slash_various() {
    // Various unknown slash commands
    assert_eq!(route_command("/banana"), CommandRoute::UnknownSlash);
    assert_eq!(route_command("/testing123"), CommandRoute::UnknownSlash);
    assert_eq!(route_command("/hello world"), CommandRoute::UnknownSlash);
    assert_eq!(route_command("/x"), CommandRoute::UnknownSlash);
    assert_eq!(
        route_command("/superlongcommandthatdoesnotexist"),
        CommandRoute::UnknownSlash
    );
}

#[test]
fn test_route_not_a_command_various() {
    // Regular text is not a command
    assert_eq!(route_command("help"), CommandRoute::NotACommand);
    assert_eq!(route_command("quit"), CommandRoute::NotACommand);
    assert_eq!(
        route_command("please run my tests"),
        CommandRoute::NotACommand
    );
    // Numbers, symbols (non-/ non-!) are not commands
    assert_eq!(route_command("42"), CommandRoute::NotACommand);
    assert_eq!(route_command("#comment"), CommandRoute::NotACommand);
    assert_eq!(route_command("@mention"), CommandRoute::NotACommand);
}

#[test]
fn test_route_revisit_and_skill() {
    assert_eq!(route_command("/revisit"), CommandRoute::Revisit);
    assert_eq!(route_command("/revisit scan"), CommandRoute::Revisit);
    assert_eq!(route_command("/skill"), CommandRoute::Skill);
    assert_eq!(route_command("/skill list"), CommandRoute::Skill);
    assert_eq!(route_command("/skill show myskill"), CommandRoute::Skill);
}

#[test]
fn test_route_goal_and_plan() {
    assert_eq!(route_command("/goal"), CommandRoute::Goal);
    assert_eq!(
        route_command("/goal set build better tests"),
        CommandRoute::Goal
    );
    assert_eq!(route_command("/goal clear"), CommandRoute::Goal);
    assert_eq!(route_command("/plan"), CommandRoute::Plan);
    assert_eq!(route_command("/plan create"), CommandRoute::Plan);
    assert_eq!(route_command("/plan show"), CommandRoute::Plan);
}

#[test]
fn test_route_spawn_and_bg() {
    assert_eq!(route_command("/spawn"), CommandRoute::Spawn);
    assert_eq!(
        route_command("/spawn run all the tests"),
        CommandRoute::Spawn
    );
    assert_eq!(route_command("/bg"), CommandRoute::Bg);
    assert_eq!(route_command("/bg list"), CommandRoute::Bg);
    assert_eq!(route_command("/bg kill 1"), CommandRoute::Bg);
}

#[test]
fn test_route_read() {
    assert_eq!(route_command("/read"), CommandRoute::Read);
    assert_eq!(route_command("/read on"), CommandRoute::Read);
    assert_eq!(route_command("/read off"), CommandRoute::Read);
}

#[test]
fn test_route_slash_only() {
    // A bare "/" has no command after it — splits to empty, falls to UnknownSlash
    assert_eq!(route_command("/"), CommandRoute::UnknownSlash);
}

#[test]
fn test_route_exact_match_trumps_prefix_for_single_word() {
    // These commands have exact matches in the first match arm AND prefix
    // matches in route_command_prefix. The exact match should win for bare forms.
    assert_eq!(route_command("/quit"), CommandRoute::Quit);
    assert_eq!(route_command("/version"), CommandRoute::Version);
    assert_eq!(route_command("/status"), CommandRoute::Status);
    assert_eq!(route_command("/tokens"), CommandRoute::Tokens);
    assert_eq!(route_command("/cost"), CommandRoute::Cost);
    assert_eq!(route_command("/profile"), CommandRoute::Profile);
    assert_eq!(route_command("/clear"), CommandRoute::Clear);
    assert_eq!(route_command("/clear!"), CommandRoute::ClearForce);
    assert_eq!(route_command("/health"), CommandRoute::Health);
    assert_eq!(route_command("/doctor"), CommandRoute::Doctor);
    assert_eq!(route_command("/test"), CommandRoute::Test);
    assert_eq!(route_command("/fix"), CommandRoute::Fix);
    assert_eq!(route_command("/marks"), CommandRoute::Marks);
    assert_eq!(route_command("/hooks"), CommandRoute::Hooks);
    assert_eq!(route_command("/permissions"), CommandRoute::Permissions);
    assert_eq!(route_command("/init"), CommandRoute::Init);
    assert_eq!(route_command("/index"), CommandRoute::Index);
    assert_eq!(route_command("/retry"), CommandRoute::Retry);
    assert_eq!(route_command("/run"), CommandRoute::Run);
    assert_eq!(route_command("/update"), CommandRoute::Update);
    assert_eq!(route_command("/docs"), CommandRoute::Docs);
    assert_eq!(route_command("/find"), CommandRoute::Find);
    assert_eq!(route_command("/grep"), CommandRoute::Grep);
    assert_eq!(route_command("/search"), CommandRoute::Search);
}

#[test]
fn test_route_all_prefix_commands_with_args() {
    // Verify every prefix-routed command correctly routes when given arguments
    let cases: Vec<(&str, CommandRoute)> = vec![
        ("/changelog 10", CommandRoute::Changelog),
        ("/evolution latest", CommandRoute::Evolution),
        ("/model switch opus", CommandRoute::Model),
        ("/provider anthropic", CommandRoute::Provider),
        ("/think medium", CommandRoute::Think),
        ("/save my_session.json", CommandRoute::Save),
        ("/load prev.json", CommandRoute::Load),
        ("/stash pop", CommandRoute::Stash),
        ("/fork delete old", CommandRoute::Fork),
        ("/checkpoint restore cp1", CommandRoute::Checkpoint),
        ("/diff HEAD~3", CommandRoute::Diff),
        ("/blame src/dispatch.rs", CommandRoute::Blame),
        ("/undo src/main.rs", CommandRoute::Undo),
        ("/history detail 5", CommandRoute::History),
        ("/search pattern here", CommandRoute::Search),
        ("/changes json", CommandRoute::Changes),
        ("/export report.md", CommandRoute::Export),
        ("/mark milestone-1", CommandRoute::Mark),
        ("/jump milestone-1", CommandRoute::Jump),
        ("/commit initial commit", CommandRoute::Commit),
        ("/context files", CommandRoute::Context),
        ("/add src/lib.rs", CommandRoute::Add),
        ("/docs api", CommandRoute::Docs),
        ("/find *.toml", CommandRoute::Find),
        ("/grep TODO", CommandRoute::Grep),
        ("/rename old_fn new_fn", CommandRoute::Rename),
        ("/extract fn my_helper", CommandRoute::Extract),
        ("/move method to_impl", CommandRoute::Move),
        ("/refactor inline var", CommandRoute::Refactor),
        ("/remember this is important", CommandRoute::Remember),
        ("/memories list", CommandRoute::Memories),
        ("/forget 3", CommandRoute::Forget),
        ("/map src/tools.rs", CommandRoute::Map),
        ("/outline src/main.rs", CommandRoute::Outline),
        ("/tree docs/", CommandRoute::Tree),
        ("/web https://example.com", CommandRoute::Web),
        ("/open src/main.rs", CommandRoute::Open),
        ("/copy code", CommandRoute::Copy),
        ("/watch set cargo test", CommandRoute::Watch),
        ("/loop 3 do something", CommandRoute::Loop),
        ("/todo add fix tests", CommandRoute::Todo),
        ("/teach on", CommandRoute::Teach),
        ("/architect on", CommandRoute::Architect),
        ("/mcp status", CommandRoute::Mcp),
        ("/compact 10", CommandRoute::Compact),
        ("/ast pattern here", CommandRoute::Ast),
        ("/apply patch.diff", CommandRoute::Apply),
        ("/bg status 1", CommandRoute::Bg),
        ("/run echo hi", CommandRoute::Run),
        ("/pr create", CommandRoute::Pr),
        ("/git status", CommandRoute::Git),
        ("/goal set ship v1", CommandRoute::Goal),
        ("/spawn do task", CommandRoute::Spawn),
        ("/review main", CommandRoute::Review),
        ("/revisit scan", CommandRoute::Revisit),
        ("/skill show core", CommandRoute::Skill),
        ("/explain this function", CommandRoute::Explain),
        ("/plan next steps", CommandRoute::Plan),
        ("/extended long prompt", CommandRoute::Extended),
        ("/side quick question", CommandRoute::Side),
        ("/quick check this", CommandRoute::Quick),
        ("/tips", CommandRoute::Tips),
    ];
    for (input, expected) in cases {
        assert_eq!(
            route_command(input),
            expected,
            "Failed for input: {input:?}"
        );
    }
}

#[test]
fn test_route_commands_with_multiple_spaces() {
    // Commands with extra spaces between command and args
    // split_whitespace handles multiple spaces gracefully
    assert_eq!(route_command("/add   file.rs"), CommandRoute::Add);
    assert_eq!(route_command("/grep   pattern"), CommandRoute::Grep);
    assert_eq!(route_command("/model   sonnet"), CommandRoute::Model);
}

#[test]
fn test_route_help_with_various_args() {
    // /help routes through prefix matching (starts_with("help"))
    assert_eq!(route_command("/help"), CommandRoute::Help);
    assert_eq!(route_command("/help commands"), CommandRoute::Help);
    assert_eq!(route_command("/help model"), CommandRoute::Help);
    assert_eq!(route_command("/help config"), CommandRoute::Help);
    assert_eq!(route_command("/help nonexistent"), CommandRoute::Help);
}

#[test]
fn test_route_debug_format() {
    // CommandRoute derives Debug — verify it's usable (compile-time + runtime)
    let route = route_command("/help");
    let debug_str = format!("{:?}", route);
    assert_eq!(debug_str, "Help");

    let route = route_command("/nonexistent");
    let debug_str = format!("{:?}", route);
    assert_eq!(debug_str, "UnknownSlash");

    let route = route_command("plain text");
    let debug_str = format!("{:?}", route);
    assert_eq!(debug_str, "NotACommand");
}

#[test]
fn test_command_result_debug_format() {
    // CommandResult derives Debug — verify variants are formattable
    let cr = CommandResult::Continue;
    assert!(format!("{:?}", cr).contains("Continue"));

    let cr = CommandResult::Quit;
    assert!(format!("{:?}", cr).contains("Quit"));

    let cr = CommandResult::SendToAgent("test prompt".to_string());
    let debug = format!("{:?}", cr);
    assert!(debug.contains("SendToAgent"));
    assert!(debug.contains("test prompt"));

    let cr = CommandResult::NotACommand;
    assert!(format!("{:?}", cr).contains("NotACommand"));
}

#[test]
fn test_route_exhaustive_exact_matches() {
    // Verify every exact-match branch in route_command's first match arm
    // maps to the correct variant (completeness check)
    let exact_matches: Vec<(&str, CommandRoute)> = vec![
        ("/quit", CommandRoute::Quit),
        ("/exit", CommandRoute::Quit),
        ("/version", CommandRoute::Version),
        ("/status", CommandRoute::Status),
        ("/tokens", CommandRoute::Tokens),
        ("/cost", CommandRoute::Cost),
        ("/profile", CommandRoute::Profile),
        ("/clear", CommandRoute::Clear),
        ("/clear!", CommandRoute::ClearForce),
        ("/model", CommandRoute::Model),
        ("/provider", CommandRoute::Provider),
        ("/think", CommandRoute::Think),
        ("/health", CommandRoute::Health),
        ("/doctor", CommandRoute::Doctor),
        ("/agents", CommandRoute::Agents),
        ("/test", CommandRoute::Test),
        ("/lint fix", CommandRoute::LintFix),
        ("/fix", CommandRoute::Fix),
        ("/marks", CommandRoute::Marks),
        ("/config", CommandRoute::Config),
        ("/hooks", CommandRoute::Hooks),
        ("/permissions", CommandRoute::Permissions),
        ("/init", CommandRoute::Init),
        ("/index", CommandRoute::Index),
        ("/retry", CommandRoute::Retry),
        ("/run", CommandRoute::Run),
        ("/update", CommandRoute::Update),
        ("/docs", CommandRoute::Docs),
        ("/find", CommandRoute::Find),
        ("/grep", CommandRoute::Grep),
        ("/search", CommandRoute::Search),
        ("/tips", CommandRoute::Tips),
        ("/read", CommandRoute::Read),
    ];
    for (input, expected) in exact_matches {
        assert_eq!(
            route_command(input),
            expected,
            "Exact match failed for: {input:?}"
        );
    }
}

// ── effective_cwd tests (Day 153 round-12 experiment, h1) ──

#[test]
fn test_effective_cwd_prefers_live_over_startup() {
    // `/cd` mutates the process cwd, but DispatchContext.cwd is a `&str`
    // captured once at REPL start and never written back. Views that report
    // "cwd" must read the live value, or they truthfully report the wrong
    // object: the directory the session STARTED in, long after /cd left it.
    let live = std::path::PathBuf::from("/tmp/after-cd");
    assert_eq!(
        effective_cwd("/home/user/original", Some(live)),
        "/tmp/after-cd"
    );
}

#[test]
fn test_effective_cwd_falls_back_to_startup_when_live_unavailable() {
    // A deleted or unreadable cwd makes current_dir() fail. Reporting the
    // startup path is better than reporting nothing — but it is only
    // correct as a FALLBACK, never as the primary source.
    assert_eq!(
        effective_cwd("/home/user/original", None),
        "/home/user/original"
    );
}

#[test]
fn test_effective_cwd_agrees_with_startup_when_no_cd_happened() {
    // The overwhelmingly common case: no /cd this session, so the live
    // value equals the captured one and nothing observable changes.
    let same = std::path::PathBuf::from("/home/user/original");
    assert_eq!(
        effective_cwd("/home/user/original", Some(same)),
        "/home/user/original"
    );
}

#[test]
fn test_route_effort() {
    assert_eq!(route_command("/effort"), CommandRoute::Effort);
    assert_eq!(route_command("/effort low"), CommandRoute::Effort);
    assert_eq!(route_command("/effort high"), CommandRoute::Effort);
    assert_eq!(route_command("/effort medium"), CommandRoute::Effort);
}

/// #1261: `/doctor`'s Agents row points at `/agents` in the REPL, so the
/// command must route and must not be reported as unknown.
#[test]
fn agents_routes_in_the_repl_and_is_not_unknown() {
    assert_eq!(route_command("/agents"), CommandRoute::Agents);
    assert_eq!(route_command("/agents "), CommandRoute::Agents);
    assert!(!crate::commands::is_unknown_command("/agents"));
    assert!(crate::commands::KNOWN_COMMANDS.contains(&"/agents"));
}

// ── #1390: /model prints the thinking clamp note ──

fn clamp_test_config(provider: &str, model: &str, thinking: ThinkingLevel) -> AgentConfig {
    AgentConfig {
        model: model.to_string(),
        api_key: "test-key".to_string(),
        provider: provider.to_string(),
        base_url: None,
        skills: yoagent::skills::SkillSet::empty(),
        system_prompt: "Test.".to_string(),
        thinking,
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
    }
}

#[test]
fn model_switch_door_prints_the_thinking_clamp_note() {
    // The #1390 specimen: `--model claude-opus-4-7 --thinking xhigh`, then
    // `/model claude-opus-4-6`, which accepts max but not xhigh.
    let mut cfg = clamp_test_config("anthropic", "claude-opus-4-7", ThinkingLevel::XHigh);
    let mut agent = cfg.build_agent();
    let notes = switch_model("claude-opus-4-6", &mut cfg, &mut agent);
    assert_eq!(cfg.model, "claude-opus-4-6");
    assert_eq!(
        notes,
        vec![
            "thinking: xhigh asked; sent as high (claude-opus-4-6 accepts max but not xhigh)"
                .to_string()
        ]
    );
    // Back to a model that takes xhigh: sent as asked, so silent.
    assert!(switch_model("claude-opus-4-7", &mut cfg, &mut agent).is_empty());
    // Near-misses: max IS accepted by 4.6; high is never clamped.
    for level in [ThinkingLevel::Max, ThinkingLevel::High] {
        let mut cfg = clamp_test_config("anthropic", "claude-opus-4-7", level);
        let mut agent = cfg.build_agent();
        let notes = switch_model("claude-opus-4-6", &mut cfg, &mut agent);
        assert!(notes.is_empty(), "{level:?}: {notes:?}");
    }
    // #1398: a custom (local) endpoint sends no reasoning field at all.
    let mut cfg = clamp_test_config("custom", "qwen/qwen4-coder", ThinkingLevel::Max);
    let mut agent = cfg.build_agent();
    assert_eq!(
        switch_model("qwen/qwen4-coder-mini", &mut cfg, &mut agent),
        vec![
            "thinking: max asked; this provider arm (custom) sends no reasoning \
             field, so the model's default applies"
                .to_string()
        ]
    );
    // Nothing asked (Off is the default) on OpenRouter: the "off asked"
    // note must not appear at a door that never saw a request.
    let mut cfg = clamp_test_config("openrouter", "openai/gpt-5.5", ThinkingLevel::Off);
    let mut agent = cfg.build_agent();
    assert!(switch_model("anthropic/claude-sonnet-5.5", &mut cfg, &mut agent).is_empty());
}

/// #1396: drive one REPL line through the real `dispatch_command` from a
/// config at `start`, then `/provider openrouter`, on a fresh thread (the
/// was-asked bit is thread-local in a test binary). Returns that switch's
/// notes and whether the line recorded an ask.
fn notes_after_line_then_openrouter(
    start: ThinkingLevel,
    line: &'static str,
) -> (Vec<String>, bool) {
    std::thread::spawn(move || {
        let mut cfg = clamp_test_config("anthropic", "claude-opus-5-5", start);
        let mut agent = cfg.build_agent();
        let mut session_total = Usage::default();
        let session_changes = SessionChanges::new();
        let mut turn_history = TurnHistory::new();
        let bg_tracker = commands::BackgroundJobTracker::new();
        let spawn_tracker = commands::SpawnTracker::new();
        let mut undo_context = None;
        let mut last_input = None;
        let mut last_error = None;
        let mut last_error_tool = None;
        let mut bookmarks = commands::Bookmarks::new();
        let mut checkpoint_store = commands::CheckpointStore::new();
        let mut ctx = DispatchContext {
            input: line,
            agent: &mut agent,
            agent_config: &mut cfg,
            session_total: &mut session_total,
            session_changes: &session_changes,
            turn_history: &mut turn_history,
            bg_tracker: &bg_tracker,
            spawn_tracker: &spawn_tracker,
            undo_context: &mut undo_context,
            last_input: &mut last_input,
            last_error: &mut last_error,
            last_error_tool: &mut last_error_tool,
            bookmarks: &mut bookmarks,
            checkpoint_store: &mut checkpoint_store,
            session_start: Instant::now(),
            turn_count: 0,
            cwd: ".",
            mcp_cli_servers: &[],
            mcp_server_configs: &[],
            mcp_count: 0,
            openapi_count: 0,
        };
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let result = rt.block_on(dispatch_command(&mut ctx));
        assert!(matches!(result, CommandResult::Continue), "{line}");
        let asked = crate::thinking_clamp::thinking_was_asked();
        let notes = commands::handle_provider_switch("openrouter", &mut cfg, &mut agent);
        (notes, asked)
    })
    .join()
    .unwrap()
}

#[test]
fn think_door_records_the_ask_so_openrouter_says_off_asked() {
    // The #1396 specimen: start on anthropic with nothing asked, `/think off`
    // (equal to the default, so the "already set" branch), then
    // `/provider openrouter`: exactly the note startup prints for
    // `--thinking off --provider openrouter`, once.
    let off_note = "thinking: off asked; OpenRouter gets no reasoning field, \
                    so the model's default applies"
        .to_string();
    let off = ThinkingLevel::Off;
    assert_eq!(
        notes_after_line_then_openrouter(off, "/think off"),
        (vec![off_note.clone()], true)
    );
    // The level-changing branch (high -> off), with the `none` spelling.
    assert_eq!(
        notes_after_line_then_openrouter(ThinkingLevel::High, "/think none"),
        (vec![off_note], true)
    );
    // Near-misses: an unknown word falls back to medium with a warning and
    // records nothing (asserted on the bit, since medium prints no note
    // either way); a bare `/think` (show) asks nothing, and the switch from
    // the nothing-asked default stays silent.
    assert_eq!(
        notes_after_line_then_openrouter(off, "/think bogus"),
        (vec![], false)
    );
    assert_eq!(
        notes_after_line_then_openrouter(off, "/think"),
        (vec![], false)
    );
}
