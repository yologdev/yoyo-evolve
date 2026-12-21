//! The `# Environment` note appended to every composed system prompt (#1354):
//! working directory, git status, platform and UTC date. Composed once by
//! `agent_builder::compose_system_prompt`, never per turn.

/// Where the agent is running, stated once when the prompt is composed (#1354).
/// Without it a model guessed `/root/` for an output file whose grader read
/// `./` (terminal-bench prove-plus-comm, 2026-12-21). Claude Code sends the same
/// facts in its `<env>` block. Set once, never per turn: rewriting the system
/// prompt each turn breaks the provider's prompt cache (yoagent skill, pitfalls).
/// `cwd = None` means the directory could not be read; the lines that depend on
/// it are omitted and the note says so, rather than guessing a path.
pub(crate) fn environment_note(
    cwd: Option<&std::path::Path>,
    is_git_repo: bool,
    platform: &str,
    date: &str,
) -> String {
    let mut s = String::from("# Environment\n\n");
    if let Some(dir) = cwd {
        s.push_str(&format!("Working directory: {}\n", dir.display()));
        let git = if is_git_repo { "yes" } else { "no" };
        s.push_str(&format!("Is a git repository: {git}\n"));
    }
    s.push_str(&format!("Platform: {platform}\n"));
    s.push_str(&format!("Today's date (UTC): {date}\n\n"));
    if cwd.is_some() {
        s.push_str(
            "Relative paths in tool calls resolve against the working directory above; \
             write output files there unless the user says otherwise. These facts were \
             read when this prompt was written: if the directory may have changed since \
             (the user ran `/cd`), check with `pwd`.",
        );
    } else {
        s.push_str(
            "The working directory could not be read; run `pwd` before relying on \
             relative paths.",
        );
    }
    s
}

/// Whether `dir` or any ancestor holds a `.git` entry — a directory for a
/// normal clone, a file for a worktree or submodule. No subprocess: this runs
/// on every prompt composition, including in projects with no git installed.
pub(crate) fn is_in_git_repo(dir: &std::path::Path) -> bool {
    dir.ancestors().any(|d| d.join(".git").exists())
}

/// `YYYY-MM-DD` in UTC for `unix_secs`. UTC, not local: yoyo has no direct
/// time-zone dependency, and the note labels the date as UTC so it is not
/// read as the user's local day.
pub(crate) fn utc_date_string(unix_secs: u64) -> String {
    let (y, m, d) = crate::session_store::civil_from_days((unix_secs / 86_400) as i64);
    format!("{y:04}-{m:02}-{d:02}")
}

/// [`environment_note`] for this process: its cwd (canonicalised when
/// possible), whether that is inside a git repo, the OS/arch yoyo was built
/// for, and today's UTC date.
pub(crate) fn process_environment_note() -> String {
    let cwd = std::env::current_dir()
        .ok()
        .map(|c| std::fs::canonicalize(&c).unwrap_or(c));
    let is_git = cwd.as_deref().is_some_and(is_in_git_repo);
    let platform = format!("{} {}", std::env::consts::OS, std::env::consts::ARCH);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    environment_note(cwd.as_deref(), is_git, &platform, &utc_date_string(now))
}

#[cfg(test)]
mod tests {
    use super::*;

    // #1354 (terminal-bench prove-plus-comm): the model guessed `/root/` for an
    // output file because nothing told it where it was running.
    #[test]
    fn test_environment_note_states_all_four_facts() {
        let note = environment_note(
            Some(std::path::Path::new("/work/proj dir/ü")),
            true,
            "linux x86_64",
            "2026-12-21",
        );
        assert!(
            note.contains("Working directory: /work/proj dir/ü\n"),
            "{note}"
        );
        assert!(note.contains("Is a git repository: yes\n"), "{note}");
        assert!(note.contains("Platform: linux x86_64\n"), "{note}");
        assert!(note.contains("Today's date (UTC): 2026-12-21\n"), "{note}");
        assert!(
            note.contains("Relative paths in tool calls resolve against the working directory"),
            "{note}"
        );
    }

    #[test]
    fn test_environment_note_without_cwd_omits_the_directory_lines_and_says_so() {
        let note = environment_note(None, true, "macos aarch64", "2026-01-02");
        assert!(!note.contains("Working directory:"), "{note}");
        assert!(!note.contains("Is a git repository"), "{note}");
        assert!(note.contains("could not be read"), "{note}");
        assert!(note.contains("Platform: macos aarch64"), "{note}");
        assert!(note.contains("Today's date (UTC): 2026-01-02"), "{note}");
    }

    #[test]
    fn test_is_in_git_repo_walks_up_and_says_no_outside_one() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let nested = root.join("a").join("b");
        std::fs::create_dir_all(&nested).unwrap();
        // tempdir lives under the OS temp dir, which is not inside a repo here;
        // guard the premise so a weird runner fails loudly, not silently.
        let premise = root.ancestors().any(|d| d.join(".git").exists());
        if !premise {
            assert!(!is_in_git_repo(root), "no .git anywhere above");
            assert!(!is_in_git_repo(&nested));
        }
        std::fs::create_dir(root.join(".git")).unwrap();
        assert!(is_in_git_repo(root), ".git dir in cwd");
        assert!(is_in_git_repo(&nested), "parent's .git found from a subdir");
        // A worktree / submodule has a `.git` FILE, not a directory.
        let wt = tempfile::tempdir().unwrap();
        std::fs::write(wt.path().join(".git"), "gitdir: /elsewhere\n").unwrap();
        assert!(is_in_git_repo(wt.path()), ".git file counts");
    }

    #[test]
    fn test_utc_date_string_known_epochs() {
        assert_eq!(utc_date_string(0), "1970-01-01");
        // 2026-12-21T14:12:00Z
        assert_eq!(utc_date_string(1_797_862_320), "2026-12-21");
        // 2024-02-29 (leap day), late in the day
        assert_eq!(utc_date_string(1_709_251_199), "2024-02-29");
    }
}
