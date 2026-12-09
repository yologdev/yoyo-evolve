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
}

impl WaitRoutes {
    pub(crate) fn any(self) -> bool {
        self.bell || self.desktop || self.command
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
) -> WaitRoutes {
    if !human_at_terminal {
        return WaitRoutes::default();
    }
    WaitRoutes {
        bell: bell_on && elapsed.as_secs() >= LONG_PROMPT_THRESHOLD_SECS,
        desktop: notify_on && should_send_notification(elapsed),
        command: should_run_notify_command(elapsed, command_set),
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
    );
    if !routes.any() {
        return routes;
    }
    let message = wait_message(what);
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
        };
        assert_eq!(wait_routes(true, LONG, true, true, true), all);
        // Not at a terminal (piped, -p into a program): nothing, whatever is on.
        assert_eq!(
            wait_routes(false, LONG, true, true, true),
            WaitRoutes::default()
        );
        // Notifications off: no desktop notification; bell and command keep their own switches.
        assert!(!wait_routes(true, LONG, true, false, false).desktop);
        assert!(!wait_routes(true, LONG, false, false, false).any());
        // Near-miss: a prompt 2s into the turn does not ring; at 3s it does,
        // and the desktop notification waits for 10s, as at turn end.
        let at = |s| wait_routes(true, Duration::from_secs(s), true, true, true);
        assert!(!at(2).any());
        assert_eq!(
            at(3),
            WaitRoutes {
                bell: true,
                desktop: false,
                command: true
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
