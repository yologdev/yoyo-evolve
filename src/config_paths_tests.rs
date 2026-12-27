use super::*;

// === #1185: a rung that is the same file as a higher rung is one config ===
//
// Running from $HOME makes the project rung `./.yoyo.toml` and the home rung
// `~/.yoyo.toml` one file. Every consumer of the chain is asserted on its own
// output, over a tempdir standing in for both cwd and HOME (no env, no cwd).
#[test]
fn cwd_is_home_lists_the_one_config_once_and_no_consumer_calls_it_skipped() {
    let tmp = tempfile::tempdir().unwrap();
    let home_dir = tmp.path().join("home");
    std::fs::create_dir_all(&home_dir).unwrap();
    let home_file = home_dir.join(".yoyo.toml");
    std::fs::write(&home_file, "model = \"m1\"\n").unwrap();
    let xdg = home_dir.join(".config/yoyo/config.toml"); // absent

    // Two spellings of "cwd is HOME": the same string, and a symlinked dir
    // whose path differs from HOME's but names the same file.
    let link = tmp.path().join("link");
    #[cfg(unix)]
    std::os::unix::fs::symlink(&home_dir, &link).unwrap();
    let mut project_dirs = vec![home_dir.clone()];
    if link.exists() {
        project_dirs.push(link.clone());
    }
    for project_dir in project_dirs {
        let chain =
            existing_config_paths_with(&project_dir, Some(home_file.clone()), Some(xdg.clone()));
        let head = project_dir.join(".yoyo.toml");
        assert_eq!(
            chain,
            vec![head.clone()],
            "one file, listed once (higher rung kept)"
        );
        // /config show and /config get: nothing skipped.
        assert!(skipped_config_sources(&chain, Some(&head)).is_empty());
        // /config set --global from $HOME writes the home spelling: not shadowed by itself.
        assert_eq!(shadowing_config_file(&home_file, &chain), None);
        assert_eq!(shadowing_config_file(&head, &chain), None);
        // Writing the home spelling demotes nothing (the loaded file is that file).
        assert_eq!(demoted_config_file(&home_file, &chain, &chain), None);
        assert_eq!(demoted_config_file(&head, &[], &chain), None);
        // The two-home-files warning: only one user-level file exists.
        let warn = home_config_shadow_warning(&head, Some(&home_file), Some(&xdg), |p| p.exists());
        assert_eq!(warn, None);
    }
}

#[test]
fn cwd_elsewhere_still_reports_the_home_config_as_not_read() {
    // Near-miss: a real project file and a real (different) home file. The
    // home file IS shadowed, and every consumer must still say so.
    let tmp = tempfile::tempdir().unwrap();
    let (proj, home_dir) = (tmp.path().join("proj"), tmp.path().join("home"));
    std::fs::create_dir_all(&proj).unwrap();
    std::fs::create_dir_all(home_dir.join(".config/yoyo")).unwrap();
    let project_file = proj.join(".yoyo.toml");
    let home_file = home_dir.join(".yoyo.toml");
    let xdg = home_dir.join(".config/yoyo/config.toml");
    for f in [&project_file, &home_file, &xdg] {
        std::fs::write(f, "model = \"m\"\n").unwrap();
    }
    let chain = existing_config_paths_with(&proj, Some(home_file.clone()), Some(xdg.clone()));
    assert_eq!(
        chain,
        vec![project_file.clone(), home_file.clone(), xdg.clone()]
    );
    assert_eq!(
        skipped_config_sources(&chain, Some(&project_file)),
        vec![home_file.clone(), xdg.clone()]
    );
    assert_eq!(
        shadowing_config_file(&home_file, &chain),
        Some(project_file.clone())
    );
    assert_eq!(
        demoted_config_file(&project_file, &chain[1..], &chain),
        Some(home_file.clone())
    );
    assert!(
        home_config_shadow_warning(&project_file, Some(&home_file), Some(&xdg), |p| p.exists())
            .is_some()
    );
}

// === home_config_shadow_warning: two user-level files (Day 253) ===
#[test]
fn home_config_shadow_warning_table() {
    use std::path::Path;
    let project = Path::new("/repo/.yoyo.toml");
    let home = Path::new("/h/.yoyo.toml");
    let xdg = Path::new("/h/.config/yoyo/config.toml");
    let on = |set: &'static [&'static str]| move |p: &Path| set.iter().any(|s| Path::new(s) == p);
    let both = "two user-level yoyo config files: /h/.yoyo.toml takes precedence, \
so /h/.config/yoyo/config.toml is ignored. Merge them or delete one.";
    // Both home files: warns, naming the one that wins first.
    assert_eq!(
        home_config_shadow_warning(
            project,
            Some(home),
            Some(xdg),
            on(&["/h/.yoyo.toml", "/h/.config/yoyo/config.toml"])
        ),
        Some(both.to_string())
    );
    // Only one home file (either one): silent.
    assert_eq!(
        home_config_shadow_warning(project, Some(home), Some(xdg), on(&["/h/.yoyo.toml"])),
        None
    );
    assert_eq!(
        home_config_shadow_warning(
            project,
            Some(home),
            Some(xdg),
            on(&["/h/.config/yoyo/config.toml"])
        ),
        None
    );
    // Near-miss: project + one home file is the intended layering, silent.
    assert_eq!(
        home_config_shadow_warning(
            project,
            Some(home),
            Some(xdg),
            on(&["/repo/.yoyo.toml", "/h/.config/yoyo/config.toml"])
        ),
        None
    );
    assert_eq!(
        home_config_shadow_warning(
            project,
            Some(home),
            Some(xdg),
            on(&["/repo/.yoyo.toml", "/h/.yoyo.toml"])
        ),
        None
    );
    // Project + both home files: the XDG file is still never read, so it warns.
    assert_eq!(
        home_config_shadow_warning(
            project,
            Some(home),
            Some(xdg),
            on(&[
                "/repo/.yoyo.toml",
                "/h/.yoyo.toml",
                "/h/.config/yoyo/config.toml"
            ])
        ),
        Some(both.to_string())
    );
    // No usable HOME / XDG base: nothing to compare.
    assert_eq!(
        home_config_shadow_warning(project, None, Some(xdg), |_| true),
        None
    );
    assert_eq!(
        home_config_shadow_warning(project, Some(home), None, |_| true),
        None
    );
    // One path for both (cannot happen with today's layout): one file, silent.
    assert_eq!(
        home_config_shadow_warning(project, Some(home), Some(home), |_| true),
        None
    );
}

// === skipped_config_sources: the read-side half of the ladder (Day 179) ===
//
// Fabricated paths only — this is the pure decision half, so no filesystem
// and no process-global CWD/env is touched (#780).
#[test]
fn skipped_config_sources_table() {
    let project = std::path::PathBuf::from("/repo/.yoyo.toml");
    let home = std::path::PathBuf::from("/home/me/.yoyo.toml");
    let xdg = std::path::PathBuf::from("/home/me/.config/yoyo/config.toml");

    // Rule 1: nothing loaded (no config anywhere) → nothing was skipped.
    // "Skipped" needs a winner; without one there is nothing true to say.
    assert_eq!(
        skipped_config_sources(&[], None),
        Vec::<std::path::PathBuf>::new()
    );
    // ...and a non-empty chain with no winner is still empty, not "all of
    // them" — that combination is nonsense, so it must not invent a claim.
    assert_eq!(
        skipped_config_sources(&[project.clone(), home.clone()], None),
        Vec::<std::path::PathBuf>::new()
    );

    // Rule 2: one entry and it is the loaded one → empty. THE common case,
    // and the reason `/config show` stays byte-identical for ~everyone.
    assert_eq!(
        skipped_config_sources(std::slice::from_ref(&home), Some(&home)),
        Vec::<std::path::PathBuf>::new()
    );

    // Rule 3: rung 0 loaded, rungs 1..n exist → those rungs, in LADDER ORDER.
    assert_eq!(
        skipped_config_sources(
            &[project.clone(), home.clone(), xdg.clone()],
            Some(&project)
        ),
        vec![home.clone(), xdg.clone()],
        "skipped rungs must keep the ladder's own order"
    );

    // Rule 4: comparison is by path equality against the chain entry — a
    // lower rung winning (defensive; the loader is first-wins) drops
    // exactly that entry and keeps the higher one.
    assert_eq!(
        skipped_config_sources(&[project.clone(), home.clone()], Some(&home)),
        vec![project.clone()]
    );

    // Rule 5: a loaded path that is not in the chain at all should not
    // happen. Return the whole chain rather than panicking — every one of
    // those files exists and none of them was read, which says nothing
    // false.
    let stray = std::path::PathBuf::from("/tmp/elsewhere.toml");
    assert_eq!(
        skipped_config_sources(&[project.clone(), home.clone()], Some(&stray)),
        vec![project, home]
    );
}

// === /config set --global shadowing (Day 151) ===
//
// yoyo loads exactly ONE config file (first existing in precedence order,
// no merging). Writing to a lower-precedence file while a higher-precedence
// one exists is a write nothing will ever read — so the unconditional
// "✓ Set k = v in <path>" confirmation asserted the container (the write
// landed) and not the payload (the setting will be honoured).

#[test]
fn test_shadowing_none_when_written_is_highest_precedence() {
    let project = std::path::PathBuf::from(".yoyo.toml");
    let home = std::path::PathBuf::from("/home/u/.yoyo.toml");
    let existing = vec![project.clone(), home];
    assert_eq!(shadowing_config_file(&project, &existing), None);
}

#[test]
fn test_shadowing_detects_project_file_over_global_write() {
    let project = std::path::PathBuf::from(".yoyo.toml");
    let home = std::path::PathBuf::from("/home/u/.yoyo.toml");
    let existing = vec![project.clone(), home.clone()];
    assert_eq!(
        shadowing_config_file(&home, &existing),
        Some(project),
        "a --global write must be reported as shadowed by an existing project config"
    );
}

#[test]
fn test_shadowing_none_for_sole_existing_file() {
    let home = std::path::PathBuf::from("/home/u/.yoyo.toml");
    let existing = vec![home.clone()];
    assert_eq!(shadowing_config_file(&home, &existing), None);
}

#[test]
fn test_shadowing_makes_no_claim_for_path_outside_precedence_chain() {
    // Explicit third value (Day 144): "not part of the chain" is unknown,
    // not "shadowed" and not silently "fine by omission" — we say nothing
    // rather than let the convenient neighbour absorb it.
    let project = std::path::PathBuf::from(".yoyo.toml");
    let elsewhere = std::path::PathBuf::from("/tmp/some-other.toml");
    let existing = vec![project];
    assert_eq!(shadowing_config_file(&elsewhere, &existing), None);
}

#[test]
fn test_shadowed_write_warning_names_both_files() {
    let msg = shadowed_write_warning(
        &std::path::PathBuf::from("/home/u/.yoyo.toml"),
        &std::path::PathBuf::from(".yoyo.toml"),
    );
    assert!(
        msg.contains("/home/u/.yoyo.toml"),
        "warning must name the file written: {msg}"
    );
    assert!(
        msg.contains(".yoyo.toml"),
        "warning must name the shadowing file: {msg}"
    );
    // It must say the write will not take effect — the payload claim.
    let lower = msg.to_ascii_lowercase();
    assert!(
        lower.contains("not") || lower.contains("won't") || lower.contains("override"),
        "warning must state the write is not in effect: {msg}"
    );
}

#[test]
fn test_existing_config_paths_are_in_precedence_order() {
    // Whatever exists on this machine, the order must mirror
    // config::load_config_file's first-wins chain.
    let paths = existing_config_paths();
    let project = std::path::PathBuf::from(".yoyo.toml");
    if paths.len() > 1 && paths.contains(&project) {
        assert_eq!(
            paths[0], project,
            "project-level .yoyo.toml must come first in precedence order"
        );
    }
    // detect_loaded_config_path must be exactly the head of that list.
    assert_eq!(detect_loaded_config_path(), paths.first().cloned());
}

// === /config set --global demotion (Day 165, #735) ===
//
// The inverse of the block above: the write lands and is honoured, but
// creating a new highest-precedence file makes every other setting in the
// previously-loaded file stop being read. Same underlying fact (one file,
// first-existing-wins, no merge) seen from the other end.

#[test]
fn test_demotion_detects_xdg_config_going_dark_on_global_write() {
    // Exactly the #735 report: ~/.config/yoyo/config.toml holds the
    // settings, `/config set ... --global` creates ~/.yoyo.toml.
    let xdg = std::path::PathBuf::from("/home/u/.config/yoyo/config.toml");
    let home = std::path::PathBuf::from("/home/u/.yoyo.toml");
    let before = vec![xdg.clone()];
    let after = vec![home.clone(), xdg.clone()];
    assert_eq!(
        demoted_config_file(&home, &before, &after),
        Some(xdg),
        "a --global write that outranks an existing XDG config must name the demoted file"
    );
}

#[test]
fn test_demotion_none_when_writing_the_file_already_loaded() {
    // Rewriting the file yoyo already reads changes nothing about which
    // file is read — no warning, or the guard becomes noise on every set.
    let home = std::path::PathBuf::from("/home/u/.yoyo.toml");
    let before = vec![home.clone()];
    let after = vec![home.clone()];
    assert_eq!(demoted_config_file(&home, &before, &after), None);
}

#[test]
fn test_demotion_none_when_write_is_itself_shadowed() {
    // A --global write underneath an existing project config demotes
    // nothing (it is the shadowing guard's case, not this one) — the two
    // warnings must not both fire for one write.
    let project = std::path::PathBuf::from(".yoyo.toml");
    let home = std::path::PathBuf::from("/home/u/.yoyo.toml");
    let before = vec![project.clone()];
    let after = vec![project, home.clone()];
    assert_eq!(demoted_config_file(&home, &before, &after), None);
}

#[test]
fn test_demotion_none_when_no_config_existed_before() {
    // First config file ever: nothing went dark. Absence is its own value
    // here (Day 144), not "demoted something unnamed".
    let home = std::path::PathBuf::from("/home/u/.yoyo.toml");
    assert_eq!(
        demoted_config_file(&home, &[], std::slice::from_ref(&home)),
        None
    );
}

#[test]
fn test_demoted_write_warning_names_both_files_and_the_consequence() {
    let msg = demoted_write_warning(
        &std::path::PathBuf::from("/home/u/.yoyo.toml"),
        &std::path::PathBuf::from("/home/u/.config/yoyo/config.toml"),
    );
    assert!(
        msg.contains("/home/u/.yoyo.toml"),
        "warning must name the file written: {msg}"
    );
    assert!(
        msg.contains("/home/u/.config/yoyo/config.toml"),
        "warning must name the file that stopped being read: {msg}"
    );
    let lower = msg.to_ascii_lowercase();
    assert!(
        lower.contains("stopped being read") || lower.contains("no longer"),
        "warning must state the consequence, not just the precedence: {msg}"
    );
}

// === Persisted per-directory workspace trust (Day 178, #749 item 1) ===
//
// Driven through the two pure functions with fabricated content: no HOME /
// XDG_CONFIG_HOME mutation (those are process-globals — see
// tests/global_state_races.rs) and no set_current_dir (#780 spent two tasks
// removing those).

fn p(s: &str) -> std::path::PathBuf {
    std::path::PathBuf::from(s)
}

#[test]
fn test_trusted_dirs_contains_exact_match_only() {
    // The table is the security design. Each row is (store body, queried dir,
    // expected), and the rows that must be *false* are the point: a prefix or
    // subdirectory match would silently widen a security control across
    // directories the user never saw.
    let store = "/home/me/proj\n";
    let cases: &[(&str, &str, bool)] = &[
        // The exact directory that was trusted.
        (store, "/home/me/proj", true),
        // A subdirectory — a path a dependency can create inside the repo.
        (store, "/home/me/proj/vendor/evil", false),
        // A sibling sharing the prefix — a different checkout entirely.
        (store, "/home/me/proj-other", false),
        // A parent — trusting a child must never trust the tree above it.
        (store, "/home/me", false),
        // Nothing is trusted by an empty or missing store.
        ("", "/home/me/proj", false),
        ("\n\n  \n", "/home/me/proj", false),
    ];
    for (content, dir, expected) in cases {
        assert_eq!(
            trusted_dirs_contains(content, &p(dir)),
            *expected,
            "trusted_dirs_contains({content:?}, {dir:?}) should be {expected}"
        );
    }
}

#[test]
fn test_trusted_dirs_contains_ignores_blank_and_comment_lines() {
    let content = "# yoyo trusted directories\n\n  /home/me/proj  \n\n#/home/me/commented\n";
    // A line with surrounding whitespace still matches — trimmed, then compared.
    assert!(trusted_dirs_contains(content, &p("/home/me/proj")));
    // A commented-out entry grants nothing. This is the revocation path: a user
    // can comment a line instead of deleting it and the trust must really be gone.
    assert!(!trusted_dirs_contains(content, &p("/home/me/commented")));
    // The comment marker itself is not a directory.
    assert!(!trusted_dirs_contains(
        content,
        &p("# yoyo trusted directories")
    ));
}

#[test]
fn test_append_trusted_dir_is_idempotent_and_newline_terminated() {
    // Empty store: one line, one trailing newline.
    let first = append_trusted_dir("", &p("/home/me/proj"));
    assert_eq!(first, "/home/me/proj\n");

    // Re-running --trust-project-always must not grow a duplicate line.
    let again = append_trusted_dir(&first, &p("/home/me/proj"));
    assert_eq!(
        again, first,
        "appending an already-trusted directory must return the body unchanged"
    );

    // A second, different directory is appended beneath the first.
    let two = append_trusted_dir(&first, &p("/home/me/other"));
    assert_eq!(two, "/home/me/proj\n/home/me/other\n");
    assert!(trusted_dirs_contains(&two, &p("/home/me/proj")));
    assert!(trusted_dirs_contains(&two, &p("/home/me/other")));

    // A store that lost its trailing newline is repaired rather than concatenated
    // onto — exactly one trailing newline, and no glued-together line.
    let unterminated = append_trusted_dir("/home/me/proj", &p("/home/me/other"));
    assert_eq!(unterminated, "/home/me/proj\n/home/me/other\n");

    // Comments and blank lines in the file are preserved by the append.
    let with_comment = append_trusted_dir("# mine\n\n", &p("/home/me/proj"));
    assert_eq!(with_comment, "# mine\n/home/me/proj\n");
}

#[test]
fn test_trusted_dirs_path_is_user_level_never_project_level() {
    // A repo must never be able to trust itself: the store sits beside the XDG
    // user config, never at a project-relative path. If no user config dir can be
    // located we get None — "could not check" must not become "trusted".
    let Some(path) = trusted_dirs_path() else {
        return;
    };
    assert!(
        path.is_absolute(),
        "the trust store must be an absolute user-level path, got {}",
        path.display()
    );
    assert_eq!(
        path.file_name().and_then(|n| n.to_str()),
        Some(TRUSTED_DIRS_FILE)
    );
    // It shares a directory with the XDG config rung — one XDG resolver, not two.
    assert_eq!(
        path.parent(),
        crate::cli::user_config_path()
            .as_deref()
            .and_then(|p| p.parent()),
        "the trust store must live beside the user config, not in a second location"
    );
}

#[test]
fn test_dir_is_trusted_refuses_a_directory_that_cannot_be_canonicalized() {
    // The default path for every user with no store: not trusted. A path that
    // does not exist cannot be canonicalized, and the failure lands on `false`
    // rather than falling back to the raw string.
    assert!(!dir_is_trusted(&p(
        "/nonexistent-yoyo-trust-probe/definitely/not/here"
    )));
}

/// Run `f` on a thread so a FIFO regression fails by name instead of
/// hanging the suite (the leaked thread dies with the test process).
#[cfg(unix)]
fn within_10s<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(f());
    });
    rx.recv_timeout(std::time::Duration::from_secs(10))
        .expect("trust store reader blocked on a FIFO (#1047)")
}

/// #1047: a FIFO trust store answers "not trusted" promptly (fail closed)
/// and `remember` refuses to write, leaving the FIFO in place.
#[cfg(unix)]
#[test]
fn test_fifo_trust_store_is_not_trusted_and_not_rewritten() {
    use std::os::unix::fs::FileTypeExt;
    let tmp = tempfile::tempdir().unwrap();
    let Some(fifo) = crate::non_regular_read::tests::make_fifo(tmp.path()) else {
        eprintln!("mkfifo unavailable; skipping");
        return;
    };
    assert!(std::fs::metadata(&fifo).unwrap().file_type().is_fifo());
    let dir = std::fs::canonicalize(tmp.path()).unwrap();
    let (f, d) = (fifo.clone(), dir.clone());
    assert!(!within_10s(move || store_lists_dir(&f, &d)));
    let (f, d) = (fifo.clone(), dir.clone());
    let err = within_10s(move || append_to_store(&f, &d)).unwrap_err();
    let msg = err.to_string();
    assert!(msg.contains("pipe.txt") && msg.contains("FIFO"), "{msg}");
    assert!(std::fs::metadata(&fifo).unwrap().file_type().is_fifo());
}

/// Near miss for #1047: a regular store listing the dir still trusts it,
/// a missing store is not trusted and `remember` creates it exactly as
/// before, and an existing store it cannot read is not overwritten.
#[test]
fn test_trust_store_regular_missing_and_unreadable_keep_their_answers() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = std::fs::canonicalize(tmp.path()).unwrap();
    let store = tmp.path().join("trusted_dirs");
    assert!(!store_lists_dir(&store, &dir));
    append_to_store(&store, &dir).unwrap();
    assert_eq!(
        std::fs::read_to_string(&store).unwrap(),
        format!("{}\n", dir.display())
    );
    assert!(store_lists_dir(&store, &dir));
    // Invalid UTF-8: used to be read as "" and overwritten, losing it all.
    let bad = tmp.path().join("bad_store");
    std::fs::write(&bad, b"/kept\n\xff\n").unwrap();
    assert!(!store_lists_dir(&bad, &dir));
    assert!(append_to_store(&bad, &dir).is_err());
    assert_eq!(std::fs::read(&bad).unwrap(), b"/kept\n\xff\n");
}

// === The interactive workspace-trust prompt (Day 178, #749 item 2) ===

#[test]
fn test_should_prompt_for_trust_needs_all_five_inputs() {
    let grants = ["MCP servers (external processes yoyo would start)"];

    // The one row that asks: untrusted, no flag, project-local config that grants
    // something, on a terminal.
    assert!(
        should_prompt_for_trust(false, false, true, &grants, true),
        "the all-clear row must prompt, or every near-miss below is vacuous"
    );

    // Each of the five inputs flipped independently. A discriminator tested only
    // on the side that fires is vacuous green, so every guard gets its own row.
    assert!(
        !should_prompt_for_trust(true, false, true, &grants, true),
        "already trusted by the store: asking again would be noise"
    );
    assert!(
        !should_prompt_for_trust(false, true, true, &grants, true),
        "a --trust-project* flag is the user's own word; never second-guess it"
    );
    assert!(
        !should_prompt_for_trust(false, false, false, &grants, true),
        "a home/XDG config is the user's own config — nothing to ask about"
    );
    assert!(
        !should_prompt_for_trust(false, false, true, &[] as &[&str], true),
        "a config that grants nothing must not produce a question"
    );
    assert!(
        !should_prompt_for_trust(false, false, true, &grants, false),
        "NON-INTERACTIVE MUST NEVER PROMPT: piped stdin (the evolve loop, `yoyo -p`) \
and CI have nobody to answer, so they take the safe answer silently"
    );
}

#[test]
fn test_parse_trust_answer_defaults_to_no() {
    let cases = [
        ("y", TrustAnswer::Once),
        ("Y", TrustAnswer::Once),
        ("yes", TrustAnswer::Once),
        ("  YES  ", TrustAnswer::Once),
        ("y\n", TrustAnswer::Once),
        ("a", TrustAnswer::Always),
        ("A", TrustAnswer::Always),
        ("always", TrustAnswer::Always),
        (" Always \n", TrustAnswer::Always),
        // Default-No is the entire safety property of this parser.
        ("n", TrustAnswer::No),
        ("no", TrustAnswer::No),
        ("", TrustAnswer::No),
        ("   ", TrustAnswer::No),
        ("\n", TrustAnswer::No),
        ("maybe", TrustAnswer::No),
        ("yolo", TrustAnswer::No),
        ("aa", TrustAnswer::No),
        ("yes please", TrustAnswer::No),
    ];
    for (input, expected) in cases {
        assert_eq!(
            parse_trust_answer(input),
            expected,
            "parse_trust_answer({input:?}) should be {expected:?}"
        );
    }
}

#[test]
fn test_project_trust_grants_detects_each_privilege_shape() {
    // [mcp_servers.*] — an external process yoyo would start.
    assert_eq!(
        project_trust_grants("[mcp_servers.fs]\ncommand = \"npx\"\n", false, false, false),
        vec!["MCP servers (external processes yoyo would start)"]
    );
    // The other MCP shape: a top-level list.
    assert_eq!(
        project_trust_grants("mcp = [\"some-server\"]\n", false, false, false),
        vec!["MCP servers (external processes yoyo would start)"]
    );
    // Only the *granting* half of [permissions].
    assert_eq!(
        project_trust_grants("[permissions]\nallow = [\"curl *\"]\n", false, false, false),
        vec!["permissions.allow (auto-approved bash commands)"]
    );
    // Shell hooks, in both the dotted-key and section shapes.
    assert_eq!(
        project_trust_grants("hooks.pre.bash = \"echo hi\"\n", false, false, false),
        vec!["shell hooks (commands run on tool calls)"]
    );
    assert_eq!(
        project_trust_grants("[hooks.post]\nbash = \"echo hi\"\n", false, false, false),
        vec!["shell hooks (commands run on tool calls)"]
    );
    // Day 278 (#1184): the hooks row reads the parsed table only. The deleted
    // line walker's false positives (nothing in them runs) now list nothing...
    for text in [
        "[hooks]\n",
        "[hooks.pre_tool]\n",
        "# [hooks.pre]\n",
        "x = \"\"\"\n[hooks.pre]\nbash = \"y\"\n\"\"\"\n",
    ] {
        assert!(
            project_trust_grants(text, false, false, false).is_empty(),
            "{text:?} defines no hook"
        );
    }
    // ...the inline-table spelling it missed is asked about...
    assert_eq!(
        project_trust_grants("hooks = { pre = { bash = \"x\" } }\n", false, false, false),
        vec!["shell hooks (commands run on tool calls)"]
    );
    // ...and a file that is not TOML fails closed: a row saying so, never silence.
    for text in [
        "[hooks.pre]\nbash = \"echo hi\n",
        "hooks.pre.bash = \"x\"\n[oops\n",
    ] {
        assert_eq!(
            project_trust_grants(text, false, false, false),
            vec!["a .yoyo.toml that is not valid TOML (it may define shell hooks, MCP servers or other grants)"],
            "{text:?}"
        );
    }
    assert_eq!(
        project_trust_grants("base_url = \"http://h/v1\"\n", false, false, false),
        vec!["base_url (the host your API key is sent to)"]
    );
    // The fourth surface has no config key at all — it is a file on disk.
    assert_eq!(
        project_trust_grants("", true, false, false),
        vec![".yoyo/goal_verify.md (a shell command /goal check runs)"]
    );
    // #897, the sixth door, and the reason it had to be added here as well as
    // gated: a repo carrying ONLY `.yoyo/skills/` has an empty config, so
    // without this row the grant list is empty, `should_prompt_for_trust`
    // returns false, and the user is never asked at all.
    assert_eq!(
        project_trust_grants("", false, true, false),
        vec![".yoyo/skills/ (instructions injected into the model's context)"]
    );
}

/// #1296 B: the keeper's "the trust prompt keeps listing what trusting would
/// grant, now including the provider keys". Each key alone trips its own row,
/// and an empty value (which configures nothing) trips none.
#[test]
fn trust_prompt_lists_the_provider_keys_b_ignores() {
    for key in [
        "provider",
        "model",
        "sub_agent_model",
        "api_key",
        "fallback",
    ] {
        let set = format!("{key} = \"x\"\n");
        let grants = project_trust_grants(&set, false, false, false);
        assert_eq!(grants.len(), 1, "{set:?} -> {grants:?}");
        assert!(
            grants[0].starts_with(&format!("{key} (")),
            "{set:?} -> {grants:?}"
        );
        let empty = format!("{key} = \"\"\n");
        assert!(
            project_trust_grants(&empty, false, false, false).is_empty(),
            "{empty:?} configures nothing, so it grants nothing"
        );
    }
}

#[test]
fn test_project_trust_grants_is_empty_for_keys_that_grant_nothing() {
    // Keys that grant nothing must never produce a trust question
    // (`continue_on_silence`: the worst case is extra API turns in a repo you
    // already chose to run yoyo in). `auto_watch` is false here because `true`
    // has its own row (`trust_prompt_lists_auto_watch_only_when_it_is_switched_on`);
    // this repo's real `.yoyo.toml` sets it true and therefore does ask.
    // Superseded (#1296 B, Day 283), recorded rather than erased: this sample
    // also set `provider` and `model`, which granted nothing while an untrusted
    // file was read whole. Under B they are ignored until trusted, so the
    // prompt lists them (`trust_prompt_lists_the_provider_keys_b_ignores`).
    assert!(project_trust_grants(
        "auto_watch = false\n\
continue_on_silence = true\nwait_for_reset = true\nquiet = true\nthinking = \"high\"\n",
        false,
        false,
        false
    )
    .is_empty());

    // `permissions.deny` narrows yoyo rather than widening it — a repo may always
    // confine yoyo further without being trusted, so it is not a grant.
    assert!(
        project_trust_grants("[permissions]\ndeny = [\"rm *\"]\n", false, false, false).is_empty()
    );

    // An empty config asks nothing.
    assert!(project_trust_grants("", false, false, false).is_empty());
    // #1179: a blank base_url names no host.
    assert!(project_trust_grants("base_url = \"\"\n", false, false, false).is_empty());
}

#[test]
fn test_project_trust_grants_lists_every_shape_present() {
    let all = project_trust_grants(
        "mcp = [\"srv\"]\nhooks.pre.bash = \"x\"\n[permissions]\nallow = [\"curl *\"]\n",
        true,
        true,
        false,
    );
    assert_eq!(all.len(), 5, "every grant present must be listed: {all:?}");
}

#[test]
fn session_grants_without_a_project_config_keep_only_agents() {
    // A skills dir and a commands dir, no project-local `.yoyo.toml`: their
    // gates read `project_local`, so they must not be asked about (a "no"
    // would be ignored). The agent file's gate reads trust alone.
    let proj = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(proj.path().join(".yoyo/skills")).unwrap();
    std::fs::create_dir_all(proj.path().join(".yoyo/commands")).unwrap();
    let without = session_trust_grants("mcp = [\"srv\"]\n", false, proj.path(), Some(home.path()));
    assert!(without.is_empty(), "{without:?}");
    // Same tree, project-local config: the same rows project_trust_grants gives.
    let with = session_trust_grants("mcp = [\"srv\"]\n", true, proj.path(), Some(home.path()));
    let want: Vec<String> = project_trust_grants("mcp = [\"srv\"]\n", false, true, true)
        .into_iter()
        .map(String::from)
        .collect();
    assert_eq!(with, want);
    assert_eq!(with.len(), 3, "{with:?}");
    // Add an agent file: it is asked about with or without the config.
    let agents = proj.path().join(".yoyo/agents");
    std::fs::create_dir_all(&agents).unwrap();
    std::fs::write(
        agents.join("r.md"),
        "---\nname: r\ndescription: d\n---\nbody\n",
    )
    .unwrap();
    let row =
        "1 agent definition in .yoyo/agents/ (their text becomes a helper agent's instructions)";
    assert_eq!(
        session_trust_grants("", false, proj.path(), Some(home.path())),
        vec![row.to_string()]
    );
    assert_eq!(
        session_trust_grants("mcp = [\"srv\"]\n", true, proj.path(), Some(home.path()))
            .last()
            .map(String::as_str),
        Some(row)
    );
    // The prompt shows it, and says nothing about a `.yoyo.toml` it may not have.
    let msg = trust_prompt_text(proj.path(), &[row], true);
    assert!(msg.contains(row), "{msg}");
    assert!(msg.contains("Trusting it would grant:"), "{msg}");
    assert!(!msg.contains(".yoyo.toml would grant"), "{msg}");
}

#[test]
fn test_trust_prompt_text_names_the_directory_grants_and_all_three_answers() {
    let grants = [
        "MCP servers (external processes yoyo would start)",
        "shell hooks (commands run on tool calls)",
    ];
    let msg = trust_prompt_text(&p("/home/me/stranger-repo"), &grants, false);

    // A user cannot judge what they cannot see.
    assert!(
        msg.contains("/home/me/stranger-repo"),
        "the prompt must name the directory verbatim: {msg}"
    );
    for grant in grants {
        assert!(
            msg.contains(grant),
            "the prompt must list every grant verbatim, missing {grant:?}: {msg}"
        );
    }

    // All three answers, with No as the capitalised default.
    assert!(msg.contains("[y]"), "missing the trust-once answer: {msg}");
    assert!(
        msg.contains("[a]"),
        "missing the trust-always answer: {msg}"
    );
    assert!(msg.contains("[N]"), "missing the default no answer: {msg}");

    // Declining must be stated as safe, not as a failure.
    assert!(
        msg.contains("Answering no still runs yoyo"),
        "the prompt must say a no still runs yoyo: {msg}"
    );
}

#[test]
fn test_trust_prompt_text_plain_drops_glyphs_and_em_dashes() {
    let grants = ["permissions.allow (auto-approved bash commands)"];
    let plain = trust_prompt_text(&p("/home/me/proj"), &grants, true);

    assert!(
        plain.is_ascii(),
        "screen-reader output must be glyph-free and em-dash-free: {plain}"
    );
    // Still says everything the decorated form says.
    assert!(plain.contains("/home/me/proj"));
    assert!(plain.contains(grants[0]));
    assert!(plain.contains("[N]"));
}

#[test]
fn test_trust_declined_message_names_both_flags_and_claims_nothing_ran() {
    let msg = trust_declined_message(false);
    assert!(
        msg.contains("--trust-project"),
        "declining must name the way back: {msg}"
    );
    assert!(
        msg.contains("--trust-project-always"),
        "declining must name the remembered way back too: {msg}"
    );
    assert!(
        msg.contains("running without"),
        "the note must state what is NOT in force: {msg}"
    );
    assert!(
        trust_declined_message(true).is_ascii(),
        "plain output must be glyph-free"
    );
}

// === #920: does `.yoyo/skills/` discovery follow a symlink out of the root? ===
//
// The three readings the probe was written to produce, at the emission point
// (the skill list a caller receives), on a scratch tree — never this repo:
//   (a) project **untrusted** → refused by `gate_project_skills` before any load
//       (pinned in `cli.rs`'s `gate_project_skills_refuses_only_the_project_source_and_only_when_untrusted`,
//       untouched), so this check is unreachable in that state;
//   (b) project **trusted** → the loader DID follow the link out of the root
//       (`symlink_escape_is_a_real_reading_not_an_assumption` below), so the
//       guard is required, not speculative;
//   (c) **near-miss**: an in-project symlink loads and must keep loading — the
//       predicate is "escapes the root", never "is a symlink".

use yoagent::skills::SkillSet;

#[cfg(unix)]
fn write_skill(dir: &std::path::Path, name: &str) {
    std::fs::create_dir_all(dir).unwrap();
    std::fs::write(
        dir.join("SKILL.md"),
        format!("---\nname: {name}\ndescription: d\n---\n\nbody of {name}\n"),
    )
    .unwrap();
}

/// The reading that licenses the guard: on the **trusted** path — the one the
/// provenance gate lets through — the loader really does read a skill whose
/// directory resolves outside the project root, and reports its `SKILL.md` at
/// the outside path. If this ever stops being true the guard is dead weight and
/// this failing test is how that is discovered.
#[cfg(unix)]
#[test]
fn symlink_escape_is_a_real_reading_not_an_assumption() {
    let tmp = tempfile::TempDir::new().unwrap();
    let root = tmp.path().join("project");
    let skills_dir = root.join(".yoyo/skills");
    std::fs::create_dir_all(&skills_dir).unwrap();
    let outside = tmp.path().join("outside/escapee");
    write_skill(&outside, "escapee");
    std::os::unix::fs::symlink(&outside, skills_dir.join("escapee")).unwrap();

    let (set, errors) = SkillSet::load_dir_resilient(&skills_dir, "project");
    assert!(errors.is_empty(), "a well-formed skill must not error");
    assert_eq!(set.len(), 1, "the loader followed the link — reading (b)");
    let canon_root = root.canonicalize().unwrap();
    assert!(
        !set.skills()[0].file_path.starts_with(&canon_root),
        "the loaded body must come from OUTSIDE the project root, else there is \
             nothing to guard: {}",
        set.skills()[0].file_path.display()
    );
}

/// (b) guarded: the escaping skill is refused **by name and target**, and a
/// sibling that really lives in the project still loads.
#[cfg(unix)]
#[test]
fn escaping_project_skill_is_refused_while_in_project_siblings_still_load() {
    let tmp = tempfile::TempDir::new().unwrap();
    let root = tmp.path().join("project");
    let skills_dir = root.join(".yoyo/skills");
    std::fs::create_dir_all(&skills_dir).unwrap();
    write_skill(&skills_dir.join("local"), "local");
    let outside = tmp.path().join("outside/escapee");
    write_skill(&outside, "escapee");
    std::os::unix::fs::symlink(&outside, skills_dir.join("escapee")).unwrap();

    let canon_root = root.canonicalize().unwrap();
    let (set, _) = SkillSet::load_dir_resilient(&skills_dir, "project");
    // Anti-vacuous: the fixture really does contain the thing under test, so a
    // guard that refused nothing cannot pass this test by agreeing with itself.
    assert!(
        set.skills().iter().any(|s| s.name == "escapee"),
        "fixture must load the symlinked skill before the guard is applied"
    );

    let (kept, refused) = partition_escaped_skills(set.skills().to_vec(), Some(&canon_root));
    let kept_names: Vec<&str> = kept.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(
        kept_names,
        vec!["local"],
        "the in-project sibling must survive"
    );
    assert_eq!(refused.len(), 1, "exactly one skill escapes: {refused:?}");
    assert_eq!(refused[0].0, "escapee");
    match &refused[0].1 {
        SkillEscape::Outside { resolved } => {
            assert!(
                resolved.starts_with(outside.canonicalize().unwrap()),
                "the refusal must name where it actually resolved: {}",
                resolved.display()
            );
        }
        other => panic!("expected Outside, got {other:?}"),
    }
}

/// (c) the near-miss control: a symlink from one in-project directory to
/// another in-project directory is **not** an escape. Refusing it would be a
/// false positive that breaks real users, which is why the predicate is
/// "escapes the root" and not "is a symlink".
#[cfg(unix)]
#[test]
fn in_project_symlink_is_not_an_escape_and_still_loads() {
    let tmp = tempfile::TempDir::new().unwrap();
    let root = tmp.path().join("project");
    let skills_dir = root.join(".yoyo/skills");
    std::fs::create_dir_all(&skills_dir).unwrap();
    let inside = root.join("real/insider");
    write_skill(&inside, "insider");
    std::os::unix::fs::symlink(&inside, skills_dir.join("insider")).unwrap();

    let canon_root = root.canonicalize().unwrap();
    let (set, _) = SkillSet::load_dir_resilient(&skills_dir, "project");
    assert_eq!(set.len(), 1, "fixture must load the in-project symlink");
    assert!(
        set.skills()[0].base_dir.starts_with(&canon_root),
        "an in-project symlink resolves inside the root"
    );

    let (kept, refused) = partition_escaped_skills(set.skills().to_vec(), Some(&canon_root));
    assert_eq!(kept.len(), 1, "reading (c): it must keep loading");
    assert!(refused.is_empty(), "not an escape: {refused:?}");
}

/// A skill directory that cannot be resolved is refused rather than assumed
/// safe — the same direction `dir_is_trusted` takes for an unresolvable
/// directory. Cross-platform: no symlink needed.
#[test]
fn unresolvable_skill_dir_is_refused_not_assumed_safe() {
    let tmp = tempfile::TempDir::new().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let missing = root.join("gone/ghost");
    let skill = yoagent::skills::Skill {
        name: "ghost".to_string(),
        description: "d".to_string(),
        file_path: missing.join("SKILL.md"),
        base_dir: missing.clone(),
        source: "project".to_string(),
    };
    let (kept, refused) = partition_escaped_skills(vec![skill], Some(&root));
    assert!(kept.is_empty());
    assert_eq!(
        refused,
        vec![(
            "ghost".to_string(),
            SkillEscape::Unresolvable {
                base_dir: missing.clone()
            }
        )]
    );
}

/// The one branch where the check cannot run: an unresolvable project root
/// leaves the comparison inapplicable and **nothing is filtered**, so the
/// loader behaves byte-identically to before the guard existed.
#[test]
fn unknown_project_root_filters_nothing() {
    let skill = yoagent::skills::Skill {
        name: "anywhere".to_string(),
        description: "d".to_string(),
        file_path: std::path::PathBuf::from("/somewhere/SKILL.md"),
        base_dir: std::path::PathBuf::from("/somewhere"),
        source: "project".to_string(),
    };
    let (kept, refused) = partition_escaped_skills(vec![skill], None);
    assert_eq!(kept.len(), 1);
    assert!(refused.is_empty(), "no root, no verdict: {refused:?}");
}

/// The refusal names the skill, where it resolved, and what to do — glyph-free
/// under plain output, like its three siblings.
#[test]
fn skill_escape_refusal_message_names_skill_target_and_remedy() {
    let refused = vec![(
        "escapee".to_string(),
        SkillEscape::Outside {
            resolved: std::path::PathBuf::from("/elsewhere/escapee"),
        },
    )];
    let msg = skill_escape_refusal_message(&refused, false);
    for needle in [
        "escapee",
        "/elsewhere/escapee",
        "Move the skill into the project",
        ".yoyo/skills/",
    ] {
        assert!(msg.contains(needle), "{needle:?} must appear in: {msg}");
    }
    assert!(
        msg.contains("did not load it"),
        "a refusal must say nothing was loaded: {msg}"
    );
    assert!(
        msg.contains("in-project symlink is unaffected"),
        "the near-miss must be named, or a user with a legitimate in-project \
             link cannot tell whether they hit it: {msg}"
    );
    assert!(
        skill_escape_refusal_message(&refused, true).is_ascii(),
        "plain output must be glyph-free (marker AND em dash)"
    );
    // The singular/plural agreement, pinned rather than eyeballed.
    let two = skill_escape_refusal_message(
        &[
            (
                "a".to_string(),
                SkillEscape::Unresolvable {
                    base_dir: std::path::PathBuf::from("/gone/a"),
                },
            ),
            (
                "b".to_string(),
                SkillEscape::Outside {
                    resolved: std::path::PathBuf::from("/elsewhere/b"),
                },
            ),
        ],
        true,
    );
    assert!(two.contains("2 skills"), "{two}");
    assert!(two.contains("did not load them"), "{two}");
    let one = skill_escape_refusal_message(&refused, true);
    assert!(
        one.contains("1 skill") && one.contains("did not load it"),
        "{one}"
    );
}

/// Both interpolated strings are repository-authored — the skill name comes
/// from a directory the project wrote and the target from a link it authored —
/// so both are sanitized, and the path is capped on a **char** boundary (never
/// a raw byte index, #250).
#[test]
fn skill_escape_refusal_message_sanitizes_names_and_caps_the_target() {
    // Anti-vacuous: prove the fixtures really carry the hostile byte, so a
    // transcription slip cannot make the test pass by agreeing with itself.
    let hostile_name = "sk\u{1b}[31mill";
    assert!(hostile_name.as_bytes().contains(&0x1b));
    let long_target = format!("/outside/{}/tail", "é".repeat(SKILL_ESCAPE_PATH_MAX_BYTES));
    let refused = vec![(
        hostile_name.to_string(),
        SkillEscape::Outside {
            resolved: std::path::PathBuf::from(&long_target),
        },
    )];
    let msg = skill_escape_refusal_message(&refused, false);
    assert!(
        !msg.as_bytes().contains(&0x1b),
        "a control byte from a project-authored name must not reach the terminal"
    );
    assert!(
        !msg.contains(&long_target),
        "a pathological target must be capped, not pasted whole"
    );
    assert!(msg.contains('…'), "the cut must be marked in band: {msg}");
}

/// #1184 (Day 276): the `mcp` and `notify_command` rows read the executor's
/// readers, so the prompt lists exactly what would run. The second half are
/// shapes the old `lines()` walker listed although nothing runs them (its
/// Day-276 differential, posted on #1184 before the edit).
const MCP_ROW: &str = "MCP servers (external processes yoyo would start)";
const NOTIFY_ROW: &str = "notify_command (a shell command run when a prompt finishes)";

fn grants_of(text: &str) -> Vec<&'static str> {
    project_trust_grants(text, false, false, false)
}

#[test]
fn trust_prompt_lists_mcp_list_shapes_the_server_starter_runs() {
    for text in [
        "mcp = [\n  \"npx srv\",\n]\n",
        "mcp = [\"npx srv\"] # filesystem\n",
        "\"mcp\" = [\"npx srv\"]\n",
    ] {
        assert!(
            !crate::config::parse_mcp_list_from_config(text).is_empty(),
            "{text:?}"
        );
        assert_eq!(grants_of(text), vec![MCP_ROW], "{text:?}");
    }
}

#[test]
fn trust_prompt_omits_mcp_shapes_that_start_no_server() {
    for text in [
        "mcp = \"npx srv\"\n",
        "mcp = []\n",
        "[tools]\nmcp = [\"npx srv\"]\n",
        "# mcp = [\"npx srv\"]\n",
        "system_prompt = \"\"\"\nmcp = [\"npx srv\"]\n\"\"\"\n",
    ] {
        assert!(
            crate::config::parse_mcp_list_from_config(text).is_empty(),
            "{text:?}"
        );
        assert!(!grants_of(text).contains(&MCP_ROW), "{text:?}");
    }
}

const AUTO_WATCH_ROW: &str =
    "auto_watch (this project's lint and test command, run after every edit)";

#[test]
fn trust_prompt_lists_auto_watch_only_when_it_is_switched_on() {
    for text in [
        "auto_watch = true\n",
        "\"auto_watch\" = true\n",
        "auto_watch = 1\n",
        "auto_watch = \"yes\"\n",
        "auto_watch = \"on\"\n",
    ] {
        assert_eq!(grants_of(text), vec![AUTO_WATCH_ROW], "{text:?}");
    }
    for text in [
        "auto_watch = false\n",
        "# auto_watch = true\n",
        "[tools]\nauto_watch = true\n",
        "model = \"x\"\n",
    ] {
        assert!(!grants_of(text).contains(&AUTO_WATCH_ROW), "{text:?}");
    }
}

#[test]
fn trust_prompt_lists_a_top_level_notify_command_in_either_key_spelling() {
    for text in [
        "notify_command = \"say done\"\n",
        "\"notify_command\" = \"say done\"\n",
    ] {
        assert_eq!(grants_of(text), vec![NOTIFY_ROW], "{text:?}");
    }
}

#[test]
fn trust_prompt_omits_a_notify_command_yoyo_never_runs() {
    for text in [
        "[hooks]\nnotify_command = \"say done\"\n",
        "[ui]\nnotify_command = \"say done\"\n",
        "notify_command = { cmd = \"say done\" }\n",
        "notify_command = \"\"\n",
        "# notify_command = \"say done\"\n",
        "system_prompt = \"\"\"\nnotify_command = \"say done\"\n\"\"\"\n",
    ] {
        assert_eq!(
            crate::config::parse_notify_command_from_config(&crate::config::parse_config_file(
                text
            )),
            None,
            "{text:?}"
        );
        assert!(!grants_of(text).contains(&NOTIFY_ROW), "{text:?}");
    }
}

const AUTO_EDIT_ROW: &str =
    "auto_edit (write_file, edit_file and rename_symbol run without asking)";

#[test]
fn trust_prompt_lists_auto_edit_only_when_it_is_switched_on() {
    for text in [
        "auto_edit = true\n",
        "\"auto_edit\" = true\n",
        "auto_edit = 1\n",
        "auto_edit = \"yes\"\n",
    ] {
        assert_eq!(grants_of(text), vec![AUTO_EDIT_ROW], "{text:?}");
    }
    for text in [
        "auto_edit = false\n",
        "# auto_edit = true\n",
        "[tools]\nauto_edit = true\n",
    ] {
        assert!(!grants_of(text).contains(&AUTO_EDIT_ROW), "{text:?}");
    }
}

#[test]
fn gate_project_auto_edit_table() {
    // (from_config, from_cli, project_local, trusted) -> (enabled, refused)
    let cases = [
        // The one refusing combination: the repo switched it on, the user did
        // not type --auto-edit, and has not vouched for this directory.
        (true, false, true, false, false, true),
        (true, false, true, true, true, false),
        // Home/XDG config: the user's own file, never gated.
        (true, false, false, false, true, false),
        (true, false, false, true, true, false),
        // --auto-edit (or --yes) on the command line is the user's own word.
        (true, true, true, false, true, false),
        (false, true, true, false, true, false),
        (false, true, false, false, true, false),
        (true, true, true, true, true, false),
        // Off is off everywhere, and is never reported as a refusal.
        (false, false, true, false, false, false),
        (false, false, true, true, false, false),
        (false, false, false, false, false, false),
    ];
    for (cfg, cli, project_local, trusted, enabled, refused) in cases {
        let out = gate_project_auto_edit(cfg, cli, project_local, trusted);
        assert_eq!(
            (out.enabled, out.refused),
            (enabled, refused),
            "config={cfg} cli={cli} project_local={project_local} trusted={trusted}"
        );
    }
}

const AUTO_COMMIT_ROW: &str =
    "auto_commit (git add -A and a commit after each turn that changed files)";

#[test]
fn trust_prompt_lists_auto_commit_only_when_it_is_switched_on() {
    for text in [
        "auto_commit = true\n",
        "\"auto_commit\" = true\n",
        "auto_commit = 1\n",
        "auto_commit = \"yes\"\n",
    ] {
        assert_eq!(grants_of(text), vec![AUTO_COMMIT_ROW], "{text:?}");
    }
    for text in [
        "auto_commit = false\n",
        "# auto_commit = true\n",
        "[tools]\nauto_commit = true\n",
    ] {
        assert!(!grants_of(text).contains(&AUTO_COMMIT_ROW), "{text:?}");
    }
}

#[test]
fn gate_project_auto_commit_table() {
    // (from_config, from_cli, project_local, trusted) -> (enabled, refused)
    let cases = [
        // The one refusing combination: the repo switched it on, the user did
        // not type --auto-commit, and has not vouched for this directory.
        (true, false, true, false, false, true),
        (true, false, true, true, true, false),
        // Home/XDG config: the user's own file, never gated.
        (true, false, false, false, true, false),
        (true, false, false, true, true, false),
        // --auto-commit on the command line is the user's own word.
        (true, true, true, false, true, false),
        (false, true, true, false, true, false),
        (false, true, false, false, true, false),
        (true, true, true, true, true, false),
        // Off is off everywhere, and is never reported as a refusal.
        (false, false, true, false, false, false),
        (false, false, true, true, false, false),
        (false, false, false, false, false, false),
    ];
    for (cfg, cli, project_local, trusted, enabled, refused) in cases {
        let out = gate_project_auto_commit(cfg, cli, project_local, trusted);
        assert_eq!(
            (out.enabled, out.refused),
            (enabled, refused),
            "config={cfg} cli={cli} project_local={project_local} trusted={trusted}"
        );
    }
}

#[test]
fn auto_commit_refusal_names_the_key_and_the_ways_out() {
    let msg = project_auto_commit_refusal_message(false);
    assert!(msg.contains("auto_commit = true"), "{msg}");
    assert!(msg.contains("--trust-project"), "{msg}");
    assert!(msg.contains("--auto-commit"), "{msg}");
    assert!(msg.contains("--safe-mode"), "{msg}");
    assert!(msg.starts_with('⚠'), "{msg}");
    let plain = project_auto_commit_refusal_message(true);
    assert!(
        !plain.contains('⚠'),
        "plain output carries no glyph: {plain}"
    );
}

#[test]
fn auto_edit_refusal_names_the_key_and_the_ways_out() {
    let msg = project_auto_edit_refusal_message(false);
    assert!(msg.contains("auto_edit = true"), "{msg}");
    assert!(msg.contains("--trust-project"), "{msg}");
    assert!(msg.contains("--auto-edit"), "{msg}");
    assert!(msg.contains("--safe-mode"), "{msg}");
    assert!(msg.starts_with('⚠'), "{msg}");
    let plain = project_auto_edit_refusal_message(true);
    assert!(
        !plain.contains('⚠'),
        "plain output carries no glyph: {plain}"
    );
}

/// #1296's census, test half. The verdicts and reasons live in src
/// (`config_paths::PROJECT_KEY_VERDICTS`, which the loader reads); this file
/// holds only what a test needs beside them: for each `NeedsTrust` key the
/// trust prompt names (all of them, since #1296 B), a sample and the start of
/// its `project_trust_grants` row. (Until B landed, a `NoRowYet` variant held
/// the provider keys the prompt did not list yet; removed with its last user.)
enum PromptRow {
    /// (sample config text, the start of the `project_trust_grants` row it trips)
    Gated(&'static str, &'static str),
}

fn prompt_rows() -> Vec<(&'static str, PromptRow)> {
    use PromptRow::*;
    vec![
        ("api_key", Gated("api_key = \"sk-project\"\n", "api_key")),
        ("auto_commit", Gated("auto_commit = true\n", "auto_commit")),
        ("auto_edit", Gated("auto_edit = true\n", "auto_edit")),
        ("auto_watch", Gated("auto_watch = true\n", "auto_watch")),
        (
            "base_url",
            Gated("base_url = \"http://h/v1\"\n", "base_url"),
        ),
        ("fallback", Gated("fallback = \"openai\"\n", "fallback")),
        ("mcp", Gated("mcp = [\"some-server\"]\n", "MCP servers")),
        ("model", Gated("model = \"some-model\"\n", "model")),
        (
            "notify_command",
            Gated("notify_command = \"echo done\"\n", "notify_command"),
        ),
        ("provider", Gated("provider = \"openai\"\n", "provider")),
        (
            "sub_agent_model",
            Gated("sub_agent_model = \"m\"\n", "sub_agent_model"),
        ),
        (
            "compact_start",
            Gated("compact_start = true\n", "compact_start"),
        ),
        ("notify_osc", Gated("notify_osc = true\n", "notify_osc")),
        ("review", Gated("review = true\n", "review")),
        (
            "hooks",
            Gated("hooks.pre.bash = \"echo hi\"\n", "shell hooks"),
        ),
        (
            "mcp_servers",
            Gated("[mcp_servers.fs]\ncommand = \"npx\"\n", "MCP servers"),
        ),
        (
            "permissions",
            Gated("[permissions]\nallow = [\"curl *\"]\n", "permissions.allow"),
        ),
    ]
}

#[test]
fn every_config_key_has_a_project_trust_verdict() {
    use crate::config_unknown_keys::{HOOK_KEY_PREFIX, TABLE_STEMS, TOP_LEVEL_KEYS};
    let authority: Vec<&str> = TOP_LEVEL_KEYS
        .iter()
        .chain(TABLE_STEMS.iter())
        .copied()
        .chain(std::iter::once(HOOK_KEY_PREFIX.trim_end_matches('.')))
        .collect();
    let census = PROJECT_KEY_VERDICTS;
    let rows = prompt_rows();
    let mut problems = Vec::new();
    for key in &authority {
        if !census.iter().any(|(k, _, _)| k == key) {
            problems.push(format!(
                "`{key}` is read from .yoyo.toml but has no row in PROJECT_KEY_VERDICTS"
            ));
        }
    }
    for (key, verdict, reason) in census {
        if !authority.contains(key) {
            problems.push(format!(
                "verdict row `{key}` names a key yoyo does not read"
            ));
        }
        if census.iter().filter(|(k, _, _)| k == key).count() > 1 {
            problems.push(format!("verdict row `{key}` appears more than once"));
        }
        if reason.trim().is_empty() {
            problems.push(format!("`{key}` has a verdict with no reason"));
        }
        let row = rows.iter().find(|(k, _)| k == key);
        match (verdict, row) {
            (ProjectKeyTrust::Harmless, Some(_)) => problems.push(format!(
                "`{key}` is Harmless in src but has a trust-prompt row here"
            )),
            (ProjectKeyTrust::NeedsTrust, None) => problems.push(format!(
                "`{key}` needs trust but has no prompt row here (every NeedsTrust key is listed by the trust prompt since #1296 B)"
            )),
            _ => {}
        }
    }
    for (key, row) in &rows {
        match row {
            PromptRow::Gated(sample, row) => {
                let grants = project_trust_grants(sample, false, false, false);
                if !grants.iter().any(|g| g.starts_with(row)) {
                    problems.push(format!(
                        "`{key}` is marked Gated as `{row}`, but project_trust_grants lists {grants:?} for {sample:?}"
                    ));
                }
            }
        }
    }
    assert!(
        problems.is_empty(),
        "project-trust census (#1296):\n{}",
        problems.join("\n")
    );
}

/// #1296 B: the allowlist, applied. A file setting every key yoyo reads keeps
/// exactly the Harmless ones untrusted, in the map and in the raw text the
/// section readers parse, and names exactly the rest as ignored.
#[test]
fn untrusted_view_keeps_exactly_the_harmless_keys() {
    let raw: String = PROJECT_KEY_VERDICTS
        .iter()
        .map(|(k, _, _)| format!("{k} = \"v\"\n"))
        .collect::<String>()
        + "not_a_yoyo_key = 1\n";
    let map = crate::config::parse_config_file(&raw);
    assert!(map.contains_key("provider"), "precondition: {map:?}");
    let (kept, kept_raw, ignored) = untrusted_project_view(&map, &raw);
    let table: toml::Table = kept_raw.parse().expect("filtered raw is TOML");
    let mut wrong = Vec::new();
    for (key, verdict, _) in PROJECT_KEY_VERDICTS {
        let harmless = *verdict == ProjectKeyTrust::Harmless;
        if table.contains_key(*key) != harmless {
            wrong.push(format!("raw `{key}`: kept={}", table.contains_key(*key)));
        }
        if kept.contains_key(*key) != harmless {
            wrong.push(format!("map `{key}`: kept={}", kept.contains_key(*key)));
        }
        if ignored.iter().any(|k| k == key) == harmless {
            wrong.push(format!("`{key}`: named as ignored={}", !harmless));
        }
    }
    assert!(!table.contains_key("not_a_yoyo_key"), "{kept_raw}");
    assert!(
        !ignored.iter().any(|k| k == "not_a_yoyo_key"),
        "an unknown key has its own warning: {ignored:?}"
    );
    assert!(wrong.is_empty(), "#1296 B:\n{}", wrong.join("\n"));
}

/// Nothing to drop: the raw text comes back byte for byte, comments included,
/// so a project with only harmless keys reads exactly as before.
#[test]
fn untrusted_view_of_a_harmless_file_is_unchanged() {
    let raw = "# mine\nquiet = true\n\n[directories]\nallow = [\"src\"]\n";
    let map = crate::config::parse_config_file(raw);
    let (kept, kept_raw, ignored) = untrusted_project_view(&map, raw);
    assert_eq!(kept_raw, raw);
    assert_eq!(kept, map);
    assert!(ignored.is_empty(), "{ignored:?}");
}

/// `[permissions] deny` only narrows, so an untrusted project keeps it; its
/// `allow` is dropped and named. A deny-only section is not named as ignored.
#[test]
fn untrusted_view_keeps_permissions_deny_and_drops_allow() {
    let both = "[permissions]\nallow = [\"curl *\"]\ndeny = [\"rm *\"]\n";
    let (_, kept_raw, ignored) =
        untrusted_project_view(&crate::config::parse_config_file(both), both);
    let perms = crate::config::parse_permissions_from_config(&kept_raw);
    assert_eq!(perms.deny, vec!["rm *".to_string()], "{kept_raw}");
    assert!(perms.allow.is_empty(), "{kept_raw}");
    assert_eq!(ignored, vec!["permissions".to_string()]);

    let deny_only = "[permissions]\ndeny = [\"rm *\"]\n";
    let (_, kept_raw, ignored) =
        untrusted_project_view(&crate::config::parse_config_file(deny_only), deny_only);
    assert_eq!(kept_raw, deny_only, "nothing dropped: unchanged");
    assert!(ignored.is_empty(), "{ignored:?}");
}

/// #1299, layer 1 at its seam: `untrusted_view_keeps_exactly_the_harmless_keys`
/// pins the view, but every session door reads the config through
/// `apply_project_trust_view`. Day 291's control kept the view correct and made
/// the seam return the unfiltered map and raw text: no unit test failed, and the
/// hostile-project test stayed green on the per-key gates alone. This pins the
/// seam: untrusted, what comes back holds exactly the Harmless keys.
///
/// Only the untrusted half is called: the seam records `sub_agent_model` and the
/// map into process-wide `OnceLock`s (first writer wins), and the filtered map
/// holds no `sub_agent_model`, so recording it changes nothing another test
/// reads. Values are `"v"`, which `config_flag` reads as unset, so the
/// auto-watch refusal flag is not set either.
#[test]
fn apply_project_trust_view_untrusted_returns_exactly_the_harmless_keys() {
    let raw: String = PROJECT_KEY_VERDICTS
        .iter()
        .map(|(k, _, _)| format!("{k} = \"v\"\n"))
        .collect();
    let map = crate::config::parse_config_file(&raw);
    assert!(map.contains_key("provider"), "precondition: {map:?}");
    let (kept, kept_raw) = apply_project_trust_view(map, raw, true);
    let table: toml::Table = kept_raw.parse().expect("filtered raw is TOML");
    let mut wrong = Vec::new();
    for (key, verdict, _) in PROJECT_KEY_VERDICTS {
        let harmless = *verdict == ProjectKeyTrust::Harmless;
        if table.contains_key(*key) != harmless {
            wrong.push(format!("raw `{key}`: kept={}", table.contains_key(*key)));
        }
        if kept.contains_key(*key) != harmless {
            wrong.push(format!("map `{key}`: kept={}", kept.contains_key(*key)));
        }
    }
    assert!(wrong.is_empty(), "#1299 seam:\n{}", wrong.join("\n"));
}

#[test]
fn ignored_keys_notice_names_the_keys_and_the_remedy() {
    let keys = vec!["model".to_string(), "provider".to_string()];
    let msg = ignored_project_keys_notice("/p/.yoyo.toml", &keys, false);
    for needle in [
        "/p/.yoyo.toml",
        "model, provider",
        "not trusted",
        "--trust-project",
    ] {
        assert!(msg.contains(needle), "missing {needle:?}: {msg}");
    }
    assert!(msg.starts_with('⚠'), "{msg}");
    assert!(!msg.contains('\n'), "one line: {msg}");
    let plain = ignored_project_keys_notice("/p/.yoyo.toml", &keys, true);
    assert!(!plain.contains('⚠'), "{plain}");
}

// Day 288: the notice for an ignored `model` said the file "is read for
// display and model knobs only", so `model` was both ignored and, to any
// reader, a model knob that is read. The notice may name only the ignored
// keys; it must not describe what *is* read, or a verdict change makes it lie.
#[test]
fn ignored_keys_notice_does_not_claim_model_settings_are_read() {
    let keys = vec!["model".to_string()];
    let msg = ignored_project_keys_notice("/p/.yoyo.toml", &keys, true);
    for wrong in ["model knob", "is read for", "only."] {
        assert!(
            !msg.contains(wrong),
            "contradicts itself ({wrong:?}): {msg}"
        );
    }
    assert!(msg.contains("ignored model:"), "{msg}");
    // No honoured (Harmless) key is named, so no verdict can leave it stale.
    let honoured = PROJECT_KEY_VERDICTS
        .iter()
        .filter(|(_, v, _)| *v == ProjectKeyTrust::Harmless)
        .map(|(k, _, _)| *k);
    let words: Vec<&str> = msg
        .split(|c: char| !(c.is_alphanumeric() || c == '_'))
        .collect();
    for key in honoured {
        assert!(!words.contains(&key), "names honoured key {key:?}: {msg}");
    }
}

// === #1299: the hostile-project fixture sets every Gated key ===
// `tests/hostile_project_trust.rs` runs the built binary in a project whose
// `.yoyo.toml` is `tests/fixtures/hostile_project/.yoyo.toml` and checks that
// nothing it sets takes effect untrusted. That proves the gates only for the keys
// the fixture sets, so this test ties the fixture to the census: every row marked
// Gated must be a top-level key of the file AND trip its own `project_trust_grants`
// row there (so a key spelled in a shape the reader ignores does not count). It
// fails by key name, so gating a new key turns it red until the fixture sets it.
#[test]
fn fixture_sets_every_gated_census_key() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/hostile_project/.yoyo.toml");
    let text =
        std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
    let table: toml::Table = text
        .parse()
        .unwrap_or_else(|e| panic!("{} is not valid TOML: {e}", path.display()));
    let grants = project_trust_grants(&text, false, false, false);
    let mut missing = Vec::new();
    for (key, verdict) in prompt_rows() {
        let PromptRow::Gated(_, row) = verdict;
        if !table.contains_key(key) {
            missing.push(format!("`{key}` is Gated but the fixture does not set it"));
        } else if !grants.iter().any(|g| g.starts_with(row)) {
            missing.push(format!(
                "`{key}` is set in the fixture but does not trip its `{row}` row: {grants:?}"
            ));
        }
    }
    assert!(
        missing.is_empty(),
        "#1299 hostile fixture ({}):\n{}",
        path.display(),
        missing.join("\n")
    );
}

// === #1292: every list of what trust grants names every row the prompt can show ===
// The fixture is built from the census above (every `Gated` sample, sections last),
// not typed here, so a key that becomes gated joins the population with no edit to
// this test. The row's user-facing name is its text before the " (" gloss.
#[test]
fn every_trust_grant_list_names_every_trust_prompt_row() {
    let mut samples: Vec<&str> = prompt_rows()
        .iter()
        .map(|(_, PromptRow::Gated(sample, _))| *sample)
        .collect();
    samples.sort_by_key(|s| s.starts_with('['));
    let fixture = samples.concat();
    let rows = project_trust_grants(&fixture, true, true, true);
    // Anti-vacuous: the two keys #1292 is about must really be in the population.
    assert!(
        rows.iter().any(|r| r.starts_with("auto_watch"))
            && rows.iter().any(|r| r.starts_with("auto_edit")),
        "fixture must offer auto_watch and auto_edit: {rows:?}"
    );
    let flat = |s: String| s.split_whitespace().collect::<Vec<_>>().join(" ");
    let help = flat(crate::help::cli_help_text());
    let start = help
        .find("--trust-project ")
        .expect("help has --trust-project");
    let end = help
        .find("--trust-project-always")
        .expect("help has -always");
    let surfaces = [
        (
            "trust_remembered_message",
            flat(crate::cli::trust_remembered_message(
                std::path::Path::new("/p"),
                std::path::Path::new("/s"),
                true,
            )),
        ),
        (
            "trusted_by_store_message",
            flat(crate::cli::trusted_by_store_message(
                std::path::Path::new("/p"),
                Some(std::path::Path::new("/s")),
                true,
            )),
        ),
        ("--trust-project help", help[start..end].to_string()),
    ];
    let mut missing = Vec::new();
    for row in &rows {
        let name = row.split(" (").next().unwrap_or(row);
        for (surface, text) in &surfaces {
            if !text.contains(name) {
                missing.push(format!("{surface} omits `{name}`"));
            }
        }
    }
    assert!(missing.is_empty(), "#1292:\n{}", missing.join("\n"));
}
