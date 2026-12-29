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

/// #1412: off unless asked; `YOYO_NO_REVIEW` wins over `YOYO_REVIEW`.
/// #1414: `--review` / `review = true` (the `asked` bit) is a third way on,
/// and `YOYO_NO_REVIEW` beats it too.
#[test]
fn the_review_is_opt_in_and_the_off_switch_wins() {
    let rows: &[(bool, Option<&str>, Option<&str>, bool)] = &[
        (false, None, None, false),
        (false, Some(""), None, false),
        (false, Some("0"), None, false),
        (false, Some("false"), None, false),
        (false, Some("no"), None, false),
        (false, Some("1"), None, true),
        (false, Some("true"), None, true),
        (false, Some(" YES "), None, true),
        (false, Some("TRUE"), Some(""), true),
        (false, Some("1"), Some("1"), false),
        (false, None, Some("1"), false),
        // The flag or config key alone turns it on.
        (true, None, None, true),
        (true, Some(""), Some(""), true),
        // A falsy YOYO_REVIEW does not turn off what the flag asked for.
        (true, Some("0"), None, true),
        // Both ways on: still on.
        (true, Some("1"), None, true),
        // The off switch beats the flag, alone and with the env var.
        (true, None, Some("1"), false),
        (true, Some("yes"), Some("1"), false),
    ];
    for &(asked, enable, disable, want) in rows {
        assert_eq!(
            switched_on(asked, enable, disable),
            want,
            "{asked} {enable:?} {disable:?}"
        );
    }
}

/// The child's limits keep the turn and token caps when the bound is added.
#[test]
fn child_limits_carry_the_bound_and_the_caps() {
    let l = child_limits(REVIEWER_MAX_TURNS, Duration::from_secs(7));
    assert_eq!(l.max_turns, REVIEWER_MAX_TURNS);
    assert_eq!(l.max_total_tokens, 1_000_000);
    assert_eq!(l.max_duration, Duration::from_secs(7));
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
    let fake = FakeReviewer {
        answer,
        tasks: tasks.clone(),
    };
    let ext = ReviewExtension {
        child: Arc::new(move |_| Arc::new(fake.clone()) as Arc<dyn AgentTool>),
        grace: BACKSTOP_GRACE,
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

// --- the real child path (#1402: 3 of 25 owner runs had no verdict) -------

/// An `AgentConfig` with nothing configured, for dressing the real child.
fn child_config() -> crate::agent_builder::AgentConfig {
    crate::agent_builder::AgentConfig {
        model: "mock".to_string(),
        api_key: "test-key".to_string(),
        provider: "mock".to_string(),
        base_url: None,
        skills: yoagent::skills::SkillSet::empty(),
        system_prompt: "Test prompt.".to_string(),
        thinking: yoagent::ThinkingLevel::Off,
        max_tokens: None,
        temperature: None,
        max_turns: None,
        auto_approve: true,
        auto_commit: false,
        permissions: crate::cli::PermissionConfig::default(),
        dir_restrictions: crate::cli::DirectoryRestrictions::default(),
        context_strategy: crate::cli::ContextStrategy::default(),
        context_window: None,
        shell_hooks: vec![],
        fallback_provider: None,
        fallback_model: None,
        auto_watch: false,
        allowed_tools: vec![],
        disallowed_tools: vec![],
        no_tools: false,
        lite: false,
        bash_cwd: None,
        appended_prompt: None,
    }
}

/// The mock's answer, with each tool-calling turn also carrying this text
/// in front of its calls (MockProvider has no text-plus-call response).
struct Narrating {
    inner: MockProvider,
    say: Option<&'static str>,
}

#[async_trait::async_trait]
impl yoagent::provider::StreamProvider for Narrating {
    async fn stream(
        &self,
        config: yoagent::provider::StreamConfig,
        tx: tokio::sync::mpsc::UnboundedSender<yoagent::provider::StreamEvent>,
        cancel: tokio_util::sync::CancellationToken,
    ) -> Result<Message, yoagent::provider::ProviderError> {
        let mut message = self.inner.stream(config, tx, cancel).await?;
        if let (
            Some(say),
            Message::Assistant {
                content,
                stop_reason: StopReason::ToolUse,
                ..
            },
        ) = (self.say, &mut message)
        {
            content.insert(0, Content::Text { text: say.into() });
        }
        Ok(message)
    }
}

/// `checks` tool-calling turns (each a different command, so loop detection
/// stays out of it), then the reviewer's final message ending on a verdict.
fn reviewer_script(checks: usize) -> Vec<MockResponse> {
    let mut script: Vec<MockResponse> = (0..checks)
        .map(|i| {
            call(
                "bash",
                serde_json::json!({ "command": format!("check {i}") }),
            )
        })
        .collect();
    script.push(MockResponse::Text(
        "1. out.txt says hi: ran cat, saw hi\nVERDICT: PASS".into(),
    ));
    script
}

/// The reviewer's child as production builds it: `tools::dress_sub_agent`
/// with `REVIEW_AGENT_FLAVOR` (the turn cap under test), inside the two
/// wrappers `dispatch_tool_with_fallback` puts around it. Only the provider
/// is the mock's. `cap` overrides the flavor's turn cap for the control row.
async fn run_real_child(
    checks: usize,
    say: Option<&'static str>,
    cap: Option<usize>,
) -> yoagent::types::ToolResult {
    let mut flavor = crate::tools::REVIEW_AGENT_FLAVOR;
    if let Some(cap) = cap {
        flavor.max_turns = cap;
    }
    let provider = Narrating {
        inner: MockProvider::new(reviewer_script(checks)),
        say,
    };
    let child = crate::tools::dress_sub_agent(
        yoagent::SubAgentTool::from_provider(flavor.name, Arc::new(provider), ModelConfig::mock()),
        &child_config(),
        "mock",
        "mock",
        vec![Arc::new(Noop("bash")) as Arc<dyn AgentTool>],
        &yoagent::SharedState::new(),
        &flavor,
    )
    .with_api_key("test-key");
    let child = crate::tool_wrappers::SubAgentOutputMarkerTool::new(Box::new(
        crate::tool_wrappers::DiagnosticSubAgentTool::new(Box::new(child), "mock"),
    ));
    let task = reviewer_task(
        "make out.txt say hi",
        &ReviewInput {
            cwd: "/w".into(),
            written: vec!["out.txt".into()],
        },
    );
    child
        .execute(
            serde_json::json!({ "task": task }),
            ToolContext::new("review-1", "explore_agent"),
        )
        .await
        .expect("the child run itself succeeds")
}

/// Rate limited (Retry-After 1 ms) `limited` times, then the mock's text.
struct RateLimitedFirst {
    limited: usize,
    calls: Arc<std::sync::atomic::AtomicUsize>,
    inner: MockProvider,
}

#[async_trait::async_trait]
impl yoagent::provider::StreamProvider for RateLimitedFirst {
    async fn stream(
        &self,
        config: yoagent::provider::StreamConfig,
        tx: tokio::sync::mpsc::UnboundedSender<yoagent::provider::StreamEvent>,
        cancel: tokio_util::sync::CancellationToken,
    ) -> Result<Message, yoagent::provider::ProviderError> {
        let n = self.calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        if n < self.limited {
            return Err(yoagent::provider::ProviderError::RateLimited {
                retry_after_ms: Some(1),
            });
        }
        self.inner.stream(config, tx, cancel).await
    }
}

/// #1377: the window is per agent in yoagent, so a child gets it only if
/// `dress_sub_agent` sets it. Five 429s in a row outlast yoagent's
/// `max_retries` (3) and fit the default 300 s window. Near-miss in the
/// same test: the undressed child gives up after 1 + 3 calls.
#[tokio::test]
async fn a_dressed_child_waits_out_rate_limits_in_the_window() {
    let run = |dressed: bool| async move {
        let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let provider = RateLimitedFirst {
            limited: 5,
            calls: Arc::clone(&calls),
            inner: MockProvider::new(vec![MockResponse::Text("pong".into())]),
        };
        let flavor = crate::tools::REVIEW_AGENT_FLAVOR;
        let tool = yoagent::SubAgentTool::from_provider(
            flavor.name,
            Arc::new(provider),
            ModelConfig::mock(),
        );
        let tool = if dressed {
            crate::tools::dress_sub_agent(
                tool,
                &child_config(),
                "mock",
                "mock",
                vec![],
                &yoagent::SharedState::new(),
                &flavor,
            )
        } else {
            tool
        }
        .with_api_key("test-key");
        let out = tool
            .execute(
                serde_json::json!({ "task": "say pong" }),
                ToolContext::new("rl-1", flavor.name),
            )
            .await;
        (calls.load(std::sync::atomic::Ordering::SeqCst), out)
    };
    if crate::agent_builder::transient_5xx::rate_limit_window().is_none() {
        return; // the caller's shell turned the window off: nothing to test
    }
    let (calls, out) = run(true).await;
    assert_eq!(calls, 6, "five 429s, then the answer: {out:?}");
    assert!(
        out.as_ref().is_ok_and(|r| result_text(r).contains("pong")),
        "{out:?}"
    );
    let (calls, _) = run(false).await;
    assert_eq!(calls, 4, "without the window: yoagent's 1 + 3 retries");
}

fn child_turns(result: &yoagent::types::ToolResult) -> Option<u32> {
    yoagent::SessionStats::from_sub_agent_result(result).map(|s| s.turns)
}

/// The mechanism, reproduced through the real child: a reviewer still
/// checking at its turn cap returns its last text plus yoagent's
/// `[Agent stopped: …]` line, and the verdict reader sees no verdict. 30
/// checks overran the old explore cap of 25, in both shapes: tool-only
/// turns, and turns that narrate before each call.
#[tokio::test]
async fn a_reviewer_stopped_by_the_old_cap_has_no_verdict() {
    for say in [None, Some("Checking the next requirement.")] {
        let result = run_real_child(30, say, Some(crate::tools::SUB_AGENT_MAX_TURNS)).await;
        let text = result_text(&result);
        assert_eq!(parse_verdict(&text), Verdict::Missing, "{say:?}: {text}");
        let last = text.lines().rfind(|l| !l.trim().is_empty()).unwrap();
        assert!(
            last.starts_with(yoagent::agent_loop::AGENT_STOPPED_PREFIX),
            "{say:?}: the last line is the stop marker: {last}"
        );
        assert_eq!(child_turns(&result), Some(25), "{say:?}");
    }
}

/// The fix: the reviewer child's own cap (40, the owner's measured by-hand
/// setting) lets the same 30-check review reach its verdict.
#[tokio::test]
async fn the_reviewer_cap_lets_a_30_check_review_reach_its_verdict() {
    assert_eq!(
        crate::tools::REVIEW_AGENT_FLAVOR.max_turns,
        REVIEWER_MAX_TURNS
    );
    for say in [None, Some("Checking the next requirement.")] {
        let result = run_real_child(30, say, None).await;
        let text = result_text(&result);
        assert_eq!(parse_verdict(&text), Verdict::Pass, "{say:?}: {text}");
        assert_eq!(child_turns(&result), Some(31), "{say:?}");
    }
}

/// Past even the new cap, the verdict is still missing, and the note now
/// says why: the stop marker, the turn count and the last lines.
#[tokio::test]
async fn past_the_new_cap_the_note_carries_the_diagnosis() {
    let result = run_real_child(50, Some("Checking requirement 7 of 9."), None).await;
    let text = result_text(&result);
    assert_eq!(parse_verdict(&text), Verdict::Missing);
    let note = missing_verdict_note(&text, child_turns(&result));
    assert!(
        note.starts_with("review gave no verdict; the answer stands unreviewed"),
        "{note}"
    );
    assert!(
        note.contains(&format!(
            "reviewer stop: {} Max turns reached ({REVIEWER_MAX_TURNS}/{REVIEWER_MAX_TURNS})]",
            yoagent::agent_loop::AGENT_STOPPED_PREFIX
        )),
        "{note}"
    );
    assert!(
        note.contains(&format!(
            "reviewer turns: {REVIEWER_MAX_TURNS} (cap {REVIEWER_MAX_TURNS})"
        )),
        "{note}"
    );
    assert!(
        note.contains("\n    | Checking requirement 7 of 9."),
        "{note}"
    );
}

#[test]
fn missing_verdict_note_table() {
    // Ended normally, verdict mid-text: says so, and shows only the last 5.
    let text = "a\n\nb\nc\nd\ne\nVERDICT: PASS (mostly)\n";
    let note = missing_verdict_note(text, Some(3));
    assert_eq!(
        note,
        "review gave no verdict; the answer stands unreviewed\n  \
         reviewer stop: ended normally (no stop marker)\n  \
         reviewer turns: 3 (cap 40)\n  reviewer's last lines:\n    \
         | b\n    | c\n    | d\n    | e\n    | VERDICT: PASS (mostly)",
    );
    // No text, no stats.
    let note = missing_verdict_note("", None);
    assert!(note.contains("reviewer turns: not reported"), "{note}");
    assert!(note.contains("(none: it wrote no text)"), "{note}");
    // Control characters are escaped; a long multi-byte line is cut on a
    // char boundary, never a byte index.
    let long = "✓".repeat(500);
    let note = missing_verdict_note(&format!("\x1b[31mred\n{long}"), Some(1));
    assert!(note.contains("| \\x1b[31mred"), "{note}");
    assert!(
        note.contains(&format!("| {}…", "✓".repeat(MISSING_LINE_MAX_CHARS))),
        "{note}"
    );
}

/// The extension is wired to the reviewer's child, not the plain
/// `explore_agent` child (which keeps the 25-turn cap). A source check: the
/// tests above dress the child the way `build_review_agent_tool` does, but
/// only this line says production uses it.
#[test]
fn the_review_extension_gets_the_review_child() {
    let src = include_str!("../agent_builder.rs");
    let at = src
        .find("agent.with_extension(review::ReviewExtension::new(child))")
        .expect("the review extension is attached");
    let before = &src[..at];
    let child_line = before
        .rfind("let child = ")
        .map(|i| &before[i..])
        .expect("the child is built just above");
    assert!(
        child_line.contains("build_review_agent_tool("),
        "{child_line}"
    );
}

/// A provider that takes `delay` per answer: turns long enough for a short
/// duration bound to fall between them.
struct Slow {
    inner: MockProvider,
    delay: Duration,
}

#[async_trait::async_trait]
impl yoagent::provider::StreamProvider for Slow {
    async fn stream(
        &self,
        config: yoagent::provider::StreamConfig,
        tx: tokio::sync::mpsc::UnboundedSender<yoagent::provider::StreamEvent>,
        cancel: tokio_util::sync::CancellationToken,
    ) -> Result<Message, yoagent::provider::ProviderError> {
        tokio::time::sleep(self.delay).await;
        self.inner.stream(config, tx, cancel).await
    }
}

/// #1412: a review stopped by its duration bound still puts its spend in
/// the run's record (`sub_agents` in json output, `/cost`). The real child
/// (production's `dress_sub_agent` with the bound in its flavor) runs over a
/// provider that takes 50 ms per turn and bills every turn; the bound is
/// 120 ms (half of a 240 ms time budget left) and the backstop 1.5 s past it,
/// while the child's 40 turns would take 2 s. Before #1412 the bound was an
/// outer timeout that dropped the child, and its spend with it.
#[tokio::test]
async fn a_review_cut_short_by_its_bound_keeps_its_spend() {
    let billed = yoagent::Usage {
        input: 1000,
        output: 10,
        ..Default::default()
    };
    let child: ChildFactory = Arc::new(move |bound| {
        let script: Vec<MockResponse> = (0..60)
            .map(|i| {
                MockResponse::ToolCallsWithUsage(
                    vec![MockToolCall {
                        name: "bash".into(),
                        arguments: serde_json::json!({ "command": format!("check {i}") }),
                        provider_metadata: None,
                    }],
                    billed.clone(),
                )
            })
            .collect();
        let flavor = crate::tools::DispatchFlavor {
            max_duration: Some(bound),
            ..crate::tools::REVIEW_AGENT_FLAVOR
        };
        let provider = Slow {
            inner: MockProvider::new(script),
            delay: Duration::from_millis(50),
        };
        let tool = crate::tools::dress_sub_agent(
            yoagent::SubAgentTool::from_provider(
                flavor.name,
                Arc::new(provider),
                ModelConfig::mock(),
            ),
            &child_config(),
            "mock",
            "mock",
            vec![Arc::new(Noop("bash")) as Arc<dyn AgentTool>],
            &yoagent::SharedState::new(),
            &flavor,
        )
        .with_api_key("test-key");
        Arc::new(tool) as Arc<dyn AgentTool>
    });
    let ext = ReviewExtension {
        child,
        grace: Duration::from_millis(1500),
        enabled: || true,
        budget: || Some((0.9, Duration::from_millis(240))),
        final_check_continues: |_| false,
        cwd: || "/w".to_string(),
        git_state: || None,
    };
    let script = vec![
        call("write_file", serde_json::json!({ "path": "out.txt" })),
        MockResponse::Text("Done.".into()),
    ];
    let mut agent = Agent::from_provider(MockProvider::new(script), ModelConfig::mock())
        .with_tools(vec![Box::new(Noop("write_file"))])
        .with_extension(ext);
    let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
    agent.prompt_with_sender("make out.txt say hi", tx).await;
    agent.finish().await;

    let spend: Vec<_> = crate::prompt::sub_agent_spend_by_call()
        .into_iter()
        .filter(|(id, _)| id == "yoyo-review")
        .collect();
    assert_eq!(spend.len(), 1, "one review recorded: {spend:?}");
    let (_, s) = &spend[0];
    assert_eq!(s.runs, 1);
    assert!(
        s.usage.input >= 1000 && s.usage.input < 40_000,
        "billed turns, fewer than the turn cap's: {:?}",
        s.usage
    );
}
