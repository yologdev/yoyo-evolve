//! #1435: bash refuses, once, an `rm` of a regular file written since this
//! session started, so a working output is not deleted before its
//! replacement exists.
//!
//! The specimen on #1435 (build b2dbc715a) already had "Keep the best valid
//! version on disk" in its system prompt and deleted its results anyway, so
//! this is a tool-side stop, not another prompt line. The refusal names each
//! file and its age (up to [`NAMED_MAX`], then "and N more"); the identical
//! command string re-issued runs normally (remembered for the rest of the
//! process). Nothing else about `rm` changes: no trash folder, no rewrite.
//!
//! Operands come from `crate::safety::rm_operands`, the argv reader the
//! recursive-rm safety check uses, and are resolved against the folder the
//! command runs in. An unquoted glob (`rm out/*.csv`) is expanded the way
//! bash would, against that folder, up to [`GLOB_MATCH_MAX`] matches; a
//! quoted one (`rm '*.csv'`) is a literal name. A directory operand of a
//! recursive rm (`-r`, `-R`, `-rf`, `--recursive`) is walked, symlinks not
//! followed, up to [`WALK_DEPTH_MAX`] levels and [`WALK_ENTRY_MAX`] entries.
//! Let through: a directory without `-r` (rm refuses it itself), `.`/`..`
//! (rm refuses those too), symlinks (not followed), nonexistent paths, and
//! words the reader leaves unexpanded (`$VAR`, `~`).
//! Not seen at all: `>` overwrite, `mv`/`cp` onto the file, `find -delete`,
//! a script that deletes, an `rm` after a `cd` (resolved against the wrong
//! folder). "Written by this session" is measured as mtime at or after the
//! session start, so a file another program changed meanwhile counts too.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex, OnceLock};
use std::time::{Duration, SystemTime};

/// The refusal's stem, read by `tool_wrappers::BASH_REFUSAL_STEMS` so the
/// auto-retry never re-prompts the model into the identical re-issue.
pub(crate) const REFUSAL_STEM: &str = "Command refused once to keep this session's output: ";

static SESSION_START: OnceLock<SystemTime> = OnceLock::new();

/// Command strings already refused once: their re-issue runs.
static REFUSED: LazyLock<Mutex<HashSet<String>>> = LazyLock::new(|| Mutex::new(HashSet::new()));

/// How far before the recorded start a file's mtime still counts as this
/// session's. File timestamps come from a coarse clock (Linux stamps with the
/// tick-granular `current_time`, measured here as a file written right after
/// `SystemTime::now()` getting an earlier mtime; FAT rounds to 2 s), so an
/// exact comparison missed a file written in the first milliseconds.
const CLOCK_SLACK: Duration = Duration::from_secs(2);

/// Record the session start the first time any bash tool is built (in
/// `StreamingBashTool::default`, which every bash door constructs at startup,
/// before the model can write anything). Later calls keep the first time.
pub(crate) fn mark_session_start() {
    SESSION_START.get_or_init(|| SystemTime::now() - CLOCK_SLACK);
}

/// The refusal for `command` run in `cwd`, or `None` to let it run.
pub(crate) fn refusal(command: &str, cwd: Option<&Path>) -> Option<String> {
    let start = *SESSION_START.get()?;
    let mut refused = crate::sync_util::lock_or_recover(&REFUSED);
    refusal_with(command, cwd, start, SystemTime::now(), &mut refused)
}

/// Most glob matches looked at per operand, so `rm big/*` cannot stall the
/// tool before the command even runs.
const GLOB_MATCH_MAX: usize = 1_000;
/// Deepest folder level a recursive rm's directory operand is walked to.
const WALK_DEPTH_MAX: usize = 32;
/// Most directory entries looked at per command across all walks.
const WALK_ENTRY_MAX: usize = 10_000;
/// Files named in the refusal; the rest are counted as "and N more".
const NAMED_MAX: usize = 5;

/// The fresh files one command would delete, and whether a cap cut the look.
#[derive(Default)]
struct Found {
    fresh: Vec<(String, Duration)>,
    capped: bool,
    entries: usize,
}

impl Found {
    fn add(&mut self, name: String, mtime: SystemTime, now: SystemTime) {
        if !self.fresh.iter().any(|(n, _)| *n == name) {
            let age = now.duration_since(mtime).unwrap_or_default();
            self.fresh.push((name, age));
        }
    }
}

fn refusal_with(
    command: &str,
    cwd: Option<&Path>,
    start: SystemTime,
    now: SystemTime,
    refused: &mut HashSet<String>,
) -> Option<String> {
    if refused.contains(command) {
        return None;
    }
    let mut found = Found::default();
    for op in crate::safety::rm_operands(command) {
        // rm refuses `.` and `..` (and `dir/.`) itself, deleting nothing.
        // `/` has no file name either; the safety check judges that one.
        if Path::new(&op.text).file_name().is_none() || op.text.ends_with("/.") {
            continue;
        }
        let resolve = |p: &Path| match cwd {
            Some(dir) if p.is_relative() => dir.join(p),
            _ => p.to_path_buf(),
        };
        let targets: Vec<(String, PathBuf)> = if op.glob {
            glob_matches(&op.text, cwd, &mut found.capped)
        } else {
            vec![(op.text.clone(), resolve(Path::new(&op.text)))]
        };
        for (name, full) in targets {
            let Ok(meta) = std::fs::symlink_metadata(&full) else {
                continue;
            };
            if meta.file_type().is_file() {
                if let Ok(mtime) = meta.modified() {
                    if mtime >= start {
                        found.add(name, mtime, now);
                    }
                }
            } else if meta.file_type().is_dir() && op.recursive {
                walk(&full, &name, 0, start, now, &mut found);
            }
        }
    }
    if found.fresh.is_empty() {
        return None;
    }
    refused.insert(command.to_string());
    Some(message(&found.fresh, found.capped))
}

/// What an unquoted glob operand matches, expanded as bash would: against
/// the command's folder, a leading `.` matched only literally, each match
/// named as bash would pass it (relative stays relative).
fn glob_matches(pattern: &str, cwd: Option<&Path>, capped: &mut bool) -> Vec<(String, PathBuf)> {
    let relative = Path::new(pattern).is_relative();
    let base = match cwd {
        Some(dir) if relative => format!(
            "{}/",
            glob::Pattern::escape(&dir.to_string_lossy()).trim_end_matches('/')
        ),
        _ => String::new(),
    };
    let options = glob::MatchOptions {
        require_literal_leading_dot: true,
        ..glob::MatchOptions::new()
    };
    let Ok(paths) = glob::glob_with(&format!("{base}{pattern}"), options) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for path in paths.flatten() {
        if out.len() == GLOB_MATCH_MAX {
            *capped = true;
            break;
        }
        let name = match cwd {
            Some(dir) if relative => path
                .strip_prefix(dir)
                .map(|p| p.to_string_lossy().to_string())
                .unwrap_or_else(|_| path.to_string_lossy().to_string()),
            _ => path.to_string_lossy().to_string(),
        };
        out.push((name, path));
    }
    out
}

/// Collect the session-fresh regular files under `dir` (named under `name`),
/// symlinks not followed, within [`WALK_DEPTH_MAX`] and [`WALK_ENTRY_MAX`].
fn walk(
    dir: &Path,
    name: &str,
    depth: usize,
    start: SystemTime,
    now: SystemTime,
    found: &mut Found,
) {
    if depth >= WALK_DEPTH_MAX {
        found.capped = true;
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        if found.entries >= WALK_ENTRY_MAX {
            found.capped = true;
            return;
        }
        found.entries += 1;
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        let child = format!(
            "{}/{}",
            name.trim_end_matches('/'),
            entry.file_name().to_string_lossy()
        );
        if kind.is_file() {
            if let Ok(mtime) = entry.metadata().and_then(|m| m.modified()) {
                if mtime >= start {
                    found.add(child, mtime, now);
                }
            }
        } else if kind.is_dir() {
            walk(&entry.path(), &child, depth + 1, start, now, found);
        }
    }
}

fn message(fresh: &[(String, Duration)], capped: bool) -> String {
    let mut list: Vec<String> = fresh
        .iter()
        .take(NAMED_MAX)
        .map(|(name, age)| format!("{name} ({} ago)", age_text(*age)))
        .collect();
    let rest = fresh.len().saturating_sub(NAMED_MAX);
    match (rest, capped) {
        (0, false) => {}
        (n, false) => list.push(format!("and {n} more")),
        (0, true) => list.push("and maybe more (the look stopped at its cap)".to_string()),
        (n, true) => list.push(format!(
            "and at least {n} more (the look stopped at its cap)"
        )),
    }
    let (verb, it) = if fresh.len() == 1 {
        ("was", "it")
    } else {
        ("were", "them")
    };
    format!(
        "{REFUSAL_STEM}{} {verb} written after this session started. If {it} already \
         meets the request, copy {it} aside before replacing {it}. Re-issue the same \
         command to delete anyway.",
        list.join(", ")
    )
}

fn age_text(age: Duration) -> String {
    let s = age.as_secs();
    match s {
        0..=59 => format!("{s} s"),
        60..=3599 => format!("{} min", s / 60),
        _ => format!("{} h {} min", s / 3600, (s % 3600) / 60),
    }
}

#[cfg(test)]
#[cfg(unix)]
mod tests {
    use super::*;
    use crate::tools::StreamingBashTool;
    use yoagent::types::{AgentTool, ToolResult};

    fn bash_in(dir: &Path) -> StreamingBashTool {
        StreamingBashTool::default().with_cwd(dir.to_string_lossy().to_string())
    }

    async fn run(tool: &StreamingBashTool, command: &str) -> Result<ToolResult, String> {
        let params = serde_json::json!({ "command": command });
        let ctx = yoagent::types::ToolContext::new("call-own-output", "bash");
        tool.execute(params, ctx).await.map_err(|e| e.to_string())
    }

    #[tokio::test]
    async fn rm_of_a_file_written_this_session_is_refused_once_then_runs() {
        let dir = tempfile::tempdir().unwrap();
        let tool = bash_in(dir.path());
        let out = dir.path().join("out.txt");
        std::fs::write(&out, "result").unwrap();
        // A unique command string: the re-issue set is process-wide.
        let cmd = format!("rm out.txt # {}", dir.path().display());
        let err = run(&tool, &cmd).await.expect_err("first rm is refused");
        assert!(err.contains(REFUSAL_STEM), "{err}");
        assert!(err.contains("out.txt ("), "names the file: {err}");
        assert!(err.contains("Re-issue the same command"), "{err}");
        assert!(out.exists(), "the file survives the refusal");
        assert!(
            crate::tool_wrappers::is_deterministic_refusal(&err),
            "{err}"
        );
        assert!(!crate::prompt_retry::is_retriable_error(&err), "{err}");
        run(&tool, &cmd).await.expect("the identical re-issue runs");
        assert!(!out.exists(), "the re-issue deleted it");
    }

    #[tokio::test]
    async fn rm_of_a_file_older_than_the_session_runs_first_time() {
        let dir = tempfile::tempdir().unwrap();
        let tool = bash_in(dir.path());
        let old = dir.path().join("old.txt");
        std::fs::write(&old, "from before").unwrap();
        let day = SystemTime::UNIX_EPOCH + Duration::from_secs(86_400);
        std::fs::File::options()
            .write(true)
            .open(&old)
            .unwrap()
            .set_modified(day)
            .unwrap();
        let cmd = format!("rm old.txt # {}", dir.path().display());
        run(&tool, &cmd).await.expect("an old file is not guarded");
        assert!(!old.exists());
    }

    #[tokio::test]
    async fn rm_rf_of_a_directory_holding_a_fresh_file_is_refused_once() {
        let dir = tempfile::tempdir().unwrap();
        let tool = bash_in(dir.path());
        std::fs::create_dir_all(dir.path().join("somedir/deep")).unwrap();
        std::fs::write(dir.path().join("somedir/deep/fresh.txt"), "x").unwrap();
        let cmd = format!("rm -rf somedir # {}", dir.path().display());
        let err = run(&tool, &cmd).await.expect_err("first rm -rf is refused");
        assert!(err.contains("somedir/deep/fresh.txt ("), "{err}");
        assert!(dir.path().join("somedir/deep/fresh.txt").exists());
        run(&tool, &cmd).await.expect("the identical re-issue runs");
        assert!(!dir.path().join("somedir").exists());
    }

    #[tokio::test]
    async fn rm_of_a_glob_matching_fresh_files_is_refused_once_then_runs() {
        let dir = tempfile::tempdir().unwrap();
        let tool = bash_in(dir.path());
        std::fs::create_dir(dir.path().join("out")).unwrap();
        let (a, b) = (dir.path().join("out/a.txt"), dir.path().join("out/b.txt"));
        std::fs::write(&a, "a").unwrap();
        std::fs::write(&b, "b").unwrap();
        let cmd = format!("rm out/*.txt # {}", dir.path().display());
        let err = run(&tool, &cmd)
            .await
            .expect_err("first glob rm is refused");
        assert!(
            err.contains("out/a.txt (") && err.contains("out/b.txt ("),
            "names both: {err}"
        );
        assert!(a.exists() && b.exists(), "both survive the refusal");
        run(&tool, &cmd).await.expect("the identical re-issue runs");
        assert!(!a.exists() && !b.exists(), "the re-issue deleted them");
    }

    fn age_into_the_past(path: &Path) {
        let day = SystemTime::UNIX_EPOCH + Duration::from_secs(86_400);
        std::fs::File::options()
            .write(true)
            .open(path)
            .unwrap()
            .set_modified(day)
            .unwrap();
    }

    #[test]
    fn globs_and_folders_holding_only_old_files_pass_and_a_plain_rm_of_a_folder_is_left_to_rm() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("old")).unwrap();
        std::fs::create_dir(dir.path().join("new")).unwrap();
        let old = dir.path().join("old/x.csv");
        std::fs::write(&old, "x").unwrap();
        age_into_the_past(&old);
        std::fs::write(dir.path().join("new/y.csv"), "y").unwrap();
        let start = SystemTime::now() - Duration::from_secs(600);
        let now = SystemTime::now();
        let at = |cmd: &str| refusal_with(cmd, Some(dir.path()), start, now, &mut HashSet::new());
        for cmd in [
            "rm -rf old",
            "rm old/*.csv",
            "rm -r old/",
            "rm new",
            "rm -f new",
        ] {
            assert_eq!(at(cmd), None, "{cmd}");
        }
        for cmd in [
            "rm -r new",
            "rm -R new/",
            "rm -fr new",
            "rm --recursive new",
            "rm --rec new",
            "rm -rf */",
            "rm */*.csv",
            "rm -f ne?/[xy].csv",
        ] {
            assert!(at(cmd).is_some(), "{cmd}");
        }
    }

    #[test]
    fn a_quoted_or_escaped_glob_is_a_literal_name() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.csv"), "a").unwrap();
        let start = SystemTime::now() - Duration::from_secs(600);
        let now = SystemTime::now();
        let at = |cmd: &str| refusal_with(cmd, Some(dir.path()), start, now, &mut HashSet::new());
        for cmd in ["rm '*.csv'", "rm \"*.csv\"", "rm \\*.csv", "rm \"a\"'*'"] {
            assert_eq!(at(cmd), None, "{cmd}");
        }
        assert!(at("rm \"a\"*").is_some(), "only the quoted part is literal");
        // A file literally named `*.csv` is guarded under that name.
        std::fs::write(dir.path().join("*.csv"), "star").unwrap();
        let got = at("rm '*.csv'").expect("the literal file is fresh");
        assert!(got.contains("*.csv (") && !got.contains("a.csv"), "{got}");
    }

    #[test]
    fn a_big_folder_names_five_and_counts_the_rest() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("many")).unwrap();
        for i in 0..8 {
            std::fs::write(dir.path().join(format!("many/f{i}.txt")), "x").unwrap();
        }
        let start = SystemTime::now() - Duration::from_secs(600);
        let got = refusal_with(
            "rm -rf many",
            Some(dir.path()),
            start,
            SystemTime::now(),
            &mut HashSet::new(),
        )
        .unwrap();
        assert_eq!(got.matches(" ago)").count(), NAMED_MAX, "{got}");
        assert!(got.contains(", and 3 more were written"), "{got}");
    }

    #[test]
    fn reads_rm_through_wrappers_and_scripts_and_lets_unresolved_words_through() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.txt"), "a").unwrap();
        std::fs::write(dir.path().join("b c.txt"), "b").unwrap();
        let start = SystemTime::now() - Duration::from_secs(600);
        let now = SystemTime::now() + Duration::from_secs(125);
        let at = |cmd: &str| refusal_with(cmd, Some(dir.path()), start, now, &mut HashSet::new());
        for cmd in [
            "sudo rm -f a.txt",
            "sh -c 'rm a.txt'",
            "echo hi && rm -- a.txt",
            "rm -f \"b c.txt\"",
            "rm *.txt",
            "sudo rm -rf *",
        ] {
            assert!(at(cmd).is_some(), "{cmd}");
        }
        let both = at("rm a.txt 'b c.txt'").unwrap();
        assert!(
            both.contains("a.txt (2 min ago), b c.txt (2 min ago) were"),
            "{both}"
        );
        for cmd in [
            "rm '*.txt'",
            "rm *.md",
            "rm $F",
            "rm $D/*.txt",
            "rm missing.txt",
            "echo rm a.txt",
            "rm -rf .",
            "rm -rf ..",
            "rm -rf ./.",
        ] {
            assert_eq!(at(cmd), None, "{cmd}");
        }
        let abs = format!("rm {}", dir.path().join("a.txt").display());
        assert!(refusal_with(&abs, None, start, now, &mut HashSet::new()).is_some());
    }

    #[test]
    fn a_symlink_to_a_fresh_file_is_not_followed() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("t.txt");
        std::fs::write(&target, "t").unwrap();
        std::os::unix::fs::symlink(&target, dir.path().join("link")).unwrap();
        // The link itself is new, but it is not a regular file.
        let start = SystemTime::now() - Duration::from_secs(600);
        let mut seen = HashSet::new();
        let got = refusal_with(
            "rm link",
            Some(dir.path()),
            start,
            SystemTime::now(),
            &mut seen,
        );
        assert_eq!(got, None);
    }
}
