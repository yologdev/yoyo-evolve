//! #1336: the shared pty harness — run the built `yoyo` on a real terminal
//! (`libc::openpty`), read what it drew, type into it, and bound every wait.
//!
//! The five pty tests that predate this file (`compact_start.rs`,
//! `project_auto_{commit,edit,watch}_trust.rs`, `repl_retry_after_zero_pty.rs`)
//! each carry their own copy of the openpty mechanism and are deliberately not
//! migrated here (#1336's limit: share it without touching them). New pty tests
//! include this file with `#[path = "common/pty.rs"] mod pty;` — it is NOT in
//! `tests/common/mod.rs`, because every test crate that includes that module
//! would then compile helpers it never calls, and dead code is fatal under
//! `clippy -D warnings`.
//!
//! What a real terminal gives a program, and this harness reproduces:
//! - stdin, stdout and stderr are the slave side of one pty, which is also the
//!   child's controlling terminal (`setsid` + `TIOCSCTTY`), so `is_terminal()`
//!   is true on all three and a `^C` byte becomes SIGINT the way it does for a
//!   person (ISIG is on in cooked mode);
//! - a window size (80×24 unless the caller asks otherwise);
//! - a reader that drains the master continuously, so the kernel's pty buffer
//!   never fills and stalls the child mid-write;
//! - an answer to the cursor-position query `ESC[6n` (`ESC[1;1R`), so a line
//!   editor that asks where the cursor is cannot hang waiting for a terminal
//!   emulator that isn't there.
#![allow(dead_code)] // one consumer so far (first_run_pty.rs); later #1336 slices use the rest

use std::fs::File;
use std::io::{Read, Write};
use std::os::fd::FromRawFd;
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// How long one `wait_for` may take before the test fails with the screen so
/// far. 20 s: a cold debug-build start of yoyo on the 4-core CI runner, with
/// several test binaries running in parallel, takes well under a second in
/// practice; 20× that is generous enough not to flake on a loaded machine and
/// short enough that a hang fails the run instead of eating the job's budget.
pub const STEP_BOUND: Duration = Duration::from_secs(20);

const CURSOR_QUERY: &[u8] = b"\x1b[6n";
const CURSOR_ANSWER: &[u8] = b"\x1b[1;1R";

pub struct Pty {
    child: Child,
    keys: File,
    screen: Arc<Mutex<Vec<u8>>>,
    reader: Option<JoinHandle<()>>,
}

/// A `Command` for the built binary with an empty environment except `PATH`,
/// `TERM=xterm`, `COLUMNS=80`, `LINES=24` — no provider key, no `HOME`. The
/// caller adds what its scenario needs (a temp `HOME`, a cwd, args).
pub fn yoyo_command() -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_yoyo"));
    cmd.env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap_or_default())
        .env("TERM", "xterm")
        .env("COLUMNS", "80")
        .env("LINES", "24");
    cmd
}

impl Pty {
    /// Spawn `cmd` on a fresh 80×24 pty.
    pub fn spawn(cmd: Command) -> Pty {
        Self::spawn_sized(cmd, 80, 24)
    }

    pub fn spawn_sized(mut cmd: Command, cols: u16, rows: u16) -> Pty {
        let size = libc::winsize {
            ws_row: rows,
            ws_col: cols,
            ws_xpixel: 0,
            ws_ypixel: 0,
        };
        let (mut master, mut slave) = (0, 0);
        let rc = unsafe {
            libc::openpty(
                &mut master,
                &mut slave,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                &size,
            )
        };
        assert_eq!(rc, 0, "openpty failed");
        let (slave_out, slave_err) = unsafe { (libc::dup(slave), libc::dup(slave)) };
        assert!(slave_out >= 0 && slave_err >= 0, "dup failed");
        // SAFETY: setsid and ioctl are async-signal-safe; this runs in the forked
        // child before exec. The child becomes a session leader whose controlling
        // terminal is the pty on fd 0, as a shell would arrange.
        unsafe {
            cmd.pre_exec(|| {
                if libc::setsid() == -1 {
                    return Err(std::io::Error::last_os_error());
                }
                if libc::ioctl(0, libc::TIOCSCTTY as _, 0) == -1 {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(())
            });
        }
        let child = cmd
            .stdin(unsafe { Stdio::from(File::from_raw_fd(slave)) })
            .stdout(unsafe { Stdio::from(File::from_raw_fd(slave_out)) })
            .stderr(unsafe { Stdio::from(File::from_raw_fd(slave_err)) })
            .spawn()
            .expect("spawn yoyo on the pty");
        // `cmd` still owns the parent's copies of the slave fds; drop it so the
        // master reads EOF/EIO once the child (the last slave holder) exits.
        drop(cmd);

        let mut master = unsafe { File::from_raw_fd(master) };
        let keys = master.try_clone().expect("clone master for keys");
        let mut answerer = master.try_clone().expect("clone master for answers");
        let screen = Arc::new(Mutex::new(Vec::new()));
        let sink = screen.clone();
        let reader = std::thread::spawn(move || {
            let mut buf = [0u8; 4096];
            let mut answered = 0;
            // Ends on EOF or on EIO, which Linux returns once no slave fd is open.
            while let Ok(n) = master.read(&mut buf) {
                if n == 0 {
                    break;
                }
                let mut s = sink.lock().unwrap();
                s.extend_from_slice(&buf[..n]);
                // Counted over the whole buffer, so a query split across two
                // reads is still seen once.
                let asked = count_bytes(&s, CURSOR_QUERY);
                drop(s);
                while answered < asked {
                    let _ = answerer.write_all(CURSOR_ANSWER);
                    answered += 1;
                }
            }
        });
        Pty {
            child,
            keys,
            screen,
            reader: Some(reader),
        }
    }

    /// The child's pid, for a test that signals it (#1423).
    pub fn id(&self) -> u32 {
        self.child.id()
    }

    /// Everything the child has written so far, escape sequences included.
    pub fn raw(&self) -> String {
        String::from_utf8_lossy(&self.screen.lock().unwrap()).into_owned()
    }

    /// The text a person would read: `raw()` with escape sequences (colour,
    /// bold, cursor movement, window title) removed, so `"Provider: Anthropic"`
    /// matches whether or not a `BOLD` sits between the two words.
    pub fn screen(&self) -> String {
        strip_escapes(&self.raw())
    }

    /// How many times `needle` has been drawn (on `screen()`) so far. A count, not a
    /// `contains`: a question drawn twice for one answer is the defect class
    /// #1336 is about, and `contains` cannot see it.
    pub fn count(&self, needle: &str) -> usize {
        self.screen().matches(needle).count()
    }

    /// Type `bytes` as a person would (`\r` is the Enter key).
    pub fn send(&mut self, bytes: &[u8]) {
        self.keys.write_all(bytes).expect("write to the pty");
        self.keys.flush().ok();
    }

    /// Wait until `needle` has been drawn at least `nth` times in total (pass
    /// the count seen before an answer plus one to wait for a *new* drawing).
    /// Panics with the whole screen if `bound` passes or yoyo exits first.
    pub fn wait_for_nth(&mut self, needle: &str, nth: usize, bound: Duration) {
        let deadline = Instant::now() + bound;
        while self.count(needle) < nth {
            if Instant::now() > deadline {
                let _ = self.child.kill();
                panic!(
                    "{needle:?} was not drawn {nth} time(s) within {bound:?}; screen so far:\n{}",
                    self.screen()
                );
            }
            if let Ok(Some(status)) = self.child.try_wait() {
                // Give the reader a moment to drain what was written just before exit.
                std::thread::sleep(Duration::from_millis(200));
                if self.count(needle) >= nth {
                    return;
                }
                panic!(
                    "yoyo exited ({}) before drawing {needle:?} {nth} time(s); screen:\n{}",
                    describe(status),
                    self.screen()
                );
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// Wait for the first occurrence of `needle`.
    pub fn wait_for(&mut self, needle: &str, bound: Duration) {
        self.wait_for_nth(needle, 1, bound)
    }

    /// Wait for the child to exit and for the reader to drain the master.
    /// Panics (after killing it) if it is still running when `bound` passes.
    /// A death by signal is named in the panic of any caller that asserts on
    /// the code, via `describe`.
    pub fn wait_exit(&mut self, bound: Duration) -> ExitStatus {
        let deadline = Instant::now() + bound;
        let status = loop {
            if let Some(status) = self.child.try_wait().expect("try_wait") {
                break status;
            }
            if Instant::now() > deadline {
                let _ = self.child.kill();
                let _ = self.child.wait();
                panic!(
                    "yoyo did not exit within {bound:?}; screen so far:\n{}",
                    self.screen()
                );
            }
            std::thread::sleep(Duration::from_millis(20));
        };
        if let Some(r) = self.reader.take() {
            r.join().expect("pty reader thread");
        }
        if let Some(sig) = status.signal() {
            eprintln!("yoyo was killed by signal {sig}");
        }
        status
    }
}

impl Drop for Pty {
    fn drop(&mut self) {
        // A panicking test must not leave yoyo running on an orphaned pty.
        if let Ok(None) = self.child.try_wait() {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

/// "exit code N" or "signal N", for assertion messages.
pub fn describe(status: ExitStatus) -> String {
    match (status.code(), status.signal()) {
        (Some(c), _) => format!("exit code {c}"),
        (None, Some(s)) => format!("killed by signal {s}"),
        _ => format!("{status:?}"),
    }
}

/// Remove CSI (`ESC [ … final`), OSC (`ESC ] … BEL` or `ESC ] … ESC \\`) and
/// two-byte `ESC x` sequences.
pub fn strip_escapes(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        if c != '\x1b' {
            out.push(c);
            continue;
        }
        match it.next() {
            Some('[') => {
                for c in it.by_ref() {
                    if ('\u{40}'..='\u{7e}').contains(&c) {
                        break;
                    }
                }
            }
            Some(']') => {
                while let Some(c) = it.next() {
                    if c == '\x07' || (c == '\x1b' && it.next_if_eq(&'\\').is_some()) {
                        break;
                    }
                }
            }
            _ => {}
        }
    }
    out
}

fn count_bytes(hay: &[u8], needle: &[u8]) -> usize {
    hay.windows(needle.len()).filter(|w| *w == needle).count()
}
