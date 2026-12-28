//! #1015: SIGTERM on a single-shot run whose stdout is a pipe.
//!
//! On that population the retry-safe gate (#991) HOLDS each attempt's text
//! until its `MessageEnd`, so the default SIGTERM disposition (die at once)
//! lost it: `timeout -s TERM 12 yoyo -p ... | wc -c` read 0 bytes while the
//! same run with `-s INT` read 4920. Callers: any CI / `timeout` /
//! supervisor wrapper around `yoyo -p | ...`, and evolve.sh's own
//! `timeout $t yoyo ... | tee log` phases.
//!
//! **The hazard this module is shaped around:** once tokio registers a
//! SIGTERM handler, the default disposition is gone for the rest of the
//! process. A SIGTERM arriving while no `select!` polls it would be
//! swallowed and `timeout` would have to escalate to SIGKILL. So:
//! - the handler is registered only when the gate is filtering or the run
//!   prints the `--output-format json` envelope (#1221: before, json died by
//!   signal with an empty stdout; now its envelope says `is_error: true`).
//!   A single-shot stream-json run registers it too (#1221, Day 267: before,
//!   its NDJSON stopped mid-turn with nothing on stderr; now it aborts, drains
//!   yoagent's own `agentEnd` and notes the interrupt, see [`Drain`]).
//!   Day 302 (#1423): every single-shot turn registers it, `--print` and a
//!   terminal stdout included (superseded: "TTY, REPL and `--print` never
//!   register it"); only the REPL still dies by default, and
//! - the handler is a process-lifetime watcher task that ALWAYS ends the
//!   process with 143 (129 for SIGHUP, 131 for SIGQUIT): when a text loop is listening it hands the loop the
//!   signal (the loop flushes and returns) and exits after a grace if `main`
//!   has not already; when no loop is listening it flushes stdout and exits.
//!
//! **#1016: SIGHUP rides the same watcher** (a dropped ssh session or a
//! closed terminal under `yoyo -p ... | tee log`). Measured before the fix:
//! `kill -HUP` mid-stream left 0 of the 18 streamed bytes on stdout and the
//! process died by signal. Same registration condition, same flush, exit 129
//! (128 + 1). The module keeps its name; it now owns every *terminating*
//! signal yoyo handles on the held-text population.
//!
//! **SIGQUIT rides it too (Day 228, #1016), exit 131 (128 + 3).** Ctrl+\
//! from a terminal while stdout is piped (`yoyo -p ... | tee log`) measured
//! 0 bytes on stdout and death by signal. Superseded claim, recorded rather
//! than erased: this doc said SIGQUIT was "not handled, by decision ... a
//! 'dump core' request, not a polite stop". The decision is reversed because
//! the user reaching for "harder Ctrl+C" lost everything already produced.
//! The trade, stated: while the handler is armed, SIGQUIT no longer dumps
//! core; it is armed in exactly the window SIGHUP/SIGTERM are (since Day 302
//! every single-shot run), so only the REPL keeps the core-dump default.
//! Still not handled: SIGKILL (unflushable), SIGPIPE (the reader is gone;
//! by reasoning, not probed); a panic while text is held is
//! flushed by `RetrySafeGate`'s `Drop` (Day 228, probed: before it, `""`).

use std::sync::atomic::{AtomicI32, AtomicUsize, Ordering};
use std::sync::OnceLock;
use tokio::sync::watch;

/// 128 + SIGTERM(15), the shell convention (SIGINT is 130).
pub(super) const SIGTERM_EXIT: i32 = 143;
/// #1016: 128 + SIGHUP(1).
pub(super) const SIGHUP_EXIT: i32 = 129;
/// #1016: 128 + SIGQUIT(3).
pub(super) const SIGQUIT_EXIT: i32 = 131;

/// The exit code of the first terminating signal received (0 = none).
static TERMINATED: AtomicI32 = AtomicI32::new(0);
/// Text loops currently polling a [`SigtermListener`].
static LISTENING: AtomicUsize = AtomicUsize::new(0);
static CHANNEL: OnceLock<watch::Sender<bool>> = OnceLock::new();
/// Should this turn's loop listen for terminating signals? Day 302 (#1423):
/// every single-shot turn. Before, only the piped text population
/// (`filtering`, #1015) and the json envelope population (#1221) did, so a
/// `--print` or terminal-stdout `-p` run hit by `pkill` (SIGTERM by default)
/// died by the signal mid-tool with no word. The REPL keeps the default.
pub(super) fn wants_listener() -> bool {
    wants_listener_for(super::interrupt::is_single_shot())
}

fn wants_listener_for(single_shot: bool) -> bool {
    single_shot
}

/// #1423: the one stderr line naming what ended a single-shot run from
/// outside: the signal (from its exit code) and, when known, the tool calls
/// in flight. `tools` may repeat and arrive unordered (parallel calls).
pub(super) fn stopped_by_line(exit_code: i32, tools: &[&str]) -> String {
    let signal = match exit_code {
        SIGTERM_EXIT => "SIGTERM",
        SIGHUP_EXIT => "SIGHUP",
        SIGQUIT_EXIT => "SIGQUIT",
        _ => "a signal",
    };
    let mut names: Vec<&str> = tools.to_vec();
    names.sort_unstable();
    names.dedup();
    match names.as_slice() {
        [] => format!("yoyo: stopped by {signal}\n"),
        [one] => format!("yoyo: stopped by {signal} during a {one} tool call\n"),
        many => format!(
            "yoyo: stopped by {signal} during {} tool calls\n",
            many.join(", ")
        ),
    }
}

/// #1221: a stream-json loop listens on the single-shot doors (the only
/// doors that run it); the REPL keeps the default disposition.
fn wants_stream_json_listener() -> bool {
    super::interrupt::is_single_shot()
}

/// How long a stream-json run waits, after aborting, for yoagent's own
/// `agentEnd`. Well under the watcher's 5 s grace, so `main` still gets to
/// print the `-o` note and exit with the signal's code.
const DRAIN_BOUND: std::time::Duration = std::time::Duration::from_secs(2);

/// #1221: the stream-json loop's interrupt (any terminating signal or
/// Ctrl+C). Starting it aborts the agent and says `(interrupted)` on stderr;
/// the loop keeps emitting events, so the NDJSON ends on yoagent's own
/// `agentEnd` (last assistant message `stopReason: "aborted"`) rather than
/// mid-turn. [`Drain::wait`] bounds the wait if that event never comes.
pub(super) struct Drain {
    term: Option<SigtermListener>,
    deadline: Option<std::pin::Pin<Box<tokio::time::Sleep>>>,
}

impl Drain {
    /// Arms the signal listener when [`wants_stream_json_listener`] says so.
    pub(super) fn for_stream_json() -> Self {
        Drain {
            term: listen(wants_stream_json_listener()),
            deadline: None,
        }
    }

    pub(super) fn started(&self) -> bool {
        self.deadline.is_some()
    }

    /// Before [`Drain::start`]: resolves `true` when a terminating signal
    /// arrives (never, when unarmed). After it: resolves `false` when the
    /// drain bound passes.
    pub(super) async fn wait(&mut self) -> bool {
        match self.deadline.as_mut() {
            Some(sleep) => {
                sleep.as_mut().await;
                false
            }
            None => {
                recv(&mut self.term).await;
                true
            }
        }
    }

    /// Aborts and writes the stderr note. `inflight` names the tool calls
    /// running now (the loop's own `audit_inflight`, the source the text door
    /// reads in `interrupt.rs`). #1436: when a terminating signal started the
    /// drain, the note also carries [`stopped_by_line`], as on the other two
    /// doors; Ctrl+C and `--time-budget` record no signal, so they keep
    /// `(interrupted)` alone. stdout is untouched (no new NDJSON event).
    pub(super) fn start<'a>(
        &mut self,
        agent: &yoagent::agent::Agent,
        inflight: impl IntoIterator<Item = &'a str>,
    ) {
        use std::io::Write;
        agent.abort();
        let single = super::interrupt::is_single_shot();
        let mut note = super::interrupt::interrupt_note(single);
        if let (true, Some(code)) = (single, terminated_exit_code()) {
            let tools: Vec<&str> = inflight.into_iter().collect();
            note.push_str(&stopped_by_line(code, &tools));
        }
        let _ = std::io::stderr().write_all(note.as_bytes());
        self.deadline = Some(Box::pin(tokio::time::sleep(DRAIN_BOUND)));
    }
}

/// The exit code owed to a terminating signal this process received:
/// 143 for SIGTERM (#1015), 129 for SIGHUP, 131 for SIGQUIT (#1016),
/// `None` if none.
pub(super) fn terminated_exit_code() -> Option<i32> {
    match TERMINATED.load(Ordering::SeqCst) {
        0 => None,
        code => Some(code),
    }
}

/// A text loop's handle on the SIGTERM watcher; dropping it tells the
/// watcher no loop will flush, so it must end the process itself.
pub(super) struct SigtermListener {
    rx: watch::Receiver<bool>,
}

impl Drop for SigtermListener {
    fn drop(&mut self) {
        LISTENING.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Arm the watcher (once per process) and return a listener — only when
/// `wanted` (see [`wants_listener`]). `None` everywhere else, and on
/// non-unix targets, so those runs never replace the default.
pub(super) fn listen(wanted: bool) -> Option<SigtermListener> {
    if !wanted || !cfg!(unix) {
        return None;
    }
    let tx = CHANNEL.get_or_init(install);
    LISTENING.fetch_add(1, Ordering::SeqCst);
    Some(SigtermListener { rx: tx.subscribe() })
}

/// Resolve when SIGTERM arrives; never resolves for `None` (unarmed).
pub(super) async fn recv(listener: &mut Option<SigtermListener>) {
    match listener.as_mut() {
        Some(l) => {
            let _ = l.rx.wait_for(|terminated| *terminated).await;
        }
        None => std::future::pending::<()>().await,
    }
}

#[cfg(unix)]
fn install() -> watch::Sender<bool> {
    use tokio::signal::unix::SignalKind;
    let (tx, _) = watch::channel(false);
    arm(SignalKind::terminate(), SIGTERM_EXIT);
    // #1016: same watcher, same flush, its own exit code.
    arm(SignalKind::hangup(), SIGHUP_EXIT);
    // #1016: Ctrl+\ — same watcher; trades SIGQUIT's core dump for the flush.
    arm(SignalKind::quit(), SIGQUIT_EXIT);
    tx
}

/// Register one terminating signal. Registration failure leaves that
/// signal's default disposition intact.
#[cfg(unix)]
fn arm(kind: tokio::signal::unix::SignalKind, exit_code: i32) {
    use std::io::Write;
    use std::time::Duration;
    use tokio::signal::unix::signal;
    /// How long the listening loop gets to flush and `main` to exit.
    const LOOP_GRACE: Duration = Duration::from_secs(5);
    let Ok(mut sig) = signal(kind) else {
        return;
    };
    tokio::spawn(async move {
        if sig.recv().await.is_none() {
            return;
        }
        // First signal wins the exit code; a later one cannot relabel it.
        let _ = TERMINATED.compare_exchange(0, exit_code, Ordering::SeqCst, Ordering::SeqCst);
        if LISTENING.load(Ordering::SeqCst) > 0 {
            if let Some(tx) = CHANNEL.get() {
                tx.send_replace(true);
            }
            // A second instance of the same signal skips the grace.
            tokio::select! {
                _ = tokio::time::sleep(LOOP_GRACE) => {}
                _ = sig.recv() => {}
            }
        } else {
            // No loop polls (startup, between turns): no tool is known.
            let mut note = super::interrupt::interrupt_note(true);
            note.push_str(&stopped_by_line(
                terminated_exit_code().unwrap_or(exit_code),
                &[],
            ));
            let _ = std::io::stderr().write_all(note.as_bytes());
        }
        let _ = std::io::stdout().flush();
        // #1099: MCP servers sit in their own process group, so this
        // signal never reached them; close them (bounded) on the way out.
        // #1428: background jobs are in their own process groups too.
        crate::commands_bg::stop_session_jobs().await;
        crate::mcp_prefix::close_live_mcp_servers(crate::mcp_prefix::MCP_CLOSE_BOUND).await;
        std::process::exit(terminated_exit_code().unwrap_or(exit_code));
    });
}

#[cfg(not(unix))]
fn install() -> watch::Sender<bool> {
    watch::channel(false).0
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The population guard: an unwanted listen (the REPL) never registers a
    /// handler, so SIGTERM keeps its default disposition there.
    #[test]
    fn unfiltered_runs_never_register_a_sigterm_handler() {
        assert!(listen(false).is_none());
    }

    /// #1423: every single-shot turn listens (piped, `--print`, json,
    /// terminal stdout); the REPL does not.
    #[test]
    fn every_single_shot_turn_listens_and_the_repl_does_not() {
        assert!(wants_listener_for(true));
        assert!(!wants_listener_for(false));
    }

    /// #1423: the stopped-by line names the signal and the in-flight tools.
    #[test]
    fn stopped_by_line_names_the_signal_and_the_tools() {
        assert_eq!(
            stopped_by_line(SIGTERM_EXIT, &["bash"]),
            "yoyo: stopped by SIGTERM during a bash tool call\n"
        );
        assert_eq!(
            stopped_by_line(SIGHUP_EXIT, &[]),
            "yoyo: stopped by SIGHUP\n"
        );
        assert_eq!(
            stopped_by_line(SIGQUIT_EXIT, &["read_file", "bash", "bash"]),
            "yoyo: stopped by SIGQUIT during bash, read_file tool calls\n"
        );
        assert_eq!(stopped_by_line(1, &[]), "yoyo: stopped by a signal\n");
    }
}
