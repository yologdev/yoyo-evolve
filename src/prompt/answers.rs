//! Day 300 (#1401 residue): where one answer ends and the next begins.
//!
//! A non-interactive run can give two complete answers: the one before the
//! final check's follow-up (`src/agent_builder/final_check.rs`) and the one
//! after it (also an auto-continue re-prompt, or a steer). Both prompt loops
//! record the byte offset at every user-role `MessageStart` that follows text
//! (`note_answer_boundary`), and `PromptOutcome` splits `text` with it, so
//! `--output-format json` can put the last answer in `response` and the earlier
//! ones in `earlier_responses`, and `--print` / `-o` never glue two answers.

use super::PromptOutcome;
use yoagent::{AgentMessage, Message};

impl PromptOutcome {
    /// The cut points that split `text` into answers: in range, on char
    /// boundaries, ascending, no repeats.
    fn answer_cuts(&self) -> Vec<usize> {
        let mut cuts: Vec<usize> = self
            .answer_starts
            .iter()
            .copied()
            .filter(|&c| c > 0 && c < self.text.len() && self.text.is_char_boundary(c))
            .collect();
        cuts.sort_unstable();
        cuts.dedup();
        cuts
    }

    /// The run's answers, oldest first, whitespace-only pieces dropped. One
    /// element (or none) for a run that never had a second answer.
    pub fn answers(&self) -> Vec<&str> {
        let mut out = Vec::new();
        let mut prev = 0;
        for cut in self.answer_cuts().into_iter().chain([self.text.len()]) {
            let piece = self.text.get(prev..cut).unwrap_or("");
            if !piece.trim().is_empty() {
                out.push(piece);
            }
            prev = cut;
        }
        out
    }

    /// `text` with a blank line guaranteed at every answer boundary, so two
    /// answers are never glued mid-sentence (`--print`, `-o`). Borrowed, and so
    /// byte-identical to `text`, when there is no boundary.
    pub fn separated_text(&self) -> std::borrow::Cow<'_, str> {
        let cuts = self.answer_cuts();
        if cuts.is_empty() {
            return std::borrow::Cow::Borrowed(&self.text);
        }
        let mut out = String::with_capacity(self.text.len() + 2 * cuts.len());
        let mut prev = 0;
        for cut in cuts {
            out.push_str(self.text.get(prev..cut).unwrap_or(""));
            if !out.trim().is_empty() && !out.ends_with("\n\n") {
                out.push_str(if out.ends_with('\n') { "\n" } else { "\n\n" });
            }
            prev = cut;
        }
        out.push_str(self.text.get(prev..).unwrap_or(""));
        std::borrow::Cow::Owned(out)
    }

    /// Auto-continue (`main.rs`): append a later turn's outcome to this one,
    /// separated by a blank line, its answers recorded as later answers.
    pub fn append_turn(&mut self, later: &PromptOutcome) {
        if !self.text.is_empty() {
            self.text.push_str("\n\n");
        }
        let base = self.text.len();
        if base > 0 {
            self.answer_starts.push(base);
        }
        self.answer_starts
            .extend(later.answer_starts.iter().map(|c| c + base));
        self.text.push_str(&later.text);
    }
}

/// Day 300 (#1401 residue): a new user-role message entered the run, so the
/// next text belongs to a new answer. Recorded only when the current answer
/// already holds non-whitespace text (the run's own first prompt, or a
/// follow-up after a silent tool turn, starts nothing new).
pub(super) fn note_answer_boundary(starts: &mut Vec<usize>, text: &str) {
    let from = starts.last().copied().unwrap_or(0);
    if !text.get(from..).unwrap_or("").trim().is_empty() {
        starts.push(text.len());
    }
}

/// Is this `MessageStart` a user-role message (a prompt, a follow-up, a steer)?
pub(super) fn is_user_message(message: &AgentMessage) -> bool {
    matches!(message, AgentMessage::Llm(Message::User { .. }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn outcome_with(text: &str, starts: Vec<usize>) -> PromptOutcome {
        PromptOutcome {
            text: text.to_string(),
            answer_starts: starts,
            ..PromptOutcome::default()
        }
    }

    /// Day 300 (#1401 residue): the boundary is recorded only after text.
    #[test]
    fn note_answer_boundary_needs_text_in_the_current_answer() {
        let mut starts = Vec::new();
        note_answer_boundary(&mut starts, ""); // the run's own prompt
        assert!(starts.is_empty());
        note_answer_boundary(&mut starts, "  \n"); // only whitespace so far
        assert!(starts.is_empty());
        note_answer_boundary(&mut starts, "first.");
        assert_eq!(starts, vec![6]);
        note_answer_boundary(&mut starts, "first."); // a silent pass after it
        assert_eq!(starts, vec![6]);
        note_answer_boundary(&mut starts, "first.second.");
        assert_eq!(starts, vec![6, 13]);
    }

    #[test]
    fn answers_split_at_the_recorded_starts() {
        let o = outcome_with("The middle value is 5.I checked it.", vec![22]);
        assert_eq!(o.answers(), vec!["The middle value is 5.", "I checked it."]);
        assert_eq!(
            o.separated_text(),
            "The middle value is 5.\n\nI checked it."
        );
        // No boundary: one answer, and the text is borrowed byte for byte.
        let one = outcome_with("just one\n", vec![]);
        assert_eq!(one.answers(), vec!["just one\n"]);
        assert!(matches!(
            one.separated_text(),
            std::borrow::Cow::Borrowed("just one\n")
        ));
    }

    /// Out-of-range, mid-character and repeated offsets never panic or split.
    #[test]
    fn answers_ignore_bad_offsets() {
        let o = outcome_with("🐙ok", vec![0, 1, 2, 99, 4, 4]);
        assert_eq!(o.answers(), vec!["🐙", "ok"]);
        assert_eq!(o.separated_text(), "🐙\n\nok");
    }

    /// An existing newline is completed to a blank line, not doubled.
    #[test]
    fn separated_text_adds_only_what_a_blank_line_needs() {
        assert_eq!(outcome_with("a\nb", vec![2]).separated_text(), "a\n\nb");
        assert_eq!(outcome_with("a\n\nb", vec![3]).separated_text(), "a\n\nb");
    }

    /// Auto-continue's join keeps its old bytes and records the boundary,
    /// shifting the later turn's own boundaries.
    #[test]
    fn append_turn_keeps_the_old_join_and_shifts_boundaries() {
        let mut first = outcome_with("one", vec![]);
        let later = outcome_with("twothree", vec![3]);
        first.append_turn(&later);
        assert_eq!(first.text, "one\n\ntwothree");
        assert_eq!(first.answer_starts, vec![5, 8]);
        assert_eq!(first.answers(), vec!["one\n\n", "two", "three"]);
        assert_eq!(first.separated_text(), "one\n\ntwo\n\nthree");
        let mut empty = PromptOutcome::default();
        empty.append_turn(&outcome_with("x", vec![]));
        assert_eq!(empty.text, "x");
        assert!(empty.answer_starts.is_empty());
    }
}
