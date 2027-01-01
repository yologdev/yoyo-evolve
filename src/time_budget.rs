//! `--time-budget <duration>` (#1384: tell, remind, stop).
//!
//! A user with a CI timeout or a cron slot knows how long a run may take;
//! before this flag there was no way to tell yoyo. The flag does four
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
//! 4. **Stops the run itself (slice 2, Day 299).** In a single-shot run,
//!    [`self_stop`] resolves at budget − min(30s, 5%) — after the 90% notice —
//!    and `prompt.rs`'s event loops end the turn the way a signal does: the
//!    agent is aborted (yoagent kills a running `bash` command's whole process
//!    group), held text is flushed, one `stopped: time budget …` line goes to
//!    stderr, and the run exits [`EXIT_CODE`] (124). The REPL is not stopped.
//!
//! Superseded, recorded rather than erased: until Day 299 this said the
//! flag did NOT stop the run or kill a running command (slice 2 of #1384).
//!
//! `YOYO_SESSION_BUDGET_SECS` alone is NOT shown to the model: it keeps its
//! narrower meaning (retry loops bail near it), and the evolve loop sets it,
//! so showing it would change every loop prompt.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use yoagent::extension::{ExtensionError, RunHooks, ToolOutput};
use yoagent::types::{Content, ToolCallRequest};

/// The flag's name, in one place for the parser, the refusal and the help.
pub(crate) const FLAG: &str = "--time-budget";

/// The budget and the instant it started counting (flag parse, i.e. process
/// start for any practical purpose: the caller's timeout counts from there).
static BUDGET: OnceLock<(Duration, Instant)> = OnceLock::new();

/// Set once [`self_stop`] has ended the run (slice 2): read by
/// [`exit_code`], so the exit ladder can tell the stop from a Ctrl+C.
static STOPPED: AtomicBool = AtomicBool::new(false);

/// The exit status of a run yoyo ended itself because the budget was nearly
/// spent: 124, as coreutils `timeout` and Codex use for a timeout; free in
/// yoyo's table (0, 1, 2, 130, 143, 129, 131).
pub(crate) const EXIT_CODE: i32 = 124;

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

/// How long before the limit the run stops itself: 5% of the budget, at
/// most 30s. So the stop always falls at or after 95% elapsed, after the 90%
/// "finish now" notice, and a long budget does not waste minutes of margin.
pub(crate) fn stop_offset(budget: Duration) -> Duration {
    budget - (budget / 20).min(Duration::from_secs(30))
}

/// The instant the run stops itself, if the flag was given.
pub(crate) fn stop_at() -> Option<Instant> {
    BUDGET
        .get()
        .map(|(budget, start)| *start + stop_offset(*budget))
}

/// Resolves when the run must stop itself: at [`stop_at`], having set the
/// stopped flag and printed one stderr line (once per process). Never
/// resolves without the flag, or when `armed` is false (the REPL: it has no
/// run to end, and stopping every later turn at once would help nobody), so
/// a `select!` arm on it changes nothing there.
pub(crate) async fn self_stop(armed: bool) {
    let (Some(at), Some(budget), true) = (stop_at(), configured(), armed) else {
        return std::future::pending().await;
    };
    tokio::time::sleep_until(tokio::time::Instant::from_std(at)).await;
    if !STOPPED.swap(true, Ordering::SeqCst) {
        eprintln!(
            "stopped: time budget of {} nearly spent; yoyo ended the run itself (exit {EXIT_CODE})",
            human(budget)
        );
    }
}

/// `Some(124)` once [`self_stop`] has ended the run.
pub(crate) fn exit_code() -> Option<i32> {
    STOPPED.load(Ordering::SeqCst).then_some(EXIT_CODE)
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
when it started; yoyo ends the run itself shortly before that limit. Put a valid \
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

// ---------------------------------------------------------------------------
// Session clock: the no-budget case (#1429, Day 306)
// ---------------------------------------------------------------------------

/// The env var that turns the session clock on: `on` for the documented
/// thresholds, or comma-separated seconds (`20` or `300,600`). Unset, `0`
/// or `off`: no clock (opt-in since Day 307, when a live measurement on the
/// bench model showed no effect; docs/architecture/src/time_budget.rs.md).
pub(crate) const CLOCK_ENV: &str = "YOYO_SESSION_CLOCK_SECS";

/// The thresholds `on` asks for, in seconds since the run started: 5, 10,
/// 20, 40 and 80 minutes. Sparse on purpose: each line changes a tool result (cache
/// cost) and is one more thing for the model to read, so it speaks rarely.
const CLOCK_DEFAULT_SECS: [u64; 5] = [300, 600, 1200, 2400, 4800];

/// The thresholds `raw` (the env var's value, if set) asks for: empty (the
/// clock is off) when unset or for `0` / `off`, the documented ones for
/// `on`, sorted and deduplicated otherwise. An unreadable value is an `Err`
/// naming it.
pub(crate) fn parse_clock_thresholds(raw: Option<&str>) -> Result<Vec<Duration>, String> {
    let Some(raw) = raw.map(str::trim) else {
        return Ok(Vec::new());
    };
    if raw.eq_ignore_ascii_case("off") || raw == "0" {
        return Ok(Vec::new());
    }
    if raw.eq_ignore_ascii_case("on") {
        return Ok(CLOCK_DEFAULT_SECS.map(Duration::from_secs).to_vec());
    }
    let mut secs = Vec::new();
    for part in raw.split(',') {
        match part.trim().parse::<u64>() {
            Ok(n) if n > 0 => secs.push(n),
            _ => {
                return Err(format!(
                    "{CLOCK_ENV}={raw:?}: expected whole seconds above 0, comma-separated, \
`on` or `off`; using the `on` thresholds (5, 10, 20, 40, 80 min)"
                ))
            }
        }
    }
    secs.sort_unstable();
    secs.dedup();
    Ok(secs.into_iter().map(Duration::from_secs).collect())
}

/// The thresholds from the environment, read once per process; an
/// unreadable value is reported once on stderr and the `on` thresholds are
/// used (the user set the variable, so they asked for a clock).
fn clock_thresholds_from_env() -> Vec<Duration> {
    static CACHED: OnceLock<Vec<Duration>> = OnceLock::new();
    CACHED
        .get_or_init(|| {
            let raw = std::env::var(CLOCK_ENV).ok();
            parse_clock_thresholds(raw.as_deref()).unwrap_or_else(|e| {
                eprintln!("yoyo: {e}");
                CLOCK_DEFAULT_SECS.map(Duration::from_secs).to_vec()
            })
        })
        .clone()
}

/// The line appended to a tool result at a crossing.
pub(crate) fn clock_line(elapsed: Duration, in_tools: Duration) -> String {
    format!(
        "[session clock] This run has been going {}, {} of it inside tool calls. \
When everything the request asked for is already in place, the work is done.",
        human(elapsed),
        human(in_tools.min(elapsed))
    )
}

/// The line due at `elapsed`, given how many thresholds were already
/// announced; `None` when no new threshold has been crossed. A jump past
/// several thresholds announces once, at the latest.
pub(crate) fn clock_notice_for(
    elapsed: Duration,
    in_tools: Duration,
    thresholds: &[Duration],
    already_sent: usize,
) -> Option<String> {
    let n = thresholds.iter().filter(|&&t| elapsed >= t).count();
    (n > already_sent).then(|| clock_line(elapsed, in_tools))
}

/// The session clock as an extension: [`Extension::start_run`] gives each
/// run (one `-p` prompt, one REPL turn) a fresh clock, so a REPL that sat
/// idle for an hour does not open its next turn with "80 min".
#[derive(Clone)]
pub(crate) struct SessionClock {
    thresholds: Vec<Duration>,
}

impl SessionClock {
    /// The extension's name in yoagent's diagnostics.
    pub(crate) const NAME: &'static str = "session-clock";

    /// The clock, or `None` when a budget is set (its own notices already
    /// tell the time: never two clocks) or when the thresholds are empty.
    pub(crate) fn unless_budget(
        budget: Option<Duration>,
        thresholds: Vec<Duration>,
    ) -> Option<Self> {
        (budget.is_none() && !thresholds.is_empty()).then_some(Self { thresholds })
    }

    /// [`Self::unless_budget`] for the configured flag and the env var.
    pub(crate) fn from_env() -> Option<Self> {
        Self::unless_budget(configured(), clock_thresholds_from_env())
    }

    fn hooks_at(&self, start: Instant) -> SessionClockHooks {
        SessionClockHooks {
            thresholds: Arc::new(self.thresholds.clone()),
            start,
            state: Arc::new(std::sync::Mutex::new(ClockState::default())),
        }
    }
}

#[async_trait::async_trait]
impl yoagent::extension::Extension for SessionClock {
    fn name(&self) -> &str {
        Self::NAME
    }

    async fn start_run(
        &self,
        _run: &yoagent::extension::RunContext<'_>,
    ) -> Result<Box<dyn RunHooks>, ExtensionError> {
        Ok(Box::new(self.hooks_at(Instant::now())))
    }
}

/// Tool-time accounting: wall time during which at least one tool call was
/// running, so parallel calls are not counted twice and the sum can never
/// exceed the run's elapsed time.
#[derive(Default)]
struct ClockState {
    running: usize,
    busy_since: Option<Instant>,
    busy: Duration,
    sent: usize,
}

#[derive(Clone)]
struct SessionClockHooks {
    thresholds: Arc<Vec<Duration>>,
    start: Instant,
    state: Arc<std::sync::Mutex<ClockState>>,
}

impl SessionClockHooks {
    fn lock(&self) -> std::sync::MutexGuard<'_, ClockState> {
        crate::sync_util::lock_or_recover(&self.state)
    }

    fn tool_started(&self, now: Instant) {
        let mut s = self.lock();
        if s.running == 0 {
            s.busy_since = Some(now);
        }
        s.running += 1;
    }

    /// Closes one call at `now` and claims the line due then, if any.
    fn tool_ended(&self, now: Instant) -> Option<String> {
        let mut s = self.lock();
        // The call's own time counts: it is still running until this point.
        let in_tools = s.busy + s.busy_since.map_or(Duration::ZERO, |b| now - b);
        if s.running > 0 {
            s.running -= 1;
            if s.running == 0 {
                s.busy = in_tools;
                s.busy_since = None;
            }
        }
        let elapsed = now.saturating_duration_since(self.start);
        let note = clock_notice_for(elapsed, in_tools, &self.thresholds, s.sent)?;
        s.sent = self.thresholds.iter().filter(|&&t| elapsed >= t).count();
        Some(note)
    }
}

#[async_trait::async_trait]
impl RunHooks for SessionClockHooks {
    async fn before_tool(&self, _call: &ToolCallRequest<'_>) -> yoagent::types::ToolDecision {
        self.tool_started(Instant::now());
        yoagent::types::ToolDecision::Allow
    }

    async fn after_tool(
        &self,
        _call: &ToolCallRequest<'_>,
        output: &mut ToolOutput,
    ) -> Result<(), ExtensionError> {
        if let Some(note) = self.tool_ended(Instant::now()) {
            output.result.content.push(Content::Text {
                text: format!("\n\n{note}"),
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
    fn the_stop_comes_at_budget_minus_five_percent_capped_at_30s() {
        let ms = Duration::from_millis;
        assert_eq!(stop_offset(secs(2)), ms(1900));
        assert_eq!(stop_offset(secs(60)), secs(57));
        assert_eq!(stop_offset(secs(600)), secs(570));
        assert_eq!(stop_offset(secs(7200)), secs(7170));
        assert_eq!(stop_offset(secs(1)), ms(950));
        // Always after the 90% notice.
        for b in [1, 2, 60, 600, 7200, 86_400] {
            assert!(crossed(stop_offset(secs(b)), secs(b)) >= 3, "{b}s");
        }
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

    // --- session clock (#1429, Day 306) ---

    fn mins(n: u64) -> Duration {
        secs(n * 60)
    }

    fn defaults() -> Vec<Duration> {
        parse_clock_thresholds(Some("on")).unwrap()
    }

    #[test]
    fn the_clock_is_off_unless_the_env_var_asks_for_it() {
        // Day 307: measured live, no effect shown (docs/architecture entry),
        // so a user who sets nothing gets no clock line at all.
        assert_eq!(parse_clock_thresholds(None).unwrap(), vec![]);
        assert!(SessionClock::unless_budget(None, parse_clock_thresholds(None).unwrap()).is_none());
    }

    #[test]
    fn clock_thresholds_parse_on_off_list_and_garbage() {
        let documented = vec![mins(5), mins(10), mins(20), mins(40), mins(80)];
        assert_eq!(defaults(), documented);
        assert_eq!(parse_clock_thresholds(Some(" ON ")).unwrap(), documented);
        assert_eq!(parse_clock_thresholds(Some("off")).unwrap(), vec![]);
        assert_eq!(parse_clock_thresholds(Some(" OFF ")).unwrap(), vec![]);
        assert_eq!(parse_clock_thresholds(Some("0")).unwrap(), vec![]);
        assert_eq!(
            parse_clock_thresholds(Some("600, 20,600")).unwrap(),
            vec![secs(20), secs(600)]
        );
        for bad in ["", "5m", "20,x", "-3", "20,0"] {
            let e = parse_clock_thresholds(Some(bad)).unwrap_err();
            assert!(e.contains(CLOCK_ENV), "{bad}: {e}");
        }
    }

    #[test]
    fn no_clock_line_before_the_first_threshold() {
        assert_eq!(clock_notice_for(secs(0), secs(0), &defaults(), 0), None);
        assert_eq!(clock_notice_for(secs(299), secs(200), &defaults(), 0), None);
    }

    #[test]
    fn the_clock_line_reads_the_time_and_the_end_of_work_sentence() {
        assert_eq!(
            clock_line(mins(10), secs(520)),
            "[session clock] This run has been going 10m, 8m 40s of it inside tool calls. \
When everything the request asked for is already in place, the work is done."
        );
        // Tool time is never shown above elapsed.
        assert!(clock_line(mins(5), mins(9)).contains("going 5m, 5m of it"));
    }

    #[test]
    fn a_disabled_or_budgeted_clock_is_not_installed() {
        let off = parse_clock_thresholds(Some("off")).unwrap();
        assert!(SessionClock::unless_budget(None, off).is_none());
        assert!(SessionClock::unless_budget(Some(mins(30)), defaults()).is_none());
        assert!(SessionClock::unless_budget(None, defaults()).is_some());
    }

    fn text_of(out: &ToolOutput) -> String {
        out.result
            .content
            .iter()
            .filter_map(|c| match c {
                Content::Text { text } => Some(text.as_str()),
                _ => None,
            })
            .collect()
    }

    async fn tool_result(hooks: &SessionClockHooks, text: &str) -> String {
        let args = serde_json::json!({"command": "true"});
        let req = ToolCallRequest::new("c", "bash", &args);
        let mut out = ToolOutput::new(
            yoagent::types::ToolResult {
                content: vec![Content::Text { text: text.into() }],
                details: serde_json::Value::Null,
            },
            false,
        );
        hooks.after_tool(&req, &mut out).await.expect("advisory");
        text_of(&out)
    }

    #[tokio::test]
    async fn the_hook_appends_one_line_per_threshold_to_the_tool_result() {
        let clock = SessionClock::unless_budget(None, defaults()).unwrap();
        let t0 = Instant::now();

        // Before 5 min: untouched.
        let h = clock.hooks_at(t0 - mins(4));
        assert_eq!(tool_result(&h, "ok").await, "ok");

        // Run started 6 min ago; the hook sees the crossing once.
        let h = clock.hooks_at(t0 - mins(6));
        let first = tool_result(&h, "ok").await;
        assert!(
            first.starts_with("ok\n\n[session clock] This run has been going 6m"),
            "{first}"
        );
        assert_eq!(tool_result(&h, "ok").await, "ok", "5 min never twice");
        assert_eq!(tool_result(&h.clone(), "ok").await, "ok", "clones share it");
    }

    #[test]
    fn one_long_call_across_two_thresholds_prints_one_line_with_its_time() {
        let clock = SessionClock::unless_budget(None, defaults()).unwrap();
        let start = Instant::now();
        let h = clock.hooks_at(start);
        // A call from 1 min to 11 min crosses 5 and 10 min: one line.
        h.tool_started(start + mins(1));
        let line = h.tool_ended(start + mins(11)).expect("crossed");
        assert!(
            line.contains("going 11m, 10m of it inside tool calls"),
            "{line}"
        );
        h.tool_started(start + mins(12));
        assert_eq!(h.tool_ended(start + mins(13)), None, "10 min already said");
        // Then at 20 min: the next line, with the tool sum still <= elapsed.
        h.tool_started(start + mins(19));
        let line = h.tool_ended(start + mins(21)).expect("20 min");
        assert!(line.contains("going 21m, 13m of it"), "{line}");
    }

    #[test]
    fn parallel_calls_count_their_overlap_once() {
        let clock = SessionClock::unless_budget(None, vec![secs(60)]).unwrap();
        let start = Instant::now();
        let h = clock.hooks_at(start);
        h.tool_started(start);
        h.tool_started(start + secs(10));
        assert_eq!(h.tool_ended(start + secs(30)), None);
        let line = h.tool_ended(start + secs(70)).expect("crossed 60s");
        assert!(line.contains("going 1m 10s, 1m 10s of it"), "{line}");
    }
}
