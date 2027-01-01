//! #1429: tell the model how many times a slow command has already run this
//! session, and what those runs cost in total.
//!
//! The owner's rerun after the blind-sleep guard (37cab72e4) showed the time
//! it saved being spent again on reruns: ten background jobs in 30 minutes for
//! a 9-minute job already correct after the first, a 25 s evaluation run three
//! times in a row after it had passed. "Nothing in front of the model says
//! 'this job has now run N times and cost M minutes in total', and nothing
//! distinguishes the first run from the fifth."
//!
//! So this is a cost fact on a result, not an interrupt: every `bash` command,
//! foreground and `run_in_background`, goes into one ledger per process, and a
//! result gets one appended line once its command (or its variant group, the
//! command with every digit run read as `#`) has run at least twice AND those
//! runs took [`MIN_TOTAL_SECS`] or more in total. Quick commands never get it.
//!
//! The line appears on a foreground `bash` result, on the `run_in_background`
//! start acknowledgement (the moment the model is about to spend again), and on
//! the `bash_job` result that first reports that job ended.
//!
//! Installed as a tree extension, so `sub_agent` children share the ledger: a
//! child re-running the parent's slow job costs the same machine time.
//! It does not declare `filters_tool_output`: it adds a line and redacts
//! nothing, and declaring it would withhold bash's streamed partial output.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Instant;

use yoagent::extension::{ExtensionError, RunHooks, ToolOutput};
use yoagent::types::{ToolCallRequest, ToolDecision};
use yoagent::Content;

/// The extension's name.
pub(crate) const EXTENSION_NAME: &str = "repeat-ledger";

/// A command's runs must add up to at least this before any line is shown.
pub(crate) const MIN_TOTAL_SECS: f64 = 30.0;

/// The exact key: the command trimmed, whitespace runs collapsed to one space.
pub(crate) fn exact_key(command: &str) -> String {
    command.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The variant key: the exact key with every run of ASCII digits as `#`, so
/// `eval.py --seeds 200` and `eval.py --seeds 100` are one group.
pub(crate) fn variant_key(exact: &str) -> String {
    let mut out = String::with_capacity(exact.len());
    let mut in_digits = false;
    for c in exact.chars() {
        if c.is_ascii_digit() {
            if !in_digits {
                out.push('#');
            }
            in_digits = true;
        } else {
            out.push(c);
            in_digits = false;
        }
    }
    out
}

/// `45 s`, `4 min 12 s`, `1 h 3 min`.
fn duration_text(secs: f64) -> String {
    let s = secs.round() as u64;
    if s < 60 {
        format!("{s} s")
    } else if s < 3600 {
        format!("{} min {} s", s / 60, s % 60)
    } else {
        format!("{} h {} min", s / 3600, (s % 3600) / 60)
    }
}

/// A unit's own run must take at least this before a line names the unit: a
/// fast line that shares a step with a slow one (`mkdir -p out && ls` after
/// `mkdir -p out && ./train.sh`) has not spent again.
pub(crate) const MIN_OWN_SECS: f64 = 10.0;

/// The most characters of a unit a line quotes.
const UNIT_SHOWN_CHARS: usize = 80;

/// Leading words that time or detach a program without being it.
const PREFIX_WORDS: &[&str] = &["time", "nohup"];

/// The steps of a command line that do work: each simple command (as the
/// bash parser reads it, redirections off) that read mode would refuse, with
/// a leading `time`/`nohup` dropped, each once. A model re-running a slow
/// step rarely re-sends the same line: Day 305's live runs wrapped
/// `./eval.sh` in `time ... && cat result.txt` first and
/// `cp ... && ./eval.sh > out; diff ...` second.
///
/// A working step whose words hold a shell expansion (`$q`, `${x}`, `$(…)`,
/// backticks, `$((…))`) is not a unit, and `expanded` is set: its text is the
/// same whatever the expansion yields, so two loops over different lists read
/// as one step (Day 306's own `for q in …; do curl "…?q=$q"; done`). Such a
/// line is counted under its exact key only, where the identical text re-sent
/// is the identical work: its other steps are not counted as units either
/// (Day 307: a `python3 -c` filter piped from that curl was).
pub(crate) fn work_units(command: &str) -> Steps {
    let mut steps = Steps::default();
    let Ok(units) = crate::bash_parse::extract_simple_commands(command) else {
        return steps;
    };
    let out = &mut steps.units;
    for unit in units {
        if crate::tool_wrappers::read_guard_refusal(&unit).is_none() {
            continue;
        }
        if crate::bash_parse::has_expansion(&unit) {
            steps.expanded = true;
            continue;
        }
        let mut words: Vec<&str> = unit.split_whitespace().collect();
        while words.len() > 1 && PREFIX_WORDS.contains(&words[0]) {
            words.remove(0);
        }
        let key = words.join(" ");
        if !key.is_empty() && !out.contains(&key) {
            out.push(key);
        }
    }
    steps
}

/// What [`work_units`] read from one command line.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Steps {
    /// The step keys, once each, in line order.
    pub(crate) units: Vec<String>,
    /// A working step held a shell expansion and was left out.
    pub(crate) expanded: bool,
}

/// `unit`, cut to [`UNIT_SHOWN_CHARS`] on a char boundary.
fn shown_unit(unit: &str) -> String {
    match unit.char_indices().nth(UNIT_SHOWN_CHARS) {
        Some((cut, _)) => format!("{}...", &unit[..cut]),
        None => unit.to_string(),
    }
}

/// Which runs a line counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Scope {
    /// The same command line.
    Line,
    /// Command lines that differ only in numbers.
    LineVariants,
    /// One step, inside whatever lines it was part of.
    Unit,
    /// One step in variants that differ only in numbers.
    UnitVariants,
}

/// The appended line. General on purpose: nothing from any one task.
pub(crate) fn repeat_note(runs: u32, secs: f64, scope: Scope, unit: &str) -> String {
    let total = duration_text(secs);
    let head = match scope {
        Scope::Line => format!("This command has now run {runs} times this session, {total} in total"),
        Scope::LineVariants => format!(
            "This command has now run {runs} times this session in variants that differ only in numbers, {total} in total"
        ),
        Scope::Unit => format!(
            "`{}` has now run {runs} times this session, {total} in total, counting each command line it was part of",
            shown_unit(unit)
        ),
        Scope::UnitVariants => format!(
            "`{}` has now run {runs} times this session in variants that differ only in numbers, {total} in total, counting each command line it was part of",
            shown_unit(unit)
        ),
    };
    format!(
        "{head} (the earlier results are above). \
If the only way to check a result is to do the work again, read the outputs you already have instead."
    )
}

#[derive(Default, Clone, Copy)]
struct Tally {
    runs: u32,
    secs: f64,
}

/// A background job counted at its start whose time is not yet added.
struct PendingJob {
    id: u64,
    key: String,
    started: Instant,
}

/// The session's runs: by line and by work unit, each exact and by variant.
#[derive(Default)]
pub(crate) struct Ledger {
    lines: HashMap<String, Tally>,
    line_variants: HashMap<String, Tally>,
    units: HashMap<String, Tally>,
    unit_variants: HashMap<String, Tally>,
    pending: Vec<PendingJob>,
    /// When each `bash` call was handed over, by tool call id: the fallback
    /// clock for a result that carries no measured wall time (a timeout).
    starts: HashMap<String, Instant>,
}

fn bump(map: &mut HashMap<String, Tally>, key: String, runs: u32, secs: f64) {
    let t = map.entry(key).or_default();
    t.runs += runs;
    t.secs += secs;
}

impl Ledger {
    fn add(&mut self, key: &str, runs: u32, secs: f64) {
        bump(&mut self.lines, key.to_string(), runs, secs);
        let steps = work_units(key);
        // A line with an expanded step counts under its exact key only.
        // `for s in 1 2 3` and `for s in 4 5 6` differ only in numbers but
        // not in work when a step expands them. And the line's other steps
        // are not units either (Day 307): a filter piped from
        // `curl "…?q=$q"` is fed whatever the expansion fetched, and the
        // line's one wall time, which may be all the expanded step's, cannot
        // be split among its steps. Line scope rather than pipeline scope,
        // because the time is measured per line, not per pipeline.
        if steps.expanded {
            return;
        }
        bump(&mut self.line_variants, variant_key(key), runs, secs);
        let mut variants: Vec<String> = Vec::new();
        for unit in steps.units {
            let v = variant_key(&unit);
            if !variants.contains(&v) {
                bump(&mut self.unit_variants, v.clone(), runs, secs);
                variants.push(v);
            }
            bump(&mut self.units, unit, runs, secs);
        }
    }

    /// The line due for `key` now, if any, widest-evidence last: the same
    /// line, then its number variants, then (only when this run itself took
    /// [`MIN_OWN_SECS`] or more, or its time is not known yet) a work unit
    /// of it, then that unit's variants. A wider scope speaks only when it
    /// counts more runs than the narrower one.
    fn note_for(&self, key: &str, own_secs: Option<f64>) -> Option<String> {
        let qualifies = |t: &Tally| t.runs >= 2 && t.secs >= MIN_TOTAL_SECS;
        let get = |m: &HashMap<String, Tally>, k: &str| m.get(k).copied().unwrap_or_default();
        let line = get(&self.lines, key);
        if qualifies(&line) {
            return Some(repeat_note(line.runs, line.secs, Scope::Line, ""));
        }
        let group = get(&self.line_variants, &variant_key(key));
        if group.runs > line.runs && qualifies(&group) {
            return Some(repeat_note(group.runs, group.secs, Scope::LineVariants, ""));
        }
        if own_secs.is_some_and(|s| s < MIN_OWN_SECS) {
            return None;
        }
        let steps = work_units(key);
        // Counted under its exact key only (see `add`): no unit speaks.
        if steps.expanded {
            return None;
        }
        let floor = group.runs.max(line.runs);
        let units = steps.units;
        // The unit with the most runs speaks; ties go to the first in the line.
        let mut best: Option<(Tally, Scope, &str)> = None;
        for unit in &units {
            for (t, scope) in [
                (get(&self.units, unit), Scope::Unit),
                (
                    get(&self.unit_variants, &variant_key(unit)),
                    Scope::UnitVariants,
                ),
            ] {
                if t.runs > floor && qualifies(&t) && best.is_none_or(|(b, _, _)| t.runs > b.runs) {
                    best = Some((t, scope, unit));
                }
            }
        }
        best.map(|(t, scope, unit)| repeat_note(t.runs, t.secs, scope, unit))
    }

    /// A foreground run that took `secs`.
    pub(crate) fn record_run(&mut self, command: &str, secs: f64) -> Option<String> {
        let key = exact_key(command);
        self.add(&key, 1, secs);
        self.note_for(&key, Some(secs))
    }

    /// A background job started: counted now, its time added when it ends.
    pub(crate) fn record_job_start(&mut self, command: &str, id: u64) -> Option<String> {
        let key = exact_key(command);
        self.add(&key, 1, 0.0);
        self.pending.push(PendingJob {
            id,
            key: key.clone(),
            started: Instant::now(),
        });
        self.note_for(&key, None)
    }

    /// A `bash_job` result reported job `id` (running `command`) finished.
    /// Only the first such report adds time and carries a line. `secs` is the
    /// job's own runtime; without it, start to now (an upper bound).
    pub(crate) fn record_job_end(
        &mut self,
        id: u64,
        command: &str,
        secs: Option<f64>,
    ) -> Option<String> {
        let key = exact_key(command);
        let at = self
            .pending
            .iter()
            .position(|p| p.id == id && p.key == key)?;
        let job = self.pending.remove(at);
        let secs = secs.unwrap_or_else(|| job.started.elapsed().as_secs_f64());
        self.add(&key, 0, secs);
        self.note_for(&key, Some(secs))
    }
}

/// The process-wide ledger: a session's REPL runs, rebuilt agents (`/model`,
/// a fallback switch) and sub-agent children all read and write this one.
pub(super) fn session_ledger() -> Arc<Mutex<Ledger>> {
    static LEDGER: OnceLock<Arc<Mutex<Ledger>>> = OnceLock::new();
    LEDGER.get_or_init(Default::default).clone()
}

/// Did this `bash` call run the command (to its end or to its timeout)?
/// A refusal (deny rule, read mode, blind-sleep guard) did not, and a
/// cancelled call is not counted either.
fn foreground_ran(output: &ToolOutput) -> bool {
    if output.result.details.get("exit_code").is_some() {
        return true;
    }
    matches!(
        output.result.content.first(),
        Some(Content::Text { text }) if text.starts_with(crate::tools::TIMED_OUT_PREFIX)
    )
}

/// The hooks. Clones share one ledger.
#[derive(Clone)]
pub(crate) struct RepeatLedgerHooks {
    ledger: Arc<Mutex<Ledger>>,
}

impl RepeatLedgerHooks {
    pub(crate) fn new() -> Self {
        Self {
            ledger: session_ledger(),
        }
    }

    #[cfg(test)]
    fn fresh() -> Self {
        Self {
            ledger: Arc::new(Mutex::new(Ledger::default())),
        }
    }

    fn ledger(&self) -> std::sync::MutexGuard<'_, Ledger> {
        crate::sync_util::lock_or_recover(&self.ledger)
    }

    /// The line due for this result, recording it in the ledger.
    fn note(&self, call: &ToolCallRequest<'_>, output: &ToolOutput) -> Option<String> {
        let details = &output.result.details;
        match call.tool_name {
            "bash" => {
                let started = self.ledger().starts.remove(call.tool_call_id);
                let command = call.args.get("command")?.as_str()?;
                let background =
                    call.args.get("run_in_background").and_then(|v| v.as_bool()) == Some(true);
                if background {
                    let id = details.get("job_id")?.as_u64()?;
                    return self.ledger().record_job_start(command, id);
                }
                if !foreground_ran(output) {
                    return None;
                }
                // bash's own clock (taken at exit, before any confirmation
                // wait or straggler grace), else this hook's.
                let secs = details
                    .get("wall_secs")
                    .and_then(|v| v.as_f64())
                    .or_else(|| started.map(|s| s.elapsed().as_secs_f64()))?;
                self.ledger().record_run(command, secs)
            }
            "bash_job" if details.get("finished").and_then(|v| v.as_bool()) == Some(true) => {
                let id = details.get("job_id")?.as_u64()?;
                let command = details.get("command")?.as_str()?;
                let secs = details.get("runtime_secs").and_then(|v| v.as_f64());
                self.ledger().record_job_end(id, command, secs)
            }
            _ => None,
        }
    }
}

#[async_trait::async_trait]
impl RunHooks for RepeatLedgerHooks {
    async fn before_tool(&self, call: &ToolCallRequest<'_>) -> ToolDecision {
        if call.tool_name == "bash" {
            self.ledger()
                .starts
                .insert(call.tool_call_id.to_string(), Instant::now());
        }
        ToolDecision::Allow
    }

    async fn after_tool(
        &self,
        call: &ToolCallRequest<'_>,
        output: &mut ToolOutput,
    ) -> Result<(), ExtensionError> {
        if let Some(note) = self.note(call, output) {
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
    use yoagent::types::ToolResult;

    #[test]
    fn exact_key_collapses_whitespace_and_keeps_arguments_apart() {
        assert_eq!(
            exact_key("  ./eval.sh   --fast\t-v \n"),
            "./eval.sh --fast -v"
        );
        assert_eq!(exact_key("ls a"), "ls a");
        assert_ne!(exact_key("ls a"), exact_key("ls b"));
        assert_ne!(
            variant_key(&exact_key("ls a")),
            variant_key(&exact_key("ls b"))
        );
    }

    #[test]
    fn variant_key_reads_every_digit_run_as_one_hash() {
        assert_eq!(
            variant_key("python eval.py --seeds 200 -j4"),
            "python eval.py --seeds # -j#"
        );
        assert_eq!(
            variant_key("python eval.py --seeds 200"),
            variant_key("python eval.py --seeds 100")
        );
        // Non-ASCII text survives untouched (no byte indexing).
        assert_eq!(variant_key("echo ✓12✓"), "echo ✓#✓");
    }

    #[test]
    fn no_line_on_the_first_run_or_under_thirty_seconds_in_total() {
        let mut l = Ledger::default();
        assert_eq!(l.record_run("./eval.sh", 40.0), None, "run 1 never");
        let mut quick = Ledger::default();
        for _ in 0..20 {
            assert_eq!(quick.record_run("git status", 1.0), None);
        }
        // 20 runs x 1 s = 20 s: still under. Ten more seconds crosses it.
        assert!(quick.record_run("git status", 10.0).is_some());
        let note = l.record_run("./eval.sh", 1.0).expect("run 2, 41 s");
        assert!(
            note.contains("has now run 2 times this session, 41 s in total"),
            "{note}"
        );
        assert!(!note.contains("variants"), "{note}");
    }

    #[test]
    fn variants_that_differ_only_in_numbers_are_one_group() {
        let mut l = Ledger::default();
        assert_eq!(l.record_run("python eval.py --seeds 200", 20.0), None);
        let note = l
            .record_run("python eval.py --seeds 100", 15.0)
            .expect("group: 2 runs, 35 s");
        assert!(
            note.contains("run 2 times this session in variants that differ only in numbers, 35 s"),
            "{note}"
        );
        // A different command is a different group.
        assert_eq!(l.record_run("python train.py --seeds 100", 50.0), None);
    }

    #[test]
    fn duration_text_reads_like_a_person_wrote_it() {
        assert_eq!(duration_text(41.4), "41 s");
        assert_eq!(duration_text(252.0), "4 min 12 s");
        assert_eq!(duration_text(3790.0), "1 h 3 min");
    }

    #[test]
    fn a_background_job_counts_at_start_and_adds_its_runtime_once_when_it_ends() {
        let mut l = Ledger::default();
        assert_eq!(l.record_job_start("./train.sh", 1), None);
        assert_eq!(
            l.record_job_end(1, "./train.sh", Some(540.0)),
            None,
            "still one run"
        );
        // Second start: the moment the model is about to spend again.
        let note = l.record_job_start("./train.sh", 2).expect("run 2 at start");
        assert!(
            note.contains("run 2 times this session, 9 min 0 s"),
            "{note}"
        );
        let note = l.record_job_end(2, "./train.sh", Some(60.0)).expect("end");
        assert!(note.contains("10 min 0 s"), "{note}");
        // A second status on an ended job adds nothing and says nothing.
        assert_eq!(l.record_job_end(2, "./train.sh", Some(60.0)), None);
        // Same id, other command (a child's own tracker): not this job.
        assert_eq!(l.record_job_end(1, "./other.sh", Some(60.0)), None);
    }

    #[test]
    fn work_units_are_the_steps_that_do_work_without_time_or_redirections() {
        assert_eq!(
            work_units("cd /w && time ./eval.sh && echo done && cat result.txt").units,
            vec!["./eval.sh"]
        );
        assert_eq!(
            work_units("cp r.txt /tmp/r1 && ./eval.sh > /tmp/o 2>&1; diff -u /tmp/r1 r.txt").units,
            vec!["cp r.txt /tmp/r1", "./eval.sh"]
        );
        assert_eq!(work_units("ls -la && cat x"), Steps::default());
        assert_eq!(
            work_units("./a.sh; ./a.sh").units,
            vec!["./a.sh"],
            "once per line"
        );
    }

    /// The pair Day 305's live run sent (paths shortened): the same slow
    /// step inside two different lines. Neither line key matches.
    #[test]
    fn the_same_slow_step_inside_different_lines_is_counted_as_one() {
        let mut l = Ledger::default();
        let first = "cd /w && time ./eval.sh && echo \"--- result.txt ---\" && cat result.txt";
        let second =
            "cd /w && cp result.txt /tmp/r1 && ./eval.sh > /tmp/o 2>&1; echo \"exit=$?\"; diff -u /tmp/r1 result.txt";
        assert_eq!(l.record_run(first, 40.1), None);
        let note = l
            .record_run(second, 40.2)
            .expect("./eval.sh ran twice, 80 s");
        assert_eq!(
            note,
            repeat_note(2, 80.3, Scope::Unit, "./eval.sh"),
            "whole payload"
        );
        assert!(note.starts_with("`./eval.sh` has now run 2 times this session, 1 min 20 s in total, counting each command line it was part of"), "{note}");
    }

    /// Day 306's own assessment session (paths shortened): two loops that
    /// differ only in the `for` list fetched different pages, but the curl
    /// step's text is the same because `$q` is unexpanded in it.
    #[test]
    fn a_step_holding_an_expansion_is_not_the_same_command_twice() {
        let mut l = Ledger::default();
        let step = "curl -sS --max-time 15 \"$B/api/wiki/search?q=$q&scope=agent:$A\"";
        let first = format!("for q in a b c d; do {step}; done");
        let second = format!("for q in e f g h; do {step}; done");
        assert_eq!(l.record_run(&first, 17.0), None);
        assert_eq!(l.record_run(&second, 17.0), None, "different fetches");
        // A numeric loop list is not a number variant of the same work either.
        let mut l = Ledger::default();
        let num = |list: &str| format!("for s in {list}; do ./train.sh --seed $s; done");
        assert_eq!(l.record_run(&num("1 2 3"), 20.0), None);
        assert_eq!(l.record_run(&num("4 5 6"), 20.0), None, "other seeds");
    }

    /// Day 307's own assessment session, verbatim: the curl step is dropped
    /// for its `$q`, but the `python3 -c` filter it feeds was a unit of its
    /// own, differed only in numbers, and was charged the curl's 43 s.
    #[test]
    fn a_step_fed_by_an_expanded_step_is_not_the_same_work_twice() {
        let mut l = Ledger::default();
        let first = r#"for q in budget deadline; do curl -s "$B/api/wiki/search?q=$q&limit=5" | python3 -c 'import sys,json; d=json.load(sys.stdin); [print(x["title"][:200]) for x in d[:4]]'; done"#;
        let second = r#"for q in clock timeout;   do curl -s "$B/api/wiki/search?q=$q&limit=5" | python3 -c 'import sys,json; d=json.load(sys.stdin); [print(x["title"][:400]) for x in d[:2]]'; done"#;
        assert_eq!(l.record_run(first, 21.0), None);
        assert_eq!(l.record_run(second, 22.0), None, "different fetches");
        // The same filter word for word is still fed different data.
        let mut l = Ledger::default();
        let filter =
            |list: &str| format!("for q in {list}; do curl -s \"$B?q=$q\" | jq .title; done");
        assert_eq!(l.record_run(&filter("a b"), 21.0), None);
        assert_eq!(l.record_run(&filter("c d"), 22.0), None, "same filter");
        // Nor does a plain step beside an expanded one in the line earn the
        // expanded step's time: the line's wall time cannot be split.
        let mut l = Ledger::default();
        assert_eq!(l.record_run("./prep.sh && ./fetch.sh \"$A\"", 30.0), None);
        assert_eq!(l.record_run("./prep.sh && ./fetch.sh \"$C\"", 30.0), None);
    }

    /// The near-misses Day 307's rule must leave firing: with no expansion
    /// anywhere, a filter in a pipeline still groups by number variant, and
    /// the identical expanded line re-sent still counts as a line.
    #[test]
    fn with_no_expansion_a_piped_step_still_groups_by_numbers() {
        let mut l = Ledger::default();
        assert_eq!(
            l.record_run("python3 eval.py --seeds 200 | tail -5", 20.0),
            None
        );
        assert_eq!(
            l.record_run("python3 eval.py --seeds 100 | tail -5", 20.0),
            Some(repeat_note(2, 40.0, Scope::LineVariants, ""))
        );
        let mut l = Ledger::default();
        let first = r#"for q in budget deadline; do curl -s "$B/api/wiki/search?q=$q&limit=5" | python3 -c 'import sys,json; d=json.load(sys.stdin); [print(x["title"][:200]) for x in d[:4]]'; done"#;
        assert_eq!(l.record_run(first, 21.0), None);
        assert_eq!(
            l.record_run(first, 22.0),
            Some(repeat_note(2, 43.0, Scope::Line, ""))
        );
    }

    #[test]
    fn which_words_are_expansions() {
        for (step, expanded) in [
            ("./eval.sh \"$OUT\"", true),
            ("./eval.sh ${OUT}", true),
            ("./eval.sh $(cat seeds)", true),
            ("./eval.sh `cat seeds`", true),
            ("./eval.sh --n $((N+1))", true),
            ("./eval.sh '$OUT'", false),
            ("./eval.sh --out out.txt", false),
        ] {
            let steps = work_units(step);
            assert_eq!(steps.units.is_empty(), expanded, "{step}: {steps:?}");
            assert_eq!(steps.expanded, expanded, "{step}: {steps:?}");
        }
    }

    /// The near-miss: the identical line sent twice is the identical work
    /// (same text, same shell variables in one session), so its whole-line
    /// key still counts it even though its step is not a unit.
    #[test]
    fn the_identical_line_with_an_expansion_still_counts_under_its_line_key() {
        let mut l = Ledger::default();
        assert_eq!(l.record_run("./eval.sh \"$OUT\"", 20.0), None);
        assert_eq!(
            l.record_run("./eval.sh   \"$OUT\"", 20.0),
            Some(repeat_note(2, 40.0, Scope::Line, ""))
        );
    }

    #[test]
    fn a_fast_line_sharing_a_step_with_slow_ones_gets_no_line() {
        let mut l = Ledger::default();
        assert_eq!(l.record_run("mkdir -p out && ./train.sh", 40.0), None);
        assert!(l
            .record_run("mkdir -p out && ./train.sh --resume", 40.0)
            .is_some());
        // mkdir now has 2 runs and 80 s credited, but this run took 0.2 s.
        assert_eq!(l.record_run("mkdir -p out && ls", 0.2), None);
    }

    #[test]
    fn a_step_in_number_variants_inside_different_lines_is_one_group() {
        let mut l = Ledger::default();
        assert_eq!(
            l.record_run("python eval.py --seeds 200 | tail -5", 20.0),
            None
        );
        let note = l
            .record_run("cd /w && python eval.py --seeds 100 > out.txt", 15.0)
            .expect("one step in two variants, 35 s");
        assert_eq!(
            note,
            repeat_note(2, 35.0, Scope::UnitVariants, "python eval.py --seeds 100")
        );
    }

    #[test]
    fn a_long_step_is_quoted_cut_on_a_char_boundary() {
        let unit = format!("./run.sh {}", "✓".repeat(100));
        let note = repeat_note(2, 60.0, Scope::Unit, &unit);
        assert!(
            note.contains(&format!("`./run.sh {}...`", "✓".repeat(71))),
            "{note}"
        );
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

    async fn call(
        hooks: &RepeatLedgerHooks,
        id: &str,
        tool: &str,
        args: serde_json::Value,
        text: &str,
        details: serde_json::Value,
        is_error: bool,
    ) -> String {
        let req = ToolCallRequest::new(id, tool, &args);
        assert!(matches!(hooks.before_tool(&req).await, ToolDecision::Allow));
        let mut out = ToolOutput::new(
            ToolResult {
                content: vec![Content::Text { text: text.into() }],
                details,
            },
            is_error,
        );
        hooks.after_tool(&req, &mut out).await.expect("advisory");
        text_of(&out)
    }

    #[tokio::test]
    async fn the_hook_appends_the_line_to_foreground_background_and_job_end_results() {
        let hooks = RepeatLedgerHooks::fresh();
        let fg = serde_json::json!({"command": "./eval.sh"});
        let done = serde_json::json!({"exit_code": 0, "success": true, "wall_secs": 40.2});
        let first = call(
            &hooks,
            "c1",
            "bash",
            fg.clone(),
            "score: 0.93",
            done.clone(),
            false,
        )
        .await;
        assert_eq!(first, "score: 0.93", "run 1 is untouched");
        let second = call(&hooks, "c2", "bash", fg.clone(), "score: 0.93", done, false).await;
        assert_eq!(
            second,
            format!("score: 0.93\n\n{}", repeat_note(2, 80.4, Scope::Line, "")),
            "whole payload"
        );

        // A refusal is not a run: no line, and the count does not move.
        let refused = call(
            &hooks,
            "c3",
            "bash",
            fg.clone(),
            "refused",
            serde_json::Value::Null,
            true,
        )
        .await;
        assert_eq!(refused, "refused");

        // Background start of the same command: run 3, before it spends.
        let bg = serde_json::json!({"command": "./eval.sh", "run_in_background": true});
        let started = call(
            &hooks,
            "c4",
            "bash",
            bg,
            "Started background job 7",
            serde_json::json!({"job_id": 7}),
            false,
        )
        .await;
        assert!(
            started.contains("has now run 3 times this session, 1 min 20 s"),
            "{started}"
        );

        // Its end, reported by bash_job, adds the job's own runtime.
        let wait = serde_json::json!({"action": "wait", "id": 7});
        let end = serde_json::json!({"job_id": 7, "finished": true, "exit_code": 0, "command": "./eval.sh", "runtime_secs": 40.0});
        let ended = call(
            &hooks,
            "c5",
            "bash_job",
            wait.clone(),
            "Job 7: finished",
            end.clone(),
            false,
        )
        .await;
        assert!(ended.contains("3 times this session, 2 min 0 s"), "{ended}");
        let again = call(
            &hooks,
            "c6",
            "bash_job",
            wait,
            "Job 7: finished",
            end,
            false,
        )
        .await;
        assert_eq!(again, "Job 7: finished", "only the first report of the end");
    }

    #[tokio::test]
    async fn a_timeout_is_a_run_timed_by_the_hook_and_a_cancel_is_not() {
        let hooks = RepeatLedgerHooks::fresh();
        let fg = serde_json::json!({"command": "./slow.sh"});
        let timeout = format!("{}30s", crate::tools::TIMED_OUT_PREFIX);
        call(
            &hooks,
            "t1",
            "bash",
            fg.clone(),
            &timeout,
            serde_json::Value::Null,
            true,
        )
        .await;
        call(
            &hooks,
            "t2",
            "bash",
            fg.clone(),
            "Cancelled",
            serde_json::Value::Null,
            true,
        )
        .await;
        let l = hooks.ledger();
        let t = l.lines.get("./slow.sh").expect("counted");
        assert_eq!(t.runs, 1, "the timeout counted, the cancel did not");
        assert!(l.starts.is_empty(), "every start was consumed");
    }
}
