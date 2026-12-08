//! #1234: a failed stdout write on the `-p` paths is a failed run.
//!
//! The answer's writers (streamed text, `--print`, the json envelope, each
//! stream-json line) used to drop their `io::Result` (`let _ = write!`) or
//! panic (`println!`), so `yoyo -p ... > out.txt` on a full disk exited 0
//! with the answer lost, or 101. Each writer now hands its result to
//! [`note`], which keeps the first real failure; the run's exit path calls
//! [`take_failure_message`], which also flushes stdout, and turns a recorded
//! failure into one stderr line and exit 1 — the shape `-o` already uses
//! (`error writing to <path>: <os error>`).
//!
//! `BrokenPipe` is never recorded. Since #1302 yoyo keeps Rust's ignored
//! SIGPIPE (so a write to a dead MCP server is an error, not a kill), and a
//! closed stdout is turned back into the quiet death `cat` has by
//! [`die_of_closed_pipe`]: from [`note`] for the answer's writers, and from
//! the panic hook [`install_closed_pipe_hook`] for every `println!`.

use crate::format::{RED, RESET};
use crate::sync_util::lock_or_recover;
use std::io::{self, ErrorKind, Write};
use std::sync::Mutex;

/// The first non-EPIPE stdout write failure of this process, as its message.
static FAILURE: Mutex<Option<String>> = Mutex::new(None);

/// Whether a write error is one #1234 reports (everything except EPIPE).
pub fn is_reportable(e: &io::Error) -> bool {
    e.kind() != ErrorKind::BrokenPipe
}

/// Record a stdout write result; only the first reportable error is kept.
/// Returns whether the write succeeded.
pub fn note(result: io::Result<()>) -> bool {
    match result {
        Ok(()) => true,
        // #1302: the reader is gone; end as SIGPIPE used to end us, rather
        // than run on (and spend turns) answering nobody.
        #[cfg(unix)]
        Err(e) if e.kind() == ErrorKind::BrokenPipe => die_of_closed_pipe(),
        Err(e) => {
            if is_reportable(&e) {
                let mut slot = lock_or_recover(&FAILURE);
                slot.get_or_insert_with(|| e.to_string());
            }
            false
        }
    }
}

/// #1302: end the process the way a closed pipe ended it before yoyo stopped
/// resetting SIGPIPE to `SIG_DFL`: terminated by SIGPIPE (a shell shows 141),
/// with nothing printed. That is what `cat` and `grep` do, so a
/// `set -o pipefail` script sees `yoyo … | head` exactly as it did. Only the
/// calling path changes the disposition, at the moment it dies; MCP servers
/// are left to yoagent's parent-death signal, as they were under `SIG_DFL`.
#[cfg(unix)]
pub fn die_of_closed_pipe() -> ! {
    // A unit test that reaches this fails by name instead of killing the
    // test binary by signal (the #1187 rule for exits).
    #[cfg(not(test))]
    // SAFETY: plain libc calls on a local `sigset_t`; nothing returns into
    // Rust state after the signal is delivered.
    unsafe {
        libc::signal(libc::SIGPIPE, libc::SIG_DFL);
        let mut set: libc::sigset_t = std::mem::zeroed();
        libc::sigemptyset(&mut set);
        libc::sigaddset(&mut set, libc::SIGPIPE);
        libc::pthread_sigmask(libc::SIG_UNBLOCK, &set, std::ptr::null_mut());
        libc::raise(libc::SIGPIPE);
    }
    // Reached only if the signal was somehow not fatal; 128 + 13.
    crate::dispatch_sub::exit_process(141)
}

/// #1302: is this panic message std's `println!`/`eprintln!` failing on a
/// closed pipe? The EPIPE text is taken from the OS, never typed here.
#[cfg(unix)]
pub fn is_closed_pipe_print_panic(msg: &str) -> bool {
    let epipe = broken_pipe_os_text();
    (msg.starts_with("failed printing to stdout: ")
        || msg.starts_with("failed printing to stderr: "))
        && msg.ends_with(&epipe)
}

/// The OS's own text for EPIPE, e.g. `Broken pipe (os error 32)`.
#[cfg(unix)]
fn broken_pipe_os_text() -> String {
    io::Error::from_raw_os_error(libc::EPIPE).to_string()
}

/// #1302: put a panic hook in front of the current one that turns a
/// `println!` into a closed pipe into [`die_of_closed_pipe`], and passes
/// every other panic on unchanged (the #1142 counter, the default message).
/// Install it after the counter. Unix only: elsewhere nothing changed.
#[cfg(unix)]
pub fn install_closed_pipe_hook() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let payload = info.payload();
        let msg = payload
            .downcast_ref::<String>()
            .map(String::as_str)
            .or_else(|| payload.downcast_ref::<&str>().copied());
        if msg.is_some_and(is_closed_pipe_print_panic) {
            die_of_closed_pipe();
        }
        previous(info);
    }));
}

/// Whether a reportable stdout write has already failed (writers stop then,
/// rather than keep writing into a dead stdout).
pub fn has_failed() -> bool {
    lock_or_recover(&FAILURE).is_some()
}

/// Write `s` to stdout and record any failure. Skips once stdout has failed.
pub fn write_str(s: &str) {
    if has_failed() {
        return;
    }
    note(io::stdout().lock().write_all(s.as_bytes()));
}

/// The stderr line for a stdout write failure, matching `-o`'s shape.
pub fn failure_line(err: &str) -> String {
    format!("error writing to stdout: {err}")
}

/// Flush stdout (buffered text can fail only here), then return the stderr
/// line for the first recorded failure, if any. Called once on exit paths.
pub fn take_failure_message() -> Option<String> {
    if !has_failed() {
        note(io::stdout().flush());
    }
    lock_or_recover(&FAILURE).take().map(|e| failure_line(&e))
}

/// Exit-code helper for the `-p` paths: on a recorded stdout failure print
/// the line and turn a 0 into 1 (a non-zero code already says "failed" and
/// keeps its more specific meaning).
pub fn exit_code_after_stdout(code: i32) -> i32 {
    match take_failure_message() {
        Some(line) => {
            eprintln!("{RED}  {line}{RESET}");
            if code == 0 {
                1
            } else {
                code
            }
        }
        None => code,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn broken_pipe_is_not_reportable_but_a_full_disk_is() {
        assert!(!is_reportable(&io::Error::from(ErrorKind::BrokenPipe)));
        assert!(is_reportable(&io::Error::from_raw_os_error(28)));
        assert!(is_reportable(&io::Error::from(ErrorKind::Other)));
    }

    #[cfg(unix)]
    #[test]
    fn closed_pipe_print_panics_are_recognised_and_near_misses_are_not() {
        let epipe = broken_pipe_os_text();
        assert!(is_closed_pipe_print_panic(&format!(
            "failed printing to stdout: {epipe}"
        )));
        assert!(is_closed_pipe_print_panic(&format!(
            "failed printing to stderr: {epipe}"
        )));
        // A full disk on stdout is a real failure and must still panic loudly.
        let enospc = io::Error::from_raw_os_error(28).to_string();
        assert!(!is_closed_pipe_print_panic(&format!(
            "failed printing to stdout: {enospc}"
        )));
        // Some other panic that merely mentions a broken pipe.
        assert!(!is_closed_pipe_print_panic(&format!(
            "MCP write failed: {epipe}"
        )));
        assert!(!is_closed_pipe_print_panic(""));
    }

    #[cfg(unix)]
    #[test]
    fn the_os_text_is_epipe_as_std_prints_it() {
        // What std's print! panics with on a closed pipe (32 on Linux/macOS).
        let t = broken_pipe_os_text();
        assert!(t.contains(&format!("(os error {})", libc::EPIPE)), "{t}");
    }

    #[test]
    fn failure_line_matches_the_output_flag_shape() {
        let e = io::Error::from_raw_os_error(28).to_string();
        assert_eq!(
            failure_line(&e),
            format!("error writing to stdout: {e}"),
            "same shape as `-o`'s `error writing to <path>: <err>`"
        );
        assert!(e.contains("No space left on device"), "{e}");
    }
}
