//! #1401: one final check before "done" in a non-interactive run.
//!
//! A `-p` or piped run has no person reading the answer before it counts, so
//! when the model says it is finished after doing real work (a file written or
//! edited, a shell command not shown read-only), yoagent's `on_stop` sends it back exactly once with
//! [`FINAL_CHECK_TEXT`]: re-read the request itself, check each requirement
//! against what is on disk by the request's own method, then answer with a
//! mark per requirement. The second stop is always accepted, so the pass costs
//! at most one extra model turn (plus whatever fixing it does).
//!
//! Skipped when: the run is interactive (the person is the reviewer; the REPL
//! never sets the single-shot flag), `YOYO_NO_FINAL_CHECK` is set to anything
//! non-empty, the run already continued once, the answer was cut off at the
//! output limit (`prompt/output_limit.rs` owns that path), the request did no
//! write, edit or non-read-only command (a question answered by reading, with
//! `read_file` or a `git status`/`ls`/`cat` that `/read` would allow, or a
//! one-line answer), or
//! `--time-budget` has 10% or less left.

use yoagent::extension::{RunHooks, StopContext, StopDecision, EXTENSION_MESSAGE_PREFIX};
use yoagent::{AgentMessage, Content, Message, StopReason};

/// The extension's name.
pub(crate) const EXTENSION_NAME: &str = "final-check";

/// The env var that turns the pass off for a run (any non-empty value).
pub(crate) const DISABLE_ENV: &str = "YOYO_NO_FINAL_CHECK";

/// The tools whose use makes a run "real work" worth a final check. `bash`
/// counts only when its command is not shown read-only ([`bash_call_is_work`]).
const WORK_TOOLS: &[&str] = &["write_file", "edit_file", "bash", "rename_symbol"];

/// The pass is skipped when no more than this fraction of `--time-budget` is left.
const MIN_TIME_LEFT_FRACTION: f64 = 0.10;

/// The continuation message. Generic on purpose: nothing from any one task.
/// #1430 added the given-material clause (Day 305: its default became
/// "remove it", no longer "remove it or name it"), #1429 the slow-rerun clause.
pub(crate) const FINAL_CHECK_TEXT: &str =
    "Before you finish: re-read the original request itself, \
not your notes or plan. List each checkable requirement it states (outputs and where they go, \
formats, numeric conditions, and how the request says a value is computed or judged). Check each \
against what is actually on disk now, using the request's own method, tool or reference where it \
names one, not an equivalent you chose. If the request is to run, port, wrap or convert something \
it gives, that material is the specification: find each step or transformation you added that \
neither the request nor the given files contain, and remove it from the work. Being usual, being \
\"for robustness\", or scoring better on data you fetched or made yourself is not the given \
material settling it, and naming a step in the final message does not make it part of the work. \
Keep an addition only if the request asks for it, and list it as \"added by me\". Where the \
material truly cannot settle a choice, keep the option that adds nothing, and say in the final \
message what you left out and why, as an assumption, not as a checked requirement. Do not rerun a slow command whose result is already in the conversation just to see it again; \
size any new check from how long the command took. Fix anything that fails. Then write the final \
message, marking each requirement as checked against the request, cross-checked your own way, or not \
checked (say why). If everything was already checked this way, say so in one line and stop.";

/// Whether this stop gets the final check. Pure: every input is passed in.
/// `time_left_fraction` is `None` without `--time-budget`.
pub(crate) fn should_check(
    messages: &[AgentMessage],
    answer: &Message,
    continues: usize,
    time_left_fraction: Option<f64>,
    enabled: bool,
) -> bool {
    let finished = matches!(
        answer,
        Message::Assistant {
            stop_reason: StopReason::Stop,
            ..
        }
    );
    enabled
        && continues == 0
        && finished
        && time_left_fraction.is_none_or(|f| f > MIN_TIME_LEFT_FRACTION)
        && did_real_work(messages)
}

/// Did the current request (everything after its last user prompt) call a
/// tool that writes, edits or runs something? Earlier history (a `--continue`d
/// session) does not count, and neither do read-only tools or read-only
/// `bash` commands (Day 305).
/// Also the review's trigger (`review.rs`, #1402).
pub(crate) fn did_real_work(messages: &[AgentMessage]) -> bool {
    let start = request_start(messages);
    messages[start..].iter().any(|m| match m {
        AgentMessage::Llm(Message::Assistant { content, .. }) => content.iter().any(|c| match c {
            Content::ToolCall {
                name, arguments, ..
            } => is_work_call(name, arguments),
            _ => false,
        }),
        _ => false,
    })
}

/// One tool call's verdict: does it change the work? The single rule behind
/// [`did_real_work`] and the `-p` output hold (`prompt/final_check_hold.rs`,
/// #1448), so "worth a check" and "the check changed something" cannot drift.
pub(crate) fn is_work_call(name: &str, arguments: &serde_json::Value) -> bool {
    if name == "bash" {
        return bash_call_is_work(arguments);
    }
    WORK_TOOLS.contains(&name)
}

/// Is this the user-role message yoagent appends for this extension's
/// `Continue` (`[Extension message: final-check] …`, one line per extension)?
/// Read by the `-p` output hold (#1448) to know the check has started.
pub(crate) fn is_check_message(message: &AgentMessage) -> bool {
    let marker = format!("{EXTENSION_MESSAGE_PREFIX}{EXTENSION_NAME}] ");
    match message {
        AgentMessage::Llm(Message::User { content, .. }) => content.iter().any(
            |c| matches!(c, Content::Text { text } if text.lines().any(|l| l.starts_with(&marker))),
        ),
        _ => false,
    }
}

/// Day 305: a `bash` call is work unless read mode's whole verdict
/// ([`crate::tool_wrappers::read_guard_refusal`]: denylist, write detection,
/// parse, then the read-only allowlist) would let it run. No second list: what
/// `/read` would refuse is a write here. Arguments without a `command` string
/// are work too, failing toward checking.
fn bash_call_is_work(arguments: &serde_json::Value) -> bool {
    match arguments.get("command").and_then(|c| c.as_str()) {
        Some(cmd) => crate::tool_wrappers::read_guard_refusal(cmd).is_some(),
        None => true,
    }
}

/// Index of the current request: the last user message that is not an
/// extension's continuation (0 if none). Shared with `review.rs` (#1402),
/// which hands that message, and nothing after it, to the reviewer.
pub(crate) fn request_start(messages: &[AgentMessage]) -> usize {
    let is_prompt = |m: &AgentMessage| match m {
        AgentMessage::Llm(Message::User { content, .. }) => !content.iter().any(
            |c| matches!(c, Content::Text { text } if text.starts_with(EXTENSION_MESSAGE_PREFIX)),
        ),
        _ => false,
    };
    messages.iter().rposition(is_prompt).unwrap_or(0)
}

/// Will the final check continue at this stop? Read by the review (#1402),
/// which runs only at a stop the final check lets through.
pub(crate) fn would_continue_now(stop: &StopContext<'_>) -> bool {
    should_check(
        stop.messages,
        stop.answer,
        stop.continues,
        time_left_now(),
        enabled_now(),
    )
}

/// Non-interactive (`-p` or piped: `main.rs` marks those single-shot) and
/// not turned off by [`DISABLE_ENV`].
fn enabled_now() -> bool {
    crate::prompt::interrupt::is_single_shot()
        && std::env::var(DISABLE_ENV).map_or(true, |v| v.is_empty())
}

/// The fraction of `--time-budget` left, if the flag was given.
fn time_left_now() -> Option<f64> {
    let budget = crate::time_budget::configured()?;
    let left = crate::time_budget::remaining()?;
    Some(left.as_secs_f64() / budget.as_secs_f64().max(f64::MIN_POSITIVE))
}

/// The `on_stop` hook. Its inputs are read at stop time, not at build time,
/// because `main.rs` marks a run single-shot after building the agent.
#[derive(Clone)]
pub(crate) struct FinalCheckHooks {
    enabled: fn() -> bool,
    time_left: fn() -> Option<f64>,
}

impl FinalCheckHooks {
    /// For `review.rs`'s ordering test: enabled or not, no time budget.
    #[cfg(test)]
    pub(crate) fn for_test(enabled: bool) -> Self {
        Self {
            enabled: if enabled { || true } else { || false },
            time_left: || None,
        }
    }

    pub(crate) fn new() -> Self {
        Self {
            enabled: enabled_now,
            time_left: time_left_now,
        }
    }
}

#[async_trait::async_trait]
impl RunHooks for FinalCheckHooks {
    async fn on_stop(&mut self, stop: &StopContext<'_>) -> StopDecision {
        if should_check(
            stop.messages,
            stop.answer,
            stop.continues,
            (self.time_left)(),
            (self.enabled)(),
        ) {
            StopDecision::Continue(FINAL_CHECK_TEXT.into())
        } else {
            StopDecision::Accept
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use yoagent::extension::ClonedHooks;
    use yoagent::provider::mock::{MockResponse, MockToolCall};
    use yoagent::provider::{MockProvider, ModelConfig};
    use yoagent::types::{AgentTool, ToolContext, ToolError, ToolResult};
    use yoagent::Agent;

    /// A tool that answers "ok" under whatever name the test gives it.
    struct Noop(&'static str);

    #[async_trait::async_trait]
    impl AgentTool for Noop {
        fn name(&self) -> &str {
            self.0
        }
        fn label(&self) -> &str {
            self.0
        }
        fn description(&self) -> &str {
            "test tool"
        }
        fn parameters_schema(&self) -> serde_json::Value {
            serde_json::json!({"type": "object", "properties": {}})
        }
        async fn execute(
            &self,
            _params: serde_json::Value,
            _ctx: ToolContext,
        ) -> Result<ToolResult, ToolError> {
            Ok(ToolResult {
                content: vec![Content::Text { text: "ok".into() }],
                details: serde_json::Value::Null,
            })
        }
    }

    fn call(name: &str) -> MockResponse {
        MockResponse::ToolCalls(vec![MockToolCall {
            name: name.into(),
            arguments: serde_json::json!({}),
            provider_metadata: None,
        }])
    }

    fn hooks(enabled: bool) -> FinalCheckHooks {
        FinalCheckHooks {
            enabled: if enabled { || true } else { || false },
            time_left: || None,
        }
    }

    /// Runs the script with the hook attached; returns the final history.
    async fn run(script: Vec<MockResponse>, enabled: bool) -> Vec<AgentMessage> {
        let mut agent = Agent::from_provider(MockProvider::new(script), ModelConfig::mock())
            .with_tools(vec![Box::new(Noop("bash")), Box::new(Noop("read_file"))])
            .with_extension(ClonedHooks::new(EXTENSION_NAME, hooks(enabled)));
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        agent.prompt_with_sender("do the thing", tx).await;
        agent.finish().await;
        agent.messages().to_vec()
    }

    fn user_texts(messages: &[AgentMessage]) -> Vec<String> {
        messages
            .iter()
            .filter_map(|m| match m {
                AgentMessage::Llm(Message::User { content, .. }) => Some(
                    content
                        .iter()
                        .filter_map(|c| match c {
                            Content::Text { text } => Some(text.clone()),
                            _ => None,
                        })
                        .collect::<String>(),
                ),
                _ => None,
            })
            .collect()
    }

    fn assistant_count(messages: &[AgentMessage]) -> usize {
        messages
            .iter()
            .filter(|m| matches!(m, AgentMessage::Llm(Message::Assistant { .. })))
            .count()
    }

    fn continuations(messages: &[AgentMessage]) -> usize {
        user_texts(messages)
            .iter()
            .filter(|t| t.contains(FINAL_CHECK_TEXT))
            .count()
    }

    #[tokio::test]
    async fn work_then_done_gets_exactly_one_pass() {
        let script = vec![
            call("bash"),
            MockResponse::Text("Done, verified.".into()),
            MockResponse::Text("Checked against the request: all of it.".into()),
            MockResponse::Text("never reached".into()),
        ];
        let messages = run(script, true).await;
        assert_eq!(continuations(&messages), 1, "{:?}", user_texts(&messages));
        // tool call, "Done, verified.", and the one extra turn.
        assert_eq!(assistant_count(&messages), 3);
        let last = messages.last().unwrap();
        assert!(
            matches!(last, AgentMessage::Llm(Message::Assistant { content, .. })
                if content.iter().any(|c| matches!(c, Content::Text { text } if text.starts_with("Checked against"))))
        );
    }

    #[tokio::test]
    async fn the_same_run_without_the_flag_gets_no_pass() {
        let script = vec![
            call("bash"),
            MockResponse::Text("Done, verified.".into()),
            MockResponse::Text("never reached".into()),
        ];
        let messages = run(script, false).await;
        assert_eq!(continuations(&messages), 0);
        assert_eq!(assistant_count(&messages), 2);
    }

    #[tokio::test]
    async fn a_text_only_answer_gets_no_pass() {
        let script = vec![
            MockResponse::Text("The answer is 4.".into()),
            MockResponse::Text("never reached".into()),
        ];
        let messages = run(script, true).await;
        assert_eq!(continuations(&messages), 0);
        assert_eq!(assistant_count(&messages), 1);
    }

    #[tokio::test]
    async fn read_only_work_gets_no_pass() {
        let script = vec![
            call("read_file"),
            MockResponse::Text("It says hello.".into()),
            MockResponse::Text("never reached".into()),
        ];
        let messages = run(script, true).await;
        assert_eq!(continuations(&messages), 0);
        assert_eq!(assistant_count(&messages), 2);
    }

    fn worked_history() -> Vec<AgentMessage> {
        vec![
            AgentMessage::Llm(Message::user("do the thing")),
            AgentMessage::Llm(Message::assistant(
                vec![Content::tool_call("c1", "edit_file", serde_json::json!({}))],
                StopReason::ToolUse,
                "mock",
                "mock",
                Default::default(),
            )),
        ]
    }

    fn answer(stop_reason: StopReason) -> Message {
        Message::assistant(
            vec![Content::Text {
                text: "Done.".into(),
            }],
            stop_reason,
            "mock",
            "mock",
            Default::default(),
        )
    }

    /// A request whose assistant turns made exactly these tool calls.
    fn history_with(calls: &[(&str, serde_json::Value)]) -> Vec<AgentMessage> {
        let content = calls
            .iter()
            .enumerate()
            .map(|(i, (name, args))| Content::tool_call(format!("c{i}"), *name, args.clone()))
            .collect();
        vec![
            AgentMessage::Llm(Message::user("do the thing")),
            AgentMessage::Llm(Message::assistant(
                content,
                StopReason::ToolUse,
                "mock",
                "mock",
                Default::default(),
            )),
        ]
    }

    fn bash(cmd: &str) -> (&'static str, serde_json::Value) {
        ("bash", serde_json::json!({ "command": cmd }))
    }

    /// Day 305: a run whose only tool work was a read-only shell command
    /// (`git status`, `ls`, `cat`) only read, so it gets no final check.
    #[test]
    fn read_only_bash_is_not_work() {
        for cmd in ["git status", "ls -la", "cat README.md", "grep -n x src"] {
            assert!(!did_real_work(&history_with(&[bash(cmd)])), "{cmd}");
        }
    }

    /// Anything the read guard would refuse is work.
    #[test]
    fn writing_bash_is_work() {
        for cmd in ["echo x > f", "rm f", "cargo build", "touch f && ls"] {
            assert!(did_real_work(&history_with(&[bash(cmd)])), "{cmd}");
        }
    }

    /// Fail toward checking: a bash call whose command cannot be read is work.
    #[test]
    fn unreadable_bash_arguments_count_as_work() {
        let rows = [
            serde_json::json!({}),
            serde_json::json!({ "command": 7 }),
            serde_json::json!("git status"),
            serde_json::Value::Null,
        ];
        for args in rows {
            assert!(
                did_real_work(&history_with(&[("bash", args.clone())])),
                "{args}"
            );
        }
    }

    #[test]
    fn writing_tools_and_mixed_runs_are_still_work() {
        for name in ["write_file", "edit_file", "rename_symbol"] {
            assert!(
                did_real_work(&history_with(&[(name, serde_json::json!({}))])),
                "{name}"
            );
        }
        let mixed = [bash("git status"), ("edit_file", serde_json::json!({}))];
        assert!(did_real_work(&history_with(&mixed)));
        // read_file alone stays reading.
        assert!(!did_real_work(&history_with(&[(
            "read_file",
            serde_json::json!({})
        )])));
    }

    /// The Day-305 self-test specimen (#1444). Superseded claim, recorded
    /// rather than erased: until Day 305 (11:03) `sleep` was missing from the
    /// read guard's list, so this asserted the specimen *was* work and the run
    /// got a checklist. `sleep`, `true` and `:` are now on the allowlist, so a
    /// look-and-pause run is not checked; a pause beside a write still is.
    #[test]
    fn the_self_test_specimen_verdict() {
        for cmd in [
            "echo hi; sleep 2",
            "time (echo hi; sleep 2)",
            "sleep 2",
            "true",
            ":",
        ] {
            assert!(!did_real_work(&history_with(&[bash(cmd)])), "{cmd}");
        }
        for cmd in [
            "sleep 2; rm f",
            "sleep 2 > f",
            "true && touch f",
            "time (touch f)",
        ] {
            assert!(did_real_work(&history_with(&[bash(cmd)])), "{cmd}");
        }
    }

    /// (enabled, stop reason, continues, time left, want, row name)
    type Row = (bool, StopReason, usize, Option<f64>, bool, &'static str);

    #[test]
    fn should_check_table() {
        let h = worked_history();
        let stop = answer(StopReason::Stop);
        let rows: &[Row] = &[
            (true, StopReason::Stop, 0, None, true, "worked, no budget"),
            (
                false,
                StopReason::Stop,
                0,
                None,
                false,
                "interactive / disabled",
            ),
            (
                true,
                StopReason::Length,
                0,
                None,
                false,
                "cut at output limit",
            ),
            (
                true,
                StopReason::Stop,
                1,
                None,
                false,
                "already continued once",
            ),
            (
                true,
                StopReason::Stop,
                0,
                Some(0.05),
                false,
                "95% of budget spent",
            ),
            (
                true,
                StopReason::Stop,
                0,
                Some(0.10),
                false,
                "exactly 90% spent",
            ),
            (true, StopReason::Stop, 0, Some(0.50), true, "50% spent"),
        ];
        for (enabled, reason, continues, left, want, row) in rows {
            let a = answer(reason.clone());
            assert_eq!(
                should_check(&h, &a, *continues, *left, *enabled),
                *want,
                "row: {row}"
            );
        }
        // Work in an earlier request (a --continue'd session) does not count.
        let mut resumed = h.clone();
        resumed.push(AgentMessage::Llm(Message::user("what does it say?")));
        assert!(!should_check(&resumed, &stop, 0, None, true));
        // ...but the extension's own message does not start a new request.
        let mut continued = h.clone();
        continued.push(AgentMessage::Llm(Message::user(format!(
            "{EXTENSION_MESSAGE_PREFIX}other] go on"
        ))));
        assert!(should_check(&continued, &stop, 0, None, true));
    }

    /// #1430: a port or wrap of given material removes the steps it added,
    /// and an undetermined choice takes the option adding nothing and says so.
    #[test]
    fn the_text_removes_added_steps_by_default() {
        let t = FINAL_CHECK_TEXT;
        assert!(t.contains("run, port, wrap or convert"), "{t}");
        assert!(t.contains("the specification"), "{t}");
        assert!(
            t.contains(
                "neither the request nor the given files contain, and remove it from the work"
            ),
            "{t}"
        );
        assert!(
            t.contains("naming a step in the final message does not make it part of the work"),
            "{t}"
        );
        assert!(t.contains("\"for robustness\""), "{t}");
        assert!(t.contains("data you fetched or made yourself"), "{t}");
        assert!(
            t.contains("Keep an addition only if the request asks for it"),
            "{t}"
        );
        assert!(t.contains("\"added by me\""), "{t}");
        assert!(t.contains("keep the option that adds nothing"), "{t}");
        assert!(t.contains("what you left out and why"), "{t}");
        assert!(t.contains("not as a checked requirement"), "{t}");
    }

    /// #1430, Day 305: the Day-302 text offered "remove it or name it" as
    /// equal exits, and the board model took the naming one (the step stayed
    /// in the tool). The old phrase must not come back.
    #[test]
    fn the_text_no_longer_offers_naming_as_an_equal_exit() {
        let t = FINAL_CHECK_TEXT;
        assert!(!t.contains("remove it or name it"), "{t}");
        assert!(!t.contains("or name it in the final message"), "{t}");
    }

    /// #1429 candidate (4): the final check itself must not send the model
    /// back to rerun a slow command it already has the result of.
    #[test]
    fn the_text_does_not_ask_for_slow_reruns() {
        let t = FINAL_CHECK_TEXT;
        assert!(t.contains("Do not rerun a slow command"), "{t}");
        assert!(t.contains("already in the conversation"), "{t}");
        assert!(t.contains("how long the command took"), "{t}");
    }

    #[test]
    fn the_text_pins_both_done_when_clauses_and_names_no_task() {
        assert!(FINAL_CHECK_TEXT.contains("re-read the original request"));
        assert!(FINAL_CHECK_TEXT.contains("not checked"));
        assert!(FINAL_CHECK_TEXT.contains("request's own method"));
        let lower = FINAL_CHECK_TEXT.to_lowercase();
        for word in [
            "bench",
            "terminal",
            "arena",
            "chess",
            "cargo",
            "rust",
            "test",
            // #1430's specimen (a ported classifier that gained an input step):
            "image",
            "pixel",
            "normaliz",
            "preprocess",
            "accuracy",
            "model",
            "weights",
            // #1430's Day-305 rerun (what one attempt added "for robustness"):
            "alpha",
            "luma",
            "bilinear",
            "resiz",
            // #1429's specimen (seed sweeps on a slow evaluation script):
            "seed",
            "evaluat",
        ] {
            assert!(!lower.contains(word), "generic text names {word:?}");
        }
    }
}
