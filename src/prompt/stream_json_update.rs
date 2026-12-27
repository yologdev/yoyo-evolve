//! #1432: a stream-json `toolExecutionUpdate` line carries a bounded **tail**
//! of the tool's output so far, not all of it.
//!
//! `StreamingBashTool` (src/tools.rs, `emit_update`) sends an update every 20
//! lines / 500 ms whose text is the **cumulative** output (up to the tool's
//! 256 KB `max_output_bytes`). The TTY path needs that cumulative text and
//! keeps it; the stream-json path wrote every update verbatim, so one noisy
//! command cost O(updates × 256 KB) on stdout: terminal-bench run 52070916754
//! (dna-assembly) wrote a 417 MB `yoyo.jsonl`, ~1,300 of its 1,624 updates
//! about 265 KB each.
//!
//! This module edits only the event written to the NDJSON wire. The final
//! result the model sees, and `toolExecutionEnd` (which carries it), are not
//! touched. A cut update keeps the last [`UPDATE_TEXT_CAP_BYTES`] of each text
//! block, cut at a char boundary, and says so in `partialResult.details`:
//! `"tailOnly": true, "omittedBytes": N` (N = bytes dropped from the front).
//! Existing fields (`"streaming": true` for bash) are kept as they were.

use std::borrow::Cow;

use yoagent::{AgentEvent, Content};

/// The most text bytes one text block of a stream-json tool update carries.
///
/// 8 KB because an update is live progress, not the record: it is roughly the
/// last 100-200 lines of typical terminal output, more than a progress pane
/// shows, and `toolExecutionEnd` still carries the whole result. At the
/// measured 1,624 updates it bounds the worst run near 13 MB instead of 417 MB.
pub(crate) const UPDATE_TEXT_CAP_BYTES: usize = 8 * 1024;

/// The last at most `cap` bytes of `text`, starting on a char boundary, and the
/// number of bytes dropped from the front. `None` when nothing needs cutting.
pub(crate) fn tail_within(text: &str, cap: usize) -> Option<(&str, usize)> {
    if text.len() <= cap {
        return None;
    }
    let mut start = text.len() - cap;
    while start < text.len() && !text.is_char_boundary(start) {
        start += 1;
    }
    Some((&text[start..], start))
}

/// The event to write on the stream-json wire: a `ToolExecutionUpdate` whose
/// text is over `cap` comes back as a tail with the marker; every other event,
/// and an update already within the cap, is borrowed unchanged.
pub(crate) fn bound_update_with(event: &AgentEvent, cap: usize) -> Cow<'_, AgentEvent> {
    let AgentEvent::ToolExecutionUpdate { partial_result, .. } = event else {
        return Cow::Borrowed(event);
    };
    let over = partial_result
        .content
        .iter()
        .any(|c| matches!(c, Content::Text { text } if text.len() > cap));
    if !over {
        return Cow::Borrowed(event);
    }
    // Clone the whole event and edit the one result in place, so every other
    // field stays as yoagent sent it.
    let mut bounded = event.clone();
    if let AgentEvent::ToolExecutionUpdate { partial_result, .. } = &mut bounded {
        let mut omitted = 0usize;
        for c in partial_result.content.iter_mut() {
            if let Content::Text { text } = c {
                if let Some((tail, dropped)) = tail_within(text, cap) {
                    omitted += dropped;
                    *text = tail.to_string();
                }
            }
        }
        let details = &mut partial_result.details;
        if !details.is_object() {
            // `null` (or a non-object, kept under "value") becomes an object.
            let old = std::mem::take(details);
            *details = if old.is_null() {
                serde_json::json!({})
            } else {
                serde_json::json!({ "value": old })
            };
        }
        if let Some(map) = details.as_object_mut() {
            map.insert("tailOnly".into(), serde_json::Value::Bool(true));
            map.insert("omittedBytes".into(), serde_json::json!(omitted));
        }
    }
    Cow::Owned(bounded)
}

/// [`bound_update_with`] at [`UPDATE_TEXT_CAP_BYTES`], for the emit site.
pub(crate) fn bound_update(event: &AgentEvent) -> Cow<'_, AgentEvent> {
    bound_update_with(event, UPDATE_TEXT_CAP_BYTES)
}

#[cfg(test)]
mod tests {
    use super::*;
    use yoagent::types::ToolResult;

    fn update(text: &str, details: serde_json::Value) -> AgentEvent {
        AgentEvent::ToolExecutionUpdate {
            tool_call_id: "tc-1".into(),
            tool_name: "bash".into(),
            partial_result: ToolResult {
                content: vec![Content::Text { text: text.into() }],
                details,
            },
        }
    }

    fn wire(event: &AgentEvent) -> serde_json::Value {
        serde_json::to_value(event).unwrap()
    }

    #[test]
    fn short_update_is_unchanged_byte_for_byte() {
        let ev = update("hello\nworld\n", serde_json::json!({"streaming": true}));
        let out = bound_update_with(&ev, 64);
        assert!(matches!(out, Cow::Borrowed(_)));
        assert_eq!(
            serde_json::to_string(&*out).unwrap(),
            serde_json::to_string(&ev).unwrap()
        );
    }

    #[test]
    fn exactly_cap_is_not_cut() {
        let ev = update(&"a".repeat(64), serde_json::json!({"streaming": true}));
        assert!(matches!(bound_update_with(&ev, 64), Cow::Borrowed(_)));
    }

    #[test]
    fn long_ascii_keeps_the_tail_within_cap_and_marks_it() {
        let text: String = (1..=5000).map(|i| format!("{i}\n")).collect();
        let ev = update(&text, serde_json::json!({"streaming": true}));
        let v = wire(&bound_update_with(&ev, 100));
        let got = v["partialResult"]["content"][0]["text"].as_str().unwrap();
        assert!(got.len() <= 100, "{}", got.len());
        assert_eq!(got, &text[text.len() - 100..]);
        assert!(got.ends_with("5000\n"));
        let d = &v["partialResult"]["details"];
        assert_eq!(d["streaming"], true, "existing field kept: {d}");
        assert_eq!(d["tailOnly"], true);
        assert_eq!(d["omittedBytes"], (text.len() - 100) as u64);
        // Every other field as yoagent sent it.
        assert_eq!(v["type"], "toolExecutionUpdate");
        assert_eq!(v["toolCallId"], "tc-1");
        assert_eq!(v["toolName"], "bash");
    }

    #[test]
    fn multibyte_text_cuts_on_a_char_boundary() {
        // ✓ is 3 bytes: a cap of 100 falls inside one for most alignments.
        for cap in 95..=101 {
            let text = "✓".repeat(1000);
            let ev = update(&text, serde_json::Value::Null);
            let v = wire(&bound_update_with(&ev, cap));
            let got = v["partialResult"]["content"][0]["text"].as_str().unwrap();
            assert!(got.len() <= cap);
            assert!(got.chars().all(|c| c == '✓'));
            assert_eq!(
                v["partialResult"]["details"]["omittedBytes"],
                (text.len() - got.len()) as u64
            );
        }
    }

    #[test]
    fn null_details_become_an_object_with_the_marker() {
        let ev = update(&"x".repeat(50), serde_json::Value::Null);
        let v = wire(&bound_update_with(&ev, 10));
        assert_eq!(
            v["partialResult"]["details"],
            serde_json::json!({"tailOnly": true, "omittedBytes": 40})
        );
    }

    #[test]
    fn marker_absent_when_not_cut() {
        let ev = update("small", serde_json::json!({"streaming": true}));
        let v = wire(&bound_update_with(&ev, 10));
        assert!(v["partialResult"]["details"].get("tailOnly").is_none());
        assert!(v["partialResult"]["details"].get("omittedBytes").is_none());
    }

    #[test]
    fn other_events_pass_untouched_even_when_large() {
        let big = "y".repeat(100);
        let ev = AgentEvent::ToolExecutionEnd {
            tool_call_id: "tc-1".into(),
            tool_name: "bash".into(),
            result: ToolResult {
                content: vec![Content::Text { text: big }],
                details: serde_json::Value::Null,
            },
            is_error: false,
        };
        assert!(matches!(bound_update_with(&ev, 10), Cow::Borrowed(_)));
    }

    #[test]
    fn default_cap_is_8_kib() {
        assert_eq!(UPDATE_TEXT_CAP_BYTES, 8192);
    }
}
