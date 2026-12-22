//! Spinner, ToolProgressTimer, ThinkBlockFilter.

use super::*;
use std::io::{self, Write};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};
use yoagent::types::{Content, ToolResult};

// --- Plain output (screen reader) mode ---

/// Whether plain, linear, animation-free output is enabled (via --screen-reader).
/// When set, the Spinner and ToolProgressTimer never emit `\r` redraws or ANSI
/// cursor-movement escapes — at most a single plain line each.
static PLAIN_OUTPUT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Enable/disable plain (screen-reader-friendly) output. Call from CLI arg parsing.
pub fn set_plain_output(enabled: bool) {
    PLAIN_OUTPUT.store(enabled, std::sync::atomic::Ordering::Relaxed);
}

/// Check whether plain (screen-reader-friendly) output is active.
pub fn is_plain_output() -> bool {
    PLAIN_OUTPUT.load(std::sync::atomic::Ordering::Relaxed)
}

/// The exact sequence a teardown path may write to erase an in-place progress
/// line, or `None` when it must write nothing at all.
///
/// One rule for all four teardown sites — `Spinner::stop`, `Spinner::drop`,
/// `ToolProgressTimer::stop`, `ToolProgressTimer::drop` — so they cannot drift
/// apart again. An *erase* is an ANSI cursor sequence exactly like the paint it
/// removes, so it is subject to the *same* condition as the painting: a
/// terminal, and plain output off.
///
/// Blind round 63 (day 174) found the two `ToolProgressTimer` sites gating on
/// `stderr_is_terminal()` alone, so `--screen-reader` printed its one linear
/// line via [`plain_tool_progress_line`] and then wrote `\r\x1b[K` into the
/// screen reader's stream — falsifying this module's own promise above that the
/// Spinner and ToolProgressTimer never emit `\r` redraws or cursor escapes. The
/// `Spinner` pair was already correct; taking both through one helper is what
/// keeps the two twins answering the same question.
pub(crate) fn teardown_clear_sequence(is_terminal: bool, plain: bool) -> Option<&'static str> {
    if is_terminal && !plain {
        Some("\r\x1b[K")
    } else {
        None
    }
}

/// Write the teardown erase for the current output mode, if one is permitted.
fn write_teardown_clear() {
    if let Some(seq) = teardown_clear_sequence(stderr_is_terminal(), is_plain_output()) {
        eprint!("{seq}");
        let _ = io::stderr().flush();
    }
}

/// The single plain line the Spinner prints in plain-output mode.
/// Deliberately free of `\r` and ANSI escapes — screen readers get one
/// linear announcement instead of an animation.
pub fn plain_spinner_line() -> String {
    "  thinking...".to_string()
}

/// The single plain line the ToolProgressTimer prints in plain-output mode
/// once a tool exceeds the display threshold. No `\r`, no ANSI escapes.
pub fn plain_tool_progress_line(tool_name: &str) -> String {
    format!("  running {tool_name}...")
}

/// The single plain line the watch-command streamer prints in plain-output
/// mode when output starts arriving (replaces the `\r`-repainted live line
/// counter). No `\r`, no ANSI escapes.
pub fn plain_watch_progress_line() -> String {
    "  collecting watch output...".to_string()
}

pub const SPINNER_FRAMES: &[char] = &['⠋', '⠙', '⠹', '⠸', '⠼', '⠴', '⠦', '⠧', '⠇', '⠏'];

/// Get the spinner frame for a given tick index (wraps around).
pub fn spinner_frame(tick: usize) -> char {
    SPINNER_FRAMES[tick % SPINNER_FRAMES.len()]
}

// --- Terminal gate (#1336) ---
//
// The thinking spinner is its own tokio task, the `▶` tool line is printed by
// the event consumer, and a confirm question is printed by the tool's execute,
// which yoagent starts on its own schedule. Nothing ordered the three, so in
// about 1 run in 11 the spinner or the `▶` line was drawn into the middle of
// `⚠ Allow write: …?`. This gate is the one arbiter: a question holds it from
// the first byte it draws until the answer is read; spinner frames `try_lock`
// it and skip; the `▶` block takes it. No Ctrl-C or signal path takes it.

/// Held while a confirm question is on screen (and by each spinner frame and
/// `▶` block for the instant it draws). See [`with_terminal_prompt`].
static TERMINAL_GATE: std::sync::Mutex<()> = std::sync::Mutex::new(());
/// How many questions are open or waiting for the gate. Lets a spinner stop
/// that finds the gate held tell "a question owns the screen (it already
/// erased the frame)" from "a frame is being drawn this instant (wait for it)".
static QUESTIONS_OPEN: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
/// Whether a spinner frame is drawn on the current line. Written only under
/// [`TERMINAL_GATE`].
static SPINNER_ON_SCREEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn lock_terminal_gate() -> std::sync::MutexGuard<'static, ()> {
    crate::sync_util::lock_or_recover(&TERMINAL_GATE)
}

/// Erase a spinner frame if one is on screen. Caller holds the gate.
fn erase_spinner_frame_locked() {
    if SPINNER_ON_SCREEN.swap(false, Ordering::SeqCst) {
        write_teardown_clear();
    }
}

/// Erase the spinner's frame, if any, without ever waiting on an open
/// question: a question erases the frame itself when it takes the gate, and
/// the spinner re-reads its stop flag under the gate before drawing again.
fn erase_spinner_frame() {
    loop {
        if let Some(_gate) = try_terminal_gate() {
            return erase_spinner_frame_locked();
        }
        if QUESTIONS_OPEN.load(Ordering::SeqCst) > 0 {
            return;
        }
        // A spinner frame or a `▶` block holds it for microseconds.
        std::thread::yield_now();
    }
}

/// The gate if it is free (a poisoned gate counts as free), else `None`.
fn try_terminal_gate() -> Option<std::sync::MutexGuard<'static, ()>> {
    match TERMINAL_GATE.try_lock() {
        Ok(gate) => Some(gate),
        Err(std::sync::TryLockError::Poisoned(e)) => Some(e.into_inner()),
        Err(std::sync::TryLockError::WouldBlock) => None,
    }
}

/// Draw a terminal question and read its answer with the screen to itself:
/// no spinner frame and no `▶` tool line can be drawn while `ask` runs. Any
/// spinner frame on the line is erased first, so the question starts clean.
/// Never call it from a Ctrl-C or signal path, and never nest it.
pub fn with_terminal_prompt<T>(ask: impl FnOnce() -> T) -> T {
    QUESTIONS_OPEN.fetch_add(1, Ordering::SeqCst);
    let gate = lock_terminal_gate();
    erase_spinner_frame_locked();
    let answer = ask();
    drop(gate);
    QUESTIONS_OPEN.fetch_sub(1, Ordering::SeqCst);
    answer
}

/// Hold the gate while drawing a block of tool chrome (the `▶` line and its
/// preview), so it lands whole before a question or after the answer. Blocks
/// while a question is open, so an async caller awaits
/// [`terminal_question_closed`] first (racing it against Ctrl-C).
pub fn terminal_chrome_guard() -> std::sync::MutexGuard<'static, ()> {
    lock_terminal_gate()
}

/// Resolves once no question holds or waits for the gate. Polls, so it can
/// sit in a `select!` beside Ctrl-C without tying up a worker thread.
pub async fn terminal_question_closed() {
    while QUESTIONS_OPEN.load(Ordering::SeqCst) > 0 {
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
}

/// A handle to a running spinner task. Dropping or calling `stop()` cancels it.
pub struct Spinner {
    cancel: tokio::sync::watch::Sender<bool>,
    handle: Option<tokio::task::JoinHandle<()>>,
}

impl Spinner {
    /// Start a spinner that prints frames to stderr every 100ms.
    /// The spinner shows `⠋ thinking...` cycling through braille characters.
    /// When stderr is not a TTY, the spinner thread is skipped entirely to
    /// prevent ANSI escape sequences from leaking into piped/captured output.
    pub fn start() -> Self {
        let (cancel_tx, mut cancel_rx) = tokio::sync::watch::channel(false);

        // Skip the spinner thread when stderr isn't a terminal — ANSI escape
        // sequences (\r, \x1b[K) would leak as garbage into piped output.
        if !stderr_is_terminal() {
            return Self {
                cancel: cancel_tx,
                handle: None,
            };
        }

        // Plain (screen reader) mode: one linear announcement, no animation.
        if is_plain_output() {
            eprintln!("{}", plain_spinner_line());
            return Self {
                cancel: cancel_tx,
                handle: None,
            };
        }

        let handle = tokio::spawn(async move {
            let mut tick: usize = 0;
            loop {
                // #1336: every frame is drawn under the terminal gate, and the
                // stop flag is re-read under it, so no frame can land inside an
                // open question or after `stop()` has returned. A held gate
                // skips the frame rather than waiting.
                if let Some(_gate) = try_terminal_gate() {
                    if *cancel_rx.borrow() {
                        erase_spinner_frame_locked();
                        break;
                    }
                    let frame = spinner_frame(tick);
                    eprint!("\r{DIM}  {frame} thinking...{RESET}");
                    let _ = io::stderr().flush();
                    SPINNER_ON_SCREEN.store(true, Ordering::SeqCst);
                }
                tick = tick.wrapping_add(1);

                // Wait 100ms or until cancelled
                tokio::select! {
                    _ = tokio::time::sleep(std::time::Duration::from_millis(100)) => {}
                    _ = cancel_rx.changed() => {
                        erase_spinner_frame();
                        break;
                    }
                }
            }
        });
        Self {
            cancel: cancel_tx,
            handle: Some(handle),
        }
    }

    /// Stop the spinner and clear its output.
    /// Clears the spinner line directly (don't rely on the async task to clear,
    /// since abort() can race with the clear sequence).
    ///
    /// render_latency_budget: This is the first-token cost (~0.1ms).
    /// The synchronous eprint + flush ensures the spinner line is cleared
    /// before any stdout text appears. The async handle abort is deferred
    /// to Drop to minimize latency on the critical path.
    pub fn stop(self) {
        let _ = self.cancel.send(true);
        erase_spinner_frame();
        // Defer handle.abort() to Drop — it interacts with the tokio runtime
        // and doesn't need to complete before the first text token is printed.
        // The cancel signal already ensures the spinner task won't write again.
    }
}

impl Drop for Spinner {
    fn drop(&mut self) {
        let _ = self.cancel.send(true);
        erase_spinner_frame();
        if let Some(handle) = self.handle.take() {
            handle.abort();
        }
    }
}

// --- Live tool progress display ---

/// Maximum display length for a tool progress label (command preview).
const TOOL_LABEL_MAX_CHARS: usize = 40;

/// Format a live progress line for a running tool.
///
/// Shows spinner frame, tool name, optional label (e.g. command), elapsed time,
/// and optional line count.
/// Examples:
/// - Without label: `  ⠹ bash ⏱ 12s`
/// - With label: `  ⠹ bash: ls -la src/ ⏱ 12s`
/// - With label + lines: `  ⠹ bash: cargo test ⏱ 1m 5s ─ 142 lines captured`
pub fn format_tool_progress(
    tool_name: &str,
    elapsed: Duration,
    tick: usize,
    line_count: Option<usize>,
    label: Option<&str>,
) -> String {
    let frame = spinner_frame(tick);
    let time_str = format_duration_live(elapsed);
    let lines_str = match line_count {
        Some(n) if n > 0 => {
            let word = pluralize(n, "line", "lines");
            format!(" ─ {n} {word} captured")
        }
        _ => String::new(),
    };
    let label_str = match label {
        Some(l) if !l.is_empty() => {
            let truncated = truncate_with_ellipsis(l, TOOL_LABEL_MAX_CHARS);
            format!(": {truncated}")
        }
        _ => String::new(),
    };
    format!("{DIM}  {frame} {tool_name}{label_str} ⏱ {time_str}{lines_str}{RESET}")
}

/// Format elapsed duration for live display (compact, human-friendly).
///
/// - Under 60s: `5s`
/// - 60s+: `1m 5s`
/// - 60m+: `1h 2m`
pub fn format_duration_live(d: Duration) -> String {
    let secs = d.as_secs();
    if secs < 60 {
        format!("{secs}s")
    } else if secs < 3600 {
        let m = secs / 60;
        let s = secs % 60;
        if s == 0 {
            format!("{m}m")
        } else {
            format!("{m}m {s}s")
        }
    } else {
        let h = secs / 3600;
        let m = (secs % 3600) / 60;
        if m == 0 {
            format!("{h}h")
        } else {
            format!("{h}h {m}m")
        }
    }
}

/// Format the last N lines of partial output for live display.
///
/// Returns dimmed, indented lines showing the tail of tool output.
/// Used to give users a preview of what a running command is producing.
/// Empty input returns empty string.
pub fn format_partial_tail(output: &str, max_lines: usize) -> String {
    if output.is_empty() || max_lines == 0 {
        return String::new();
    }
    let lines: Vec<&str> = output.lines().collect();
    let total = lines.len();
    let start = total.saturating_sub(max_lines);
    let tail: Vec<&str> = lines[start..].to_vec();

    let mut result = String::new();
    if start > 0 {
        let shown = tail.len();
        result.push_str(&format!(
            "{DIM}    │ (showing last {shown} of {total} lines){RESET}\n"
        ));
    }
    for line in tail {
        let truncated = truncate_with_ellipsis(line, 120);
        result.push_str(&format!("{DIM}    ┆ {truncated}{RESET}\n"));
    }
    // Remove trailing newline
    if result.ends_with('\n') {
        result.pop();
    }
    result
}

/// Count the number of lines in a tool result's text content.
pub fn count_result_lines(result: &ToolResult) -> usize {
    result
        .content
        .iter()
        .filter_map(|c| match c {
            Content::Text { text } => Some(text.lines().count()),
            _ => None,
        })
        .sum()
}

/// Extract all text content from a ToolResult as a single string.
pub fn extract_result_text(result: &ToolResult) -> String {
    result
        .content
        .iter()
        .filter_map(|c| match c {
            Content::Text { text } => Some(text.as_str()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// A handle to a running tool-progress timer task.
/// Shows `  ⠹ bash ⏱ 12s` on stderr, updating every second.
/// Optionally shows a label (e.g. command being run): `  ⠹ bash: ls -la ⏱ 12s`
/// Dropping or calling `stop()` cancels it and clears the line.
pub struct ToolProgressTimer {
    cancel: tokio::sync::watch::Sender<bool>,
    line_count: Arc<std::sync::atomic::AtomicUsize>,
    label: Arc<std::sync::Mutex<Option<String>>>,
    handle: Option<tokio::task::JoinHandle<()>>,
}

impl ToolProgressTimer {
    /// Start a timer that shows elapsed time for a tool on stderr.
    /// Updates every second with the current line count.
    /// When stderr is not a TTY, the progress thread is skipped entirely to
    /// prevent ANSI escape sequences from leaking into piped/captured output.
    pub fn start(tool_name: String) -> Self {
        let (cancel_tx, mut cancel_rx) = tokio::sync::watch::channel(false);
        let line_count = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let label: Arc<std::sync::Mutex<Option<String>>> = Arc::new(std::sync::Mutex::new(None));

        // Skip the progress thread when stderr isn't a terminal
        if !stderr_is_terminal() {
            return Self {
                cancel: cancel_tx,
                line_count,
                label,
                handle: None,
            };
        }

        // Plain (screen reader) mode: no repaints — print a single plain line
        // once the tool exceeds the display threshold, then stay silent.
        if is_plain_output() {
            let handle = tokio::spawn(async move {
                tokio::select! {
                    _ = tokio::time::sleep(Duration::from_secs(2)) => {
                        eprintln!("{}", plain_tool_progress_line(&tool_name));
                    }
                    _ = cancel_rx.changed() => {}
                }
            });
            return Self {
                cancel: cancel_tx,
                line_count,
                label,
                handle: Some(handle),
            };
        }

        let line_count_clone = Arc::clone(&line_count);
        let label_clone = Arc::clone(&label);
        let handle = tokio::spawn(async move {
            let start = Instant::now();
            let mut tick: usize = 0;
            // Wait 2 seconds before showing the timer — short commands
            // finish fast and don't need a progress display.
            tokio::select! {
                _ = tokio::time::sleep(Duration::from_secs(2)) => {}
                _ = cancel_rx.changed() => {
                    return;
                }
            }
            loop {
                if *cancel_rx.borrow() {
                    eprint!("\r\x1b[K");
                    let _ = io::stderr().flush();
                    break;
                }
                let elapsed = start.elapsed();
                let lc = line_count_clone.load(std::sync::atomic::Ordering::Relaxed);
                let lc_opt = if lc > 0 { Some(lc) } else { None };
                let lbl = label_clone.lock().ok().and_then(|g| g.clone());
                let progress =
                    format_tool_progress(&tool_name, elapsed, tick, lc_opt, lbl.as_deref());
                eprint!("\r\x1b[K{progress}");
                let _ = io::stderr().flush();
                tick = tick.wrapping_add(1);

                tokio::select! {
                    _ = tokio::time::sleep(Duration::from_millis(500)) => {}
                    _ = cancel_rx.changed() => {
                        eprint!("\r\x1b[K");
                        let _ = io::stderr().flush();
                        break;
                    }
                }
            }
        });
        Self {
            cancel: cancel_tx,
            line_count,
            label,
            handle: Some(handle),
        }
    }

    /// Update the line count shown in the timer display.
    pub fn set_line_count(&self, count: usize) {
        self.line_count
            .store(count, std::sync::atomic::Ordering::Relaxed);
    }

    /// Set a label (e.g. command name) to display alongside the tool name.
    /// The label is truncated to ~40 chars in the display.
    pub fn set_label(&self, label: String) {
        if let Ok(mut guard) = self.label.lock() {
            *guard = Some(label);
        }
    }

    /// Stop the timer and clear its output.
    pub fn stop(self) {
        let _ = self.cancel.send(true);
        write_teardown_clear();
    }
}

impl Drop for ToolProgressTimer {
    fn drop(&mut self) {
        let _ = self.cancel.send(true);
        write_teardown_clear();
        if let Some(handle) = self.handle.take() {
            handle.abort();
        }
    }
}

// ── Think block filter ───────────────────────────────────────────────────
// Filters `<think>...</think>` blocks from streamed text deltas.
// Some models emit reasoning as raw text (not the Thinking stream),
// and we don't want that XML leaking into the user-visible output.

/// State machine for filtering `<think>...</think>` blocks from streamed text.
/// Returns the text that should be displayed (everything outside think blocks).
pub struct ThinkBlockFilter {
    in_block: bool,
    buffer: String,
}

impl ThinkBlockFilter {
    pub fn new() -> Self {
        Self {
            in_block: false,
            buffer: String::new(),
        }
    }

    /// Process a text delta, returning only the visible (non-think) portion.
    pub fn filter(&mut self, delta: &str) -> String {
        let mut result = String::new();
        self.buffer.push_str(delta);

        loop {
            if self.in_block {
                // Look for </think>
                if let Some(end_pos) = self.buffer.find("</think>") {
                    // Skip everything up to and including </think>
                    drop(self.buffer.drain(..end_pos + 8));
                    self.in_block = false;
                } else if self.buffer.ends_with('<')
                    || self.buffer.ends_with("</")
                    || self.buffer.ends_with("</t")
                    || self.buffer.ends_with("</th")
                    || self.buffer.ends_with("</thi")
                    || self.buffer.ends_with("</thin")
                    || self.buffer.ends_with("</think")
                {
                    // Might be a partial </think> — keep buffering
                    break;
                } else {
                    // No closing tag possibility — discard buffer
                    self.buffer.clear();
                    break;
                }
            } else {
                // Look for <think>
                if let Some(start_pos) = self.buffer.find("<think>") {
                    // Emit everything before <think>
                    result.push_str(&self.buffer[..start_pos]);
                    drop(self.buffer.drain(..start_pos + 7));
                    self.in_block = true;
                } else if self.buffer.ends_with('<')
                    || self.buffer.ends_with("<t")
                    || self.buffer.ends_with("<th")
                    || self.buffer.ends_with("<thi")
                    || self.buffer.ends_with("<thin")
                    || self.buffer.ends_with("<think")
                {
                    // Might be a partial <think> — emit everything before the '<'
                    if let Some(lt_pos) = self.buffer.rfind('<') {
                        result.push_str(&self.buffer[..lt_pos]);
                        drop(self.buffer.drain(..lt_pos));
                    }
                    break;
                } else {
                    // No tag possibility — emit all
                    result.push_str(&self.buffer);
                    self.buffer.clear();
                    break;
                }
            }
        }
        result
    }

    /// Flush any remaining buffered text (call at end of stream).
    pub fn flush(&mut self) -> String {
        let remaining = std::mem::take(&mut self.buffer);
        if self.in_block {
            String::new() // Still inside think block — discard
        } else {
            remaining // Partial tag that never completed — emit as-is
        }
    }
}

/// The completion mark of one tool call (Day 296). `own_block` says this
/// call's `▶` block was the last chrome drawn: then the mark is bare
/// (` ✓ (2ms)`), appended to its open `▶` line or under its own diff — the
/// single-call shape, unchanged. Otherwise another call's start came in
/// between (parallel calls in one turn), so the mark goes on its own line and
/// names the call (`  ✓ read b.txt (6ms)`); a bare ` ✓ (6ms)` there tied to
/// nothing. `mark` carries its own colour codes; `dur_str` its leading space.
pub fn tool_end_mark(mark: &str, own_block: bool, summary: &str, dur_str: &str) -> String {
    if own_block {
        format!(" {mark}{dur_str}\n")
    } else {
        format!("  {mark} {summary}{dur_str}\n")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn tool_end_mark_appends_to_its_own_open_line() {
        assert_eq!(
            tool_end_mark("✓", true, "read a.txt", " (2ms)"),
            " ✓ (2ms)\n"
        );
    }

    #[test]
    fn tool_end_mark_names_the_call_when_its_line_is_closed() {
        assert_eq!(
            tool_end_mark("✗", false, "$ pwd", " (6ms)"),
            "  ✗ $ pwd (6ms)\n"
        );
    }

    #[test]
    fn test_spinner_frames_not_empty() {
        assert!(!SPINNER_FRAMES.is_empty());
    }

    #[test]
    fn test_plain_output_flag_roundtrip() {
        // Default is off; setting and clearing must round-trip.
        set_plain_output(true);
        assert!(is_plain_output());
        set_plain_output(false);
        assert!(!is_plain_output());
    }

    #[test]
    fn test_plain_render_lines_have_no_ansi_or_carriage_returns() {
        // Screen-reader mode's render output must be linear plain text:
        // no \r in-place redraws, no ANSI escape sequences.
        let lines = [
            plain_spinner_line(),
            plain_tool_progress_line("bash"),
            plain_tool_progress_line("web_search"),
            plain_watch_progress_line(),
        ];
        for line in &lines {
            assert!(!line.contains('\r'), "plain line contains \\r: {line:?}");
            assert!(
                !line.contains('\x1b'),
                "plain line contains ANSI escape: {line:?}"
            );
            assert!(!line.is_empty(), "plain line should announce something");
        }
    }

    #[test]
    fn test_teardown_clear_sequence_table() {
        // The rule all four teardown sites share, in all four states.
        // Animated terminal: the erase is exactly the sequence the paint used.
        assert_eq!(
            teardown_clear_sequence(true, false),
            Some("\r\x1b[K"),
            "an animated terminal must still erase its progress line"
        );
        // Plain (screen-reader) output: nothing at all, terminal or not.
        assert_eq!(teardown_clear_sequence(true, true), None);
        assert_eq!(teardown_clear_sequence(false, true), None);
        // Not a terminal: escapes would leak into piped/captured output.
        assert_eq!(teardown_clear_sequence(false, false), None);
    }

    #[test]
    fn test_plain_output_teardown_writes_no_carriage_return_or_ansi() {
        // Blind round 63 (day 174). ToolProgressTimer::stop/drop gated this
        // erase on stderr_is_terminal() alone, so --screen-reader printed its
        // one linear line and then wrote `\r\x1b[K` into the screen reader's
        // stream — while this module's own doc comment promises the Spinner and
        // ToolProgressTimer never emit `\r` redraws or ANSI cursor escapes.
        //
        // Asserted at the emission point: `write_teardown_clear` writes exactly
        // the string this function returns and nothing else, so the string a
        // caller receives is the string under test.
        let emitted = teardown_clear_sequence(true, true).unwrap_or("");
        assert!(
            !emitted.contains('\r'),
            "plain-output teardown emitted \\r: {emitted:?}"
        );
        assert!(
            !emitted.contains('\x1b'),
            "plain-output teardown emitted an ANSI escape: {emitted:?}"
        );
        assert!(
            emitted.is_empty(),
            "plain-output teardown must emit nothing"
        );
    }

    #[test]
    fn test_both_progress_twins_share_one_teardown_rule() {
        // The defect was one twin (Spinner) obeying plain output at teardown
        // while the other (ToolProgressTimer) did not. Pin that all four
        // teardown sites route through the single shared writer, so the two
        // cannot answer this question differently again. Needle built at
        // runtime so this assertion cannot match itself.
        // #1336: the Spinner's stop, drop and task-exit erases now go through
        // `erase_spinner_frame` (under the terminal gate), whose one locked
        // body calls the shared writer: 2 timer sites + 1 spinner site.
        let src = include_str!("tools.rs");
        let needle = format!("write_{}_clear();", "teardown");
        assert_eq!(
            src.matches(needle.as_str()).count(),
            3,
            "expected ToolProgressTimer::stop/drop and erase_spinner_frame_locked \
             to share one teardown writer"
        );
        let spinner_needle = format!("erase_spinner_{}();", "frame");
        assert_eq!(
            src.matches(spinner_needle.as_str()).count(),
            3,
            "expected Spinner::stop, Spinner::drop and the spinner task's cancel \
             arm to erase through the gate"
        );
    }

    #[test]
    fn terminal_prompt_holds_the_gate_and_the_chrome_waits() {
        // #1336: while a question is open, a spinner frame cannot take the
        // gate and a stop does not wait for it; after the answer it is free.
        let held = with_terminal_prompt(|| {
            let frame_could_draw = try_terminal_gate().is_some();
            // Must return, not wait for the answer (called through a pointer
            // so the twins test above counts only the production call sites).
            let erase: fn() = erase_spinner_frame;
            erase();
            (frame_could_draw, QUESTIONS_OPEN.load(Ordering::SeqCst) > 0)
        });
        assert_eq!(held, (false, true));
        let after = try_terminal_gate().is_some();
        assert!(after, "the gate must be free once the answer is read");
    }

    #[test]
    fn test_spinner_frames_are_braille() {
        // All braille characters are in the Unicode range U+2800..U+28FF
        for &frame in SPINNER_FRAMES {
            assert!(
                ('\u{2800}'..='\u{28FF}').contains(&frame),
                "Expected braille character, got {:?}",
                frame
            );
        }
    }

    #[test]
    fn test_spinner_frame_cycling() {
        // First 10 frames should match SPINNER_FRAMES exactly
        for (i, &expected) in SPINNER_FRAMES.iter().enumerate() {
            assert_eq!(spinner_frame(i), expected);
        }
    }

    #[test]
    fn test_spinner_frame_wraps_around() {
        let len = SPINNER_FRAMES.len();
        // After one full cycle, it should repeat
        assert_eq!(spinner_frame(0), spinner_frame(len));
        assert_eq!(spinner_frame(1), spinner_frame(len + 1));
        assert_eq!(spinner_frame(2), spinner_frame(len + 2));
    }

    #[test]
    fn test_spinner_frame_large_index() {
        // Should not panic even with very large indices
        let frame = spinner_frame(999_999);
        assert!(SPINNER_FRAMES.contains(&frame));
    }

    #[test]
    fn test_spinner_frames_all_unique() {
        // Each frame in the animation should be distinct
        let mut seen = std::collections::HashSet::new();
        for &frame in SPINNER_FRAMES {
            assert!(seen.insert(frame), "Duplicate spinner frame: {:?}", frame);
        }
    }

    // --- format_edit_diff tests ---

    #[test]
    fn test_format_duration_live_seconds() {
        assert_eq!(format_duration_live(Duration::from_secs(0)), "0s");
        assert_eq!(format_duration_live(Duration::from_secs(5)), "5s");
        assert_eq!(format_duration_live(Duration::from_secs(59)), "59s");
    }

    #[test]
    fn test_format_duration_live_minutes() {
        assert_eq!(format_duration_live(Duration::from_secs(60)), "1m");
        assert_eq!(format_duration_live(Duration::from_secs(65)), "1m 5s");
        assert_eq!(format_duration_live(Duration::from_secs(120)), "2m");
        assert_eq!(format_duration_live(Duration::from_secs(3599)), "59m 59s");
    }

    #[test]
    fn test_format_duration_live_hours() {
        assert_eq!(format_duration_live(Duration::from_secs(3600)), "1h");
        assert_eq!(format_duration_live(Duration::from_secs(3660)), "1h 1m");
        assert_eq!(format_duration_live(Duration::from_secs(7200)), "2h");
    }

    #[test]
    fn test_format_tool_progress_no_lines() {
        let output = format_tool_progress("bash", Duration::from_secs(5), 0, None, None);
        assert!(output.contains("bash"), "should contain tool name");
        assert!(output.contains("⏱"), "should contain timer emoji");
        assert!(output.contains("5s"), "should contain elapsed time");
        // Should contain spinner frame
        assert!(
            output.contains('⠋'),
            "should contain spinner frame for tick 0"
        );
    }

    #[test]
    fn test_format_tool_progress_with_lines() {
        let output = format_tool_progress("bash", Duration::from_secs(12), 3, Some(142), None);
        assert!(output.contains("bash"), "should contain tool name");
        assert!(output.contains("12s"), "should contain elapsed time");
        assert!(
            output.contains("─ 142 lines captured"),
            "should contain line count with dash separator"
        );
    }

    #[test]
    fn test_format_tool_progress_single_line() {
        let output = format_tool_progress("bash", Duration::from_secs(1), 0, Some(1), None);
        assert!(
            output.contains("─ 1 line captured"),
            "should use singular 'line'"
        );
        assert!(!output.contains("1 lines"), "should not use plural for 1");
    }

    #[test]
    fn test_format_tool_progress_zero_lines_hidden() {
        let output = format_tool_progress("bash", Duration::from_secs(3), 0, Some(0), None);
        assert!(!output.contains("line"), "zero lines should be hidden");
    }

    #[test]
    fn test_format_tool_progress_with_label() {
        let output = format_tool_progress(
            "bash",
            Duration::from_secs(5),
            0,
            Some(42),
            Some("ls -la src/"),
        );
        assert!(output.contains("bash"), "should contain tool name");
        assert!(
            output.contains(": ls -la src/"),
            "should contain label after colon"
        );
        assert!(output.contains("5s"), "should contain elapsed time");
        assert!(
            output.contains("─ 42 lines captured"),
            "should contain line count"
        );
    }

    #[test]
    fn test_format_tool_progress_label_truncation() {
        let long_cmd = "cargo test --release --features all-the-things -- some::very::long::test::path::that::goes::on::forever";
        let output = format_tool_progress("bash", Duration::from_secs(10), 0, None, Some(long_cmd));
        // The label should be truncated (40 char limit + ellipsis)
        assert!(output.contains("bash"), "should contain tool name");
        assert!(output.contains(": "), "should contain colon separator");
        // Should NOT contain the full command
        assert!(!output.contains(long_cmd), "should truncate long labels");
        // Should contain the ellipsis character from truncation
        assert!(
            output.contains('…'),
            "should contain ellipsis for truncation"
        );
    }

    #[test]
    fn test_format_tool_progress_empty_label_ignored() {
        let output = format_tool_progress("bash", Duration::from_secs(3), 0, None, Some(""));
        // Empty label should not produce a colon separator
        assert!(!output.contains(": "), "empty label should not show colon");
    }

    #[test]
    fn test_format_partial_tail_empty() {
        assert_eq!(format_partial_tail("", 3), "");
    }

    #[test]
    fn test_format_partial_tail_zero_lines() {
        assert_eq!(format_partial_tail("hello\nworld", 0), "");
    }

    #[test]
    fn test_format_partial_tail_fewer_lines_than_max() {
        let output = format_partial_tail("line1\nline2", 5);
        assert!(output.contains("line1"), "should show all lines");
        assert!(output.contains("line2"), "should show all lines");
        assert!(
            !output.contains("above"),
            "should not show 'above' indicator"
        );
    }

    #[test]
    fn test_format_partial_tail_more_lines_than_max() {
        let output = format_partial_tail("line1\nline2\nline3\nline4\nline5", 2);
        assert!(!output.contains("line1"), "should not show early lines");
        assert!(!output.contains("line2"), "should not show early lines");
        assert!(!output.contains("line3"), "should not show line3");
        assert!(output.contains("line4"), "should show tail lines");
        assert!(output.contains("line5"), "should show tail lines");
        assert!(
            output.contains("showing last 2 of 5 lines"),
            "should show truncation header"
        );
    }

    #[test]
    fn test_format_partial_tail_uses_pipe_indent() {
        let output = format_partial_tail("hello", 1);
        assert!(
            output.contains("┆"),
            "should use dotted pipe for indentation"
        );
    }

    #[test]
    fn test_format_partial_tail_truncation_header_with_six_lines() {
        // Simulate what the live display now shows (6 lines from a longer output)
        let input = (1..=20)
            .map(|i| format!("line{i}"))
            .collect::<Vec<_>>()
            .join("\n");
        let output = format_partial_tail(&input, 6);
        assert!(
            output.contains("showing last 6 of 20 lines"),
            "should show truncation header for 20-line output with max 6"
        );
        assert!(output.contains("line15"), "should show 6th-from-last");
        assert!(output.contains("line20"), "should show last line");
        assert!(
            !output.contains("line14"),
            "should not show lines before window"
        );
    }

    #[test]
    fn test_format_partial_tail_no_header_when_all_fit() {
        let output = format_partial_tail("a\nb\nc", 6);
        assert!(
            !output.contains("showing last"),
            "no header when all lines fit"
        );
        assert!(output.contains("a"), "should show first line");
        assert!(output.contains("c"), "should show last line");
    }

    #[test]
    fn test_format_partial_tail_exact_match_no_header() {
        let output = format_partial_tail("a\nb\nc", 3);
        assert!(
            !output.contains("showing last"),
            "no header when lines == max_lines"
        );
    }

    #[test]
    fn test_count_result_lines() {
        let result = ToolResult {
            content: vec![Content::Text {
                text: "line1\nline2\nline3".to_string(),
            }],
            details: serde_json::Value::Null,
        };
        assert_eq!(count_result_lines(&result), 3);
    }

    #[test]
    fn test_count_result_lines_empty() {
        let result = ToolResult {
            content: vec![],
            details: serde_json::Value::Null,
        };
        assert_eq!(count_result_lines(&result), 0);
    }

    #[test]
    fn test_extract_result_text() {
        let result = ToolResult {
            content: vec![
                Content::Text {
                    text: "hello".to_string(),
                },
                Content::Text {
                    text: "world".to_string(),
                },
            ],
            details: serde_json::Value::Null,
        };
        assert_eq!(extract_result_text(&result), "hello\nworld");
    }

    #[test]
    fn test_extract_result_text_empty() {
        let result = ToolResult {
            content: vec![],
            details: serde_json::Value::Null,
        };
        assert_eq!(extract_result_text(&result), "");
    }

    // ── Streaming contract tests ──
    //
    // These tests document and lock in the current behavior of the streaming
    // pipeline (MarkdownRenderer::render_delta + flush). They exist to prevent
    // regressions when modifying the renderer. Each test describes a specific
    // contract about when content is buffered vs. emitted immediately.

    #[test]
    fn test_think_filter_simple_block() {
        let mut f = ThinkBlockFilter::new();
        let out = f.filter("Hello <think>reasoning</think> World");
        assert_eq!(out, "Hello  World");
    }

    #[test]
    fn test_think_filter_no_block() {
        let mut f = ThinkBlockFilter::new();
        let out = f.filter("Hello World");
        assert_eq!(out, "Hello World");
    }

    #[test]
    fn test_think_filter_streaming_split() {
        let mut f = ThinkBlockFilter::new();
        let out1 = f.filter("Hello <thi");
        assert_eq!(out1, "Hello ");
        let out2 = f.filter("nk>secret</think> World");
        assert_eq!(out2, " World");
    }

    #[test]
    fn test_think_filter_nested_or_repeated() {
        let mut f = ThinkBlockFilter::new();
        let out = f.filter("A<think>x</think>B<think>y</think>C");
        assert_eq!(out, "ABC");
    }

    #[test]
    fn test_think_filter_partial_at_end() {
        // Buffer has partial "<thi" that never completes — flush emits it as-is
        let mut f = ThinkBlockFilter::new();
        let out1 = f.filter("Hello <thi");
        assert_eq!(out1, "Hello ");
        let flushed = f.flush();
        assert_eq!(flushed, "<thi");
    }

    #[test]
    fn test_think_filter_flush_inside_block() {
        // Flush while inside a think block — discard remaining
        let mut f = ThinkBlockFilter::new();
        let out = f.filter("Hello <think>still going");
        assert_eq!(out, "Hello ");
        let flushed = f.flush();
        assert_eq!(flushed, "");
    }

    #[test]
    fn test_think_filter_empty_input() {
        let mut f = ThinkBlockFilter::new();
        let out = f.filter("");
        assert_eq!(out, "");
        let flushed = f.flush();
        assert_eq!(flushed, "");
    }

    #[test]
    fn test_think_filter_block_at_start() {
        let mut f = ThinkBlockFilter::new();
        let out = f.filter("<think>hidden</think>visible");
        assert_eq!(out, "visible");
    }

    #[test]
    fn test_think_filter_block_at_end() {
        let mut f = ThinkBlockFilter::new();
        let out = f.filter("visible<think>hidden</think>");
        assert_eq!(out, "visible");
    }

    #[test]
    fn test_think_filter_split_closing_tag() {
        // Closing tag split across deltas
        let mut f = ThinkBlockFilter::new();
        let out1 = f.filter("<think>hidden</thi");
        assert_eq!(out1, "");
        let out2 = f.filter("nk>visible");
        assert_eq!(out2, "visible");
    }

    #[test]
    fn test_think_filter_char_by_char() {
        // Simulate extreme token-by-token streaming
        let mut f = ThinkBlockFilter::new();
        let input = "Hi<think>x</think>!";
        let mut collected = String::new();
        for ch in input.chars() {
            collected.push_str(&f.filter(&ch.to_string()));
        }
        collected.push_str(&f.flush());
        assert_eq!(collected, "Hi!");
    }

    #[tokio::test]
    async fn test_spinner_start_stop_no_panic() {
        // Spinner should be creatable and stoppable without panicking,
        // regardless of whether stderr is a TTY. When not a TTY (as in CI),
        // the spinner thread is skipped entirely.
        let spinner = Spinner::start();
        spinner.stop();
    }

    #[tokio::test]
    async fn test_spinner_drop_no_panic() {
        // Dropping a spinner without calling stop() should not panic.
        let spinner = Spinner::start();
        drop(spinner);
    }

    #[tokio::test]
    async fn test_tool_progress_timer_start_stop_no_panic() {
        // ToolProgressTimer should be creatable and stoppable without panicking,
        // regardless of whether stderr is a TTY.
        let timer = ToolProgressTimer::start("test_tool".to_string());
        timer.set_line_count(5);
        timer.set_label("test label".to_string());
        timer.stop();
    }

    #[tokio::test]
    async fn test_tool_progress_timer_drop_no_panic() {
        // Dropping a timer without calling stop() should not panic.
        let timer = ToolProgressTimer::start("test_tool".to_string());
        drop(timer);
    }
}
