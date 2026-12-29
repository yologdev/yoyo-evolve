//! #1435: before bash runs an `rm` of a regular file written since this
//! session started, the file is copied into a private per-session folder,
//! the command runs as asked, and its result names the folder. So a working
//! output survives a delete that came before its replacement existed.
//!
//! Day 304 (evening) replaced a refuse-once stop with this copy: live runs on
//! two models (measured on #1435, comment 8201802246) kept the result 3 of 3
//! times, 0 because of the refusal, and the refusal cost 3 turns and two
//! false stops (`cp X /tmp/.. && rm -f X`, then a reworded rm). A copy taken
//! by the tool costs no turn, does not depend on the exact command string,
//! and keeps the result even when the model would not have.
//!
//! Operands come from `crate::safety::rm_operands`, the argv reader the
//! recursive-rm safety check uses, and are resolved against the folder the
//! command runs in. An unquoted glob (`rm out/*.csv`) is expanded the way
//! bash would, against that folder, up to [`GLOB_MATCH_MAX`] matches; a
//! quoted one (`rm '*.csv'`) is a literal name. A directory operand of a
//! recursive rm (`-r`, `-R`, `-rf`, `--recursive`) is walked, symlinks not
//! followed, up to [`WALK_DEPTH_MAX`] levels and [`WALK_ENTRY_MAX`] entries.
//! Not copied: a directory without `-r` (rm refuses it itself), `.`/`..`,
//! symlinks, nonexistent paths, words the reader leaves unexpanded (`$VAR`,
//! `~`), and anything past [`KEEP_CAP_BYTES`] for the session.
//! Not seen at all: `>` overwrite, `mv`/`cp` onto the file, `find -delete`,
//! a script that deletes (`python -c 'shutil.rmtree(..)'`), an `rm` after a
//! `cd` (resolved against the wrong folder). "Written by this session" is
//! mtime at or after the session start, so a file another program changed
//! meanwhile counts too. The copies live in the system temp folder, which the
//! OS may clean.

use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};
use std::sync::{LazyLock, Mutex, OnceLock};
use std::time::{Duration, SystemTime};

static SESSION_START: OnceLock<SystemTime> = OnceLock::new();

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

/// Most glob matches looked at per operand, so `rm big/*` cannot stall the
/// tool before the command even runs.
const GLOB_MATCH_MAX: usize = 1_000;
/// Deepest folder level a recursive rm's directory operand is walked to.
const WALK_DEPTH_MAX: usize = 32;
/// Most directory entries looked at per command across all walks.
const WALK_ENTRY_MAX: usize = 10_000;
/// Files named in the note; the rest are counted as "and N more".
const NAMED_MAX: usize = 5;
/// Most bytes kept per session (256 MiB): results and logs fit; a model
/// deleting a multi-GB checkpoint or dataset does not fill the temp disk.
const KEEP_CAP_BYTES: u64 = 256 * 1024 * 1024;

/// One session-fresh regular file a command would delete.
struct Fresh {
    /// As bash would pass it (relative stays relative).
    name: String,
    full: PathBuf,
}

/// The fresh files one command would delete, and whether a cap cut the look.
#[derive(Default)]
struct Found {
    fresh: Vec<Fresh>,
    capped: bool,
    entries: usize,
}

impl Found {
    fn add(&mut self, name: String, full: PathBuf) {
        if !self.fresh.iter().any(|f| f.name == name) {
            self.fresh.push(Fresh { name, full });
        }
    }
}

/// The per-session folder copies go to, made on the first copy.
struct Keeper {
    folder: PathBuf,
    cap: u64,
    /// `None` until the first copy tries to make the folder; `Err` stays.
    /// `Ok` holds the folder's identity, checked before every copy.
    made: Option<Result<(u64, u64), String>>,
    kept_bytes: u64,
    /// Bytes held per path under `folder` (a later copy replaces it).
    kept: HashMap<PathBuf, u64>,
}

impl Keeper {
    fn new(folder: PathBuf, cap: u64) -> Self {
        Self {
            folder,
            cap,
            made: None,
            kept_bytes: 0,
            kept: HashMap::new(),
        }
    }

    /// Make the folder with `create`, never `create_dir_all`: a path someone
    /// else made first (or a symlink there) fails, and nothing is written
    /// into a folder this process did not just create. Mode 0o700 on unix.
    /// Every later use checks the folder is still the one made (same device
    /// and inode, not a symlink): if a temp cleaner or a command removed it,
    /// something else may sit at that path now, and it is not written into.
    fn ensure_folder(&mut self) -> Result<(), String> {
        if self.made.is_none() {
            let mut builder = std::fs::DirBuilder::new();
            #[cfg(unix)]
            std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
            self.made = Some(
                builder
                    .create(&self.folder)
                    .map_err(|e| format!("could not create {}: {e}", self.folder.display()))
                    .and_then(|_| {
                        folder_identity(&self.folder).ok_or_else(|| {
                            format!("could not read {} after creating it", self.folder.display())
                        })
                    }),
            );
        }
        match self.made.clone().unwrap_or_else(|| Err(String::new())) {
            Err(e) => Err(e),
            Ok(id) if folder_identity(&self.folder) == Some(id) => Ok(()),
            Ok(_) => Err(format!(
                "{} is gone or was replaced since this session made it",
                self.folder.display()
            )),
        }
    }
}

/// A real directory's (device, inode) on unix; `(0, 0)` elsewhere. `None`
/// for a symlink, a non-directory, or a missing path.
fn folder_identity(path: &Path) -> Option<(u64, u64)> {
    let meta = std::fs::symlink_metadata(path).ok()?;
    if !meta.file_type().is_dir() {
        return None;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        Some((meta.dev(), meta.ino()))
    }
    #[cfg(not(unix))]
    {
        Some((0, 0))
    }
}

static KEEPER: LazyLock<Mutex<Keeper>> = LazyLock::new(|| {
    let nanos = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let name = format!("yoyo-kept-{}-{nanos}", std::process::id());
    Mutex::new(Keeper::new(std::env::temp_dir().join(name), KEEP_CAP_BYTES))
});

/// Copy every session-fresh file `command` (run in `cwd`) would delete into
/// the session's kept folder, and return the note for the bash result, or
/// `None` when the command deletes nothing this session wrote. The command
/// runs either way; this never refuses.
pub(crate) fn keep_copies(command: &str, cwd: Option<&Path>) -> Option<String> {
    let start = *SESSION_START.get()?;
    let found = fresh_with(command, cwd, start);
    if found.fresh.is_empty() {
        return None;
    }
    let mut keeper = crate::sync_util::lock_or_recover(&KEEPER);
    Some(keep_with(&found, &mut keeper))
}

/// Put `note` first in a bash result's text, beside the over-limit note.
pub(crate) fn with_note(text: String, note: Option<&str>) -> String {
    match note {
        Some(note) => format!("{note}\n{text}"),
        None => text,
    }
}

fn fresh_with(command: &str, cwd: Option<&Path>, start: SystemTime) -> Found {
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
                        found.add(name, full);
                    }
                }
            } else if meta.file_type().is_dir() && op.recursive {
                walk(&full, &name, 0, start, &mut found);
            }
        }
    }
    found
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
fn walk(dir: &Path, name: &str, depth: usize, start: SystemTime, found: &mut Found) {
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
                    found.add(child, entry.path());
                }
            }
        } else if kind.is_dir() {
            walk(&entry.path(), &child, depth + 1, start, found);
        }
    }
}

/// Where a file goes under the kept folder: its path relative to the
/// command's folder when bash was given a plain relative name, else under
/// `_elsewhere/` at its full path. Only normal components are kept, so no
/// name (`../x`, `/etc/x`) can reach outside the folder.
fn dest_rel(name: &str, full: &Path) -> PathBuf {
    let normal = |p: &Path| -> PathBuf {
        p.components()
            .filter_map(|c| match c {
                Component::Normal(s) => Some(s),
                _ => None,
            })
            .collect()
    };
    let n = Path::new(name);
    let plain = n.is_relative()
        && n.components()
            .all(|c| matches!(c, Component::Normal(_) | Component::CurDir));
    if plain {
        normal(n)
    } else {
        Path::new("_elsewhere").join(normal(full))
    }
}

/// Copy `found` into `keeper`'s folder and say what happened. A path kept
/// earlier in the session is replaced by the newer version (the newest is
/// the one this command is about to delete).
fn keep_with(found: &Found, keeper: &mut Keeper) -> String {
    let mut kept: Vec<PathBuf> = Vec::new();
    // (reason, names) in first-seen order.
    let mut not_kept: Vec<(String, Vec<String>)> = Vec::new();
    let mut skip =
        |reason: String, name: &str| match not_kept.iter_mut().find(|(r, _)| *r == reason) {
            Some((_, names)) => names.push(name.to_string()),
            None => not_kept.push((reason, vec![name.to_string()])),
        };
    for f in &found.fresh {
        if let Err(e) = keeper.ensure_folder() {
            skip(format!("no private folder for copies: {e}"), &f.name);
            continue;
        }
        let rel = dest_rel(&f.name, &f.full);
        let len = std::fs::metadata(&f.full).map(|m| m.len()).unwrap_or(0);
        let held = keeper.kept.get(&rel).copied().unwrap_or(0);
        if keeper.kept_bytes - held + len > keeper.cap {
            skip(
                format!(
                    "over the {} MiB cap for this session's copies",
                    keeper.cap / (1024 * 1024)
                ),
                &f.name,
            );
            continue;
        }
        let dest = keeper.folder.join(&rel);
        let copied = match dest.parent() {
            // Inside the folder made above, so creating parents is safe.
            Some(parent) => {
                std::fs::create_dir_all(parent).and_then(|_| std::fs::copy(&f.full, &dest))
            }
            None => std::fs::copy(&f.full, &dest),
        };
        match copied {
            Ok(bytes) => {
                keeper.kept_bytes = keeper.kept_bytes - held + bytes;
                keeper.kept.insert(rel.clone(), bytes);
                kept.push(rel);
            }
            Err(e) => skip(format!("copy failed: {e}"), &f.name),
        }
    }
    note(&kept, &keeper.folder, &not_kept, found.capped)
}

fn name_list(names: &[String]) -> String {
    let mut list: Vec<String> = names.iter().take(NAMED_MAX).cloned().collect();
    let rest = names.len().saturating_sub(NAMED_MAX);
    if rest > 0 {
        list.push(format!("and {rest} more"));
    }
    list.join(", ")
}

/// The note, one line per outcome; singular and plural are separate
/// sentences, not a "(s)" or a swapped pronoun.
fn note(
    kept: &[PathBuf],
    folder: &Path,
    not_kept: &[(String, Vec<String>)],
    capped: bool,
) -> String {
    let mut lines = Vec::new();
    match kept {
        [] => {}
        [one] => lines.push(format!(
            "Kept a copy of {}, which this session wrote, before this command could remove it: {}. \
             If the replacement fails, copy it back.",
            one.display(),
            folder.join(one).display()
        )),
        many => {
            let names: Vec<String> = many.iter().map(|p| p.display().to_string()).collect();
            lines.push(format!(
                "Kept a copy of {} files this session wrote before this command could remove them, \
                 in {}: {}. If the replacement fails, copy them back.",
                many.len(),
                folder.display(),
                name_list(&names)
            ));
        }
    }
    for (reason, names) in not_kept {
        lines.push(format!("Not kept ({reason}): {}.", name_list(names)));
    }
    if capped {
        lines.push(
            "The look for files this session wrote stopped at its cap; any past it were not kept."
                .to_string(),
        );
    }
    lines.join("\n")
}

#[cfg(test)]
#[cfg(unix)]
mod tests {
    use super::*;
    use crate::tools::StreamingBashTool;
    use yoagent::types::{AgentTool, Content, ToolResult};

    fn bash_in(dir: &Path) -> StreamingBashTool {
        StreamingBashTool::default().with_cwd(dir.to_string_lossy().to_string())
    }

    async fn run(tool: &StreamingBashTool, command: &str) -> Result<String, String> {
        let params = serde_json::json!({ "command": command });
        let ctx = yoagent::types::ToolContext::new("call-own-output", "bash");
        let r: ToolResult = tool.execute(params, ctx).await.map_err(|e| e.to_string())?;
        Ok(match r.content.first() {
            Some(Content::Text { text }) => text.clone(),
            _ => String::new(),
        })
    }

    /// The kept folder a note names (the session folder is process-wide).
    fn kept_path(note: &str, rel: &str) -> PathBuf {
        let marker = "yoyo-kept-";
        let at = note.find(marker).expect("note names the kept folder");
        let start = note[..at].rfind([' ', '\n']).map(|i| i + 1).unwrap_or(0);
        let end = note[at..]
            .find(['/', ':', '.', ' '])
            .map(|i| at + i)
            .unwrap_or(note.len());
        Path::new(&note[start..end]).join(rel)
    }

    fn fresh_names(command: &str, dir: &Path, start: SystemTime) -> Vec<String> {
        fresh_with(command, Some(dir), start)
            .fresh
            .into_iter()
            .map(|f| f.name)
            .collect()
    }

    fn found_in(dir: &Path, names: &[&str]) -> Found {
        let mut found = Found::default();
        for n in names {
            found.add(n.to_string(), dir.join(n));
        }
        found
    }

    #[tokio::test]
    async fn rm_of_a_file_written_this_session_runs_and_its_copy_is_kept() {
        let dir = tempfile::tempdir().unwrap();
        let tool = bash_in(dir.path());
        let out = dir.path().join("out.txt");
        std::fs::write(&out, "result 1\n").unwrap();
        let text = run(&tool, "rm out.txt").await.expect("rm runs first time");
        assert!(!out.exists(), "the command deleted it: {text}");
        let first = text.lines().next().unwrap();
        assert!(
            first.starts_with("Kept a copy of out.txt, which this session wrote"),
            "{text}"
        );
        assert!(
            first.ends_with("If the replacement fails, copy it back."),
            "{text}"
        );
        let copy = kept_path(first, "out.txt");
        assert_eq!(std::fs::read(&copy).unwrap(), b"result 1\n", "{text}");
        assert!(text.contains("Exit code: 0"), "{text}");
    }

    #[tokio::test]
    async fn cp_aside_then_rm_runs_on_the_first_try() {
        // The specimen of the old refusal's false stop (#1435 comment 8201802246).
        let dir = tempfile::tempdir().unwrap();
        let tool = bash_in(dir.path());
        std::fs::write(dir.path().join("x.csv"), "x").unwrap();
        let text = run(&tool, "cp x.csv x.bak && rm -f x.csv")
            .await
            .expect("runs first time");
        assert!(!dir.path().join("x.csv").exists(), "{text}");
        assert!(dir.path().join("x.bak").exists(), "{text}");
        assert!(text.contains("Kept a copy of x.csv"), "{text}");
    }

    #[tokio::test]
    async fn rm_of_a_file_older_than_the_session_keeps_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let tool = bash_in(dir.path());
        let old = dir.path().join("old.txt");
        std::fs::write(&old, "from before").unwrap();
        age_into_the_past(&old);
        let text = run(&tool, "rm old.txt").await.expect("an old file runs");
        assert!(!old.exists());
        assert!(
            !text.contains("Kept") && !text.contains("Not kept"),
            "{text}"
        );
        assert!(text.starts_with("Exit code: 0"), "{text}");
    }

    #[tokio::test]
    async fn rm_rf_and_globs_keep_every_fresh_file_at_its_relative_path() {
        let dir = tempfile::tempdir().unwrap();
        let tool = bash_in(dir.path());
        std::fs::create_dir_all(dir.path().join("somedir/deep")).unwrap();
        std::fs::write(dir.path().join("somedir/deep/summary.csv"), "deep").unwrap();
        std::fs::write(dir.path().join("somedir/summary.csv"), "top").unwrap();
        let text = run(&tool, "rm -rf somedir").await.expect("rm -rf runs");
        assert!(!dir.path().join("somedir").exists(), "{text}");
        assert!(text.starts_with("Kept a copy of 2 files"), "{text}");
        let first = text.lines().next().unwrap();
        assert_eq!(
            std::fs::read(kept_path(first, "somedir/deep/summary.csv")).unwrap(),
            b"deep"
        );
        assert_eq!(
            std::fs::read(kept_path(first, "somedir/summary.csv")).unwrap(),
            b"top"
        );

        std::fs::create_dir(dir.path().join("out")).unwrap();
        std::fs::write(dir.path().join("out/a.txt"), "a").unwrap();
        std::fs::write(dir.path().join("out/b.txt"), "b").unwrap();
        let text = run(&tool, "rm out/*.txt").await.expect("glob rm runs");
        assert!(!dir.path().join("out/a.txt").exists(), "{text}");
        let first = text.lines().next().unwrap();
        assert!(first.contains(": out/a.txt, out/b.txt."), "{text}");
        assert_eq!(std::fs::read(kept_path(first, "out/a.txt")).unwrap(), b"a");
        assert_eq!(std::fs::read(kept_path(first, "out/b.txt")).unwrap(), b"b");
    }

    #[test]
    fn a_folder_someone_else_made_first_gets_nothing_written_into_it() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("r.csv"), "r").unwrap();
        let found = found_in(dir.path(), &["r.csv"]);
        // A plain directory already at the predicted path.
        let taken = dir.path().join("kept-taken");
        std::fs::create_dir(&taken).unwrap();
        let mut keeper = Keeper::new(taken.clone(), KEEP_CAP_BYTES);
        let got = keep_with(&found, &mut keeper);
        assert_eq!(
            got,
            format!(
                "Not kept (no private folder for copies: could not create {}: File exists (os error 17)): r.csv.",
                taken.display()
            )
        );
        assert_eq!(std::fs::read_dir(&taken).unwrap().count(), 0);
        // A symlink at the predicted path, pointing at a folder.
        let elsewhere = dir.path().join("elsewhere");
        std::fs::create_dir(&elsewhere).unwrap();
        let link = dir.path().join("kept-link");
        std::os::unix::fs::symlink(&elsewhere, &link).unwrap();
        let mut keeper = Keeper::new(link, KEEP_CAP_BYTES);
        let got = keep_with(&found, &mut keeper);
        assert!(got.starts_with("Not kept (no private folder"), "{got}");
        assert_eq!(std::fs::read_dir(&elsewhere).unwrap().count(), 0);
        assert!(dir.path().join("r.csv").exists(), "keeping never deletes");
    }

    #[test]
    fn a_folder_removed_and_remade_by_someone_else_mid_session_is_not_written_into() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("r.csv"), "r").unwrap();
        let found = found_in(dir.path(), &["r.csv"]);
        let folder = dir.path().join("kept");
        let mut keeper = Keeper::new(folder.clone(), KEEP_CAP_BYTES);
        assert!(keep_with(&found, &mut keeper).starts_with("Kept a copy of r.csv"));
        // A temp cleaner removes it; another folder appears at the same path.
        std::fs::remove_dir_all(&folder).unwrap();
        let stand_in = dir.path().join("stand-in");
        std::fs::create_dir(&stand_in).unwrap();
        std::fs::create_dir(&folder).unwrap();
        assert_eq!(
            keep_with(&found, &mut keeper),
            format!(
                "Not kept (no private folder for copies: {} is gone or was replaced since this \
                 session made it): r.csv.",
                folder.display()
            )
        );
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 0);
        // Gone without a replacement: not recreated either.
        std::fs::remove_dir(&folder).unwrap();
        assert!(keep_with(&found, &mut keeper).starts_with("Not kept (no private folder"));
        assert!(!folder.exists(), "never recreated with create_dir_all");
    }

    #[test]
    fn the_folder_is_private_and_a_file_over_the_cap_is_named_not_kept() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("small.csv"), "12345").unwrap();
        std::fs::write(dir.path().join("big.bin"), vec![0u8; 20]).unwrap();
        let folder = dir.path().join("kept");
        let mut keeper = Keeper::new(folder.clone(), 10);
        let got = keep_with(
            &found_in(dir.path(), &["small.csv", "big.bin"]),
            &mut keeper,
        );
        assert_eq!(
            got,
            format!(
                "Kept a copy of small.csv, which this session wrote, before this command could \
                 remove it: {}. If the replacement fails, copy it back.\n\
                 Not kept (over the 0 MiB cap for this session's copies): big.bin.",
                folder.join("small.csv").display()
            )
        );
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&folder).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o700);
        assert!(!folder.join("big.bin").exists());
        // The same path kept again replaces its bytes, not adds to them.
        std::fs::write(dir.path().join("small.csv"), "1234567").unwrap();
        let got = keep_with(&found_in(dir.path(), &["small.csv"]), &mut keeper);
        assert!(got.starts_with("Kept a copy of small.csv"), "{got}");
        assert_eq!(keeper.kept_bytes, 7);
        assert_eq!(std::fs::read(folder.join("small.csv")).unwrap(), b"1234567");
    }

    #[test]
    fn notes_are_whole_sentences_for_one_file_and_for_many() {
        let folder = Path::new("/tmp/yoyo-kept-1-2");
        assert_eq!(
            note(&[PathBuf::from("out/a.csv")], folder, &[], false),
            "Kept a copy of out/a.csv, which this session wrote, before this command could \
             remove it: /tmp/yoyo-kept-1-2/out/a.csv. If the replacement fails, copy it back."
        );
        let many: Vec<PathBuf> = (0..7).map(|i| PathBuf::from(format!("f{i}"))).collect();
        assert_eq!(
            note(&many, folder, &[], true),
            "Kept a copy of 7 files this session wrote before this command could remove them, \
             in /tmp/yoyo-kept-1-2: f0, f1, f2, f3, f4, and 2 more. If the replacement fails, \
             copy them back.\n\
             The look for files this session wrote stopped at its cap; any past it were not kept."
        );
        assert_eq!(
            note(
                &[],
                folder,
                &[("copy failed: x".into(), vec!["a".into(), "b".into()])],
                false
            ),
            "Not kept (copy failed: x): a, b."
        );
    }

    #[test]
    fn names_that_climb_or_are_absolute_stay_inside_the_folder() {
        assert_eq!(
            dest_rel("out/a.csv", Path::new("/w/out/a.csv")),
            PathBuf::from("out/a.csv")
        );
        assert_eq!(
            dest_rel("./a.csv", Path::new("/w/a.csv")),
            PathBuf::from("a.csv")
        );
        assert_eq!(
            dest_rel("../x.csv", Path::new("/w/../x.csv")),
            PathBuf::from("_elsewhere/w/x.csv")
        );
        assert_eq!(
            dest_rel("/etc/x", Path::new("/etc/x")),
            PathBuf::from("_elsewhere/etc/x")
        );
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
        let at = |cmd: &str| fresh_names(cmd, dir.path(), start);
        for cmd in [
            "rm -rf old",
            "rm old/*.csv",
            "rm -r old/",
            "rm new",
            "rm -f new",
        ] {
            assert!(at(cmd).is_empty(), "{cmd}");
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
            assert!(!at(cmd).is_empty(), "{cmd}");
        }
    }

    #[test]
    fn a_quoted_or_escaped_glob_is_a_literal_name() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.csv"), "a").unwrap();
        let start = SystemTime::now() - Duration::from_secs(600);
        let at = |cmd: &str| fresh_names(cmd, dir.path(), start);
        for cmd in ["rm '*.csv'", "rm \"*.csv\"", "rm \\*.csv", "rm \"a\"'*'"] {
            assert!(at(cmd).is_empty(), "{cmd}");
        }
        assert_eq!(
            at("rm \"a\"*"),
            ["a.csv"],
            "only the quoted part is literal"
        );
        // A file literally named `*.csv` is kept under that name.
        std::fs::write(dir.path().join("*.csv"), "star").unwrap();
        assert_eq!(at("rm '*.csv'"), ["*.csv"]);
    }

    #[test]
    fn a_big_folder_is_found_whole_and_the_note_names_five() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("many")).unwrap();
        for i in 0..8 {
            std::fs::write(dir.path().join(format!("many/f{i}.txt")), "x").unwrap();
        }
        let start = SystemTime::now() - Duration::from_secs(600);
        let found = fresh_with("rm -rf many", Some(dir.path()), start);
        assert_eq!(found.fresh.len(), 8);
        let mut keeper = Keeper::new(dir.path().join("kept"), KEEP_CAP_BYTES);
        let got = keep_with(&found, &mut keeper);
        assert!(got.starts_with("Kept a copy of 8 files"), "{got}");
        assert!(
            got.contains(", and 3 more. If the replacement fails"),
            "{got}"
        );
        assert_eq!(keeper.kept.len(), 8);
    }

    #[test]
    fn reads_rm_through_wrappers_and_scripts_and_lets_unresolved_words_through() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.txt"), "a").unwrap();
        std::fs::write(dir.path().join("b c.txt"), "b").unwrap();
        let start = SystemTime::now() - Duration::from_secs(600);
        let at = |cmd: &str| fresh_names(cmd, dir.path(), start);
        for cmd in [
            "sudo rm -f a.txt",
            "sh -c 'rm a.txt'",
            "echo hi && rm -- a.txt",
            "rm -f \"b c.txt\"",
            "rm *.txt",
            "sudo rm -rf *",
        ] {
            assert!(!at(cmd).is_empty(), "{cmd}");
        }
        assert_eq!(at("rm a.txt 'b c.txt'"), ["a.txt", "b c.txt"]);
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
            assert!(at(cmd).is_empty(), "{cmd}");
        }
        let abs = format!("rm {}", dir.path().join("a.txt").display());
        assert_eq!(fresh_with(&abs, None, start).fresh.len(), 1);
    }

    #[test]
    fn a_symlink_to_a_fresh_file_is_not_followed() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("t.txt");
        std::fs::write(&target, "t").unwrap();
        std::os::unix::fs::symlink(&target, dir.path().join("link")).unwrap();
        // The link itself is new, but it is not a regular file.
        let start = SystemTime::now() - Duration::from_secs(600);
        assert!(fresh_names("rm link", dir.path(), start).is_empty());
    }
}
