//! #1308: tell the user when yoyo stops and waits on them.
//!
//! The turn-end notifier (`notify_turn_finished`, #1310) fires when yoyo is
//! back at its prompt. A turn that stops halfway on an `ask_user` question or
//! a permission prompt raised nothing, so a user who switched windows came
//! back to a yoyo that had been sitting on a question. This module sends the
//! same three signals (bell, desktop notification, `notify_command`) at the
//! moment such a prompt is shown.
//!
//! Rules, in user terms:
//! - Only when a human is being asked at a terminal: stdin and stderr are
//!   both terminals. Piped or redirected runs never notify from here.
//! - Same switches as the turn-end notification: `--no-bell`/`no_bell`,
//!   `--no-notify`/`YOYO_NO_NOTIFY`, and `notify_command` only when set.
//! - Same thresholds, measured from the start of the turn: a prompt shown
//!   within 3s of the user pressing Enter does not ring (they are looking),
//!   and the desktop notification needs 10s, as at turn end.
//! - A wait does not consume the turn-end notification: a turn that waits
//!   and then finishes notifies twice, for two distinct events.

use std::time::{Duration, Instant};

use super::{
    bell_enabled, notify_command, notify_enabled, safe_truncate_with_suffix,
    should_run_notify_command, should_send_notification, LONG_PROMPT_THRESHOLD_SECS,
};

/// Longest slice of the question or command carried into the notification.
const WAIT_MESSAGE_MAX_BYTES: usize = 120;

/// When the current turn started (production: process-wide; tests:
/// per-thread, so parallel tests cannot see each other's clock).
#[cfg(not(test))]
static TURN_STARTED: std::sync::Mutex<Option<Instant>> = std::sync::Mutex::new(None);

#[cfg(test)]
thread_local! {
    static TURN_STARTED: std::cell::Cell<Option<Instant>> = const { std::cell::Cell::new(None) };
}

fn set_turn_started(at: Instant) {
    #[cfg(not(test))]
    {
        *crate::sync_util::lock_or_recover(&TURN_STARTED) = Some(at);
    }
    #[cfg(test)]
    TURN_STARTED.with(|c| c.set(Some(at)));
}

fn turn_started() -> Option<Instant> {
    #[cfg(not(test))]
    {
        *crate::sync_util::lock_or_recover(&TURN_STARTED)
    }
    #[cfg(test)]
    TURN_STARTED.with(|c| c.get())
}

/// The user just submitted input that may run the model: start the clock
/// the wait thresholds are measured from.
pub(crate) fn mark_turn_started() {
    set_turn_started(Instant::now());
}

/// Which signals a wait sends.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) struct WaitRoutes {
    pub bell: bool,
    pub desktop: bool,
    pub command: bool,
    /// `notify_osc = true`: the desktop notification goes to the terminal as
    /// OSC 9 instead of a spawned notifier (never both: one event, one popup).
    pub osc: bool,
}

impl WaitRoutes {
    pub(crate) fn any(self) -> bool {
        self.bell || self.desktop || self.command || self.osc
    }
}

/// Pure decision: which signals fire for a wait shown `elapsed` into the
/// turn. Nothing fires unless a human is at a terminal to answer.
pub(crate) fn wait_routes(
    human_at_terminal: bool,
    elapsed: Duration,
    bell_on: bool,
    notify_on: bool,
    command_set: bool,
    osc_on: bool,
) -> WaitRoutes {
    if !human_at_terminal {
        return WaitRoutes::default();
    }
    let notify = notify_on && should_send_notification(elapsed);
    WaitRoutes {
        bell: bell_on && elapsed.as_secs() >= LONG_PROMPT_THRESHOLD_SECS,
        desktop: notify && !osc_on,
        command: should_run_notify_command(elapsed, command_set),
        osc: notify && osc_on,
    }
}

/// Longest OSC 9 body yoyo sends (Ghostty caps the body at 255 bytes).
const OSC9_MAX_BYTES: usize = 200;

/// The OSC 9 sequence for `message`, terminated by ST (`ESC \`), the form
/// iTerm2's docs give. The body is model/tool text, so every control
/// character (C0, DEL, C1 including 0x9b CSI) becomes a space, whitespace
/// collapses, and the body is cut on a char boundary at `OSC9_MAX_BYTES`. A
/// body that starts `<digits>;` is prefixed, because ConEmu and Windows
/// Terminal read `OSC 9;4;…` as a progress command, not a message.
pub(crate) fn osc9_sequence(message: &str) -> String {
    let flat: String = message
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let mut body = flat.split_whitespace().collect::<Vec<_>>().join(" ");
    let digits = body.bytes().take_while(u8::is_ascii_digit).count();
    if digits > 0 && body.as_bytes().get(digits) == Some(&b';') {
        body.insert_str(0, "yoyo: ");
    }
    let mut cut = OSC9_MAX_BYTES.min(body.len());
    while !body.is_char_boundary(cut) {
        cut -= 1;
    }
    body.truncate(cut);
    format!("\x1b]9;{body}\x1b\\")
}

/// #1399: `/config set notify_osc <v>` in the running session. 0 = never
/// set (the start-up snapshot decides), 1 = false, 2 = true. Production:
/// process-wide; tests: per-thread, so parallel tests cannot see each other's.
#[cfg(not(test))]
static NOTIFY_OSC_OVERRIDE: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

#[cfg(test)]
thread_local! {
    static NOTIFY_OSC_OVERRIDE: std::cell::Cell<u8> = const { std::cell::Cell::new(0) };
}

/// Record a live `notify_osc` value; it outranks the start-up config
/// snapshot for every later notification in this process.
pub(crate) fn set_notify_osc_override(on: bool) {
    let v = if on { 2 } else { 1 };
    #[cfg(not(test))]
    NOTIFY_OSC_OVERRIDE.store(v, std::sync::atomic::Ordering::Relaxed);
    #[cfg(test)]
    NOTIFY_OSC_OVERRIDE.with(|c| c.set(v));
}

/// The live `notify_osc` value, if `/config set` gave one this session.
fn notify_osc_override() -> Option<bool> {
    #[cfg(not(test))]
    let v = NOTIFY_OSC_OVERRIDE.load(std::sync::atomic::Ordering::Relaxed);
    #[cfg(test)]
    let v = NOTIFY_OSC_OVERRIDE.with(|c| c.get());
    match v {
        1 => Some(false),
        2 => Some(true),
        _ => None,
    }
}

/// Whether OSC 9 goes out: `notify_osc` on (a live `/config set` value
/// first, #1399, else the loaded, trust-filtered config), a human at the
/// terminal (the waits' own check), and, as #1308's body asks, stdout a
/// terminal that is not reserved for a `-p`/json payload.
fn osc9_enabled() -> bool {
    // The stand-in replaces only the start-up snapshot: the live value
    // outranks it here exactly as it outranks the snapshot below.
    #[cfg(test)]
    if let Some(on) = OSC_STANDIN.with(|c| c.get()) {
        let on = notify_osc_override().unwrap_or(on);
        return osc9_allowed(on, human_at_terminal(), super::stdout_reserved(), true);
    }
    osc9_allowed(
        notify_osc_override().unwrap_or_else(|| {
            crate::config::parse_notify_osc_from_config(&crate::repl::effective_file_config())
        }),
        human_at_terminal(),
        super::stdout_reserved(),
        std::io::IsTerminal::is_terminal(&std::io::stdout()),
    )
}

/// Pure half of [`osc9_enabled`]. When it says no, the spawned notifier is
/// used as if `notify_osc` were off.
pub(crate) fn osc9_allowed(on: bool, human: bool, stdout_reserved: bool, stdout_tty: bool) -> bool {
    on && human && !stdout_reserved && stdout_tty
}

/// Write the OSC 9 sequence to stderr, the bell's terminal stream; never
/// stdout, which may be a reply someone is capturing.
fn emit_osc9(message: &str) {
    let seq = osc9_sequence(message);
    #[cfg(test)]
    OSC_SENT.with(|f| f.borrow_mut().push(seq));
    #[cfg(not(test))]
    {
        use std::io::Write;
        let mut err = std::io::stderr();
        let _ = err.write_all(seq.as_bytes());
        let _ = err.flush();
    }
}

/// The turn-end notifier's desktop half (`format::send_desktop_notification`):
/// OSC 9 when `osc9_enabled`, else the spawned notifier as before.
pub(super) fn send_desktop_or_osc(message: &str) {
    if osc9_enabled() {
        emit_osc9(message);
    } else {
        super::send_desktop_message(message);
    }
}

/// The notification text: control characters (model-authored text can carry
/// escapes) become spaces, runs of whitespace collapse, and the result is cut
/// on a char boundary.
pub(crate) fn wait_message(what: &str) -> String {
    let flat: String = what
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let flat = flat.split_whitespace().collect::<Vec<_>>().join(" ");
    let cut = safe_truncate_with_suffix(&flat, WAIT_MESSAGE_MAX_BYTES, "…");
    format!("yoyo is waiting: {cut}")
}

#[cfg(test)]
thread_local! {
    /// Test seam: the routes the last fired wait would have used, and its message.
    static FIRED: std::cell::RefCell<Vec<(WaitRoutes, String)>> =
        const { std::cell::RefCell::new(Vec::new()) };
    /// Test stand-in for "stdin and stderr are terminals".
    static TERMINAL_STANDIN: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
    /// Test stand-in for `notify_osc`, and the OSC 9 sequences "written".
    static OSC_STANDIN: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
    static OSC_SENT: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
}

#[cfg(test)]
pub(crate) fn set_osc_standin(on: bool) {
    OSC_STANDIN.with(|c| c.set(Some(on)));
}

#[cfg(test)]
pub(crate) fn take_osc_sent() -> Vec<String> {
    OSC_SENT.with(|f| std::mem::take(&mut *f.borrow_mut()))
}

#[cfg(test)]
pub(crate) fn set_terminal_standin(at_terminal: bool) {
    TERMINAL_STANDIN.with(|c| c.set(Some(at_terminal)));
}

#[cfg(test)]
pub(crate) fn take_fired_waits() -> Vec<(WaitRoutes, String)> {
    FIRED.with(|f| std::mem::take(&mut *f.borrow_mut()))
}

#[cfg(test)]
pub(crate) fn backdate_turn_start(by: Duration) {
    let now = Instant::now();
    set_turn_started(now.checked_sub(by).unwrap_or(now));
}

fn human_at_terminal() -> bool {
    #[cfg(test)]
    if let Some(v) = TERMINAL_STANDIN.with(|c| c.get()) {
        return v;
    }
    std::io::IsTerminal::is_terminal(&std::io::stdin()) && super::stderr_is_terminal()
}

/// yoyo is about to block on the user (`what` is the question or the thing
/// asked about). Sends whichever signals `wait_routes` allows; returns them.
pub(crate) fn notify_waiting_for_user(what: &str) -> WaitRoutes {
    let elapsed = turn_started().map(|t| t.elapsed()).unwrap_or_default();
    let command = notify_command();
    let routes = wait_routes(
        human_at_terminal(),
        elapsed,
        bell_enabled(),
        notify_enabled(),
        command.is_some(),
        osc9_enabled(),
    );
    if !routes.any() {
        return routes;
    }
    let message = wait_message(what);
    if routes.osc {
        emit_osc9(&message);
    }
    #[cfg(test)]
    {
        let _ = &command;
        FIRED.with(|f| f.borrow_mut().push((routes, message)));
    }
    #[cfg(not(test))]
    {
        if routes.bell {
            super::ring_bell();
        }
        if routes.desktop {
            super::send_desktop_message(&message);
        }
        if let Some(cmd) = command.filter(|_| routes.command) {
            super::run_notify_event(&cmd, "waiting_for_user", elapsed);
        }
    }
    routes
}

#[cfg(test)]
mod tests {
    use super::*;

    const LONG: Duration = Duration::from_secs(30);

    #[test]
    fn wait_routes_table() {
        let all = WaitRoutes {
            bell: true,
            desktop: true,
            command: true,
            osc: false,
        };
        assert_eq!(wait_routes(true, LONG, true, true, true, false), all);
        // Not at a terminal (piped, -p into a program): nothing, whatever is on.
        assert_eq!(
            wait_routes(false, LONG, true, true, true, true),
            WaitRoutes::default()
        );
        // Notifications off: no desktop notification; bell and command keep their own switches.
        assert!(!wait_routes(true, LONG, true, false, false, false).desktop);
        assert!(!wait_routes(true, LONG, false, false, false, false).any());
        // notify_osc on: OSC 9 replaces the spawned notifier, never both;
        // --no-notify turns it off too, and it waits for the same 10s.
        let osc = wait_routes(true, LONG, true, true, true, true);
        assert_eq!((osc.desktop, osc.osc), (false, true));
        assert!(!wait_routes(true, LONG, false, false, false, true).any());
        assert!(!wait_routes(true, Duration::from_secs(9), false, true, false, true).osc);
        // Near-miss: a prompt 2s into the turn does not ring; at 3s it does,
        // and the desktop notification waits for 10s, as at turn end.
        let at = |s| wait_routes(true, Duration::from_secs(s), true, true, true, false);
        assert!(!at(2).any());
        assert_eq!(
            at(3),
            WaitRoutes {
                bell: true,
                desktop: false,
                command: true,
                osc: false,
            }
        );
        assert_eq!(at(10), all);
    }

    #[test]
    fn wait_message_strips_control_bytes_and_cuts_on_a_char_boundary() {
        assert_eq!(
            wait_message("Which\x1b[31m file?\n\tpick one"),
            "yoyo is waiting: Which [31m file? pick one"
        );
        let long = "✓".repeat(100); // 300 bytes, 3 per char
        let msg = wait_message(&long);
        assert_eq!(msg, format!("yoyo is waiting: {}…", "✓".repeat(40)));
    }

    #[test]
    fn osc9_sequence_cleans_caps_and_guards_the_body() {
        assert_eq!(
            osc9_sequence("yoyo is waiting: q?"),
            "\x1b]9;yoyo is waiting: q?\x1b\\"
        );
        // ESC, BEL and the C1 CSI (U+009B) inside the message cannot end or
        // restart the sequence: each became a space, then whitespace collapsed.
        let seq = osc9_sequence("a\x1b]9;b\x07c\u{9b}31md\x1b\\e\u{7f}");
        assert_eq!(seq, "\x1b]9;a ]9;b c 31md \\e\x1b\\");
        let body = &seq[4..seq.len() - 2];
        assert!(!body.chars().any(char::is_control), "{body:?}");
        // 1000 bytes of 3-byte ✓: cut on a char boundary, at most 200 bytes.
        let long = format!("{}x", "✓".repeat(333));
        assert_eq!(long.len(), 1000);
        let seq = osc9_sequence(&long);
        let body = &seq[4..seq.len() - 2];
        assert_eq!(body, "✓".repeat(66), "198 bytes: 200 is inside a ✓");
        // `4;3` would be a ConEmu/Windows Terminal progress command.
        assert_eq!(osc9_sequence("4;3"), "\x1b]9;yoyo: 4;3\x1b\\");
        assert_eq!(osc9_sequence(" 12;x"), "\x1b]9;yoyo: 12;x\x1b\\");
        // Near-misses keep their text: digits without `;`, `;` without digits.
        assert_eq!(osc9_sequence("4 files;"), "\x1b]9;4 files;\x1b\\");
        assert_eq!(osc9_sequence(";4"), "\x1b]9;;4\x1b\\");
    }

    #[test]
    fn osc9_is_sent_once_for_a_wait_only_when_on_and_at_a_terminal() {
        let wait = |osc_on, at_terminal| {
            take_osc_sent();
            backdate_turn_start(LONG);
            set_osc_standin(osc_on);
            set_terminal_standin(at_terminal);
            let routes = notify_waiting_for_user("Which branch?");
            take_fired_waits();
            (routes, take_osc_sent())
        };
        let (routes, sent) = wait(true, true);
        // The real --no-notify / YOYO_NO_NOTIFY switch turns OSC 9 off too.
        if notify_enabled() {
            assert!(routes.osc && !routes.desktop);
            assert_eq!(
                sent,
                vec!["\x1b]9;yoyo is waiting: Which branch?\x1b\\".to_string()]
            );
        } else {
            assert!(sent.is_empty());
        }
        let (routes, sent) = wait(false, true);
        assert!(!routes.osc && sent.is_empty(), "notify_osc off: no OSC 9");
        assert_eq!(routes.desktop, notify_enabled());
        let (routes, sent) = wait(true, false);
        assert!(!routes.any() && sent.is_empty(), "no terminal: no OSC 9");
    }

    #[test]
    fn osc9_allowed_table() {
        assert!(osc9_allowed(true, true, false, true));
        // Off; no human at stdin+stderr; `-p`/json reserved stdout; stdout
        // piped (#1308: "only when stdout is a terminal"): each alone says no.
        assert!(!osc9_allowed(false, true, false, true));
        assert!(!osc9_allowed(true, false, false, true));
        assert!(!osc9_allowed(true, true, true, true));
        assert!(!osc9_allowed(true, true, false, false));
    }

    #[test]
    fn turn_end_sends_osc9_only_when_on_and_at_a_terminal() {
        take_osc_sent();
        set_osc_standin(true);
        set_terminal_standin(false);
        // (Not sent here: off a terminal it would spawn the real notifier.)
        assert!(
            !osc9_enabled(),
            "no terminal: the spawned notifier, not OSC 9"
        );
        set_terminal_standin(true);
        send_desktop_or_osc("yoyo finished after 12s");
        assert_eq!(
            take_osc_sent(),
            vec!["\x1b]9;yoyo finished after 12s\x1b\\".to_string()]
        );
    }

    #[test]
    fn a_wait_fires_at_a_terminal_and_not_off_one() {
        take_fired_waits();
        backdate_turn_start(LONG);
        set_terminal_standin(false);
        assert!(!notify_waiting_for_user("q?").any());
        assert!(take_fired_waits().is_empty());

        set_terminal_standin(true);
        let routes = notify_waiting_for_user("q?");
        // Desktop follows the real --no-notify / YOYO_NO_NOTIFY switch.
        assert_eq!(routes.desktop, notify_enabled());
        let fired = take_fired_waits();
        if routes.any() {
            assert_eq!(fired, vec![(routes, "yoyo is waiting: q?".to_string())]);
        } else {
            assert!(fired.is_empty());
        }
    }
}
