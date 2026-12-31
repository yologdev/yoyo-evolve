//! #1448: in a `-p`/piped run, a final check that changed nothing does not
//! put a second answer on stdout.
//!
//! The final check (`agent_builder/final_check.rs`, #1401) sends the model
//! back once after real work. When the model then only re-reads and says
//! "all checked", that reply used to stream to stdout after the real answer,
//! so a script reading stdout got two answers. This module holds the check's
//! text from the moment yoagent appends the check message:
//!
//! - a tool call that changes the work ([`final_check::is_work_call`], the
//!   same rule that decided the check was worth running) **releases** it: the
//!   held text is printed where it would have gone, and the run streams as
//!   before, so a check that fixed something still ends with the corrected
//!   answer on stdout;
//! - a run (or check segment) that ends without one **diverts** it: the text
//!   leaves the answer (`collected_text`, so `--print`, `-o` and json
//!   `response` carry the first answer) and goes to stderr behind a dim
//!   `final check: ` prefix; json also gets it in a `final_check` key.
//!
//! Nothing here changes what the model is asked or whether the check runs.

use super::answers::note_answer_boundary;
use super::PromptEventState;
use crate::agent_builder::final_check;
use crate::format::{DIM, RESET};
use crate::sync_util::lock_or_recover;
use std::io::Write;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use yoagent::AgentMessage;

/// While the text door holds a check, its tool chrome (`▶ $ cat …`) goes to
/// stderr too, so a check that only read leaves stdout as it was.
static CHROME_HELD: AtomicBool = AtomicBool::new(false);

/// Diverted check texts of this process, for the json envelope's
/// `final_check` key. Written only by the text door, drained by `main.rs`.
static NOTES: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Is the text door holding a final check right now? Read by `write_chrome`.
pub(super) fn chrome_held() -> bool {
    CHROME_HELD.load(Ordering::SeqCst)
}

/// The diverted check texts of this run, oldest first, joined by a blank
/// line; `None` when no check was diverted. Drains the store.
pub(crate) fn take_final_check_note() -> Option<String> {
    let mut notes = lock_or_recover(&NOTES);
    let joined = notes.join("\n\n");
    notes.clear();
    (!joined.is_empty()).then_some(joined)
}

/// The json envelope with the diverted check text under `final_check`
/// (absent with no note, so the envelope is byte-identical then).
pub(crate) fn attach_note(envelope: String, note: Option<String>) -> String {
    let Some(note) = note else { return envelope };
    match serde_json::from_str::<serde_json::Value>(&envelope) {
        Ok(serde_json::Value::Object(mut obj)) => {
            obj.insert("final_check".into(), serde_json::Value::String(note));
            serde_json::to_string(&obj)
                .map(|j| super::escape_unsafe_json_chars(&j))
                .unwrap_or(envelope)
        }
        _ => envelope,
    }
}

/// Where the held check text starts, and the closing text it displaced.
#[derive(Debug)]
struct Held {
    start: usize,
    closing_before: String,
}

/// The hold itself, over the door's own text buffers. Pure: no I/O.
#[derive(Debug, Default)]
pub(super) struct CheckHold {
    held: Option<Held>,
}

impl CheckHold {
    pub(super) fn holding(&self) -> bool {
        self.held.is_some()
    }

    /// A user-role message entered the run. A check still held ends here
    /// unchanged (its text is returned, already cut from `text`); then the
    /// answer boundary is noted; then, if this is the check message, holding
    /// starts at the end of `text`.
    pub(super) fn on_user_message(
        &mut self,
        message: &AgentMessage,
        text: &mut String,
        starts: &mut Vec<usize>,
        since: &mut String,
    ) -> Option<String> {
        let diverted = self.settle(text, starts, since);
        note_answer_boundary(starts, text);
        if final_check::is_check_message(message) {
            self.held = Some(Held {
                start: text.len(),
                closing_before: since.clone(),
            });
        }
        diverted
    }

    /// A tool call started. If it changes the work, the hold ends and the
    /// start of the held text is returned (the caller prints it).
    pub(super) fn on_tool_start(&mut self, name: &str, args: &serde_json::Value) -> Option<usize> {
        if self.held.is_none() || !final_check::is_work_call(name, args) {
            return None;
        }
        self.held.take().map(|h| h.start)
    }

    /// The held check ended with no change: cut its text out of `text`, drop
    /// the boundaries it added, restore the closing text, and return it
    /// (trimmed; `None` when nothing is held or it was blank).
    pub(super) fn settle(
        &mut self,
        text: &mut String,
        starts: &mut Vec<usize>,
        since: &mut String,
    ) -> Option<String> {
        let held = self.held.take()?;
        let mut start = held.start.min(text.len());
        while start > 0 && !text.is_char_boundary(start) {
            start -= 1;
        }
        let note = text.split_off(start);
        starts.retain(|&c| c < start);
        *since = held.closing_before;
        let note = note.trim();
        (!note.is_empty()).then(|| note.to_string())
    }
}

/// The diverted text as the stderr line a person reads.
pub(super) fn stderr_line(note: &str) -> String {
    format!("{DIM}final check: {note}{RESET}\n")
}

fn announce(note: String) {
    let _ = std::io::stderr().write_all(stderr_line(&note).as_bytes());
    lock_or_recover(&NOTES).push(note);
}

/// The text door's side of the hold: the same transitions, plus the I/O.
impl PromptEventState {
    /// `MessageStart` of a user-role message (replaces the bare boundary note).
    pub(super) fn user_message_entered(&mut self, message: &AgentMessage) {
        let diverted = self.hold.on_user_message(
            message,
            &mut self.collected_text,
            &mut self.answer_starts,
            &mut self.text_since_last_tool,
        );
        CHROME_HELD.store(self.hold.holding(), Ordering::SeqCst);
        if let Some(note) = diverted {
            announce(note);
        }
    }

    /// Answer text while holding is collected, not printed. Returns whether
    /// it was held (the caller then prints nothing).
    pub(super) fn hold_text(&mut self, text: &str) -> bool {
        if !self.hold.holding() {
            return false;
        }
        self.collected_text.push_str(text);
        self.text_since_last_tool.push_str(text);
        true
    }

    /// `ToolExecutionStart`: a changing call releases the hold and prints
    /// the held text where it would have streamed.
    pub(super) fn check_hold_tool_start(&mut self, name: &str, args: &serde_json::Value) {
        let Some(start) = self.hold.on_tool_start(name, args) else {
            return;
        };
        CHROME_HELD.store(false, Ordering::SeqCst);
        let held = self.collected_text.get(start..).unwrap_or("").to_string();
        if held.trim().is_empty() {
            return;
        }
        super::write_stream_text("\n");
        let rendered = self.md_renderer.render_delta(&held);
        super::write_stream_text(&rendered);
        super::write_stream_text(&self.md_renderer.flush());
        super::write_stream_text("\n");
        let _ = std::io::stdout().flush();
    }

    /// The run ended (or was interrupted) while holding: divert.
    pub(super) fn settle_check_hold(&mut self) {
        CHROME_HELD.store(false, Ordering::SeqCst);
        if let Some(note) = self.hold.settle(
            &mut self.collected_text,
            &mut self.answer_starts,
            &mut self.text_since_last_tool,
        ) {
            announce(note);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use yoagent::{Content, Message};

    fn user(text: &str) -> AgentMessage {
        AgentMessage::Llm(Message::user(text.to_string()))
    }

    fn check_message() -> AgentMessage {
        user(&format!(
            "{}{}] {}",
            yoagent::extension::EXTENSION_MESSAGE_PREFIX,
            final_check::EXTENSION_NAME,
            final_check::FINAL_CHECK_TEXT
        ))
    }

    /// The buffers a door keeps, after the first answer of the specimen.
    fn after_first_answer() -> (CheckHold, String, Vec<usize>, String) {
        let mut hold = CheckHold::default();
        let mut text = String::new();
        let mut starts = Vec::new();
        let mut since = String::new();
        assert!(hold
            .on_user_message(&user("Create hello.py"), &mut text, &mut starts, &mut since)
            .is_none());
        text.push_str("It printed hi.");
        since.push_str("It printed hi.");
        (hold, text, starts, since)
    }

    #[test]
    fn the_check_message_is_recognised_and_a_prompt_is_not() {
        assert!(final_check::is_check_message(&check_message()));
        assert!(!final_check::is_check_message(&user(
            "Before you finish: hi"
        )));
        assert!(!final_check::is_check_message(&user(&format!(
            "{}review] FAIL",
            yoagent::extension::EXTENSION_MESSAGE_PREFIX
        ))));
        // Two extensions continuing at one stop share one message, a line each.
        assert!(final_check::is_check_message(&user(&format!(
            "{p}time-budget] note\n{p}final-check] check",
            p = yoagent::extension::EXTENSION_MESSAGE_PREFIX
        ))));
        let assistant = AgentMessage::Llm(Message::assistant(
            vec![Content::Text {
                text: format!(
                    "{}final-check] x",
                    yoagent::extension::EXTENSION_MESSAGE_PREFIX
                ),
            }],
            yoagent::StopReason::Stop,
            "mock",
            "mock",
            Default::default(),
        ));
        assert!(!final_check::is_check_message(&assistant));
    }

    #[test]
    fn a_check_that_changed_nothing_leaves_only_the_first_answer() {
        let (mut hold, mut text, mut starts, mut since) = after_first_answer();
        assert!(hold
            .on_user_message(&check_message(), &mut text, &mut starts, &mut since)
            .is_none());
        assert!(hold.holding());
        text.push_str("\n\nAll checked against the request.");
        since.clear(); // a read-only tool ran inside the check
        assert_eq!(
            hold.on_tool_start("bash", &serde_json::json!({"command": "cat hello.py"})),
            None
        );
        assert_eq!(
            hold.on_tool_start("read_file", &serde_json::json!({"path": "hello.py"})),
            None
        );
        let note = hold.settle(&mut text, &mut starts, &mut since);
        assert_eq!(note.as_deref(), Some("All checked against the request."));
        assert_eq!(text, "It printed hi.");
        assert_eq!(
            since, "It printed hi.",
            "the closing text is the first answer's"
        );
        assert!(starts.iter().all(|&c| c < text.len()), "starts={starts:?}");
        assert!(!hold.holding());
        assert_eq!(
            hold.settle(&mut text, &mut starts, &mut since),
            None,
            "settles once"
        );
    }

    #[test]
    fn a_changing_call_releases_the_check() {
        for (name, args) in [
            ("edit_file", serde_json::json!({"path": "hello.py"})),
            ("write_file", serde_json::json!({"path": "hello.py"})),
            ("bash", serde_json::json!({"command": "touch g"})),
        ] {
            let (mut hold, mut text, mut starts, mut since) = after_first_answer();
            hold.on_user_message(&check_message(), &mut text, &mut starts, &mut since);
            let start = text.len();
            text.push_str("Fixing the output.");
            assert_eq!(hold.on_tool_start(name, &args), Some(start), "{name}");
            assert!(!hold.holding(), "{name}");
            assert_eq!(
                hold.settle(&mut text, &mut starts, &mut since),
                None,
                "{name}"
            );
            assert_eq!(text, "It printed hi.Fixing the output.", "{name}: kept");
        }
    }

    /// The specimen's exact re-check shape counts as work under the shared
    /// classifier (`python3` can write), so it is released, not diverted.
    #[test]
    fn the_specimens_rerun_shape_is_work_under_the_shared_rule() {
        assert!(final_check::is_work_call(
            "bash",
            &serde_json::json!({"command": "cat hello.py && python3 hello.py"})
        ));
        assert!(!final_check::is_work_call(
            "bash",
            &serde_json::json!({"command": "cat hello.py"})
        ));
    }

    #[test]
    fn a_later_prompt_ends_a_held_check_unchanged() {
        let (mut hold, mut text, mut starts, mut since) = after_first_answer();
        hold.on_user_message(&check_message(), &mut text, &mut starts, &mut since);
        text.push_str("All checked.");
        let note = hold.on_user_message(
            &user(&format!(
                "{}review] FAIL: wrong",
                yoagent::extension::EXTENSION_MESSAGE_PREFIX
            )),
            &mut text,
            &mut starts,
            &mut since,
        );
        assert_eq!(note.as_deref(), Some("All checked."));
        assert_eq!(text, "It printed hi.");
        assert!(!hold.holding());
    }

    #[test]
    fn no_check_message_means_no_hold() {
        let (mut hold, mut text, mut starts, mut since) = after_first_answer();
        assert!(!hold.holding());
        assert_eq!(
            hold.on_tool_start("edit_file", &serde_json::json!({})),
            None
        );
        assert_eq!(hold.settle(&mut text, &mut starts, &mut since), None);
        assert_eq!(text, "It printed hi.");
    }

    #[test]
    fn the_json_note_is_a_separate_key_and_absent_without_one() {
        let env = r#"{"response":"It printed hi."}"#.to_string();
        assert_eq!(attach_note(env.clone(), None), env);
        let v: serde_json::Value =
            serde_json::from_str(&attach_note(env, Some("All checked.".into()))).unwrap();
        assert_eq!(v["response"], "It printed hi.");
        assert_eq!(v["final_check"], "All checked.");
    }
}
