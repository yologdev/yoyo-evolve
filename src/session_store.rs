//! Per-directory store of auto-saved sessions (#1312, slice 1).
//!
//! Every REPL exit used to overwrite the single `.yoyo/last-session.json`, so
//! only one session per directory survived and two yoyos exiting in the same
//! directory raced on one file. Now each auto-save also lands in its own file
//! under `.yoyo/sessions/`, named `<UTC yyyymmddTHHMMSS>-<pid>.json`. One file
//! per session removes the two-writers race by construction (the pid makes two
//! processes exiting in the same second distinct), and every write goes through
//! [`write_atomic`], so a reader never sees a half-written file.
//!
//! `.yoyo/last-session.json` stays the newest copy: `--continue` and the
//! start-up resume hint read it unchanged. Restoring still goes through
//! yoagent's `save_messages` / `restore_messages`; this module only decides
//! where the JSON lives and how many copies are kept.
//!
//! Every function takes the project `root` explicitly, so tests use temp dirs
//! and never the process cwd.

use std::path::{Path, PathBuf};

/// Directory, relative to the project root, that holds one file per session.
pub const SESSIONS_DIR: &str = ".yoyo/sessions";

/// How many auto-saved sessions to keep per directory. Twenty is enough to
/// find "the one from this morning" and small enough (sessions are usually
/// tens to hundreds of KB) that the store never becomes a disk cost.
pub const KEEP_SESSIONS: usize = 20;

/// Where an auto-save's own copy landed in the store, or why it did not.
pub type Kept = Result<PathBuf, String>;

/// Write `bytes` to `path` atomically: write a temp sibling
/// (`<name>.tmp.<pid>`, same directory so the rename never crosses a
/// filesystem), then rename it over the target. On any error the temp file is
/// removed and the target is left as it was.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let file_name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "session".to_string());
    let tmp = path.with_file_name(format!("{file_name}.tmp.{}", std::process::id()));
    let result = write_new(&tmp, bytes).and_then(|()| std::fs::rename(&tmp, path));
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

/// Write `bytes` to a file that this call creates (`create_new`, so an
/// existing path, a planted symlink included, is never followed). A leftover
/// at that name (a crashed run with the same pid, or a plant) is removed
/// once, which unlinks a symlink rather than its target, and creation is
/// retried; if something is there again, the write fails.
fn write_new(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write as _;
    let open = || {
        std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)
    };
    let mut f = match open() {
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
            std::fs::remove_file(path)?;
            open()?
        }
        other => other?,
    };
    f.write_all(bytes)
}

/// Civil date (year, month, day) for a count of days since 1970-01-01
/// (Howard Hinnant's `civil_from_days`, proleptic Gregorian).
pub(crate) fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    (y, m, d)
}

/// File name for a session saved at `unix_secs` by process `pid`:
/// `<UTC yyyymmddTHHMMSS>-<pid>.json`. ASCII only; sorts by time.
pub fn session_file_name(unix_secs: u64, pid: u32) -> String {
    let days = (unix_secs / 86_400) as i64;
    let rem = unix_secs % 86_400;
    let (y, mo, d) = civil_from_days(days);
    let (h, mi, s) = (rem / 3600, (rem % 3600) / 60, rem % 60);
    format!("{y:04}{mo:02}{d:02}T{h:02}{mi:02}{s:02}-{pid}.json")
}

/// Seconds since the epoch encoded in a store file name's leading
/// `yyyymmddTHHMMSS` stamp (the inverse of [`session_file_name`]), or `None`
/// when the name doesn't start with one (a file someone renamed or dropped in).
pub fn stamp_secs(file_name: &str) -> Option<u64> {
    let num = |a: usize, b: usize| file_name.get(a..b)?.parse::<i64>().ok();
    if file_name.get(8..9)? != "T" {
        return None;
    }
    let (y, m, d) = (num(0, 4)?, num(4, 6)?, num(6, 8)?);
    let (h, mi, s) = (num(9, 11)?, num(11, 13)?, num(13, 15)?);
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) || h > 23 || mi > 59 || s > 59 {
        return None;
    }
    // Howard Hinnant's `days_from_civil`, the inverse of `civil_from_days`.
    let yy = if m <= 2 { y - 1 } else { y };
    let era = if yy >= 0 { yy } else { yy - 399 } / 400;
    let yoe = yy - era * 400;
    let doy = (153 * ((m + 9) % 12) + 2) / 5 + d - 1;
    let days = era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468;
    u64::try_from(days * 86_400 + h * 3600 + mi * 60 + s).ok()
}

/// Write `json` as a new session file in the store under `name`. If that
/// name is already taken (the same process saving twice in one second), a
/// `-<n>` suffix is added so an earlier session is never overwritten; the
/// suffixed stem sorts after the plain one, i.e. as newer.
pub fn store_session_as(root: &Path, name: &str, json: &str) -> Result<PathBuf, String> {
    let dir = root.join(SESSIONS_DIR);
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let stem = name.strip_suffix(".json").unwrap_or(name);
    let mut path = dir.join(format!("{stem}.json"));
    let mut n = 1;
    while path.exists() {
        path = dir.join(format!("{stem}-{n}.json"));
        n += 1;
    }
    write_atomic(&path, json.as_bytes()).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(path)
}

/// Write `json` as a new session file named for now and this process.
pub fn store_session(root: &Path, json: &str) -> Result<PathBuf, String> {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    store_session_as(root, &session_file_name(secs, std::process::id()), json)
}

/// Session files in the store, newest first. Todo sidecars (`*.todos.json`)
/// and temp files (`*.tmp.*`) are not sessions and are excluded.
pub fn session_files_newest_first(root: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(root.join(SESSIONS_DIR)) else {
        return Vec::new();
    };
    let mut files: Vec<(String, PathBuf)> = entries
        .filter_map(|e| e.ok())
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            let stem = name.strip_suffix(".json")?;
            if stem.ends_with(".todos") || name.contains(".tmp.") {
                return None;
            }
            Some((stem.to_string(), e.path()))
        })
        .collect();
    // Compare stems, not names: "X-1" (a same-second re-save) must sort after
    // "X", and with the ".json" attached '-' < '.' would put it first.
    files.sort_by(|a, b| b.0.cmp(&a.0));
    files.into_iter().map(|(_, p)| p).collect()
}

/// Delete every session beyond the newest `keep`, together with its todo
/// sidecar. A file that cannot be deleted is left in place and reported in
/// the returned notes; this never panics.
pub fn prune_sessions(root: &Path, keep: usize) -> Vec<String> {
    let mut notes = Vec::new();
    for old in session_files_newest_first(root).into_iter().skip(keep) {
        let sidecar = crate::commands_todo::todos_sidecar_path(&old);
        for path in [old, sidecar] {
            match std::fs::remove_file(&path) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => notes.push(format!(
                    "could not prune old session {}: {e}",
                    path.display()
                )),
            }
        }
    }
    notes
}

/// The tail of the auto-save success line: `; kept as .yoyo/sessions/<name>`,
/// or nothing when the store copy failed (that failure gets its own note).
pub fn kept_label(kept: &Kept) -> String {
    match kept {
        Ok(path) => {
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            format!("; kept as {SESSIONS_DIR}/{name}")
        }
        Err(_) => String::new(),
    }
}

/// Finish an auto-save's store copy: save the todo sidecar beside it, report
/// a failed store write, then prune to [`KEEP_SESSIONS`]. Returns one note
/// per thing worth telling the user (empty when all went well).
pub fn after_store(root: &Path, kept: &Kept) -> Vec<String> {
    let mut notes = Vec::new();
    match kept {
        Ok(path) => notes.extend(crate::commands_todo::save_session_todos(path)),
        Err(e) => notes.push(format!(
            "warning: session not kept in {SESSIONS_DIR}/ ({e}); only the newest copy was saved"
        )),
    }
    notes.extend(prune_sessions(root, KEEP_SESSIONS));
    notes
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp() -> tempfile::TempDir {
        tempfile::Builder::new()
            .prefix("yoyo_session_store_")
            .tempdir()
            .unwrap()
    }

    fn names(root: &Path) -> Vec<String> {
        session_files_newest_first(root)
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
            .collect()
    }

    #[test]
    fn file_name_is_utc_stamp_and_pid() {
        // 2026-12-09 22:00:05 UTC
        assert_eq!(
            session_file_name(1_796_853_605, 4242),
            "20261209T220005-4242.json"
        );
        assert_eq!(session_file_name(0, 1), "19700101T000000-1.json");
        // 2024-02-29 (leap day) 23:59:59 UTC
        assert_eq!(
            session_file_name(1_709_251_199, 7),
            "20240229T235959-7.json"
        );
    }

    #[test]
    fn stamp_secs_inverts_session_file_name() {
        for secs in [0, 1_709_251_199, 1_796_853_605, 4_102_444_799] {
            assert_eq!(
                stamp_secs(&session_file_name(secs, 7)),
                Some(secs),
                "{secs}"
            );
        }
        // A same-second re-save's "-1" suffix doesn't change the stamp.
        assert_eq!(
            stamp_secs("20261209T220005-4242-1.json"),
            Some(1_796_853_605)
        );
        for bad in [
            "notes.json",
            "20261309T000000-1.json",
            "2026120xT000000-1.json",
            "ü",
        ] {
            assert_eq!(stamp_secs(bad), None, "{bad}");
        }
    }

    #[test]
    fn two_pids_in_the_same_second_get_different_names() {
        let a = session_file_name(1_796_853_605, 100);
        let b = session_file_name(1_796_853_605, 101);
        assert_ne!(a, b);
    }

    #[test]
    fn write_atomic_leaves_full_content_and_no_temp_file() {
        let dir = tmp();
        let target = dir.path().join("s.json");
        std::fs::write(&target, "old").unwrap();
        let body = "x".repeat(100_000);
        write_atomic(&target, body.as_bytes()).unwrap();
        assert_eq!(std::fs::read_to_string(&target).unwrap(), body);
        let leftovers: Vec<_> = std::fs::read_dir(dir.path())
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_string_lossy().contains(".tmp."))
            .collect();
        assert!(leftovers.is_empty(), "temp file left behind: {leftovers:?}");
    }

    /// The temp file of the atomic write is created with `create_new`, so a
    /// symlink planted at its predictable `<name>.tmp.<pid>` is never
    /// followed: the victim it points at stays as it was. (Moved here from
    /// `src/tls_preflight.rs` on Day 294, when that module stopped writing a
    /// file; it always tested this function.)
    #[cfg(unix)]
    #[test]
    fn planted_symlink_at_the_temp_name_is_not_followed() {
        let dir = tmp();
        let victim = dir.path().join("victim");
        std::fs::write(&victim, b"untouched").unwrap();
        let name = "roots.pem";
        let planted = dir
            .path()
            .join(format!("{name}.tmp.{}", std::process::id()));
        std::os::unix::fs::symlink(&victim, &planted).unwrap();
        let path = dir.path().join(name);
        write_atomic(&path, b"PEM").unwrap();
        assert_eq!(std::fs::read_to_string(&victim).unwrap(), "untouched");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "PEM");
        assert!(std::fs::symlink_metadata(&planted).is_err());
    }

    #[test]
    fn write_atomic_failure_removes_temp_and_keeps_target() {
        let dir = tmp();
        // The target is a non-empty directory, so the rename must fail.
        let target = dir.path().join("blocked.json");
        std::fs::create_dir(&target).unwrap();
        std::fs::write(target.join("inside"), "x").unwrap();
        assert!(write_atomic(&target, b"new").is_err());
        assert!(target.is_dir());
        assert!(!dir
            .path()
            .join(format!("blocked.json.tmp.{}", std::process::id()))
            .exists());
    }

    #[test]
    fn two_saves_keep_two_files_and_last_is_the_newer() {
        let dir = tmp();
        let root = dir.path();
        let last = root.join(crate::cli_config::AUTO_SAVE_SESSION_PATH);
        for (name, json) in [
            ("20261209T220000-1.json", "[1]"),
            ("20261209T220100-2.json", "[2]"),
        ] {
            store_session_as(root, name, json).unwrap();
            write_atomic(&last, json.as_bytes()).unwrap();
        }
        assert_eq!(
            names(root),
            vec!["20261209T220100-2.json", "20261209T220000-1.json"]
        );
        assert_eq!(std::fs::read_to_string(&last).unwrap(), "[2]");
    }

    #[test]
    fn same_name_twice_does_not_overwrite_and_sorts_newer() {
        let dir = tmp();
        let root = dir.path();
        let a = store_session_as(root, "20261209T220000-9.json", "[a]").unwrap();
        let b = store_session_as(root, "20261209T220000-9.json", "[b]").unwrap();
        assert_ne!(a, b);
        assert_eq!(std::fs::read_to_string(&a).unwrap(), "[a]");
        assert_eq!(
            names(root),
            vec!["20261209T220000-9-1.json", "20261209T220000-9.json"]
        );
    }

    #[test]
    fn prune_deletes_oldest_and_their_sidecars_only() {
        let dir = tmp();
        let root = dir.path();
        let mut paths = Vec::new();
        for i in 1..=4 {
            let p = store_session_as(root, &format!("2026120{i}T000000-1.json"), "[]").unwrap();
            std::fs::write(crate::commands_todo::todos_sidecar_path(&p), "[]").unwrap();
            paths.push(p);
        }
        let notes = prune_sessions(root, 2);
        assert!(notes.is_empty(), "unexpected notes: {notes:?}");
        for old in &paths[..2] {
            assert!(!old.exists(), "{} should be pruned", old.display());
            assert!(!crate::commands_todo::todos_sidecar_path(old).exists());
        }
        for kept in &paths[2..] {
            assert!(kept.exists(), "{} should be kept", kept.display());
            assert!(crate::commands_todo::todos_sidecar_path(kept).exists());
        }
        // Sidecars are not counted as sessions: two sessions remain.
        assert_eq!(names(root).len(), 2);
    }

    #[test]
    fn listing_ignores_temp_files_and_sidecars() {
        let dir = tmp();
        let root = dir.path();
        let store = root.join(SESSIONS_DIR);
        std::fs::create_dir_all(&store).unwrap();
        std::fs::write(store.join("20261201T000000-1.json"), "[]").unwrap();
        std::fs::write(store.join("20261201T000000-1.todos.json"), "[]").unwrap();
        std::fs::write(store.join("20261202T000000-1.json.tmp.55"), "[]").unwrap();
        assert_eq!(names(root), vec!["20261201T000000-1.json"]);
    }

    #[test]
    fn kept_label_names_the_store_file() {
        let ok = Ok(PathBuf::from("/x/.yoyo/sessions/20261209T220000-1.json"));
        assert_eq!(
            kept_label(&ok),
            "; kept as .yoyo/sessions/20261209T220000-1.json"
        );
        assert_eq!(kept_label(&Err("boom".to_string())), "");
    }
}
