//! #1435: bash refuses, once, an `rm` of a regular file written since this
//! session started, so a working output is not deleted before its
//! replacement exists.
//!
//! The specimen on #1435 (build b2dbc715a) already had "Keep the best valid
//! version on disk" in its system prompt and deleted its results anyway, so
//! this is a tool-side stop, not another prompt line. The refusal names each
//! file and its age; the identical command string re-issued runs normally
//! (remembered for the rest of the process). Nothing else about `rm` changes:
//! no trash folder, no rewrite.
//!
//! Operands come from `crate::safety::rm_operands`, the argv reader the
//! recursive-rm safety check uses, and are resolved against the folder the
//! command runs in. Let through: directories, symlinks (not followed),
//! nonexistent paths, and anything the reader leaves unexpanded (`$VAR`,
//! globs, `~`), because none of those exists under its literal name.
//! Not seen at all: `>` overwrite, `mv`/`cp` onto the file, `find -delete`,
//! a script that deletes, an `rm` after a `cd` (resolved against the wrong
//! folder). "Written by this session" is measured as mtime at or after the
//! session start, so a file another program changed meanwhile counts too.

use std::collections::HashSet;
use std::path::Path;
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
    let mut fresh: Vec<(String, Duration)> = Vec::new();
    for op in crate::safety::rm_operands(command) {
        let path = Path::new(&op);
        let full = match cwd {
            Some(dir) if path.is_relative() => dir.join(path),
            _ => path.to_path_buf(),
        };
        let Ok(meta) = std::fs::symlink_metadata(&full) else {
            continue;
        };
        let Ok(mtime) = meta.modified() else {
            continue;
        };
        let new = meta.file_type().is_file() && mtime >= start;
        if new && !fresh.iter().any(|(name, _)| *name == op) {
            fresh.push((op, now.duration_since(mtime).unwrap_or_default()));
        }
    }
    if fresh.is_empty() {
        return None;
    }
    refused.insert(command.to_string());
    Some(message(&fresh))
}

fn message(fresh: &[(String, Duration)]) -> String {
    let list: Vec<String> = fresh
        .iter()
        .map(|(name, age)| format!("{name} ({} ago)", age_text(*age)))
        .collect();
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
    async fn rm_r_of_a_directory_holding_a_fresh_file_is_not_refused() {
        let dir = tempfile::tempdir().unwrap();
        let tool = bash_in(dir.path());
        std::fs::create_dir(dir.path().join("somedir")).unwrap();
        std::fs::write(dir.path().join("somedir/fresh.txt"), "x").unwrap();
        let cmd = format!("rm -r somedir # {}", dir.path().display());
        run(&tool, &cmd)
            .await
            .expect("directories are out of scope");
        assert!(!dir.path().join("somedir").exists());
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
        ] {
            assert!(at(cmd).is_some(), "{cmd}");
        }
        let both = at("rm a.txt 'b c.txt'").unwrap();
        assert!(
            both.contains("a.txt (2 min ago), b c.txt (2 min ago) were"),
            "{both}"
        );
        for cmd in [
            "rm *.txt",
            "rm $F",
            "rm missing.txt",
            "echo rm a.txt",
            "rm -rf .",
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
