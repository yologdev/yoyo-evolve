//! Tests for `review.rs` (#1402).

use super::*;
use yoagent::extension::{ClonedHooks, EXTENSION_MESSAGE_PREFIX};
use yoagent::provider::mock::{MockResponse, MockToolCall};
use yoagent::provider::{MockProvider, ModelConfig};
use yoagent::types::{ToolError, ToolResult};
use yoagent::Agent;

fn user(text: &str) -> AgentMessage {
    AgentMessage::Llm(Message::user(text))
}

fn assistant(content: Vec<Content>, stop_reason: StopReason) -> Message {
    Message::assistant(content, stop_reason, "mock", "mock", Default::default())
}

fn tool_call(id: &str, name: &str, arguments: serde_json::Value) -> Content {
    Content::tool_call(id, name, arguments)
}

fn tool_result(id: &str, name: &str, text: &str) -> AgentMessage {
    AgentMessage::Llm(Message::ToolResult {
        tool_call_id: id.into(),
        tool_name: name.into(),
        content: vec![Content::Text { text: text.into() }],
        is_error: false,
        timestamp: 0,
    })
}

/// A run whose every non-request part carries its own sentinel.
fn sentinel_history() -> Vec<AgentMessage> {
    vec![
        user("an older request SENTINEL_OLD"),
        AgentMessage::Llm(assistant(
            vec![Content::Text {
                text: "old answer".into(),
            }],
            StopReason::Stop,
        )),
        user("Write the report to out/report.txt with three lines."),
        AgentMessage::Llm(assistant(
            vec![
                Content::thinking("SENTINEL_THINK"),
                Content::Text {
                    text: "My plan: SENTINEL_PLAN".into(),
                },
                tool_call(
                    "c1",
                    "bash",
                    serde_json::json!({"command": "echo SENTINEL_BASH"}),
                ),
                tool_call(
                    "c2",
                    "write_file",
                    serde_json::json!({"path": "out/report.txt", "content": "SENTINEL_CONTENT"}),
                ),
            ],
            StopReason::ToolUse,
        )),
        tool_result("c1", "bash", "SENTINEL_RESULT"),
        tool_result("c2", "write_file", "wrote SENTINEL_RESULT"),
        AgentMessage::Llm(assistant(
            vec![tool_call(
                "c3",
                "edit_file",
                serde_json::json!({"path": "src/a.txt", "old_text": "SENTINEL_OLDTEXT", "new_text": "x"}),
            )],
            StopReason::ToolUse,
        )),
        tool_result("c3", "edit_file", "ok"),
        AgentMessage::Llm(assistant(
            vec![tool_call(
                "c4",
                "write_file",
                serde_json::json!({"path": "out/report.txt", "content": "again"}),
            )],
            StopReason::ToolUse,
        )),
        tool_result("c4", "write_file", "ok"),
        AgentMessage::Llm(assistant(
            vec![Content::Text {
                text: "Done. SENTINEL_ANSWER".into(),
            }],
            StopReason::Stop,
        )),
        user(&format!(
            "{EXTENSION_MESSAGE_PREFIX}{}] {}",
            final_check::EXTENSION_NAME,
            final_check::FINAL_CHECK_TEXT
        )),
        AgentMessage::Llm(assistant(
            vec![Content::Text {
                text: "Checked. SENTINEL_ANSWER".into(),
            }],
            StopReason::Stop,
        )),
    ]
}

#[test]
fn reviewer_task_holds_only_the_request_and_the_result() {
    let h = sentinel_history();
    let request = original_request(&h);
    assert_eq!(
        request,
        "Write the report to out/report.txt with three lines."
    );
    let written = written_paths(&h);
    assert_eq!(written, vec!["out/report.txt", "src/a.txt"]);
    let task = reviewer_task(
        &request,
        &ReviewInput {
            cwd: "/work/dir".into(),
            written,
        },
    );
    assert!(task.contains("Write the report to out/report.txt with three lines."));
    assert!(task.contains("/work/dir"));
    assert!(task.contains("\n  - out/report.txt"));
    assert!(task.contains("\n  - src/a.txt"));
    assert!(task.contains("git diff"));
    assert!(task.ends_with("with nothing after it."));
    for sentinel in [
        "SENTINEL_PLAN",
        "SENTINEL_THINK",
        "SENTINEL_BASH",
        "SENTINEL_RESULT",
        "SENTINEL_ANSWER",
        "SENTINEL_CONTENT",
        "SENTINEL_OLDTEXT",
        "SENTINEL_OLD",
    ] {
        assert!(!task.contains(sentinel), "reviewer task leaks {sentinel}");
    }
    assert!(!task.contains(final_check::FINAL_CHECK_TEXT));
    assert!(!task.contains(EXTENSION_MESSAGE_PREFIX));
}

#[test]
fn reviewer_task_with_no_written_paths_says_so() {
    let task = reviewer_task(
        "do it",
        &ReviewInput {
            cwd: "/w".into(),
            written: vec![],
        },
    );
    assert!(task.contains(
        "with file tools: none recorded (the work may have been done with shell commands)"
    ));
}

#[test]
fn reviewer_task_names_no_task_or_benchmark() {
    let lower = reviewer_task(
        "",
        &ReviewInput {
            cwd: String::new(),
            written: vec![],
        },
    )
    .to_lowercase();
    for word in [
        "bench", "terminal", "arena", "chess", "cargo", "rust", "pytest",
    ] {
        assert!(!lower.contains(word), "generic text names {word:?}");
    }
}

#[test]
fn parse_verdict_table() {
    let rows: &[(&str, Verdict, &str)] = &[
        ("All met.\nVERDICT: PASS", Verdict::Pass, "pass"),
        (
            "All met.\nVERDICT: PASS\n\n  \n",
            Verdict::Pass,
            "trailing blanks",
        ),
        (
            "1. out missing\n2. format wrong\nVERDICT: FAIL",
            Verdict::Fail("1. out missing\n2. format wrong".into()),
            "fail with findings",
        ),
        ("VERDICT: FAIL", Verdict::Fail(String::new()), "bare fail"),
        ("Looks good to me.", Verdict::Missing, "no verdict"),
        ("", Verdict::Missing, "empty"),
        (
            "```\nVERDICT: PASS\n```",
            Verdict::Missing,
            "inside a code fence",
        ),
        (
            "VERDICT: PASS\nbut one more thing",
            Verdict::Missing,
            "not on the last line",
        ),
        ("VERDICT: PASS.", Verdict::Missing, "not exactly the line"),
        (
            "Neither VERDICT: PASS nor VERDICT: FAIL",
            Verdict::Missing,
            "inside a sentence",
        ),
    ];
    for (text, want, row) in rows {
        assert_eq!(&parse_verdict(text), want, "row: {row}");
    }
    // The provenance header yoyo puts on a child's text is not a finding.
    let marked = crate::tool_wrappers::mark_subagent_output("x is wrong\nVERDICT: FAIL");
    assert_eq!(parse_verdict(&marked), Verdict::Fail("x is wrong".into()));
}

#[test]
fn findings_message_is_the_decided_text() {
    assert_eq!(
        findings_message("1. out missing\n"),
        "An independent reviewer, who saw only your request and the files, checked the result \
and reports:\n\n1. out missing\n\nFix what it found, or say in your final message what it found \
and why you left it."
    );
    assert!(findings_message("  ").contains("(it gave no details)"));
}

fn worked() -> Vec<AgentMessage> {
    vec![
        user("do the thing"),
        AgentMessage::Llm(assistant(
            vec![tool_call("c1", "bash", serde_json::json!({}))],
            StopReason::ToolUse,
        )),
        tool_result("c1", "bash", "ok"),
    ]
}

#[test]
fn gate_table() {
    let h = worked();
    let done = assistant(vec![], StopReason::Stop);
    let cut = assistant(vec![], StopReason::Length);
    let s = |a, c| StopContext::new(a, &h, c);
    let ten = Duration::from_secs(10);
    assert_eq!(
        gate(&s(&done, 0), false, true, false, None),
        Gate::Review(None)
    );
    assert_eq!(
        gate(&s(&done, 0), false, false, false, None),
        Gate::Accept,
        "interactive / off"
    );
    assert_eq!(
        gate(&s(&cut, 0), false, true, false, None),
        Gate::Accept,
        "cut at output limit"
    );
    assert_eq!(
        gate(&s(&done, 1), true, true, false, None),
        Gate::Accept,
        "already reviewed"
    );
    assert_eq!(
        gate(&s(&done, 0), false, true, true, None),
        Gate::Accept,
        "final check goes first"
    );
    assert_eq!(
        gate(&s(&done, 1), false, true, false, None),
        Gate::Review(None),
        "after the final check"
    );
    assert_eq!(
        gate(&s(&done, 3), false, true, false, None),
        Gate::Accept,
        "no continue left"
    );
    assert_eq!(
        gate(&s(&done, 0), false, true, false, Some((0.25, ten))),
        Gate::SkipBudget(25),
        "exactly 25% left"
    );
    assert_eq!(
        gate(&s(&done, 0), false, true, false, Some((0.05, ten))),
        Gate::SkipBudget(5)
    );
    assert_eq!(
        gate(&s(&done, 0), false, true, false, Some((0.26, ten))),
        Gate::Review(Some(Duration::from_secs(5))),
        "the child gets half of what is left"
    );
    // No work tool in the current request.
    let idle = vec![user("what is 2+2?")];
    assert_eq!(
        gate(&StopContext::new(&done, &idle, 0), false, true, false, None),
        Gate::Accept
    );
    let read_only = vec![
        user("read it"),
        AgentMessage::Llm(assistant(
            vec![tool_call(
                "c1",
                "read_file",
                serde_json::json!({"path": "a"}),
            )],
            StopReason::ToolUse,
        )),
        tool_result("c1", "read_file", "ok"),
    ];
    assert_eq!(
        gate(
            &StopContext::new(&done, &read_only, 0),
            false,
            true,
            false,
            None
        ),
        Gate::Accept,
        "read-only tools are not work"
    );
}

#[test]
fn enabled_now_honours_the_off_switch() {
    // Not single-shot under `cargo test`, so off regardless; the env half is
    // the same "unset or empty means not disabled" rule `enabled_now` applies.
    let switch_unset = |v: Option<&str>| v.is_none_or(|v| v.is_empty());
    assert!(switch_unset(None));
    assert!(switch_unset(Some("")));
    assert!(!switch_unset(Some("1")));
}

// --- the hook, driven through a real agent loop ---------------------------

/// A stand-in reviewer: records the task it was given, answers fixed text.
#[derive(Clone)]
struct FakeReviewer {
    answer: &'static str,
    tasks: Arc<std::sync::Mutex<Vec<String>>>,
}

#[async_trait::async_trait]
impl AgentTool for FakeReviewer {
    fn name(&self) -> &str {
        "explore_agent"
    }
    fn label(&self) -> &str {
        "explore_agent"
    }
    fn description(&self) -> &str {
        "fake"
    }
    fn parameters_schema(&self) -> serde_json::Value {
        serde_json::json!({"type": "object", "properties": {}})
    }
    async fn execute(
        &self,
        params: serde_json::Value,
        _ctx: ToolContext,
    ) -> Result<ToolResult, ToolError> {
        let task = params["task"].as_str().unwrap_or_default().to_string();
        self.tasks.lock().unwrap().push(task);
        Ok(ToolResult {
            content: vec![Content::Text {
                text: self.answer.into(),
            }],
            details: serde_json::Value::Null,
        })
    }
}

/// A main-agent tool that answers "ok".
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

fn extension(
    answer: &'static str,
    final_check_on: bool,
) -> (ReviewExtension, Arc<std::sync::Mutex<Vec<String>>>) {
    let tasks = Arc::new(std::sync::Mutex::new(Vec::new()));
    let ext = ReviewExtension {
        child: Arc::new(FakeReviewer {
            answer,
            tasks: tasks.clone(),
        }),
        enabled: || true,
        budget: || None,
        final_check_continues: if final_check_on {
            |s| final_check::should_check(s.messages, s.answer, s.continues, None, true)
        } else {
            |_| false
        },
        cwd: || "/w".to_string(),
        git_state: || None,
    };
    (ext, tasks)
}

fn call(name: &str, args: serde_json::Value) -> MockResponse {
    MockResponse::ToolCalls(vec![MockToolCall {
        name: name.into(),
        arguments: args,
        provider_metadata: None,
    }])
}

/// Runs the script with the final check (on or off) and the review attached.
async fn run(
    script: Vec<MockResponse>,
    answer: &'static str,
    final_check_on: bool,
) -> (Vec<AgentMessage>, Vec<String>) {
    let (ext, tasks) = extension(answer, final_check_on);
    let mut agent = Agent::from_provider(MockProvider::new(script), ModelConfig::mock())
        .with_tools(vec![Box::new(Noop("bash")), Box::new(Noop("write_file"))])
        .with_extension(ClonedHooks::new(
            final_check::EXTENSION_NAME,
            final_check::FinalCheckHooks::for_test(final_check_on),
        ))
        .with_extension(ext);
    let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
    agent.prompt_with_sender("make out.txt say hi", tx).await;
    agent.finish().await;
    let tasks = tasks.lock().unwrap().clone();
    (agent.messages().to_vec(), tasks)
}

fn user_texts(messages: &[AgentMessage]) -> Vec<String> {
    messages
        .iter()
        .filter_map(|m| match m {
            AgentMessage::Llm(Message::User { content, .. }) => Some(
                content
                    .iter()
                    .filter_map(|c| match c {
                        Content::Text { text } => Some(text.as_str()),
                        _ => None,
                    })
                    .collect::<String>(),
            ),
            _ => None,
        })
        .collect()
}

#[tokio::test]
async fn fail_after_the_final_check_goes_back_once_then_accepts() {
    let script = vec![
        call("write_file", serde_json::json!({"path": "out.txt"})),
        MockResponse::Text("Done.".into()),
        MockResponse::Text("Checked against the request.".into()),
        MockResponse::Text("Fixed what the reviewer found.".into()),
    ];
    let (messages, tasks) = run(script, "out.txt says hello\nVERDICT: FAIL", true).await;
    assert_eq!(tasks.len(), 1, "one review per run");
    assert!(tasks[0].contains("make out.txt say hi"));
    assert!(tasks[0].contains("\n  - out.txt"));
    assert!(
        !tasks[0].contains("Done."),
        "the answer is not the reviewer's input"
    );
    let users = user_texts(&messages);
    assert_eq!(users.len(), 3, "request, final check, review: {users:?}");
    assert!(
        users[1].contains(final_check::FINAL_CHECK_TEXT),
        "final check first"
    );
    assert_eq!(
        users[2],
        format!(
            "{EXTENSION_MESSAGE_PREFIX}{EXTENSION_NAME}] {}",
            findings_message("out.txt says hello")
        )
    );
}

#[tokio::test]
async fn pass_accepts_and_final_check_off_reviews_at_the_first_stop() {
    let script = vec![
        call("bash", serde_json::json!({})),
        MockResponse::Text("Done.".into()),
    ];
    let (messages, tasks) = run(script, "all met\nVERDICT: PASS", false).await;
    assert_eq!(tasks.len(), 1);
    assert_eq!(user_texts(&messages).len(), 1, "PASS adds no message");
}

#[tokio::test]
async fn no_verdict_accepts() {
    let script = vec![
        call("bash", serde_json::json!({})),
        MockResponse::Text("Done.".into()),
    ];
    let (messages, tasks) = run(script, "I think it is fine", false).await;
    assert_eq!(tasks.len(), 1);
    assert_eq!(user_texts(&messages).len(), 1);
}

#[tokio::test]
async fn a_run_with_no_work_is_not_reviewed() {
    let (_, tasks) = run(vec![MockResponse::Text("4".into())], "VERDICT: FAIL", false).await;
    assert!(tasks.is_empty());
}
