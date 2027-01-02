//! Which shell the bash tool runs a command under when `bash` cannot start
//! (#1456).
//!
//! The bash tool always tries `bash` first, exactly as before. Only when that
//! spawn fails with "not found" does it ask this module what to do:
//!
//! - bash IS on PATH → the not-found came from somewhere else (a missing
//!   working directory, say), so the original error stands, word for word;
//! - no bash, but a POSIX `sh` (on PATH, else `/bin/sh`) → the command runs
//!   under `sh -c`, and every result says so, because bash-only syntax will
//!   not work and the model must not forget it;
//! - neither → an error naming both missing interpreters and the PATH
//!   searched, and the tools that need no shell. It is a fixed fact of the
//!   machine, so it is a deterministic refusal: no retry, no "check if the
//!   command exists" hint (that hint is what sent the model hunting for a
//!   missing folder in the issue's run).
//!
//! Claude Code refuses every Bash call here ("No suitable shell found",
//! anthropics/claude-code#8270); running under `sh` recovers most commands.

use std::collections::HashMap;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

/// The shell used when no `sh` is on PATH.
pub(crate) const SH_FALLBACK: &str = "/bin/sh";

/// How the no-shell error starts; listed in `tool_wrappers::BASH_REFUSAL_STEMS`
/// so the error is not retried and gets no recovery hint.
pub(crate) const NO_SHELL_STEM: &str = "Cannot run shell commands: neither bash nor sh was found";

/// The resolver's verdict over one PATH.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ShellChoice {
    /// `bash` is on PATH.
    Bash(PathBuf),
    /// No `bash`, but this POSIX `sh`.
    PosixSh(PathBuf),
    /// Neither.
    None,
}

/// An executable regular file (on Unix, with an execute bit).
fn is_executable(p: &Path) -> bool {
    let Ok(meta) = std::fs::metadata(p) else {
        return false;
    };
    if !meta.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        true
    }
}

/// The first `name` on `path_var`, searched as `execvp` does (an empty entry
/// is the current directory).
fn find_on_path(name: &str, path_var: Option<&OsStr>) -> Option<PathBuf> {
    let path_var = path_var?;
    std::env::split_paths(path_var)
        .map(|dir| {
            if dir.as_os_str().is_empty() {
                PathBuf::from(".").join(name)
            } else {
                dir.join(name)
            }
        })
        .find(|p| is_executable(p))
}

/// Pick the interpreter: bash on PATH, else sh on PATH, else `sh_fallback`.
pub(crate) fn resolve_shell(path_var: Option<&OsStr>, sh_fallback: &Path) -> ShellChoice {
    if let Some(bash) = find_on_path("bash", path_var) {
        return ShellChoice::Bash(bash);
    }
    if let Some(sh) = find_on_path("sh", path_var) {
        return ShellChoice::PosixSh(sh);
    }
    if is_executable(sh_fallback) {
        return ShellChoice::PosixSh(sh_fallback.to_path_buf());
    }
    ShellChoice::None
}

/// The error when neither shell exists.
pub(crate) fn no_shell_message(path_var: Option<&OsStr>) -> String {
    let path = match path_var {
        Some(p) => p.to_string_lossy().into_owned(),
        None => "(unset)".to_string(),
    };
    format!(
        "{NO_SHELL_STEM} on PATH (PATH={path}) or at {SH_FALLBACK}. \
         read_file, write_file and edit_file do not need a shell; search and list_files \
         run grep (or rg) and find directly, not through a shell."
    )
}

/// What to say when spawning `program` (a hook's or `/run`'s `sh -c`) failed
/// with `err`: `Some` names the missing interpreter and the PATH that was
/// searched when the error is NotFound, `None` keeps the caller's old wording
/// for every other error (#1457 rows 2-3). Without this a missing `sh` read
/// as "No such file or directory", as if the user's command or file were gone.
pub(crate) fn missing_program_message(
    err: &std::io::Error,
    program: &str,
    path_var: Option<&OsStr>,
) -> Option<String> {
    if err.kind() != std::io::ErrorKind::NotFound {
        return None;
    }
    let path = match path_var {
        Some(p) => p.to_string_lossy().into_owned(),
        None => "(unset)".to_string(),
    };
    Some(format!(
        "cannot run this command: `{program}` was not found on PATH (PATH={path}); \
         yoyo runs it with `{program} -c`, so install a POSIX {program} or add its \
         directory to PATH"
    ))
}

/// The PATH a child spawned with these extra env pairs searches: the last
/// `PATH` among them, else this process's.
pub(crate) fn child_path_var(extra_env: &[(&str, &str)]) -> Option<std::ffi::OsString> {
    extra_env
        .iter()
        .rev()
        .find(|(k, _)| *k == "PATH")
        .map(|(_, v)| std::ffi::OsString::from(v))
        .or_else(|| std::env::var_os("PATH"))
}

/// The line every result of a command run under `sh` carries.
pub(crate) fn sh_note(sh: &Path) -> String {
    format!(
        "note: bash is not installed (not on PATH); this ran under {} (POSIX sh). \
         Bash-only syntax ([[ ]], arrays, <(...), brace expansion) is not available.",
        sh.display()
    )
}

/// Whether `sh` accepts `-o pipefail` (busybox ash and dash >= 0.5.12 do),
/// probed once per shell path.
pub(crate) fn sh_accepts_pipefail(sh: &Path) -> bool {
    static CACHE: OnceLock<Mutex<HashMap<PathBuf, bool>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Some(ok) = cache.lock().ok().and_then(|c| c.get(sh).copied()) {
        return ok;
    }
    let ok = std::process::Command::new(sh)
        .args(["-o", "pipefail", "-c", "true"])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    if let Ok(mut c) = cache.lock() {
        c.insert(sh.to_path_buf(), ok);
    }
    ok
}

/// A shell to run the command under instead of bash.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ShFallback {
    pub sh: PathBuf,
    pub pipefail: bool,
}

impl ShFallback {
    pub(crate) fn note(&self) -> String {
        sh_note(&self.sh)
    }
}

/// What to do after `bash` failed to spawn with `err`: `Ok` = run under this
/// sh; `Err` = the tool error to return (byte-identical to the old one unless
/// bash is really missing).
pub(crate) fn after_bash_spawn_error(
    err: &std::io::Error,
    path_var: Option<&OsStr>,
    sh_fallback: &Path,
) -> Result<ShFallback, String> {
    let old = format!("Failed to spawn: {err}");
    if err.kind() != std::io::ErrorKind::NotFound {
        return Err(old);
    }
    match resolve_shell(path_var, sh_fallback) {
        ShellChoice::Bash(_) => Err(old),
        ShellChoice::PosixSh(sh) => Ok(ShFallback {
            pipefail: sh_accepts_pipefail(&sh),
            sh,
        }),
        ShellChoice::None => Err(no_shell_message(path_var)),
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    fn not_found() -> std::io::Error {
        std::io::Error::from(std::io::ErrorKind::NotFound)
    }

    #[test]
    fn bash_on_path_is_bash() {
        let Some(real) = find_on_path("bash", std::env::var_os("PATH").as_deref()) else {
            return; // no bash on this machine: nothing to link
        };
        let dir = tempfile::tempdir().unwrap();
        symlink(&real, dir.path().join("bash")).unwrap();
        symlink("/bin/sh", dir.path().join("sh")).unwrap();
        assert_eq!(
            resolve_shell(Some(dir.path().as_os_str()), Path::new("/nonexistent/sh")),
            ShellChoice::Bash(dir.path().join("bash"))
        );
        // bash present, spawn said not-found anyway (e.g. missing cwd): the
        // old error stands, word for word.
        let got = after_bash_spawn_error(
            &not_found(),
            Some(dir.path().as_os_str()),
            Path::new("/nonexistent/sh"),
        );
        assert_eq!(got, Err(format!("Failed to spawn: {}", not_found())));
    }

    #[test]
    fn only_sh_on_path_is_posix_sh() {
        let dir = tempfile::tempdir().unwrap();
        symlink("/bin/sh", dir.path().join("sh")).unwrap();
        let p = Some(dir.path().as_os_str());
        assert_eq!(
            resolve_shell(p, Path::new("/nonexistent/sh")),
            ShellChoice::PosixSh(dir.path().join("sh"))
        );
        let fb = after_bash_spawn_error(&not_found(), p, Path::new("/nonexistent/sh")).unwrap();
        assert_eq!(fb.sh, dir.path().join("sh"));
        let note = fb.note();
        assert!(note.starts_with("note: bash is not installed"), "{note}");
        assert!(note.contains(&dir.path().join("sh").display().to_string()));
    }

    #[test]
    fn sh_fallback_is_used_when_path_has_neither() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(
            resolve_shell(Some(dir.path().as_os_str()), Path::new("/bin/sh")),
            ShellChoice::PosixSh(PathBuf::from("/bin/sh"))
        );
    }

    #[test]
    fn no_shell_names_both_interpreters_and_the_path() {
        let dir = tempfile::tempdir().unwrap();
        let p = Some(dir.path().as_os_str());
        assert_eq!(
            resolve_shell(p, Path::new("/nonexistent/sh")),
            ShellChoice::None
        );
        let err = after_bash_spawn_error(&not_found(), p, Path::new("/nonexistent/sh"))
            .expect_err("no shell");
        assert!(err.starts_with(NO_SHELL_STEM), "{err}");
        assert!(err.contains("bash") && err.contains("sh"), "{err}");
        assert!(
            err.contains(&format!("PATH={}", dir.path().display())),
            "{err}"
        );
        // Deterministic: no retry and no "check if the command exists" hint.
        assert!(crate::prompt_retry::is_deterministic_tool_error(&err));
    }

    #[test]
    fn a_non_executable_bash_does_not_count() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let fake = dir.path().join("bash");
        std::fs::write(&fake, "not a program").unwrap();
        std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o644)).unwrap();
        assert_eq!(
            resolve_shell(Some(dir.path().as_os_str()), Path::new("/nonexistent/sh")),
            ShellChoice::None
        );
    }

    #[test]
    fn missing_program_names_sh_and_the_path() {
        let dir = tempfile::tempdir().unwrap();
        let msg = missing_program_message(&not_found(), "sh", Some(dir.path().as_os_str()))
            .expect("NotFound gets a message");
        assert!(msg.contains("`sh` was not found on PATH"), "{msg}");
        assert!(
            msg.contains(&format!("PATH={}", dir.path().display())),
            "{msg}"
        );
        assert!(!msg.contains("No such file or directory"), "{msg}");
        let unset = missing_program_message(&not_found(), "sh", None).unwrap();
        assert!(unset.contains("PATH=(unset)"), "{unset}");
    }

    #[test]
    fn missing_program_leaves_other_errors_alone() {
        let e = std::io::Error::from(std::io::ErrorKind::PermissionDenied);
        assert_eq!(missing_program_message(&e, "sh", None), None);
    }

    #[test]
    fn other_spawn_errors_keep_the_old_message() {
        let dir = tempfile::tempdir().unwrap();
        let e = std::io::Error::from(std::io::ErrorKind::PermissionDenied);
        assert_eq!(
            after_bash_spawn_error(&e, Some(dir.path().as_os_str()), Path::new("/bin/sh")),
            Err(format!("Failed to spawn: {e}"))
        );
    }
}
