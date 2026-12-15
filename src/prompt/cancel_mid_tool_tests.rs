//! #988 Q-unpaired: after a Ctrl-C lands while a tool is executing, does the
//! NEXT prompt send a `tool_use` with no `tool_result`?
//!
//! The REPL's cancel seam (`run_prompt_*` in `src/prompt.rs`) calls
//! `agent.abort()` and returns without draining; the next prompt's history is
//! whatever `agent.finish()` restores. These tests drive that exact sequence
//! against yoagent's `MockProvider` — abort while the tool runs, no drain,
//! `finish()`, then a second prompt — and read the history back.
//!
//! The second prompt checks that the turn really answered: a panic inside the
//! spawned loop leaves `finish()` with stale state, so a silent panic cannot
//! pass as a clean run. Superseded (yoagent 0.27 upgrade, #1142): this said the
//! second prompt also caught an unpaired `tool_use` because `MockProvider`
//! panics on one. Since 0.27.0 the loop answers such a call when the next run
//! starts, so only the id-set check on the restored history can see H.
//!
//! Three tool shapes, because "a tool mid-cancel" is not one population:
//! a tool that honours `ctx.cancel`, a tool that ignores it and finishes late,
//! and yoyo's real `StreamingBashTool` running `sleep 30`.

use std::collections::BTreeSet;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::time::Duration;
use yoagent::provider::mock::{MockResponse, MockToolCall};
use yoagent::provider::{MockProvider, ModelConfig};
use yoagent::types::{AgentTool, ToolContext, ToolError, ToolResult};
use yoagent::{Agent, AgentEvent, AgentMessage, Content, Message, StopReason};

const AFTER: &str = "SECOND_TURN_ANSWER_Q7";

/// How the stub tool behaves once started.
#[derive(Clone, Copy)]
enum Shape {
    /// Waits for `ctx.cancel`, then returns `ToolError::Cancelled`.
    HonoursCancel,
    /// Ignores `ctx.cancel`, finishes after a short sleep.
    IgnoresCancel,
    /// Returns immediately (the no-cancel near-miss).
    Instant,
}

struct SlowTool(Shape);

#[async_trait::async_trait]
impl AgentTool for SlowTool {
    fn name(&self) -> &str {
        "slow"
    }
    fn label(&self) -> &str {
        "slow"
    }
    fn description(&self) -> &str {
        "a tool that takes a while"
    }
    fn parameters_schema(&self) -> serde_json::Value {
        serde_json::json!({"type": "object", "properties": {}})
    }
    async fn execute(
        &self,
        _params: serde_json::Value,
        ctx: ToolContext,
    ) -> Result<ToolResult, ToolError> {
        match self.0 {
            Shape::HonoursCancel => {
                tokio::select! {
                    _ = ctx.cancel.cancelled() => Err(ToolError::Cancelled),
                    _ = tokio::time::sleep(Duration::from_secs(30)) => {
                        Err(ToolError::Failed("stub was never cancelled".into()))
                    }
                }
            }
            Shape::IgnoresCancel => {
                tokio::time::sleep(Duration::from_millis(300)).await;
                Ok(text_result("slow finished anyway"))
            }
            Shape::Instant => Ok(text_result("slow finished")),
        }
    }
}

fn text_result(text: &str) -> ToolResult {
    ToolResult {
        content: vec![Content::Text { text: text.into() }],
        details: serde_json::Value::Null,
    }
}

fn tool_call(name: &str, args: serde_json::Value) -> MockToolCall {
    MockToolCall {
        name: name.into(),
        arguments: args,
        provider_metadata: None,
    }
}

fn agent_with(tool: Box<dyn AgentTool>, first: MockToolCall) -> Agent {
    let provider = MockProvider::new(vec![
        MockResponse::ToolCalls(vec![first]),
        MockResponse::Text(AFTER.into()),
    ]);
    Agent::from_provider(provider, ModelConfig::mock())
        .with_api_key("not-a-real-key")
        .with_tools(vec![tool])
}

/// Every `tool_use` id in the history, and every `tool_result` id.
fn call_and_result_ids(msgs: &[AgentMessage]) -> (BTreeSet<String>, BTreeSet<String>) {
    let mut calls = BTreeSet::new();
    let mut results = BTreeSet::new();
    for m in msgs {
        match m {
            AgentMessage::Llm(Message::Assistant { content, .. }) => {
                for c in content {
                    if let Content::ToolCall { id, .. } = c {
                        calls.insert(id.clone());
                    }
                }
            }
            AgentMessage::Llm(Message::ToolResult { tool_call_id, .. }) => {
                results.insert(tool_call_id.clone());
            }
            _ => {}
        }
    }
    (calls, results)
}

/// One line per message: role, block kinds, stop reason, ids — the raw reading.
fn describe(msgs: &[AgentMessage]) -> String {
    let mut out = String::new();
    for m in msgs {
        let line = match m {
            AgentMessage::Llm(Message::User { content, .. }) => {
                format!("user {:?}", kinds(content))
            }
            AgentMessage::Llm(Message::Assistant {
                content,
                stop_reason,
                ..
            }) => format!("assistant {:?} stop={stop_reason:?}", kinds(content)),
            AgentMessage::Llm(Message::ToolResult {
                tool_call_id,
                is_error,
                content,
                ..
            }) => format!(
                "toolResult id={tool_call_id} is_error={is_error} {:?}",
                texts(content)
            ),
            other => format!("other {other:?}"),
        };
        out.push_str(&line);
        out.push('\n');
    }
    out
}

fn kinds(content: &[Content]) -> Vec<String> {
    content
        .iter()
        .map(|c| match c {
            Content::Text { text } => format!("text({text:?})"),
            Content::ToolCall { id, name, .. } => format!("tool_use({name},{id})"),
            other => format!("{other:?}"),
        })
        .collect()
}

fn texts(content: &[Content]) -> Vec<String> {
    content
        .iter()
        .filter_map(|c| match c {
            Content::Text { text } => Some(text.clone()),
            _ => None,
        })
        .collect()
}

/// Turn 1: prompt, wait for the tool to START, abort (the REPL's Ctrl-C arm),
/// return without draining, `finish()`. Returns the restored history.
async fn cancel_mid_tool(agent: &mut Agent) -> Vec<AgentMessage> {
    let mut rx = agent.prompt("run the slow tool").await;
    let started = tokio::time::timeout(Duration::from_secs(10), async {
        while let Some(ev) = rx.recv().await {
            if matches!(ev, AgentEvent::ToolExecutionStart { .. }) {
                return true;
            }
        }
        false
    })
    .await
    .unwrap_or(false);
    assert!(
        started,
        "the tool never started, so nothing was cancelled mid-tool"
    );
    // Give the tool a moment to be genuinely in flight.
    tokio::time::sleep(Duration::from_millis(50)).await;
    agent.abort();
    drop(rx); // the Ctrl-C arm returns without draining
    tokio::time::timeout(Duration::from_secs(20), agent.finish())
        .await
        .expect("finish() hung after abort");
    agent.messages().to_vec()
}

/// Turn 2: a fresh prompt, drained to the end. Returns the full history.
async fn second_turn(agent: &mut Agent) -> Vec<AgentMessage> {
    let mut rx = agent.prompt("are you still there?").await;
    tokio::time::timeout(Duration::from_secs(10), async {
        while rx.recv().await.is_some() {}
    })
    .await
    .expect("second turn hung");
    agent.finish().await;
    agent.messages().to_vec()
}

fn last_assistant_text(msgs: &[AgentMessage]) -> Option<String> {
    msgs.iter().rev().find_map(|m| match m {
        AgentMessage::Llm(Message::Assistant { content, .. }) => Some(texts(content).join("")),
        _ => None,
    })
}

/// The whole probe for one tool shape: cancel mid-tool, then a second turn.
/// Asserts every `tool_use` id is paired (full set equality, both turns) and
/// that the second turn's answer really arrived.
async fn probe(label: &str, tool: Box<dyn AgentTool>, first: MockToolCall) {
    let mut agent = agent_with(tool, first);
    let after_cancel = cancel_mid_tool(&mut agent).await;
    let reading = describe(&after_cancel);
    eprintln!("[{label}] after cancel + finish:\n{reading}");

    let (calls, results) = call_and_result_ids(&after_cancel);
    assert!(
        !calls.is_empty(),
        "[{label}] anti-vacuous: the cancelled turn must contain a tool_use, got:\n{reading}"
    );
    assert_eq!(
        calls, results,
        "[{label}] H: an unpaired tool_use after a mid-tool cancel:\n{reading}"
    );

    let after_second = second_turn(&mut agent).await;
    let reading2 = describe(&after_second);
    eprintln!("[{label}] after second prompt:\n{reading2}");
    let (calls2, results2) = call_and_result_ids(&after_second);
    assert_eq!(
        calls2, results2,
        "[{label}] the second request's history has an unpaired tool_use:\n{reading2}"
    );
    assert_eq!(
        last_assistant_text(&after_second).as_deref(),
        Some(AFTER),
        "[{label}] the second turn never answered (a transcript the provider \
         rejects panics inside the loop and leaves stale history):\n{reading2}"
    );
}

#[tokio::test]
async fn cancel_mid_tool_that_honours_cancel_leaves_every_tool_use_paired() {
    probe(
        "honours-cancel",
        Box::new(SlowTool(Shape::HonoursCancel)),
        tool_call("slow", serde_json::json!({})),
    )
    .await;
}

#[tokio::test]
async fn cancel_mid_tool_that_ignores_cancel_leaves_every_tool_use_paired() {
    probe(
        "ignores-cancel",
        Box::new(SlowTool(Shape::IgnoresCancel)),
        tool_call("slow", serde_json::json!({})),
    )
    .await;
}

#[tokio::test]
async fn cancel_mid_real_bash_sleep_leaves_every_tool_use_paired() {
    let bash = crate::tools::build_bash_tool(
        true,
        &crate::cli::PermissionConfig::default(),
        &Arc::new(AtomicBool::new(false)),
        None,
    );
    probe(
        "real-bash",
        Box::new(bash),
        tool_call("bash", serde_json::json!({"command": "sleep 30"})),
    )
    .await;
}

/// Near-miss: no cancel. The tool finishes, the model answers, and the history
/// is exactly user → assistant(tool_use) → toolResult → assistant(text).
#[tokio::test]
async fn no_cancel_history_is_the_ordinary_four_message_shape() {
    let mut agent = agent_with(
        Box::new(SlowTool(Shape::Instant)),
        tool_call("slow", serde_json::json!({})),
    );
    let msgs = second_turn(&mut agent).await;
    let (calls, results) = call_and_result_ids(&msgs);
    assert_eq!(calls.len(), 1);
    assert_eq!(calls, results);
    let shape: Vec<&str> = msgs
        .iter()
        .map(|m| match m {
            AgentMessage::Llm(Message::User { .. }) => "user",
            AgentMessage::Llm(Message::Assistant { stop_reason, .. }) => match stop_reason {
                StopReason::ToolUse => "assistant:tool_use",
                StopReason::Stop => "assistant:stop",
                _ => "assistant:other",
            },
            AgentMessage::Llm(Message::ToolResult { .. }) => "toolResult",
            _ => "other",
        })
        .collect();
    assert_eq!(
        shape,
        ["user", "assistant:tool_use", "toolResult", "assistant:stop"]
    );
    assert_eq!(last_assistant_text(&msgs).as_deref(), Some(AFTER));
}

/// Positive control for the id-set check `probe` relies on: hand the agent the
/// exact shape H describes (the measured post-cancel history with its
/// `toolResult` removed) and confirm the check reports the unpaired id. If it
/// were blind, every "paired" verdict above would be vacuous. The second half
/// pins what yoagent 0.27 does with that history: it answers the call with an
/// error result before sending (never re-runs it), so the next turn answers.
/// Superseded (0.27 upgrade, #1142): under 0.26 the second turn must NOT have
/// answered, as `MockProvider` rejected the transcript the way a provider 400s.
#[tokio::test]
async fn positive_control_id_check_sees_an_unpaired_tool_use_and_yoagent_answers_it() {
    let mut agent = agent_with(
        Box::new(SlowTool(Shape::HonoursCancel)),
        tool_call("slow", serde_json::json!({})),
    );
    let measured = cancel_mid_tool(&mut agent).await;
    let unpaired: Vec<AgentMessage> = measured
        .into_iter()
        .filter(|m| !matches!(m, AgentMessage::Llm(Message::ToolResult { .. })))
        .collect();

    let (calls, results) = call_and_result_ids(&unpaired);
    assert_eq!(calls.len(), 1, "fixture must keep its tool_use");
    assert!(results.is_empty(), "fixture must have no tool_result");
    assert_ne!(calls, results, "the id-set check must see the unpaired id");

    agent.replace_messages(unpaired);
    let after = second_turn(&mut agent).await;
    let reading = describe(&after);
    let (calls2, results2) = call_and_result_ids(&after);
    assert_eq!(
        calls2, calls,
        "the healed history keeps the one call:\n{reading}"
    );
    assert_eq!(calls2, results2, "yoagent answers the call:\n{reading}");
    assert!(
        reading.contains("is_error=true") && reading.contains("No result was recorded"),
        "the answer is yoagent's error result, not a re-run:\n{reading}"
    );
    assert_eq!(
        last_assistant_text(&after).as_deref(),
        Some(AFTER),
        "{reading}"
    );
}

/// A provider that never sends a token: it holds the stream open until the
/// run is cancelled, like a server stalled before its first byte.
struct StallsUntilCancelled;

#[async_trait::async_trait]
impl yoagent::provider::traits::StreamProvider for StallsUntilCancelled {
    async fn stream(
        &self,
        _config: yoagent::provider::traits::StreamConfig,
        _tx: tokio::sync::mpsc::UnboundedSender<yoagent::provider::traits::StreamEvent>,
        cancel: tokio_util::sync::CancellationToken,
    ) -> Result<Message, yoagent::provider::traits::ProviderError> {
        cancel.cancelled().await;
        Err(yoagent::provider::traits::ProviderError::Cancelled)
    }
}

/// Ctrl-C while waiting for the model's first token, DRAINED to the end the
/// way the provider-retry and loop-guard aborts drain: returns the messages
/// `AgentEvent::AgentEnd` carries, which is exactly what `handle_agent_end`
/// receives. (A cancel mid-TOOL leaves no `Aborted` message at all, only the
/// `[Agent stopped: cancelled]` marker, measured with `describe` on Day 234.)
async fn cancel_while_waiting_for_the_model() -> Vec<AgentMessage> {
    let mut agent = Agent::from_provider(StallsUntilCancelled, ModelConfig::mock())
        .with_api_key("not-a-real-key");
    let mut rx = agent.prompt("hello").await;
    tokio::time::sleep(Duration::from_millis(50)).await;
    agent.abort();
    let end = tokio::time::timeout(Duration::from_secs(10), async {
        let mut end = None;
        while let Some(ev) = rx.recv().await {
            if let AgentEvent::AgentEnd { messages, .. } = ev {
                end = Some(messages);
            }
        }
        end
    })
    .await
    .expect("the drain hung after abort");
    agent.finish().await;
    end.expect("an aborted run must still send AgentEnd")
}

/// Hand a REAL aborted run's history (not a hand-typed message) to the same
/// `handle_agent_end` the drained event loops call, and name the verdict.
fn verdict_for(msgs: Vec<AgentMessage>) -> (&'static str, Option<String>) {
    let mut state = super::PromptEventState::new();
    if let Some(s) = state.spinner.take() {
        s.stop();
    }
    state.handle_agent_end(msgs, "mock");
    let fatal = state.fatal_error.clone();
    let label = match state.into_result() {
        super::PromptResult::Done { .. } => "Done",
        super::PromptResult::FatalError { .. } => "FatalError",
        super::PromptResult::RetriableError { .. } => "RetriableError",
        super::PromptResult::ContextOverflow { .. } => "ContextOverflow",
    };
    (label, fatal)
}

/// #988 Q1, pinned at the lowest seam. yoagent ≥0.23 ends a cancelled run as
/// `StopReason::Aborted`, not `Error("Cancelled")`. The REPL's Ctrl-C arm
/// returns without draining (so it never reads this stop), but the drained
/// paths do: the provider-retry abort (`handle_provider_retry` → `abort()`),
/// the loop guard, SIGTERM racing a drain. On every one of them an `Aborted`
/// stop must read as a finished turn — never an error, a retry or an
/// "incomplete" turn, which would print `error:` over a cancel the user asked
/// for. Probed on the built binary in a pty on Day 234 (transcripts on #988):
/// both Ctrl-C while waiting for the first token and Ctrl-C mid-`bash sleep`
/// printed the interrupt note and the next prompt was answered.
#[tokio::test]
async fn aborted_stop_from_a_real_cancel_reads_as_done_not_as_an_error() {
    let msgs = cancel_while_waiting_for_the_model().await;
    let reading = describe(&msgs);
    // Anti-vacuous: the fixture really carries the stop this test is about.
    let aborted = msgs
        .iter()
        .filter(|m| {
            matches!(
                m,
                AgentMessage::Llm(Message::Assistant {
                    stop_reason: StopReason::Aborted,
                    ..
                })
            )
        })
        .count();
    assert!(
        aborted >= 1,
        "a real cancel must leave an Aborted assistant message:\n{reading}"
    );

    assert_eq!(
        verdict_for(msgs.clone()),
        ("Done", None),
        "an Aborted stop must read as a finished turn:\n{reading}"
    );

    // Near-miss: the SAME history with Aborted relabelled Error must NOT read
    // as Done, so the verdict above is decided by the stop reason's arm and
    // not by something else in the history.
    let mut relabelled = msgs;
    for m in relabelled.iter_mut() {
        if let AgentMessage::Llm(Message::Assistant { stop_reason, .. }) = m {
            if *stop_reason == StopReason::Aborted {
                *stop_reason = StopReason::Error;
            }
        }
    }
    let (label, _) = verdict_for(relabelled);
    assert_ne!(
        label, "Done",
        "the same stop spelled Error must not be a clean Done"
    );
}

// ---------------------------------------------------------------------------
// #991 item 4b: after the #989 abort (`handle_provider_retry` blocks a retry
// because a pipe already holds the partial, and the event loop calls
// `agent.abort()`), the run still ends with an `Aborted` assistant message.
// That stop must not replace the provider error the abort was FOR: the user,
// `last_api_error` and the exit code (main.rs `run_failed_overall`) must still
// see "Rate limited", never a clean Done and never "Cancelled".
// ---------------------------------------------------------------------------

/// First request: streams `PARTIAL_`, then fails with a retried
/// `RateLimited` carrying `retry_after_ms`. Any later request (only reached if
/// the abort loses a race with the backoff) streams `SECOND_` and then holds
/// until cancelled, so a missing abort shows up as a timeout, not a pass.
struct PartialThenRateLimited {
    retry_after_ms: u64,
    calls: Arc<std::sync::atomic::AtomicUsize>,
}

#[async_trait::async_trait]
impl yoagent::provider::traits::StreamProvider for PartialThenRateLimited {
    async fn stream(
        &self,
        _config: yoagent::provider::traits::StreamConfig,
        tx: tokio::sync::mpsc::UnboundedSender<yoagent::provider::traits::StreamEvent>,
        cancel: tokio_util::sync::CancellationToken,
    ) -> Result<Message, yoagent::provider::traits::ProviderError> {
        use yoagent::provider::traits::{ProviderError, StreamEvent};
        let call = self.calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let text = if call == 0 { "PARTIAL_" } else { "SECOND_" };
        tx.send(StreamEvent::Start).ok();
        tx.send(StreamEvent::TextDelta {
            content_index: 0,
            delta: text.into(),
        })
        .ok();
        if call == 0 {
            return Err(ProviderError::RateLimited {
                retry_after_ms: Some(self.retry_after_ms),
            });
        }
        tokio::select! {
            _ = cancel.cancelled() => Err(ProviderError::Cancelled),
            _ = tokio::time::sleep(Duration::from_secs(10)) => {
                Err(ProviderError::Other("stub: the retry was never aborted".into()))
            }
        }
    }
}

fn partial_then_rate_limited(retry_after_ms: u64) -> (Agent, Arc<std::sync::atomic::AtomicUsize>) {
    let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let provider = PartialThenRateLimited {
        retry_after_ms,
        calls: Arc::clone(&calls),
    };
    let agent = Agent::from_provider(provider, ModelConfig::mock()).with_api_key("not-a-real-key");
    (agent, calls)
}

/// The raw event order the abort produces, read straight off yoagent (no yoyo
/// handler), with `abort()` called where production calls it: on the
/// `ProviderRetry` event. This is the measurement behind the test below.
async fn raw_abort_sequence(retry_after_ms: u64) -> Vec<String> {
    let (mut agent, _calls) = partial_then_rate_limited(retry_after_ms);
    let mut rx = agent.prompt("hello").await;
    let seen = tokio::time::timeout(Duration::from_secs(20), async {
        let mut seen = Vec::new();
        while let Some(ev) = rx.recv().await {
            let name = match &ev {
                AgentEvent::MessageStart { message } => match message {
                    AgentMessage::Llm(Message::Assistant { .. }) => {
                        "MessageStart(assistant)".into()
                    }
                    _ => "MessageStart(other)".into(),
                },
                AgentEvent::MessageEnd { message } => match message {
                    AgentMessage::Llm(Message::Assistant { stop_reason, .. }) => {
                        format!("MessageEnd({stop_reason:?})")
                    }
                    _ => "MessageEnd(other)".into(),
                },
                AgentEvent::ProviderRetry { .. } => {
                    agent.abort();
                    "ProviderRetry".into()
                }
                AgentEvent::TurnEnd { message, .. } => match message {
                    AgentMessage::Llm(Message::Assistant { stop_reason, .. }) => {
                        format!("TurnEnd({stop_reason:?})")
                    }
                    _ => "TurnEnd(other)".into(),
                },
                AgentEvent::AgentEnd { .. } => "AgentEnd".into(),
                _ => continue,
            };
            seen.push(name);
        }
        seen
    })
    .await
    .expect("the drain hung after abort");
    agent.finish().await;
    seen
}

/// Measured on yoagent 0.28.1 (Day 290): the task's premise "no second
/// `MessageEnd`" is not what yoagent does now. An abort during the backoff
/// ANNOUNCES the aborted message (a second `MessageStart` + `MessageEnd`,
/// stop `Aborted`, carrying the first attempt's text), then `TurnEnd(Aborted)`
/// and `AgentEnd`. Either way, no `Error` stop follows the retry, so the only
/// stop `handle_agent_end` can classify after the abort is `Aborted`.
#[tokio::test]
async fn provider_retry_abort_ends_on_an_aborted_stop_and_no_later_error() {
    let seen = raw_abort_sequence(20_000).await;
    let retry = seen
        .iter()
        .position(|s| s == "ProviderRetry")
        .unwrap_or_else(|| panic!("the fixture must retry: {seen:?}"));
    let after = &seen[retry + 1..];
    assert!(
        after.iter().any(|s| s == "TurnEnd(Aborted)"),
        "the abort must end the turn as Aborted: {seen:?}"
    );
    assert!(
        !after.iter().any(|s| s.contains("(Error)")),
        "no Error stop may follow the aborted retry: {seen:?}"
    );
    eprintln!("#991 4b raw sequence (Retry-After 20s): {seen:?}");
}

/// #991 4b at the emission point: the whole production text path
/// (`run_prompt` → `handle_prompt_events` → `handle_provider_retry` →
/// `agent.abort()` → `AgentEnd` → `handle_agent_end`), with stdout read as a
/// pipe and the #997 opt-in as off, so the retry is blocked. The outcome must carry the provider error,
/// which is what `run_failed_overall` turns into exit 1. Two timings: the
/// abort lands in a long backoff, and `Retry-After: 0` (where the retry may
/// already have started; that row is #991 4a's race, measured only for 4b
/// here: whichever side wins, the error must survive).
#[tokio::test]
async fn provider_retry_abort_keeps_the_provider_error_not_the_aborted_stop() {
    // Blocked-retry conditions forced on this thread only: a pipe, opt-in off.
    super::retry_after_partial::PIPE_WITHOUT_OPT_IN_IN_TEST.with(|c| c.set(true));
    for retry_after_ms in [20_000u64, 0] {
        let expected = yoagent::provider::traits::ProviderError::RateLimited {
            retry_after_ms: Some(retry_after_ms),
        }
        .to_string();
        let (mut agent, calls) = partial_then_rate_limited(retry_after_ms);
        let mut total = yoagent::Usage::default();
        let outcome = tokio::time::timeout(
            Duration::from_secs(30),
            super::run_prompt(&mut agent, "hello", &mut total, "mock"),
        )
        .await
        .unwrap_or_else(|_| panic!("Retry-After {retry_after_ms}ms: run_prompt hung"));
        let requests = calls.load(std::sync::atomic::Ordering::SeqCst);
        eprintln!(
            "#991 4b Retry-After {retry_after_ms}ms: requests={requests} \
             last_api_error={:?} text={:?}",
            outcome.last_api_error, outcome.text
        );
        assert_eq!(
            outcome.last_api_error.as_deref(),
            Some(expected.as_str()),
            "Retry-After {retry_after_ms}ms: the provider error must survive the abort"
        );
        assert!(
            (1..=2).contains(&requests),
            "Retry-After {retry_after_ms}ms: the abort must stop the retries ({requests} requests)"
        );
    }
    super::retry_after_partial::PIPE_WITHOUT_OPT_IN_IN_TEST.with(|c| c.set(false));
}
