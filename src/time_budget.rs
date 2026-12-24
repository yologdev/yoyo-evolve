//! `--time-budget <duration>` (#1384, slice 1 of 2: tell and remind).
//!
//! A user with a CI timeout or a cron slot knows how long a run may take;
//! before this flag there was no way to tell yoyo. The flag does three
//! things and no more:
//!
//! 1. **Tells the model at the start.** [`start_text`] is appended to the
//!    main agent's system prompt (not the first user turn): it is stable for
//!    the whole run, so prompt caching keeps working, and it survives
//!    compaction, which may drop an early user turn.
//! 2. **Reminds it as time passes.** [`notice_for`] picks one short line at
//!    fixed fractions of the budget (50%, 75%, 90%, 100%), each sent once.
//!    [`TimeBudgetHooks`] appends it to the next tool result through yoagent's
//!    `RunHooks::after_tool`, so only the turn after a threshold carries it and
//!    it stays in the history. (`agent.steer` was rejected: it skips the rest
//!    of the model's tool calls in that batch, per yoagent's
//!    `docs/concepts/agent-loop.md`; `before_model`'s `Note` was rejected
//!    because it is appended to the latest *user* turn and not stored, which
//!    rewrites an early, cached part of the request and is gone a turn later.)
//! 3. **Caps the retry-bail budget.** `prompt_budget::session_budget_remaining`
//!    takes the smaller of this budget and `YOYO_SESSION_BUDGET_SECS`, so
//!    there is one clock, not two that disagree.
//!
//! What it does NOT do yet (slice 2 of #1384): stop the run before the
//! limit, or kill a running command. A model that ignores the notices runs
//! on; whatever enforces the caller's limit (a CI timeout) still ends it.
//!
//! `YOYO_SESSION_BUDGET_SECS` alone is NOT shown to the model: it keeps its
//! narrower meaning (retry loops bail near it), and the evolve loop sets it,
//! so showing it would change every loop prompt.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use yoagent::extension::{ExtensionError, RunHooks, ToolOutput};
use yoagent::types::{Content, ToolCallRequest};

/// The flag's name, in one place for the parser, the refusal and the help.
pub(crate) const FLAG: &str = "--time-budget";

/// The budget and the instant it started counting (flag parse, i.e. process
/// start for any practical purpose: the caller's timeout counts from there).
static BUDGET: OnceLock<(Duration, Instant)> = OnceLock::new();

/// Parse a duration: plain seconds (`600`) or a number with one unit suffix
/// `s`, `m` or `h` (`90s`, `10m`, `2h`). Zero, negatives, fractions and
/// anything else are refused with the expected shape.
pub(crate) fn parse_duration(raw: &str) -> Result<Duration, String> {
    let shown = crate::cli::sanitize_for_display(raw);
    let bad = || {
        format!(
            "{FLAG} value '{shown}' is not a duration; expected a whole number of \
seconds or minutes or hours above zero, e.g. {FLAG} 600, {FLAG} 10m, {FLAG} 2h. \
Nothing was sent to the model."
        )
    };
    let s = raw.trim();
    let (digits, unit) = match s.char_indices().last() {
        Some((i, c)) if c.is_ascii_alphabetic() => (&s[..i], c.to_ascii_lowercase()),
        Some(_) => (s, 's'),
        None => return Err(bad()),
    };
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return Err(bad());
    }
    let n: u64 = digits.parse().map_err(|_| bad())?;
    let mult = match unit {
        's' => 1,
        'm' => 60,
        'h' => 3600,
        _ => return Err(bad()),
    };
    match n.checked_mul(mult) {
        Some(0) | None => Err(bad()),
        Some(secs) => Ok(Duration::from_secs(secs)),
    }
}

/// Startup refusal for a bad `--time-budget` value, in the shape of
/// `cli_config::bad_numeric_flag_refusal` (whose caller prints it and exits
/// 2 before any agent is built).
pub(crate) fn flag_refusal(args: &[String]) -> Option<String> {
    let i = crate::cli_config::option_position(args, &[FLAG])?;
    let value = args.get(i + 1)?;
    parse_duration(value).err()
}

/// Read the flag (already validated by [`flag_refusal`]) and start the clock.
/// No flag: nothing is recorded and every reader below answers `None`.
pub(crate) fn init_from_args(args: &[String]) {
    let Some(i) = crate::cli_config::option_position(args, &[FLAG]) else {
        return;
    };
    if let Some(budget) = args.get(i + 1).and_then(|v| parse_duration(v).ok()) {
        let _ = BUDGET.set((budget, Instant::now()));
    }
}

/// The configured budget, if the flag was given.
pub(crate) fn configured() -> Option<Duration> {
    BUDGET.get().map(|(b, _)| *b)
}

/// Time left on the flag's budget, if the flag was given.
pub(crate) fn remaining() -> Option<Duration> {
    BUDGET
        .get()
        .map(|(budget, start)| budget.saturating_sub(start.elapsed()))
}

/// `10m`, `1h 30m`, `45s`, `2m 5s`: whole units, the two largest non-zero.
pub(crate) fn human(d: Duration) -> String {
    let s = d.as_secs();
    let (h, m, sec) = (s / 3600, (s % 3600) / 60, s % 60);
    match (h, m, sec) {
        (0, 0, sec) => format!("{sec}s"),
        (0, m, 0) => format!("{m}m"),
        (0, m, sec) => format!("{m}m {sec}s"),
        (h, 0, _) => format!("{h}h"),
        (h, m, _) => format!("{h}h {m}m"),
    }
}

/// The paragraph appended to the main agent's system prompt.
pub(crate) fn start_text(budget: Duration) -> String {
    format!(
        "Time budget: this run has {} of wall-clock time in total, counted from \
when it started; whoever started it may end it at that limit. Put a valid \
deliverable in place early and improve it in place, so that being cut off \
leaves a working result rather than nothing. Notes on how much time is left \
are appended to tool results as the run goes.",
        human(budget)
    )
}

/// `prompt` with [`start_text`] appended when the flag was given; `prompt`
/// unchanged (byte for byte) otherwise.
pub(crate) fn with_start_text(prompt: String) -> String {
    match configured() {
        Some(budget) => format!("{prompt}\n\n{}", start_text(budget)),
        None => prompt,
    }
}

/// The thresholds, as percent of the budget elapsed, in ascending order.
const THRESHOLDS: [u32; 4] = [50, 75, 90, 100];

/// How many thresholds `elapsed` has crossed.
pub(crate) fn crossed(elapsed: Duration, budget: Duration) -> usize {
    if budget.is_zero() {
        return THRESHOLDS.len();
    }
    THRESHOLDS
        .iter()
        .filter(|&&pct| elapsed.as_millis() * 100 >= budget.as_millis() * u128::from(pct))
        .count()
}

/// The notice for the highest threshold crossed, if it is newer than the
/// `already_sent` thresholds (a count). Pure, so the thresholds are tested
/// without a clock. Jumping past several thresholds at once sends only the
/// latest one: an old "half used" next to "finish now" is noise.
pub(crate) fn notice_for(
    elapsed: Duration,
    budget: Duration,
    already_sent: usize,
) -> Option<String> {
    let n = crossed(elapsed, budget);
    if n == 0 || n <= already_sent {
        return None;
    }
    let total = human(budget);
    let left = human(budget.saturating_sub(elapsed));
    Some(match THRESHOLDS[n - 1] {
        50 => format!("[time budget] Half of this run's {total} is used; about {left} left."),
        75 => format!(
            "[time budget] About {left} of {total} left: start wrapping up and make sure a valid deliverable is in place."
        ),
        90 => format!(
            "[time budget] About {left} of {total} left: finish now: leave your deliverable in place and stop."
        ),
        _ => format!(
            "[time budget] The {total} budget is used up: stop now and leave your deliverable as it is."
        ),
    })
}

/// The `after_tool` hook that appends a due notice to a tool result. Clones
/// share the sent counter, so a REPL's later runs and parallel tool calls
/// never send one threshold twice.
#[derive(Clone)]
pub(crate) struct TimeBudgetHooks {
    budget: Duration,
    start: Instant,
    sent: Arc<AtomicUsize>,
}

impl TimeBudgetHooks {
    /// The hooks for the configured budget, or `None` without the flag.
    pub(crate) fn from_flag() -> Option<Self> {
        BUDGET.get().map(|(budget, start)| Self {
            budget: *budget,
            start: *start,
            sent: Arc::new(AtomicUsize::new(0)),
        })
    }

    /// The notice due now, claimed atomically so only one caller gets it.
    fn take_due_notice(&self) -> Option<String> {
        let elapsed = self.start.elapsed();
        let now = crossed(elapsed, self.budget);
        let before = self.sent.fetch_max(now, Ordering::SeqCst);
        notice_for(elapsed, self.budget, before)
    }
}

#[async_trait::async_trait]
impl RunHooks for TimeBudgetHooks {
    async fn after_tool(
        &self,
        _call: &ToolCallRequest<'_>,
        output: &mut ToolOutput,
    ) -> Result<(), ExtensionError> {
        if let Some(note) = self.take_due_notice() {
            output.result.content.push(Content::Text {
                text: format!("\n{note}"),
            });
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn secs(n: u64) -> Duration {
        Duration::from_secs(n)
    }

    #[test]
    fn parses_seconds_and_units() {
        for (raw, want) in [
            ("600", 600),
            ("90s", 90),
            ("10m", 600),
            ("2h", 7200),
            ("10M", 600),
            (" 5m ", 300),
        ] {
            assert_eq!(parse_duration(raw), Ok(secs(want)), "{raw}");
        }
    }

    #[test]
    fn refuses_zero_negative_and_garbage() {
        for raw in [
            "0", "0m", "-5", "abc", "", "m", "1.5m", "10d", "5 m", "1e3", "+5",
        ] {
            let err = parse_duration(raw).unwrap_err();
            assert!(err.contains("--time-budget"), "{raw}: {err}");
            assert!(err.contains("Nothing was sent"), "{raw}: {err}");
        }
        // Overflow is refused, not wrapped.
        assert!(parse_duration("99999999999999999999h").is_err());
        assert!(parse_duration(&format!("{}h", u64::MAX / 2)).is_err());
    }

    #[test]
    fn refusal_reads_the_flag_value_only() {
        // argv[0] is the binary, as in the real call.
        let argv = |v: &[&str]| {
            std::iter::once("yoyo")
                .chain(v.iter().copied())
                .map(String::from)
                .collect::<Vec<_>>()
        };
        assert!(flag_refusal(&argv(&["-p", "hi"])).is_none());
        assert!(flag_refusal(&argv(&["--time-budget", "10m", "-p", "hi"])).is_none());
        let msg = flag_refusal(&argv(&["--time-budget", "-5"])).unwrap();
        assert!(msg.contains("'-5'"), "{msg}");
        let msg = flag_refusal(&argv(&["--time-budget", "x\u{1b}[31m"])).unwrap();
        assert!(!msg.as_bytes().contains(&0x1b), "{msg:?}");
    }

    #[test]
    fn human_durations() {
        assert_eq!(human(secs(45)), "45s");
        assert_eq!(human(secs(600)), "10m");
        assert_eq!(human(secs(125)), "2m 5s");
        assert_eq!(human(secs(3600)), "1h");
        assert_eq!(human(secs(5400)), "1h 30m");
        assert_eq!(human(secs(0)), "0s");
    }

    #[test]
    fn start_text_states_the_budget_and_the_advice() {
        let t = start_text(secs(600));
        assert!(t.contains("10m of wall-clock time"), "{t}");
        assert!(t.contains("deliverable in place early"), "{t}");
    }

    #[test]
    fn no_notice_before_half() {
        assert_eq!(notice_for(secs(0), secs(600), 0), None);
        assert_eq!(notice_for(secs(299), secs(600), 0), None);
    }

    #[test]
    fn each_threshold_once_with_its_wording() {
        let b = secs(600);
        let n = notice_for(secs(300), b, 0).unwrap();
        assert_eq!(
            n,
            "[time budget] Half of this run's 10m is used; about 5m left."
        );
        assert_eq!(notice_for(secs(320), b, 1), None, "50% already sent");
        let n = notice_for(secs(450), b, 1).unwrap();
        assert!(n.contains("About 2m 30s of 10m left"), "{n}");
        assert!(n.contains("start wrapping up"), "{n}");
        let n = notice_for(secs(540), b, 2).unwrap();
        assert!(
            n.contains("finish now: leave your deliverable in place and stop"),
            "{n}"
        );
        assert_eq!(notice_for(secs(560), b, 3), None);
        let n = notice_for(secs(700), b, 3).unwrap();
        assert!(n.contains("used up"), "{n}");
        assert_eq!(notice_for(secs(9999), b, 4), None);
    }

    #[test]
    fn a_jump_sends_only_the_latest_threshold() {
        let n = notice_for(secs(550), secs(600), 0).unwrap();
        assert!(n.contains("finish now"), "{n}");
        assert!(!n.contains("Half"), "{n}");
    }

    #[test]
    fn crossed_is_inclusive_at_each_boundary() {
        let b = secs(100);
        assert_eq!(crossed(Duration::from_millis(49_999), b), 0);
        assert_eq!(crossed(secs(50), b), 1);
        assert_eq!(crossed(secs(75), b), 2);
        assert_eq!(crossed(secs(90), b), 3);
        assert_eq!(crossed(secs(100), b), 4);
    }

    #[test]
    fn the_hook_claims_a_notice_once_across_clones() {
        let h = TimeBudgetHooks {
            budget: secs(10),
            start: Instant::now() - secs(6),
            sent: Arc::new(AtomicUsize::new(0)),
        };
        let clone = h.clone();
        assert!(h.take_due_notice().unwrap().contains("Half"));
        assert_eq!(clone.take_due_notice(), None, "the clone shares the count");
    }
}
