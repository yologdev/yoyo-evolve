//! A reply cut off at the output-token limit says so on stderr.
//!
//! Before this module `StopReason::Length` was classified `Ignore`
//! (`prompt_retry::classify_stop_reason`) and nothing else in `src/` read it,
//! so `yoyo --max-tokens 30 -p "numbers 1 to 200"` printed `1 … 15`, exited 0
//! and wrote nothing to stderr: a truncated answer reported as a complete one.
//!
//! yoagent 0.27.1 does not continue on `Length` by itself: `agent_loop.rs:947`
//! maps it to `RunEnd::Completed`. Since 0.27.0 `on_stop` IS called for it (it
//! said not, 0.25.2), so an extension could continue; yoyo installs none (#1142).
//! So the cut-off message is the turn's end, and the note keys on the FINAL assistant
//! message only: a `Length` stop that was followed by more turns (tool calls
//! in a truncated message) is not what the user sees as the answer ending.
//!
//! What each door's reader can tell, which is why the mechanism is one stderr
//! line for all of them: `-p` into a pipe — the reader sees only stdout bytes
//! and cannot tell a cut-off from an ending; `-p` on a terminal and the REPL —
//! the human sees the text stop mid-sentence, but not why. Stdout stays
//! exactly as streamed.
//!
//! The exit code follows WHO SET THE LIMIT (@yuanhao's decision on #1026,
//! 2026-11-03): a `max_tokens` the user set (flag or config, which is exactly
//! when `agent.max_tokens` is `Some`) exits 0 with the note, because a user who
//! sets a low limit on purpose would otherwise see every run fail; a limit the
//! user never chose (a preset or the base request default) exits 1, because a
//! script reading only stdout would take the cut answer as complete. A refusal
//! exits 1 too: no answer was produced. `final_incomplete` reads the final
//! stop, `incomplete_forces_failure` is the whole decision.
//!
//! Volume is a warning (yellow, `warning:`), never DIM: a truncated answer is
//! not trivia. Not quiet-gated, like `max_tokens_ceiling_warning`.
//!
//! #1354 cause 3: a run STOPPED by the turn limit is the same shape one level
//! up. yoagent ends the run and appends its own marker (a User message
//! `"[Agent stopped: Max turns reached (t/limit)]"`, `AGENT_STOPPED_PREFIX` +
//! `ExecutionTracker::check_limits`); yoyo counts nothing itself, it reads that
//! marker. Before this, `yoyo --max-turns 1 -p …` ran its tools and exited 0
//! with no word and `"incomplete": null`. The same #1026 rule applies: a limit
//! the user set (`--max-turns` or `max_turns` in config) exits 0 with the note,
//! the default (200, `main_agent_execution_limits`) exits 1. The token and
//! duration limits of the same marker cannot fire on the main agent (both are
//! `usize::MAX` / `Duration::MAX` there), and the other stops that share the
//! prefix (loop detection, `on_before_turn`, an extension) are not covered.

use super::PromptEventState;
use crate::format::{is_plain_output, RESET, YELLOW};
use crate::model_limits_note::{
    output_cap_source_for, OutputCapSource, WINDOW_SIZED_MAX_TOKENS_CAP,
};
use crate::prompt_retry::{classify_stop_reason, StopHandling};
use std::sync::atomic::{AtomicBool, Ordering};
use yoagent::{AgentMessage, Content, Message, StopReason};

/// Why a run's final reply is not a complete answer (#1026). `None` on
/// `PromptOutcome::incomplete` means the reply ended normally (or failed in a
/// way another field already records).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Incomplete {
    /// Cut at an output limit the user never chose (preset / base default).
    OutputLimitDefault,
    /// Cut at a `max_tokens` the user set by flag or config.
    OutputLimitUserSet,
    /// The model refused: no answer was produced.
    Refusal,
    /// yoagent stopped the run at a turn limit the user never chose (the
    /// default in `main_agent_execution_limits`). Carries the limit.
    TurnLimitDefault(usize),
    /// yoagent stopped the run at a `max_turns` the user set by flag or config.
    TurnLimitUserSet(usize),
}

/// Whether the main agent's `max_turns` came from the user (flag, config or
/// `/config set`). Written by `AgentConfig::configure_agent`, the one place
/// every main-agent build passes through with the resolved value, because the
/// built `ExecutionLimits` cannot tell a user's `200` from the default `200`.
static MAX_TURNS_USER_SET: AtomicBool = AtomicBool::new(false);

/// Record who set the main agent's turn limit; see `MAX_TURNS_USER_SET`.
pub fn note_max_turns_source(user_set: bool) {
    MAX_TURNS_USER_SET.store(user_set, Ordering::Relaxed);
}

fn max_turns_user_set() -> bool {
    MAX_TURNS_USER_SET.load(Ordering::Relaxed)
}

/// The exit-code half of the owner's decision on #1026: does this ending make
/// the run a failure? Only a user-set limit is a chosen, complete-as-asked end.
pub fn incomplete_forces_failure(incomplete: Option<Incomplete>) -> bool {
    match incomplete {
        None | Some(Incomplete::OutputLimitUserSet) | Some(Incomplete::TurnLimitUserSet(_)) => {
            false
        }
        Some(Incomplete::OutputLimitDefault)
        | Some(Incomplete::Refusal)
        | Some(Incomplete::TurnLimitDefault(_)) => true,
    }
}

/// The `incomplete` field of the `--output-format json` result object (#1026
/// item 1): `null` when the final reply ended normally (a failed run is
/// already `is_error`), else `{"reason": "output_limit", "limit_set_by":
/// "user" | "default"}` or `{"reason": "refusal"}`. A field of its own, not a
/// new meaning for `is_error` (the #895 `external_servers` precedent).
pub fn incomplete_json(incomplete: Option<Incomplete>) -> serde_json::Value {
    match incomplete {
        None => serde_json::Value::Null,
        Some(Incomplete::OutputLimitDefault) => {
            serde_json::json!({"reason": "output_limit", "limit_set_by": "default"})
        }
        Some(Incomplete::OutputLimitUserSet) => {
            serde_json::json!({"reason": "output_limit", "limit_set_by": "user"})
        }
        Some(Incomplete::Refusal) => serde_json::json!({"reason": "refusal"}),
        Some(Incomplete::TurnLimitDefault(n)) => {
            serde_json::json!({"reason": "turn_limit", "limit_set_by": "default", "limit": n})
        }
        Some(Incomplete::TurnLimitUserSet(n)) => {
            serde_json::json!({"reason": "turn_limit", "limit_set_by": "user", "limit": n})
        }
    }
}

/// The turn limit, when the run ENDED on yoagent's turn-limit stop marker:
/// the last message is the loop's User marker
/// `"{AGENT_STOPPED_PREFIX} Max turns reached (t/limit)]"`. Anything else,
/// including a marker followed by more messages, is `None`.
fn turn_limit_reached(messages: &[AgentMessage]) -> Option<usize> {
    let AgentMessage::Llm(Message::User { content, .. }) = messages.last()? else {
        return None;
    };
    let Some(Content::Text { text }) = content.first() else {
        return None;
    };
    let rest = text
        .strip_prefix(yoagent::agent_loop::AGENT_STOPPED_PREFIX)?
        .trim_start()
        .strip_prefix("Max turns reached (")?;
    let (_, limit) = rest.split_once(')')?.0.split_once('/')?;
    limit.trim().parse().ok()
}

/// The stop reason of the LAST assistant message of the run, if any.
fn final_stop_reason(messages: &[AgentMessage]) -> Option<&StopReason> {
    messages.iter().rev().find_map(|m| match m {
        AgentMessage::Llm(Message::Assistant { stop_reason, .. }) => Some(stop_reason),
        _ => None,
    })
}

/// True when the LAST assistant message of the run stopped on the output
/// limit. Reads through `classify_stop_reason` so the routing lives in one
/// place: `StopHandling::OutputLimit` is the `Length` arm.
pub(super) fn final_stop_hit_output_limit(messages: &[AgentMessage]) -> bool {
    final_stop_reason(messages)
        .is_some_and(|r| classify_stop_reason(r) == StopHandling::OutputLimit)
}

/// How the run's FINAL assistant message ended, for the exit code: earlier
/// turns that were cut or refused and then continued do not count.
/// `max_tokens` is `agent.max_tokens`, `Some` only when the user set it.
pub(super) fn final_incomplete(
    messages: &[AgentMessage],
    max_tokens: Option<u32>,
) -> Option<Incomplete> {
    final_incomplete_with(messages, max_tokens, max_turns_user_set())
}

/// `final_incomplete` with who set the turn limit passed in (pure, for tests).
fn final_incomplete_with(
    messages: &[AgentMessage],
    max_tokens: Option<u32>,
    turns_user_set: bool,
) -> Option<Incomplete> {
    // The stop marker comes AFTER the last assistant message, so it is checked
    // first: that message ended on a tool call, which is not the run's end.
    if let Some(limit) = turn_limit_reached(messages) {
        return Some(if turns_user_set {
            Incomplete::TurnLimitUserSet(limit)
        } else {
            Incomplete::TurnLimitDefault(limit)
        });
    }
    match classify_stop_reason(final_stop_reason(messages)?) {
        StopHandling::OutputLimit if max_tokens.is_some() => Some(Incomplete::OutputLimitUserSet),
        StopHandling::OutputLimit => Some(Incomplete::OutputLimitDefault),
        StopHandling::RefusalNotice => Some(Incomplete::Refusal),
        StopHandling::InspectError | StopHandling::Ignore => None,
    }
}

/// The stderr line for a reply cut off at the output limit. Pure; colour is
/// added by the caller. Glyph-free when `plain`.
/// `cap_source` (#1287) says where an unset cap came from, so the note never
/// calls a cap sized from the user's window "the model's default", and a
/// blind guess names both fixes (`--context-window` now sizes the output).
pub(crate) fn output_limit_note(
    max_tokens: Option<u32>,
    cap_source: Option<OutputCapSource>,
    plain: bool,
) -> String {
    let raise = "raise --max-tokens or max_tokens in .yoyo.toml";
    let (limit, tail) = match (max_tokens, cap_source) {
        (Some(n), _) => (format!("max_tokens = {n}"), raise.to_string()),
        (None, Some(OutputCapSource::FromWindow(n))) => (
            format!(
                "max_tokens = {n}, sized from your context window: a quarter of it, \
                 at most {WINDOW_SIZED_MAX_TOKENS_CAP}"
            ),
            raise.to_string(),
        ),
        (None, Some(OutputCapSource::FromServerWindow { cap, n_ctx })) => (
            format!(
                "max_tokens = {cap}, sized from the server's reported context ({field} = {n_ctx}): \
                 a quarter of it, at most {WINDOW_SIZED_MAX_TOKENS_CAP}",
                field = crate::server_window_probe::reported_window_field()
            ),
            raise.to_string(),
        ),
        (None, Some(OutputCapSource::Guessed(n))) => (
            format!("max_tokens = {n}, a guess: no preset is known for this model"),
            "raise --max-tokens, or give --context-window and yoyo sizes the output \
             from it (context_window / max_tokens in .yoyo.toml work too)"
                .to_string(),
        ),
        (None, None) => (
            "the model's default max_tokens".to_string(),
            raise.to_string(),
        ),
    };
    let marker = if plain { "" } else { "⚠ " };
    format!("{marker}warning: reply stopped at the output limit ({limit}); {tail}")
}

/// The stderr line for a run yoagent stopped at the turn limit. Pure; colour
/// is added by the caller. Glyph-free when `plain`. `None` for any other end.
pub(crate) fn turn_limit_note(incomplete: Option<Incomplete>, plain: bool) -> Option<String> {
    let (limit, who) = match incomplete? {
        Incomplete::TurnLimitUserSet(n) => (n, "set by you"),
        Incomplete::TurnLimitDefault(n) => (n, "the default"),
        Incomplete::OutputLimitDefault | Incomplete::OutputLimitUserSet | Incomplete::Refusal => {
            return None
        }
    };
    let marker = if plain { "" } else { "⚠ " };
    Some(format!(
        "{marker}stopped: reached the turn limit (max_turns = {limit}, {who}); the reply is \
         unfinished. Raise --max-turns or max_turns in .yoyo.toml"
    ))
}

/// The one printer of the turn-limit note, shared like
/// `print_output_limit_note` by the text path and stream-json. stderr only.
pub(super) fn print_turn_limit_note(incomplete: Option<Incomplete>) {
    if let Some(note) = turn_limit_note(incomplete, is_plain_output()) {
        eprintln!("\n{YELLOW}  {note}{RESET}");
    }
}

/// The AgentEnd step of `handle_prompt_events`: the existing handling first
/// (it flushes any held stdout text), then the note, so on a terminal the
/// warning lands after the last streamed byte.
pub(super) fn end_turn(
    state: &mut PromptEventState,
    messages: Vec<AgentMessage>,
    model: &str,
    max_tokens: Option<u32>,
) {
    let cut = final_stop_hit_output_limit(&messages);
    state.incomplete = final_incomplete(&messages, max_tokens);
    state.handle_agent_end(messages, model);
    if cut {
        print_output_limit_note(model, max_tokens);
    }
    print_turn_limit_note(state.incomplete);
}

/// The one printer of the output-limit note, shared by the text path's
/// `end_turn` and stream-json's AgentEnd arm (#1026 item 1), so the two
/// doors cannot drift into two wordings. stderr only: stream-json's stdout
/// is pure JSON lines.
pub(super) fn print_output_limit_note(model: &str, max_tokens: Option<u32>) {
    let cap_source = output_cap_source_for(model);
    let note = output_limit_note(max_tokens, cap_source, is_plain_output());
    eprintln!("\n{YELLOW}  {note}{RESET}");
}

#[cfg(test)]
mod tests {
    use super::*;
    use yoagent::{Content, StopReason, Usage};

    fn assistant(stop_reason: StopReason) -> AgentMessage {
        let text = vec![Content::Text {
            text: "1 2 3".into(),
        }];
        AgentMessage::Llm(Message::assistant(
            text,
            stop_reason,
            "m",
            "p",
            Usage::default(),
        ))
    }

    fn user(text: &str) -> AgentMessage {
        AgentMessage::Llm(Message::user(text))
    }

    #[test]
    fn output_limit_note_table() {
        let tail = "raise --max-tokens or max_tokens in .yoyo.toml";
        let cases = [
            (
                Some(30),
                true,
                format!("warning: reply stopped at the output limit (max_tokens = 30); {tail}"),
            ),
            (
                Some(30),
                false,
                format!("⚠ warning: reply stopped at the output limit (max_tokens = 30); {tail}"),
            ),
            (
                None,
                true,
                format!(
                    "warning: reply stopped at the output limit \
                     (the model's default max_tokens); {tail}"
                ),
            ),
            (
                None,
                false,
                format!(
                    "⚠ warning: reply stopped at the output limit \
                     (the model's default max_tokens); {tail}"
                ),
            ),
        ];
        for (max, plain, want) in cases {
            let got = output_limit_note(max, None, plain);
            assert_eq!(got, want, "max={max:?} plain={plain}");
            if plain {
                assert!(got.is_ascii(), "plain note must be glyph-free: {got:?}");
            }
        }
    }

    /// #1287: an unset cap says where it came from. A cap sized from the
    /// user's window is never "the model's default", and a blind guess names
    /// `--context-window` as a fix because that flag now sizes the output.
    #[test]
    fn output_limit_note_says_where_an_unset_cap_came_from() {
        let from_window = output_limit_note(None, Some(OutputCapSource::FromWindow(8192)), true);
        assert_eq!(
            from_window,
            "warning: reply stopped at the output limit (max_tokens = 8192, sized from your \
             context window: a quarter of it, at most 32000); raise --max-tokens or max_tokens \
             in .yoyo.toml"
        );
        let guessed = output_limit_note(None, Some(OutputCapSource::Guessed(4096)), true);
        assert_eq!(
            guessed,
            "warning: reply stopped at the output limit (max_tokens = 4096, a guess: no preset \
             is known for this model); raise --max-tokens, or give --context-window and yoyo \
             sizes the output from it (context_window / max_tokens in .yoyo.toml work too)"
        );
        // Near-miss: a user-set cap wins over any recorded source, unchanged.
        assert_eq!(
            output_limit_note(Some(30), Some(OutputCapSource::Guessed(4096)), true),
            output_limit_note(Some(30), None, true)
        );
    }

    #[test]
    fn length_routes_to_the_output_limit_note_and_normal_ends_do_not() {
        assert_eq!(
            classify_stop_reason(&StopReason::Length),
            StopHandling::OutputLimit
        );
        assert!(final_stop_hit_output_limit(&[
            user("hi"),
            assistant(StopReason::Length)
        ]));
        // Near-miss: every normal ending stays silent, as before.
        for r in [StopReason::Stop, StopReason::ToolUse, StopReason::Aborted] {
            assert_ne!(classify_stop_reason(&r), StopHandling::OutputLimit);
            assert!(
                !final_stop_hit_output_limit(&[user("hi"), assistant(r.clone())]),
                "{r:?} must not warn"
            );
        }
        assert!(!final_stop_hit_output_limit(&[]));
    }

    #[test]
    fn only_the_final_assistant_message_counts() {
        // A Length stop followed by a later, normally-ended turn: the answer
        // the user sees ended normally, so no note.
        assert!(!final_stop_hit_output_limit(&[
            assistant(StopReason::Length),
            user("tool result"),
            assistant(StopReason::Stop),
        ]));
        // A trailing non-assistant message does not hide the final stop.
        assert!(final_stop_hit_output_limit(&[
            assistant(StopReason::Stop),
            user("tool result"),
            assistant(StopReason::Length),
            user("stop marker"),
        ]));
    }

    /// #1026, the owner's decision as a table: who set the limit decides.
    #[test]
    fn incomplete_forces_failure_table() {
        let rows = [
            (None, false),
            (Some(Incomplete::OutputLimitUserSet), false),
            (Some(Incomplete::OutputLimitDefault), true),
            (Some(Incomplete::Refusal), true),
            // #1354 cause 3, the same rule for turns.
            (Some(Incomplete::TurnLimitUserSet(1)), false),
            (Some(Incomplete::TurnLimitDefault(200)), true),
        ];
        for (incomplete, fails) in rows {
            assert_eq!(
                incomplete_forces_failure(incomplete),
                fails,
                "{incomplete:?}"
            );
        }
    }

    /// The provenance split: `max_tokens` is `Some` only when the user set it,
    /// and only the FINAL assistant message decides.
    #[test]
    fn final_incomplete_reads_the_final_stop_and_who_set_the_limit() {
        let cut = [user("hi"), assistant(StopReason::Length)];
        assert_eq!(
            final_incomplete(&cut, None),
            Some(Incomplete::OutputLimitDefault)
        );
        assert_eq!(
            final_incomplete(&cut, Some(30)),
            Some(Incomplete::OutputLimitUserSet)
        );
        let refused = [user("hi"), assistant(StopReason::Refusal)];
        assert_eq!(final_incomplete(&refused, None), Some(Incomplete::Refusal));
        assert_eq!(
            final_incomplete(&refused, Some(30)),
            Some(Incomplete::Refusal)
        );
        // Near-misses: normal ends, errors, and an earlier cut followed by a
        // normal final turn are all `None`.
        for r in [
            StopReason::Stop,
            StopReason::ToolUse,
            StopReason::Aborted,
            StopReason::Error,
        ] {
            assert_eq!(
                final_incomplete(&[assistant(r.clone())], None),
                None,
                "{r:?}"
            );
        }
        let continued = [
            assistant(StopReason::Length),
            user("tool result"),
            assistant(StopReason::Stop),
        ];
        assert_eq!(final_incomplete(&continued, None), None);
        assert_eq!(final_incomplete(&[], None), None);
    }

    /// yoagent's turn-limit marker, made by its own producer: the main
    /// agent's real limits in an `ExecutionTracker` at the limit, wrapped the
    /// way `agent_loop` wraps every stop (`"{AGENT_STOPPED_PREFIX} {reason}]"`).
    fn turn_marker(max_turns: Option<usize>) -> AgentMessage {
        let limits = crate::agent_builder::main_agent_execution_limits(max_turns);
        let mut tracker = yoagent::context::ExecutionTracker::new(limits.clone());
        tracker.turns = limits.max_turns;
        let reason = tracker.check_limits().expect("at the limit");
        user(&format!(
            "{} {reason}]",
            yoagent::agent_loop::AGENT_STOPPED_PREFIX
        ))
    }

    /// #1354 cause 3: a run that ENDS on the turn-limit marker is incomplete,
    /// and who set the limit decides the variant. The default row is the one
    /// the binary test cannot drive (200 identical stub turns would trip
    /// yoagent's loop detection first).
    #[test]
    fn turn_limit_marker_is_incomplete_and_who_set_it_decides() {
        let tool_turn = assistant(StopReason::ToolUse);
        let user_set = [
            user("hi"),
            tool_turn.clone(),
            user("tool result"),
            turn_marker(Some(1)),
        ];
        assert_eq!(
            final_incomplete_with(&user_set, None, true),
            Some(Incomplete::TurnLimitUserSet(1))
        );
        let default = [user("hi"), tool_turn.clone(), turn_marker(None)];
        let got = final_incomplete_with(&default, None, false);
        assert_eq!(got, Some(Incomplete::TurnLimitDefault(200)));
        assert!(
            incomplete_forces_failure(got),
            "the default limit fails the run"
        );
        assert_eq!(
            incomplete_json(got),
            serde_json::json!({"reason": "turn_limit", "limit_set_by": "default", "limit": 200})
        );
        // Near-misses. A marker that is not the last message (the user's text
        // after it, or a continued run) is not the run's end.
        let continued = [
            turn_marker(Some(1)),
            user("go on"),
            assistant(StopReason::Stop),
        ];
        assert_eq!(final_incomplete_with(&continued, None, true), None);
        // The other stops that share the prefix are not a turn limit.
        for other in [
            "[Agent stopped: on_before_turn ended the run]",
            "[Agent stopped: cancelled]",
            "[Agent stopped: Max tokens reached (5/4)]",
        ] {
            assert_eq!(
                final_incomplete_with(&[tool_turn.clone(), user(other)], None, true),
                None,
                "{other}"
            );
        }
        // User text that merely mentions the words is not the marker.
        assert_eq!(
            final_incomplete_with(&[user("Max turns reached (1/1)")], None, true),
            None
        );
    }

    #[test]
    fn turn_limit_note_names_the_limit_and_who_set_it() {
        let tail = "the reply is unfinished. Raise --max-turns or max_turns in .yoyo.toml";
        assert_eq!(
            turn_limit_note(Some(Incomplete::TurnLimitUserSet(1)), false).unwrap(),
            format!("⚠ stopped: reached the turn limit (max_turns = 1, set by you); {tail}")
        );
        assert_eq!(
            turn_limit_note(Some(Incomplete::TurnLimitDefault(200)), true).unwrap(),
            format!("stopped: reached the turn limit (max_turns = 200, the default); {tail}")
        );
        for other in [
            None,
            Some(Incomplete::Refusal),
            Some(Incomplete::OutputLimitDefault),
            Some(Incomplete::OutputLimitUserSet),
        ] {
            assert_eq!(turn_limit_note(other, false), None, "{other:?}");
        }
    }
}
