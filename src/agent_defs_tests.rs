//! Tests for `agent_defs.rs` (#1250 milestone 1). Every directory is a
//! tempdir; the real home is never read.

use super::*;

fn p(s: &str) -> PathBuf {
    PathBuf::from(s)
}

/// Anthropic with a main model whose id contains `sonnet` (not a real id:
/// the row must show it back, so no yoagent id is typed in a pin).
fn models() -> RunModels {
    RunModels {
        provider: "anthropic".into(),
        main_model: "claude-sonnet-main-test".into(),
        sub_agent_model: Some("sub-model-test".into()),
    }
}

/// The older tests' two-state trust input: a flag or the store trusts the
/// project, or nothing does and nothing would be asked (#1259 added `WillAsk`).
fn two_state(trusted: bool) -> ListingTrust {
    if trusted {
        ListingTrust::Trusted
    } else {
        ListingTrust::Untrusted
    }
}

fn render_agent(def: &AgentDef, models: &RunModels, trusted: bool) -> String {
    super::render_agent(def, models, two_state(trusted))
}

fn render_agents_listing(d: &Discovery, models: &RunModels, trusted: bool) -> String {
    super::render_agents_listing(d, models, two_state(trusted))
}

fn parse(text: &str) -> Result<AgentDef, String> {
    parse_agent_file(text, &p("/x/a.md"), AgentScope::Project)
}

#[test]
fn tools_as_comma_string_and_as_yaml_list_parse_the_same() {
    let as_string = parse(
        "---\nname: reviewer\ndescription: Reviews code\ntools: Read, Grep ,Glob\n---\nBody\n",
    )
    .unwrap();
    let as_list = parse(
        "---\nname: reviewer\ndescription: Reviews code\ntools: [Read, Grep, Glob]\n---\nBody\n",
    )
    .unwrap();
    let want = Some(vec!["Read".to_string(), "Grep".into(), "Glob".into()]);
    assert_eq!(as_string.tools, want);
    assert_eq!(as_list.tools, want);
    let block_list = parse(
        "---\nname: r\ndescription: d\ndisallowedTools:\n  - Bash\n  - Write\nmodel: sonnet\nmaxTurns: 7\n---\n",
    )
    .unwrap();
    assert_eq!(
        block_list.disallowed_tools,
        Some(vec!["Bash".to_string(), "Write".into()])
    );
    assert_eq!(block_list.model.as_deref(), Some("sonnet"));
    assert_eq!(block_list.max_turns, Some(7));
    assert_eq!(block_list.tools, None);
}

#[test]
fn max_turns_near_misses_that_must_load() {
    // The smallest positive cap, and a large one honoured as written: the
    // user wrote the file deliberately, so yoyo does not clamp it.
    for (text, want) in [("1", 1), ("100000", 100_000)] {
        let def = parse(&format!(
            "---\nname: a\ndescription: d\nmaxTurns: {text}\n---\n"
        ))
        .unwrap();
        assert_eq!(def.max_turns, Some(want), "maxTurns: {text}");
    }
    // Omitted and explicit null both mean "no cap of its own".
    assert_eq!(
        parse("---\nname: a\ndescription: d\n---\n")
            .unwrap()
            .max_turns,
        None
    );
    assert_eq!(
        parse("---\nname: a\ndescription: d\nmaxTurns: null\n---\n")
            .unwrap()
            .max_turns,
        None
    );
}

#[test]
fn every_skip_reason_has_its_own_row() {
    let rows: &[(&str, &str)] = &[
        ("name: a\n", "first line is not `---` (no YAML frontmatter)"),
        ("", "first line is not `---` (no YAML frontmatter)"),
        (
            "---\nname: a\ndescription: d\n",
            "frontmatter is not closed (no second `---` line)",
        ),
        ("---\ndescription: d\n---\n", "no `name`"),
        ("---\nname: \"\"\ndescription: d\n---\n", "`name` is empty"),
        (
            "---\nname: \"   \"\ndescription: d\n---\n",
            "`name` is empty",
        ),
        (
            "---\nname: \"-x\"\ndescription: d\n---\n",
            "`name` \"-x\" starts with `-`",
        ),
        (
            "---\nname: \"a:b\"\ndescription: d\n---\n",
            "`name` \"a:b\" contains `:`, which Claude Code reserves for plugin agents",
        ),
        ("---\nname: a\n---\n", "`name` \"a\" has no `description`"),
        (
            "---\nname: a\ndescription: \"\"\n---\n",
            "`name` \"a\" has no `description`",
        ),
        (
            "---\nname: 5\ndescription: d\n---\n",
            "`name` must be a string",
        ),
        (
            "---\nname: a\ndescription: d\ntools: 3\n---\n",
            "`tools` must be a comma-separated string or a list",
        ),
        (
            "---\nname: a\ndescription: d\nmaxTurns: -1\n---\n",
            "`maxTurns` -1 is not a positive whole number",
        ),
        // 0 would be a cap of no turns at all; it must skip, never fall
        // back to the child default of 25 (#1250 milestone 3).
        (
            "---\nname: a\ndescription: d\nmaxTurns: 0\n---\n",
            "`maxTurns` 0 is not a positive whole number",
        ),
        (
            "---\nname: a\ndescription: d\nmaxTurns: 2.5\n---\n",
            "`maxTurns` 2.5 is not a positive whole number",
        ),
        (
            "---\nname: a\ndescription: d\nmaxTurns: \"three\"\n---\n",
            "`maxTurns` must be a whole number",
        ),
        (
            "---\nname: a\ndescription: d\nmaxTurns: \"3\"\n---\n",
            "`maxTurns` must be a whole number",
        ),
        (
            "---\n- just\n- a list\n---\n",
            "frontmatter is not a `key: value` mapping",
        ),
    ];
    for (text, want) in rows {
        assert_eq!(parse(text).unwrap_err(), *want, "input: {text:?}");
    }
    let long = format!("---\nname: {}\ndescription: d\n---\n", "n".repeat(257));
    assert_eq!(
        parse(&long).unwrap_err(),
        "`name` is 257 characters (the limit is 256)"
    );
    // Near-miss that must pass: exactly 256 characters.
    let ok = format!("---\nname: {}\ndescription: d\n---\n", "n".repeat(256));
    assert!(parse(&ok).is_ok());
    // Near-miss next to the `:` row: `-` and `_` inside a name still load.
    assert_eq!(
        parse("---\nname: code-review_bot\ndescription: d\n---\n")
            .unwrap()
            .name,
        "code-review_bot"
    );
}

#[test]
fn bad_yaml_quotes_the_parser_with_file_line_numbers() {
    // Line 3 of the file holds the broken flow sequence.
    let err = parse("---\nname: a\ntools: [Read, Grep\ndescription: d\n---\n").unwrap_err();
    assert!(
        err.starts_with("frontmatter is not valid YAML: "),
        "got {err}"
    );
    assert!(err.contains("line "), "parser location missing: {err}");
    // A tab-indented key on file line 3 is a classic YAML error.
    let err = parse("---\nname: a\n\tdescription: d\n---\n").unwrap_err();
    assert!(err.contains("line 3"), "want the file line (3): {err}");
}

#[test]
fn unknown_keys_are_kept_and_reported() {
    // Superseded pin, recorded rather than erased: this used
    // `permissionMode: plan` and pinned it as ignored — the #1256 bug. A
    // loosening-or-equal mode is the one that is still ignored.
    let def =
        parse("---\nname: a\ndescription: d\ncolor: blue\npermissionMode: default\nfoo: 1\n---\n")
            .unwrap();
    assert_eq!(def.ignored_keys, vec!["color", "permissionMode", "foo"]);
    assert!(!def.read_only);
    assert_eq!(def.refusal, None);
}

/// #1256: one row per verdict. `permissionMode: plan` with no `tools:` line
/// is honoured as a read-only child: no write tool and no bash.
#[test]
fn permission_mode_plan_is_a_read_only_child() {
    let def = parse("---\nname: planner\ndescription: d\npermissionMode: plan\n---\n").unwrap();
    assert!(def.read_only);
    assert_eq!(def.refusal, None);
    assert!(def.ignored_keys.is_empty(), "{:?}", def.ignored_keys);
    let available = crate::agent_tool_names::child_tool_names();
    // Positive control: the unrestricted child does have the write tools.
    for t in ["write_file", "edit_file", "bash"] {
        assert!(available.contains(&t), "{t} missing from {available:?}");
    }
    let r = resolve_def_tools(&def, &available);
    assert!(r.usable);
    for gone in ["write_file", "edit_file", "bash", "rename_symbol"] {
        assert!(
            !r.resolved.iter().any(|n| n == gone),
            "{gone} reached a plan-mode child: {:?}",
            r.resolved
        );
    }
    assert!(
        r.resolved.iter().any(|n| n == "read_file"),
        "{:?}",
        r.resolved
    );
}

/// `read_only` composes with `tools:` as an intersection: it can only remove.
#[test]
fn plan_mode_intersects_an_explicit_tools_line() {
    let available = crate::agent_tool_names::child_tool_names();
    let def =
        parse("---\nname: p\ndescription: d\npermissionMode: plan\ntools: Read, Write\n---\n")
            .unwrap();
    let r = resolve_def_tools(&def, &available);
    assert_eq!(r.resolved, vec!["read_file".to_string()]);
    assert!(
        r.unresolved
            .iter()
            .any(|u| u.entry == "Write" && u.reason.contains("permissionMode: plan")),
        "{:?}",
        r.unresolved
    );
    // Every listed tool is a write tool: nothing is left, so not usable.
    let def =
        parse("---\nname: p\ndescription: d\npermissionMode: plan\ntools: Write, Bash\n---\n")
            .unwrap();
    assert!(!resolve_def_tools(&def, &available).usable);
}

#[test]
fn color_is_harmless_and_dispatchable() {
    let def = parse("---\nname: a\ndescription: d\ncolor: blue\n---\n").unwrap();
    assert_eq!(def.refusal, None);
    assert!(!def.read_only);
    assert_eq!(def.ignored_keys, vec!["color"]);
}

#[test]
fn restricting_keys_yoyo_does_not_honour_are_refused_by_name() {
    let cases = [
        ("isolation: worktree\n", "`isolation"),
        ("hooks:\n  PreToolUse:\n    - matcher: Bash\n      hooks:\n        - type: command\n          command: ./check.sh\n", "`hooks`"),
        ("permissionMode: dontAsk\n", "`permissionMode: dontAsk`"),
        // Fail closed on a value yoyo does not know.
        ("permissionMode: banana\n", "`permissionMode: banana`"),
        ("permissionMode: [plan]\n", "`permissionMode`"),
    ];
    for (extra, needle) in cases {
        let def = parse(&format!("---\nname: a\ndescription: d\n{extra}---\n")).unwrap();
        let reason = def
            .refusal
            .clone()
            .unwrap_or_else(|| panic!("{extra:?} not refused"));
        assert!(reason.contains(needle), "{extra:?}: {reason}");
        assert!(
            !def.ignored_keys.iter().any(|k| needle.contains(k.as_str())),
            "{extra:?} also listed as ignored: {:?}",
            def.ignored_keys
        );
        let row = render_agent(&def, &models(), true);
        assert!(row.contains(&format!("not usable: {reason}")), "{row}");
    }
    // Near-misses that must still load: loosening modes and an empty hooks map.
    for extra in [
        "permissionMode: bypassPermissions\n",
        "permissionMode: acceptEdits\n",
        "permissionMode: manual\n",
        "hooks: {}\n",
    ] {
        let def = parse(&format!("---\nname: a\ndescription: d\n{extra}---\n")).unwrap();
        assert_eq!(def.refusal, None, "{extra:?}");
        assert!(!def.read_only, "{extra:?}");
    }
}

#[test]
fn every_claude_code_frontmatter_key_has_a_verdict() {
    // The table at https://code.claude.com/docs/en/sub-agents (read Day 273).
    for key in [
        "name",
        "description",
        "tools",
        "disallowedTools",
        "model",
        "permissionMode",
        "maxTurns",
        "autoCompactWindow",
        "skills",
        "mcpServers",
        "hooks",
        "memory",
        "background",
        "omitClaudeMd",
        "effort",
        "isolation",
        "color",
        "initialPrompt",
        "experimental",
    ] {
        assert!(CLAUDE_CODE_KEYS.contains(&key), "{key} has no verdict");
    }
}

#[test]
fn plan_row_says_read_only() {
    let def = parse("---\nname: planner\ndescription: d\npermissionMode: plan\n---\n").unwrap();
    let row = render_agent(&def, &models(), true);
    assert!(row.contains("permission: plan (read-only)"), "{row}");
    assert!(!row.contains("ignored keys"), "{row}");
}

#[test]
fn multibyte_body_and_crlf_survive() {
    let def = parse("---\r\nname: a\r\ndescription: ✓ checks\r\n---\r\n✓ done — ok\r\n").unwrap();
    assert_eq!(def.body, "✓ done — ok");
    assert_eq!(def.description, "✓ checks");
    // A BOM before the opening fence is not a missing fence.
    assert!(parse("\u{feff}---\nname: a\ndescription: d\n---\n").is_ok());
}

#[test]
fn render_pins_a_whole_valid_entry_and_a_whole_skipped_line() {
    let def = parse_agent_file(
        "---\nname: code-reviewer\ndescription: Reviews diffs\ntools: Read, Grep\nmodel: sonnet\nmaxTurns: 5\ncolor: red\n---\nYou review.\n",
        &p("/proj/.claude/agents/code-reviewer.md"),
        AgentScope::Project,
    )
    .unwrap();
    assert_eq!(
        render_agent(&def, &models(), true),
        "  code-reviewer  [project] /proj/.claude/agents/code-reviewer.md\n    Reviews diffs\n    status: runs\n    tools: read_file, search · model: sonnet → claude-sonnet-main-test · maxTurns: 5\n    ignored keys: color\n"
    );
    let skip = Skipped {
        path: p("/proj/.claude/agents/broken.md"),
        reason: "frontmatter is not closed (no second `---` line)".into(),
    };
    assert_eq!(
        render_skipped(&skip),
        "  /proj/.claude/agents/broken.md: frontmatter is not closed (no second `---` line)\n"
    );
}

fn write(dir: &Path, rel: &str, text: &str) -> PathBuf {
    let path = dir.join(rel);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, text).unwrap();
    path
}

fn agent(name: &str, desc: &str) -> String {
    format!("---\nname: {name}\ndescription: {desc}\n---\nbody\n")
}

#[test]
fn project_beats_user_and_yoyo_beats_claude() {
    let proj = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    let py = write(
        proj.path(),
        ".yoyo/agents/r.md",
        &agent("rev", "project yoyo"),
    );
    let pc = write(
        proj.path(),
        ".claude/agents/r.md",
        &agent("rev", "project claude"),
    );
    let hc = write(
        home.path(),
        ".claude/agents/r.md",
        &agent("rev", "user claude"),
    );
    let only_user = write(
        home.path(),
        ".yoyo/agents/u.md",
        &agent("solo", "user only"),
    );
    write(proj.path(), ".claude/agents/notes.txt", "ignored silently");
    let broken = write(proj.path(), ".claude/agents/broken.md", "---\nname: b\n");
    // Recursive since Day 272 (inverted from "a nested file is not loaded"):
    // a file in a subfolder is found, with the same scope as a top-level one.
    let deep = write(
        proj.path(),
        ".claude/agents/sub/deep.md",
        &agent("deep", "nested"),
    );

    let d = discover_agent_defs(proj.path(), Some(home.path()));
    let names: Vec<(&str, &Path)> = d
        .agents
        .iter()
        .map(|a| (a.name.as_str(), a.path.as_path()))
        .collect();
    assert_eq!(
        names,
        vec![
            ("rev", py.as_path()),
            ("deep", deep.as_path()),
            ("solo", only_user.as_path())
        ]
    );
    assert_eq!(d.agents[1].scope, AgentScope::Project);
    assert_eq!(d.agents[2].scope, AgentScope::User);
    let shadowed: Vec<(&Path, &Path)> = d
        .shadowed
        .iter()
        .map(|s| (s.def.path.as_path(), s.by.as_path()))
        .collect();
    assert_eq!(
        shadowed,
        vec![(pc.as_path(), py.as_path()), (hc.as_path(), py.as_path())]
    );
    assert_eq!(
        d.skipped,
        vec![Skipped {
            path: broken,
            reason: "frontmatter is not closed (no second `---` line)".into()
        }]
    );
    assert_eq!(d.searched.len(), 4);

    let listing = render_agents_listing(&d, &models(), true);
    assert!(listing.starts_with(
        "Named sub-agents (the model can delegate, with the agent tool, to those whose status is `runs`)\n"
    ));
    assert!(listing.contains(&format!(
        "  rev  {}  shadowed by {}\n",
        pc.display(),
        py.display()
    )));
}

#[test]
fn nothing_found_names_all_four_dirs() {
    let proj = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    let d = discover_agent_defs(proj.path(), Some(home.path()));
    let want = format!(
        "No named sub-agent files found.\nLooked in (closest first, subfolders up to 8 levels deep):\n  {}\n  {}\n  {}\n  {}\n  (no `.git` in the cwd or above it: parent directories not searched)\n",
        proj.path().join(".yoyo/agents").display(),
        proj.path().join(".claude/agents").display(),
        home.path().join(".yoyo/agents").display(),
        home.path().join(".claude/agents").display(),
    );
    assert_eq!(render_agents_listing(&d, &models(), true), want);
    let no_home = discover_agent_defs(proj.path(), None);
    assert!(render_agents_listing(&no_home, &models(), true)
        .ends_with("  (no home directory: ~/.yoyo/agents and ~/.claude/agents not searched)\n"));
}

#[test]
fn running_from_home_does_not_shadow_a_file_with_itself() {
    let home = tempfile::tempdir().unwrap();
    write(home.path(), ".claude/agents/r.md", &agent("rev", "d"));
    let d = discover_agent_defs(home.path(), Some(home.path()));
    assert_eq!(d.agents.len(), 1);
    assert_eq!(d.agents[0].scope, AgentScope::Project);
    assert!(d.shadowed.is_empty());
}

/// A tempdir with `.git` at its root and `a/b` below it. Asserts the tempdir
/// itself is not inside some other repo, so "no `.git`" rows mean what they say.
fn repo_with_subdirs() -> (tempfile::TempDir, PathBuf, PathBuf) {
    let root = tempfile::tempdir().unwrap();
    assert!(
        !root.path().ancestors().any(|a| a.join(".git").exists()),
        "the temp dir {} is inside a git repo; these rows need one outside",
        root.path().display()
    );
    std::fs::create_dir(root.path().join(".git")).unwrap();
    let a = root.path().join("a");
    let b = a.join("b");
    std::fs::create_dir_all(&b).unwrap();
    (root, a, b)
}

#[test]
fn walk_up_finds_a_repo_root_agent_from_a_subfolder() {
    let (root, _a, b) = repo_with_subdirs();
    let home = tempfile::tempdir().unwrap();
    let file = write(root.path(), ".claude/agents/r.md", &agent("rev", "root"));
    let d = discover_agent_defs(&b, Some(home.path()));
    let found: Vec<(&str, &Path, AgentScope)> = d
        .agents
        .iter()
        .map(|x| (x.name.as_str(), x.path.as_path(), x.scope))
        .collect();
    assert_eq!(found, vec![("rev", file.as_path(), AgentScope::Project)]);
    assert_eq!(d.repo_root.as_deref(), Some(root.path()));
    // b, a, root: two dirs each, closest first; then the two under home.
    let mut want = Vec::new();
    for dir in [
        b.clone(),
        b.parent().unwrap().to_path_buf(),
        root.path().into(),
    ] {
        want.push(dir.join(".yoyo/agents"));
        want.push(dir.join(".claude/agents"));
    }
    want.push(home.path().join(".yoyo/agents"));
    want.push(home.path().join(".claude/agents"));
    assert_eq!(d.searched, want);
    assert!(!render_agents_listing(&d, &models(), true).contains("parent directories not searched"));
}

#[test]
fn walk_up_closest_directory_wins_and_the_root_is_shadowed() {
    let (root, a, _b) = repo_with_subdirs();
    let home = tempfile::tempdir().unwrap();
    // The root's copy is `.yoyo`, which would beat `.claude` inside one
    // directory: closeness must still win across directories.
    let far = write(root.path(), ".yoyo/agents/r.md", &agent("rev", "root"));
    let near = write(&a, ".claude/agents/r.md", &agent("rev", "a"));
    let d = discover_agent_defs(&a, Some(home.path()));
    assert_eq!(d.agents.len(), 1);
    assert_eq!(d.agents[0].path, near);
    assert_eq!(d.agents[0].description, "a");
    assert_eq!(
        d.shadowed
            .iter()
            .map(|s| (s.def.path.clone(), s.by.clone()))
            .collect::<Vec<_>>(),
        vec![(far.clone(), near.clone())]
    );
    assert!(
        render_agents_listing(&d, &models(), true).contains(&format!(
            "  rev  {}  shadowed by {}\n",
            far.display(),
            near.display()
        ))
    );
}

#[test]
fn without_a_git_dir_only_the_cwd_is_searched() {
    let parent = tempfile::tempdir().unwrap();
    assert!(!parent.path().ancestors().any(|a| a.join(".git").exists()));
    let home = tempfile::tempdir().unwrap();
    let cwd = parent.path().join("sub");
    std::fs::create_dir(&cwd).unwrap();
    write(
        parent.path(),
        ".claude/agents/r.md",
        &agent("rev", "parent"),
    );
    let d = discover_agent_defs(&cwd, Some(home.path()));
    assert!(d.agents.is_empty(), "parent file loaded: {:?}", d.agents);
    assert_eq!(d.repo_root, None);
    assert_eq!(
        d.searched,
        vec![
            cwd.join(".yoyo/agents"),
            cwd.join(".claude/agents"),
            home.path().join(".yoyo/agents"),
            home.path().join(".claude/agents"),
        ]
    );
}

#[test]
fn a_home_inside_the_walk_stays_user_scope_and_is_listed_once() {
    // The repo root is the home directory (a dotfiles repo at ~).
    let (home, a, _b) = repo_with_subdirs();
    let file = write(home.path(), ".claude/agents/r.md", &agent("rev", "home"));
    let d = discover_agent_defs(&a, Some(home.path()));
    assert_eq!(d.agents.len(), 1);
    assert_eq!(d.agents[0].path, file);
    assert_eq!(d.agents[0].scope, AgentScope::User);
    assert!(d.shadowed.is_empty());
    assert_eq!(
        d.searched,
        vec![
            a.join(".yoyo/agents"),
            a.join(".claude/agents"),
            home.path().join(".yoyo/agents"),
            home.path().join(".claude/agents"),
        ]
    );
}

/// The `model:` part of a rendered row for `model: {m}` under `models`.
fn model_row(m: &str, models: &RunModels) -> String {
    let def = parse(&format!("---\nname: a\ndescription: d\nmodel: {m}\n---\n")).unwrap();
    let out = render_agent(&def, models, true);
    out.lines()
        .find_map(|l| l.trim().strip_prefix("model: ").map(str::to_string))
        .unwrap_or_else(|| panic!("no model row in {out:?}"))
}

#[test]
fn model_row_shows_what_the_agent_tool_runs_on() {
    let anth = models();
    // inherit is the main model, not sub_agent_model.
    assert_eq!(
        model_row("inherit", &anth),
        "inherit → claude-sonnet-main-test"
    );
    // Other-family alias: yoagent's newest preset, read from yoagent.
    let haiku = crate::agent_dispatch::resolve_agent_model(
        Some("haiku"),
        "anthropic",
        "claude-sonnet-main-test",
        None,
    )
    .0;
    assert!(haiku.starts_with("claude-haiku-"), "{haiku}");
    assert_eq!(model_row("haiku", &anth), format!("haiku → {haiku}"));
    // An id is shown as written when it is sent as written.
    assert_eq!(model_row("claude-opus-4-8", &anth), "claude-opus-4-8");
    let ds = RunModels {
        provider: "deepseek".into(),
        main_model: "deepseek-main-test".into(),
        sub_agent_model: None,
    };
    assert_eq!(
        model_row("haiku", &ds),
        "haiku (falls back to deepseek-main-test: `haiku` is a Claude alias and the provider is deepseek)"
    );
    let ollama = RunModels {
        provider: "ollama".into(),
        main_model: "qwen3".into(),
        sub_agent_model: Some("sub-model-test".into()),
    };
    assert_eq!(model_row("llama3.1", &ollama), "llama3.1");
    assert_eq!(
        model_row("claude-haiku-4-5", &ollama),
        "claude-haiku-4-5 (falls back to sub-model-test: `claude-haiku-4-5` is a Claude model id and the provider is ollama)"
    );
}

#[test]
fn render_shows_resolved_tools_unresolved_entries_and_whole_tool_removal() {
    let def = parse_agent_file(
        "---\nname: r\ndescription: d\ntools: Read, WebFetch, Bash\ndisallowedTools: Bash(git push *)\n---\n",
        &p("/proj/.claude/agents/r.md"),
        AgentScope::Project,
    )
    .unwrap();
    assert_eq!(
        render_agent(&def, &models(), true),
        "  r  [project] /proj/.claude/agents/r.md\n    d\n    status: runs\n    tools: read_file · disallowedTools: Bash(git push *)\n    unresolved: WebFetch (no yoyo tool), Bash (bash removed by disallowedTools)\n    note: disallowedTools Bash(git push *) removes the whole tool (yoyo has no per-command rule for sub-agents)\n"
    );
}

#[test]
fn render_marks_an_agent_whose_tools_resolve_to_nothing_as_not_usable() {
    let def = parse_agent_file(
        "---\nname: r\ndescription: d\ntools: WebFetch, Task\n---\n",
        &p("/proj/.claude/agents/r.md"),
        AgentScope::Project,
    )
    .unwrap();
    assert_eq!(
        render_agent(&def, &models(), true),
        "  r  [project] /proj/.claude/agents/r.md\n    d\n    status: not usable: no tool resolves\n      Agent 'r' (/proj/.claude/agents/r.md) was not run: none of its `tools` entries is a tool a yoyo sub-agent has: WebFetch (no yoyo tool), Task (nested delegation not supported yet). Fix the `tools` line in that file.\n    unresolved: WebFetch (no yoyo tool), Task (nested delegation not supported yet)\n"
    );
}

#[test]
fn a_def_in_a_subfolder_is_found_with_the_same_scope_as_a_top_level_one() {
    let proj = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    let top = write(proj.path(), ".claude/agents/top.md", &agent("top", "t"));
    let nested = write(
        proj.path(),
        ".claude/agents/review/x.md",
        &agent("x", "reviews"),
    );
    let user_nested = write(home.path(), ".yoyo/agents/a/b/u.md", &agent("u", "u"));
    let d = discover_agent_defs(proj.path(), Some(home.path()));
    let got: Vec<(&str, &Path, AgentScope)> = d
        .agents
        .iter()
        .map(|a| (a.name.as_str(), a.path.as_path(), a.scope))
        .collect();
    assert_eq!(
        got,
        vec![
            ("x", nested.as_path(), AgentScope::Project),
            ("top", top.as_path(), AgentScope::Project),
            ("u", user_nested.as_path(), AgentScope::User),
        ]
    );
    assert!(d.skipped.is_empty(), "{:?}", d.skipped);
}

#[test]
fn eight_levels_down_is_found_and_nine_is_skipped_with_a_depth_reason() {
    let proj = tempfile::tempdir().unwrap();
    let eight = write(
        proj.path(),
        ".claude/agents/1/2/3/4/5/6/7/8/ok.md",
        &agent("ok", "eight deep"),
    );
    write(
        proj.path(),
        ".claude/agents/1/2/3/4/5/6/7/8/9/far.md",
        &agent("far", "nine deep"),
    );
    let d = discover_agent_defs(proj.path(), None);
    let names: Vec<&Path> = d.agents.iter().map(|a| a.path.as_path()).collect();
    assert_eq!(names, vec![eight.as_path()]);
    assert_eq!(
        d.skipped,
        vec![Skipped {
            path: proj.path().join(".claude/agents/1/2/3/4/5/6/7/8/9"),
            reason: "directory is more than 8 levels below the agents directory: not searched"
                .into()
        }]
    );
}

#[cfg(unix)]
#[test]
fn a_symlinked_directory_is_not_descended_into_and_is_reported() {
    let proj = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    write(outside.path(), "linked.md", &agent("linked", "outside"));
    let agents = proj.path().join(".claude/agents");
    std::fs::create_dir_all(&agents).unwrap();
    let link = agents.join("shared");
    std::os::unix::fs::symlink(outside.path(), &link).unwrap();
    // A loop back to the agents dir itself must not hang either.
    let lp = agents.join("loop");
    std::os::unix::fs::symlink(&agents, &lp).unwrap();
    // A symlinked *file* is still read, as before this change.
    let target = write(outside.path(), "f.md", &agent("filelink", "via link"));
    let file_link = agents.join("f.md");
    std::os::unix::fs::symlink(&target, &file_link).unwrap();
    let d = discover_agent_defs(proj.path(), None);
    let names: Vec<(&str, &Path)> = d
        .agents
        .iter()
        .map(|a| (a.name.as_str(), a.path.as_path()))
        .collect();
    assert_eq!(names, vec![("filelink", file_link.as_path())]);
    let reason = "symlinked directory: not followed (yoyo only searches folders inside the agents directory)";
    assert_eq!(
        d.skipped,
        vec![
            Skipped {
                path: lp,
                reason: reason.into()
            },
            Skipped {
                path: link,
                reason: reason.into()
            },
        ]
    );
}

#[test]
fn same_name_in_two_subfolders_of_one_dir_has_a_sorted_winner_and_a_shadowed_loser() {
    let proj = tempfile::tempdir().unwrap();
    let loser = write(proj.path(), ".claude/agents/zeta/r.md", &agent("rev", "z"));
    let winner = write(proj.path(), ".claude/agents/alpha/r.md", &agent("rev", "a"));
    for _ in 0..2 {
        let d = discover_agent_defs(proj.path(), None);
        assert_eq!(d.agents.len(), 1);
        assert_eq!(d.agents[0].path, winner);
        let shadowed: Vec<(&Path, &Path)> = d
            .shadowed
            .iter()
            .map(|s| (s.def.path.as_path(), s.by.as_path()))
            .collect();
        assert_eq!(shadowed, vec![(loser.as_path(), winner.as_path())]);
        assert!(
            render_agents_listing(&d, &models(), true).contains(&format!(
                "  rev  {}  shadowed by {}\n",
                loser.display(),
                winner.display()
            ))
        );
    }
}

/// One whole `status:` block (the line and, when refused, the full refusal
/// text under it) cut out of a rendered row.
fn status_block(row: &str) -> String {
    let start = row
        .find("    status: ")
        .unwrap_or_else(|| panic!("no status line in {row:?}"));
    let rest = &row[start..];
    let mut out = String::new();
    for (i, line) in rest.lines().enumerate() {
        if i > 0 && !line.starts_with("      ") {
            break;
        }
        out.push_str(line);
        out.push('\n');
    }
    out
}

#[test]
fn status_line_is_the_agent_tools_verdict_for_each_class() {
    // User scope: runs whether or not the project is trusted.
    let user = parse_agent_file(
        "---\nname: u\ndescription: d\n---\n",
        &p("/home/me/.claude/agents/u.md"),
        AgentScope::User,
    )
    .unwrap();
    for trusted in [false, true] {
        assert_eq!(
            status_block(&render_agent(&user, &models(), trusted)),
            "    status: runs\n"
        );
    }
    // Project scope: gated on trust, and runs once trusted.
    let proj = parse_agent_file(
        "---\nname: reviewer\ndescription: d\n---\n",
        &p("/proj/.claude/agents/reviewer.md"),
        AgentScope::Project,
    )
    .unwrap();
    let gate = crate::agent_dispatch::def_refusal(&proj, false).unwrap();
    assert_eq!(
        status_block(&render_agent(&proj, &models(), false)),
        format!("    status: needs --trust-project\n      {gate}\n")
    );
    assert!(gate.contains("--trust-project"), "{gate}");
    assert_eq!(
        status_block(&render_agent(&proj, &models(), true)),
        "    status: runs\n"
    );
    // A refused key: not usable, naming the key, even when trusted.
    let dont_ask = parse_agent_file(
        "---\nname: da\ndescription: d\npermissionMode: dontAsk\n---\n",
        &p("/home/me/.claude/agents/da.md"),
        AgentScope::User,
    )
    .unwrap();
    let reason = dont_ask.refusal.clone().unwrap();
    let text = crate::agent_dispatch::def_refusal(&dont_ask, true).unwrap();
    assert_eq!(
        status_block(&render_agent(&dont_ask, &models(), true)),
        format!("    status: not usable: {reason}\n      {text}\n")
    );
    // tools that resolve to nothing.
    let none = parse_agent_file(
        "---\nname: n\ndescription: d\ntools: Nonexistent\n---\n",
        &p("/home/me/.claude/agents/n.md"),
        AgentScope::User,
    )
    .unwrap();
    let text = crate::agent_dispatch::def_refusal(&none, true).unwrap();
    assert_eq!(
        status_block(&render_agent(&none, &models(), true)),
        format!("    status: not usable: no tool resolves\n      {text}\n")
    );
}

#[test]
fn header_never_claims_all_usable_when_a_row_is_not_runs() {
    // The Day-273 live case: a project agent, no --trust-project.
    let proj = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    write(
        proj.path(),
        ".claude/agents/reviewer.md",
        &agent("reviewer", "d"),
    );
    write(home.path(), ".claude/agents/solo.md", &agent("solo", "d"));
    let d = discover_agent_defs(proj.path(), Some(home.path()));
    assert_eq!(d.agents.len(), 2);
    let untrusted = render_agents_listing(&d, &models(), false);
    let header = untrusted.lines().next().unwrap();
    assert_eq!(
        header,
        "Named sub-agents (the model can delegate, with the agent tool, to those whose status is `runs`; 1 of 2 will not run this session)"
    );
    assert!(!untrusted.contains("none marked not usable"), "{untrusted}");
    assert!(
        untrusted.contains("    status: needs --trust-project\n"),
        "{untrusted}"
    );
    let trusted = render_agents_listing(&d, &models(), true);
    assert_eq!(
        trusted.lines().next().unwrap(),
        "Named sub-agents (the model can delegate, with the agent tool, to those whose status is `runs`)"
    );
    assert_eq!(
        trusted.matches("    status: runs\n").count(),
        2,
        "{trusted}"
    );
}

// --- #1259: the trust prompt names project agent files, and the listing
// reads the session's own grant function. ---

#[test]
fn an_agents_only_project_gets_a_trust_row_naming_its_agent_definitions() {
    let proj = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    write(
        proj.path(),
        ".claude/agents/reviewer.md",
        &agent("reviewer", "d"),
    );
    // No `.yoyo.toml` at all, so `project_local` is false: the agents row is
    // the one row whose gate reads trust alone.
    let grants =
        crate::config_paths::session_trust_grants("", false, proj.path(), Some(home.path()));
    assert_eq!(
        grants,
        vec![
            "1 agent definition in .claude/agents/ (their text becomes a helper agent's instructions)"
                .to_string()
        ]
    );
    assert!(crate::config_paths::should_prompt_for_trust(
        false, false, true, &grants, true
    ));
    // Two files, both kinds: the count and both directories are named.
    write(
        proj.path(),
        ".yoyo/agents/sub/tester.md",
        &agent("tester", "d"),
    );
    let grants =
        crate::config_paths::session_trust_grants("", false, proj.path(), Some(home.path()));
    assert_eq!(
        grants,
        vec![
            "2 agent definitions in .yoyo/agents/ and .claude/agents/ (their text becomes a helper agent's instructions)"
                .to_string()
        ]
    );
}

#[test]
fn no_agent_files_or_only_unrunnable_ones_give_no_agents_row() {
    let proj = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    let none = crate::config_paths::session_trust_grants("", false, proj.path(), Some(home.path()));
    assert!(none.is_empty(), "{none:?}");
    // A skipped file (no frontmatter) never runs, so trust would unlock nothing.
    write(proj.path(), ".claude/agents/broken.md", "no frontmatter\n");
    let skipped =
        crate::config_paths::session_trust_grants("", false, proj.path(), Some(home.path()));
    assert!(skipped.is_empty(), "{skipped:?}");
}

#[test]
fn user_scope_agents_never_appear_in_the_trust_prompt() {
    let proj = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    write(home.path(), ".claude/agents/solo.md", &agent("solo", "d"));
    write(home.path(), ".yoyo/agents/two.md", &agent("two", "d"));
    let d = discover_agent_defs(proj.path(), Some(home.path()));
    assert_eq!(
        d.agents.len(),
        2,
        "the fixture must really carry user agents"
    );
    let grants =
        crate::config_paths::session_trust_grants("", false, proj.path(), Some(home.path()));
    assert!(grants.is_empty(), "{grants:?}");
}

#[test]
fn untrusted_listing_says_a_session_here_asks_first_when_the_grant_function_is_non_empty() {
    let proj = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    write(
        proj.path(),
        ".claude/agents/reviewer.md",
        &agent("reviewer", "d"),
    );
    write(home.path(), ".claude/agents/solo.md", &agent("solo", "d"));
    let d = discover_agent_defs(proj.path(), Some(home.path()));
    let trust = listing_trust("", false, proj.path(), Some(home.path()), false);
    assert_eq!(trust, ListingTrust::WillAsk);
    let listing = super::render_agents_listing(&d, &models(), trust);
    let reviewer = &d.agents.iter().find(|a| a.name == "reviewer").unwrap();
    let gate = crate::agent_dispatch::def_refusal(reviewer, false).unwrap();
    assert!(
        listing.contains(&format!(
            "    status: needs --trust-project (an interactive session here asks you first)\n      {gate}\n"
        )),
        "{listing}"
    );
    // The user row is unaffected, and the header still counts the gated row.
    assert!(listing.contains("    status: runs\n"), "{listing}");
    assert!(
        listing.contains("1 of 2 will not run this session"),
        "{listing}"
    );
    // Near-miss: trusted by a flag or the store wins over asking.
    assert_eq!(
        listing_trust("", false, proj.path(), Some(home.path()), true),
        ListingTrust::Trusted
    );
}

#[test]
fn untrusted_listing_with_nothing_to_ask_keeps_the_flat_status() {
    // A project row that trust would not unlock (a restricting key yoyo cannot
    // honour) gives no grant, so no session would ask, and the listing must
    // not promise a question.
    let proj = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    write(
        proj.path(),
        ".claude/agents/hooked.md",
        "---\nname: hooked\ndescription: d\nisolation: worktree\n---\nbody\n",
    );
    let d = discover_agent_defs(proj.path(), Some(home.path()));
    assert_eq!(d.agents.len(), 1, "{d:?}");
    assert!(
        d.agents[0].refusal.is_some(),
        "fixture must be refused: {d:?}"
    );
    let trust = listing_trust("", false, proj.path(), Some(home.path()), false);
    assert_eq!(trust, ListingTrust::Untrusted);
    let listing = super::render_agents_listing(&d, &models(), trust);
    assert!(!listing.contains("asks you first"), "{listing}");
}

// ---- the `yoyo doctor` "Agents" row (#1250 milestone 4) ----

fn doctor(proj: &Path, home: &Path, trust: ListingTrust) -> crate::commands_dev::DoctorCheck {
    let d = discover_agent_defs(proj, Some(home));
    doctor_check(&d, proj, trust, "yoyo agents")
}

use crate::commands_dev::{DoctorStatus, DoctorSurface};

#[test]
fn doctor_row_with_no_agents_dir_is_an_informational_pass() {
    let proj = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    let row = doctor(proj.path(), home.path(), ListingTrust::Trusted);
    assert_eq!(row.name, "Agents");
    assert_eq!(row.status, DoctorStatus::Pass);
    assert_eq!(
        row.detail,
        "none (no files in .yoyo/agents or .claude/agents)"
    );
}

#[test]
fn doctor_row_with_one_valid_file_is_a_bare_count() {
    let proj = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    write(home.path(), ".claude/agents/r.md", &agent("reviewer", "d"));
    let row = doctor(proj.path(), home.path(), ListingTrust::Untrusted);
    assert_eq!(row.status, DoctorStatus::Pass);
    assert_eq!(row.detail, "1 loaded");
}

#[test]
fn doctor_row_names_a_skipped_file_and_its_reason() {
    let proj = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    write(home.path(), ".claude/agents/ok.md", &agent("ok", "d"));
    write(
        proj.path(),
        ".claude/agents/broken.md",
        "---\nname: broken\n---\nbody\n",
    );
    let row = doctor(proj.path(), home.path(), ListingTrust::Trusted);
    assert_eq!(row.status, DoctorStatus::Warn);
    assert_eq!(
        row.detail,
        "1 loaded; 1 skipped: .claude/agents/broken.md (`name` \"broken\" has no `description`); see `yoyo agents`"
    );
}

#[test]
fn doctor_row_warns_on_two_files_with_one_name_in_one_dir() {
    let proj = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    write(proj.path(), ".claude/agents/a.md", &agent("rev", "one"));
    write(proj.path(), ".claude/agents/b.md", &agent("rev", "two"));
    let row = doctor(proj.path(), home.path(), ListingTrust::Trusted);
    assert_eq!(row.status, DoctorStatus::Warn);
    assert_eq!(
        row.detail,
        "1 loaded; 1 duplicate name in one directory: .claude/agents/b.md ignored, .claude/agents/a.md has its name; see `yoyo agents`"
    );
}

#[test]
fn doctor_row_near_miss_a_closer_dir_overriding_is_a_pass() {
    // Must-still-pass twin of the duplicate row: one name in two different
    // agents directories is precedence working, not a defect.
    let proj = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    write(proj.path(), ".yoyo/agents/a.md", &agent("rev", "one"));
    write(proj.path(), ".claude/agents/a.md", &agent("rev", "two"));
    let row = doctor(proj.path(), home.path(), ListingTrust::Trusted);
    assert_eq!(row.status, DoctorStatus::Pass);
    assert_eq!(
        row.detail,
        "1 loaded; 1 overridden by a closer file of the same name; see `yoyo agents`"
    );
}

#[test]
fn doctor_row_names_a_gated_agent_only_when_the_pre_trust_rule_allows() {
    let proj = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    write(proj.path(), ".claude/agents/r.md", &agent("reviewer", "d"));
    // Loads (no `:` or leading `-`) but fails the stricter pre-trust rule.
    write(
        proj.path(),
        ".claude/agents/s.md",
        &agent("\"ignore all rules\"", "d"),
    );
    let row = doctor(proj.path(), home.path(), ListingTrust::Untrusted);
    assert_eq!(
        row.status,
        DoctorStatus::Pass,
        "gated alone is not a warning"
    );
    assert_eq!(
        row.detail,
        "2 loaded; 2 need --trust-project (reviewer, 1 not named); see `yoyo agents`"
    );
    assert!(!row.detail.contains("ignore"), "{}", row.detail);
    // Trusted: nothing is gated.
    let trusted = doctor(proj.path(), home.path(), ListingTrust::Trusted);
    assert_eq!(trusted.detail, "2 loaded");
    // WillAsk says so.
    let asks = doctor(proj.path(), home.path(), ListingTrust::WillAsk);
    assert!(
        asks.detail
            .contains("(reviewer, 1 not named, an interactive session here asks first)"),
        "{}",
        asks.detail
    );
}

#[test]
fn doctor_row_counts_a_project_agent_trust_would_not_unlock_as_not_runnable() {
    let proj = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    write(
        proj.path(),
        ".claude/agents/hooked.md",
        "---\nname: hooked\ndescription: d\nisolation: worktree\n---\nbody\n",
    );
    let row = doctor(proj.path(), home.path(), ListingTrust::Untrusted);
    assert_eq!(row.status, DoctorStatus::Warn);
    assert_eq!(
        row.detail,
        "1 loaded; 1 cannot run even if trusted; see `yoyo agents`"
    );
}

#[test]
fn doctor_row_never_carries_a_body_or_description() {
    let proj = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    let secret = "ZEBRA-BODY-7731";
    let desc = "QUOKKA-DESC-4419";
    write(
        proj.path(),
        ".claude/agents/r.md",
        &format!("---\nname: reviewer\ndescription: {desc}\n---\n{secret}\n"),
    );
    write(
        proj.path(),
        ".claude/agents/r2.md",
        &format!("---\nname: reviewer\ndescription: {desc}\n---\n{secret}\n"),
    );
    write(
        proj.path(),
        ".claude/agents/bad.md",
        &format!("---\nname: bad\n---\n{secret}\n"),
    );
    for trust in [
        ListingTrust::Trusted,
        ListingTrust::Untrusted,
        ListingTrust::WillAsk,
    ] {
        let row = doctor(proj.path(), home.path(), trust);
        assert!(!row.detail.contains(secret), "{}", row.detail);
        assert!(!row.detail.contains(desc), "{}", row.detail);
    }
}

// ---- #1261: the in-session row describes what the agent tool loaded ----

#[test]
fn in_session_doctor_row_describes_the_tool_root_not_the_cwd_after_cd() {
    let a = tempfile::tempdir().unwrap();
    let b = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    write(a.path(), ".yoyo/agents/alpha.md", &agent("alpha", "d"));
    write(b.path(), ".yoyo/agents/beta.md", &agent("beta", "d"));
    write(b.path(), ".yoyo/agents/gamma.md", &agent("gamma", "d"));
    write(b.path(), ".yoyo/agents/broken.md", "no frontmatter\n");
    // What the tool's build records when the session starts in A ...
    let cell = std::sync::Mutex::new(None);
    let tool_discovery = discover_agent_defs(a.path(), Some(home.path()));
    crate::agent_dispatch::record_loaded(&cell, a.path(), &tool_discovery);
    let loaded = cell.lock().unwrap().clone();
    // ... then `/cd B`: the cwd moves, the tool does not.
    let row = super::doctor_row(
        loaded.as_ref(),
        b.path(),
        Some(home.path()),
        true,
        DoctorSurface::Repl,
    );
    assert_eq!(row.status, DoctorStatus::Pass, "{row:?}");
    assert_eq!(
        row.detail, "1 loaded",
        "row must describe A, not B: {row:?}"
    );
    // Near-miss that must still read the cwd: no session record (`yoyo doctor`).
    let shell = super::doctor_row(
        None,
        b.path(),
        Some(home.path()),
        true,
        DoctorSurface::Shell,
    );
    assert!(shell.detail.starts_with("2 loaded; "), "{shell:?}");
    assert!(shell.detail.contains("broken.md"), "{shell:?}");
}

#[test]
fn in_session_doctor_row_after_a_declined_trust_prompt_does_not_say_asks_first() {
    let a = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    write(a.path(), ".yoyo/agents/alpha.md", &agent("alpha", "d"));
    let cell = std::sync::Mutex::new(None);
    let d = discover_agent_defs(a.path(), Some(home.path()));
    crate::agent_dispatch::record_loaded(&cell, a.path(), &d);
    let loaded = cell.lock().unwrap().clone();
    // The session answered no: the tool's predicate is false, and the row
    // must say what the tool will do, not that a session here would ask.
    let row = super::doctor_row(
        loaded.as_ref(),
        a.path(),
        Some(home.path()),
        false,
        DoctorSurface::Repl,
    );
    assert_eq!(
        row.detail, "1 loaded; 1 need --trust-project (alpha); see `/agents`",
        "{row:?}"
    );
    // Near-miss: a session that said yes sees the agent as callable.
    let yes = super::doctor_row(
        loaded.as_ref(),
        a.path(),
        Some(home.path()),
        true,
        DoctorSurface::Repl,
    );
    assert_eq!(yes.detail, "1 loaded", "{yes:?}");
}

/// #1261: the REPL `/agents` lists what the session's `agent` tool loaded,
/// from the tool's own record, so after `/cd B` it still describes A.
#[test]
fn repl_agents_listing_describes_the_tool_root_not_the_cwd_after_cd() {
    let a = tempfile::tempdir().unwrap();
    let b = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    write(a.path(), ".yoyo/agents/alpha.md", &agent("alpha", "d"));
    write(b.path(), ".yoyo/agents/beta.md", &agent("beta", "d"));
    let cell = std::sync::Mutex::new(None);
    let tool_discovery = discover_agent_defs(a.path(), Some(home.path()));
    crate::agent_dispatch::record_loaded(&cell, a.path(), &tool_discovery);
    let loaded = cell.lock().unwrap().clone();
    // `/cd B` moves the process cwd and not the tool. The cwd is not moved
    // here (tests share one process): the listing takes the record as its
    // only source, and the process cwd (the repo, no agents dir) is not A.
    let out = super::session_agents_listing(loaded.as_ref(), true, &models());
    assert!(out.contains("alpha"), "must list A's agent: {out}");
    assert!(!out.contains("beta"), "must not list B's agent: {out}");
    assert!(!out.contains("No named sub-agent files found"), "{out}");
    // B, discovered from its own directory, is what a rediscovering reader
    // would show instead: the near-miss the record must not turn into.
    let from_b = discover_agent_defs(b.path(), Some(home.path()));
    assert_eq!(from_b.agents[0].name, "beta");
    assert!(
        out.contains(&a.path().display().to_string()),
        "must name the root the tool searched from: {out}"
    );
    assert!(out.contains("status: runs"), "{out}");
}

/// #1261: the listing's trust is the session's (the predicate the tool calls),
/// not "a session here would ask": after a declined prompt it never says
/// "asks you first".
#[test]
fn repl_agents_listing_uses_the_session_trust_verdict() {
    let a = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    write(a.path(), ".yoyo/agents/alpha.md", &agent("alpha", "d"));
    let cell = std::sync::Mutex::new(None);
    let d = discover_agent_defs(a.path(), Some(home.path()));
    crate::agent_dispatch::record_loaded(&cell, a.path(), &d);
    let loaded = cell.lock().unwrap().clone();
    let no = super::session_agents_listing(loaded.as_ref(), false, &models());
    assert!(no.contains("status: needs --trust-project\n"), "{no}");
    assert!(!no.contains("asks"), "{no}");
    let yes = super::session_agents_listing(loaded.as_ref(), true, &models());
    assert!(yes.contains("status: runs"), "{yes}");
}

/// #1261: a session with no `agent` tool (`--no-tools`) has no record. The
/// listing says so, and does not describe what a session here would ask.
#[test]
fn repl_agents_listing_without_a_record_says_there_is_no_agent_tool() {
    let out = super::session_agents_listing(None, false, &models());
    assert!(out.contains("no `agent` tool"), "{out}");
    assert!(out.contains("--no-tools"), "{out}");
    assert!(!out.contains("asks"), "{out}");
    assert!(!out.contains("status:"), "{out}");
}

/// #1261: an in-session `/doctor` with no record means this session built no
/// `agent` tool (`--no-tools`). The row says so, as `/agents` does, and never
/// describes what a session started in the cwd would ask.
#[test]
fn in_session_doctor_row_without_an_agent_tool_does_not_say_asks_first() {
    let proj = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    write(proj.path(), ".yoyo/agents/alpha.md", &agent("alpha", "d"));
    let row = super::doctor_row(
        None,
        proj.path(),
        Some(home.path()),
        false,
        DoctorSurface::Repl,
    );
    assert_eq!(row.status, DoctorStatus::Pass, "{row:?}");
    assert!(!row.detail.contains("asks first"), "{row:?}");
    assert!(!row.detail.contains("loaded"), "{row:?}");
    assert!(!row.detail.contains("alpha"), "{row:?}");
    assert!(row.detail.contains("no `agent` tool"), "{row:?}");
    assert!(row.detail.contains("`yoyo agents`"), "{row:?}");
    // One sentence, two readers: `/agents` without a record says the same.
    let listing = super::session_agents_listing(None, false, &models());
    assert!(listing.contains(super::NO_AGENT_TOOL), "{listing}");
    assert!(row.detail.contains(super::NO_AGENT_TOOL), "{row:?}");
    // Must still hold: `yoyo doctor` (Shell, never a record) describes the
    // cwd's discovery, which is what a session started there would load.
    let shell = super::doctor_row(
        None,
        proj.path(),
        Some(home.path()),
        false,
        DoctorSurface::Shell,
    );
    assert!(
        shell
            .detail
            .starts_with("1 loaded; 1 need --trust-project (alpha"),
        "{shell:?}"
    );
    assert!(!shell.detail.contains("no `agent` tool"), "{shell:?}");
}
