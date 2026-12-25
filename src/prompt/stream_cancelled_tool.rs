//! #1401 / #1238: a cancelled tool's result still reads `Cancelled` on the
//! stream-json wire after yoyo attached its own extensions.
//!
//! yoagent 0.28.3 runs every active extension's `after_tool` under the run's
//! cancel token, and when the token has already fired it replaces the tool's
//! result with `Tool result withheld: the run was cancelled before extension
//! '<name>' finished processing it.` (fail closed, because a redactor may not
//! have run). yoyo's `final-check` (attached to every agent) and `time-budget`
//! extensions never read or edit tool output, so for them that withholding
//! guards nothing. It only replaced the documented `Cancelled` row
//! (docs/src/usage/piped-mode.md; pinned by `tests/stream_json_drain_bound.rs`)
//! with a sentence blaming an extension the user never configured.
//!
//! [`restore`] maps exactly that sentence, for exactly those names, back to
//! `Cancelled`. Any other extension's withholding (an MCP or plugin extension
//! might redact) passes through unchanged, as does every other event. Only
//! the wire is edited; the agent's own `messages()` are not touched.

use std::borrow::Cow;
use yoagent::types::{AgentMessage, Content, Message};
use yoagent::AgentEvent;

/// yoyo's extensions that never filter tool output.
const NON_FILTERING: &[&str] = &[
    crate::agent_builder::final_check::EXTENSION_NAME,
    crate::agent_builder::review::EXTENSION_NAME,
    "time-budget",
];

/// What a cancelled tool returns on its own (yoagent's `ToolError::Cancelled`).
const CANCELLED: &str = "Cancelled";

/// Is `text` yoagent's withheld-on-cancel sentence for one of [`NON_FILTERING`]?
fn is_spurious_withhold(text: &str) -> bool {
    NON_FILTERING.iter().any(|name| {
        text == format!(
            "Tool result withheld: the run was cancelled before extension '{name}' \
             finished processing it."
        )
    })
}

/// Replace the spurious sentence in `content`; true if anything changed.
fn restore_content(content: &mut [Content]) -> bool {
    let mut changed = false;
    for c in content.iter_mut() {
        if let Content::Text { text } = c {
            if is_spurious_withhold(text) {
                *text = CANCELLED.to_string();
                changed = true;
            }
        }
    }
    changed
}

fn needs_restore(content: &[Content]) -> bool {
    content
        .iter()
        .any(|c| matches!(c, Content::Text { text } if is_spurious_withhold(text)))
}

fn tool_result_needs(m: &AgentMessage) -> bool {
    matches!(m, AgentMessage::Llm(Message::ToolResult { content, .. }) if needs_restore(content))
}

fn restore_message(m: &mut AgentMessage) {
    if let AgentMessage::Llm(Message::ToolResult { content, .. }) = m {
        restore_content(content);
    }
}

/// `event` as it goes on the wire: borrowed unchanged unless it carries the
/// spurious sentence in a tool result.
pub(crate) fn restore(event: &AgentEvent) -> Cow<'_, AgentEvent> {
    let hit = match event {
        AgentEvent::ToolExecutionEnd { result, .. } => needs_restore(&result.content),
        AgentEvent::MessageStart { message } | AgentEvent::MessageEnd { message } => {
            tool_result_needs(message)
        }
        AgentEvent::AgentEnd { messages, .. } => messages.iter().any(tool_result_needs),
        _ => false,
    };
    if !hit {
        return Cow::Borrowed(event);
    }
    // Clone and edit in place, so every other field stays as yoagent sent it.
    let mut out = event.clone();
    match &mut out {
        AgentEvent::ToolExecutionEnd { result, .. } => {
            restore_content(&mut result.content);
        }
        AgentEvent::MessageStart { message } | AgentEvent::MessageEnd { message } => {
            restore_message(message)
        }
        AgentEvent::AgentEnd { messages, .. } => messages.iter_mut().for_each(restore_message),
        _ => {}
    }
    Cow::Owned(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn withheld(name: &str) -> String {
        format!(
            "Tool result withheld: the run was cancelled before extension '{name}' \
             finished processing it."
        )
    }

    fn tool_msg(text: &str) -> AgentMessage {
        AgentMessage::Llm(Message::ToolResult {
            tool_call_id: "t1".into(),
            tool_name: "bash".into(),
            content: vec![Content::Text { text: text.into() }],
            is_error: true,
            timestamp: 7,
        })
    }

    fn agent_end(text: &str) -> AgentEvent {
        AgentEvent::agent_end(vec![tool_msg(text)], Default::default())
    }

    fn first_tool_text(ev: &AgentEvent) -> String {
        let AgentEvent::AgentEnd { messages, .. } = ev else {
            panic!("not agentEnd")
        };
        match &messages[0] {
            AgentMessage::Llm(Message::ToolResult { content, .. }) => match &content[0] {
                Content::Text { text } => text.clone(),
                _ => panic!("not text"),
            },
            _ => panic!("not a tool result"),
        }
    }

    #[test]
    fn yoyos_own_extensions_withholding_reads_cancelled() {
        for name in NON_FILTERING {
            let ev = agent_end(&withheld(name));
            let out = restore(&ev);
            assert!(matches!(out, Cow::Owned(_)), "{name}");
            assert_eq!(first_tool_text(&out), "Cancelled", "{name}");
        }
    }

    #[test]
    fn another_extensions_withholding_passes_through() {
        let text = withheld("redactor");
        let ev = agent_end(&text);
        let out = restore(&ev);
        assert!(matches!(out, Cow::Borrowed(_)));
        assert_eq!(first_tool_text(&out), text);
    }

    #[test]
    fn a_non_cancel_withhold_and_ordinary_output_pass_through() {
        for text in [
            "Tool result withheld: extension 'final-check' did not finish processing it.",
            "Cancelled",
            "ok",
        ] {
            let ev = agent_end(text);
            assert!(matches!(restore(&ev), Cow::Borrowed(_)), "{text}");
        }
    }

    #[test]
    fn tool_execution_end_and_message_end_are_restored_too() {
        let ev = AgentEvent::ToolExecutionEnd {
            tool_call_id: "t1".into(),
            tool_name: "bash".into(),
            result: yoagent::types::ToolResult {
                content: vec![Content::Text {
                    text: withheld("final-check"),
                }],
                details: serde_json::Value::Null,
            },
            is_error: true,
        };
        let AgentEvent::ToolExecutionEnd { result, .. } = restore(&ev).into_owned() else {
            panic!("variant changed")
        };
        assert!(matches!(&result.content[0], Content::Text { text } if text == "Cancelled"));

        let ev = AgentEvent::MessageEnd {
            message: tool_msg(&withheld("time-budget")),
        };
        let AgentEvent::MessageEnd { message } = restore(&ev).into_owned() else {
            panic!("variant changed")
        };
        assert!(!tool_result_needs(&message));
    }
}
