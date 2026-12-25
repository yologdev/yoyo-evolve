//! #1277 Q3: the model is told when to use `sub_agent` and when a
//! shell-started `yoyo -p` fits — and it is told only when `sub_agent` exists.
//!
//! The guidance rides in the `sub_agent` tool's own description
//! (`tools::SUB_AGENT_VS_SHELL_YOYO`), so the tool and the sentence arrive and
//! leave together. These tests pin both halves: with the default tool set the
//! guidance is on the `sub_agent` tool; under `--no-tools`, `--lite` or
//! `--disallowed-tools sub_agent` no surviving carrier (system prompt or tool
//! description) holds it.
//!
//! Limit, stated: yoagent's `Agent` does not expose its tool list, so the
//! disallow half applies `build_agent`'s own predicate
//! (`tool_name_disallowed` over `effective_disallowed_tools`) to the same
//! builders `build_agent` calls, rather than reading a built agent.

use crate::agent_builder::{
    compose_system_prompt, effective_disallowed_tools, tool_name_disallowed, AgentConfig,
};
use crate::cli_config::{LITE_SYSTEM_PROMPT, SYSTEM_PROMPT};
use crate::tools::{
    build_explore_agent_tool, build_sub_agent_tool, build_tools, SUB_AGENT_VS_SHELL_YOYO,
};
use yoagent::types::AgentTool;
use yoagent::ThinkingLevel;

fn config(disallowed: Vec<String>, no_tools: bool) -> AgentConfig {
    AgentConfig {
        model: "claude-sonnet-4-5".to_string(),
        api_key: "test-key".to_string(),
        provider: "anthropic".to_string(),
        base_url: None,
        skills: yoagent::skills::SkillSet::empty(),
        system_prompt: SYSTEM_PROMPT.to_string(),
        thinking: ThinkingLevel::Off,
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
        disallowed_tools: disallowed,
        no_tools,
        lite: false,
        bash_cwd: None,
        appended_prompt: None,
    }
}

/// Every tool `build_agent` would register for `cfg` from the builtin
/// builders (MCP and named-agent tools aside), after its disallow `retain`.
/// `--no-tools` registers none, as `build_agent`'s `if !self.no_tools` does.
fn registered(cfg: &AgentConfig) -> Vec<Box<dyn AgentTool>> {
    if cfg.no_tools {
        return Vec::new();
    }
    let mut tools = build_tools(
        cfg.auto_approve,
        &cfg.permissions,
        &cfg.dir_restrictions,
        10_000,
        false,
        vec![],
        None,
    );
    let (sub, state) = build_sub_agent_tool(cfg);
    tools.push(sub);
    tools.push(build_explore_agent_tool(cfg, &state));
    let disallowed = effective_disallowed_tools(&cfg.disallowed_tools);
    tools.retain(|t| !tool_name_disallowed(t.name(), &disallowed));
    tools
}

/// Everything the model reads about tools and itself: the composed system
/// prompt plus each registered tool's description.
fn carriers(cfg: &AgentConfig) -> Vec<(String, String)> {
    let mut out = vec![(
        "system prompt".to_string(),
        compose_system_prompt(&cfg.system_prompt, &cfg.provider, &cfg.model),
    )];
    for t in registered(cfg) {
        out.push((t.name().to_string(), t.description().to_string()));
    }
    out
}

fn holders(cfg: &AgentConfig) -> Vec<String> {
    carriers(cfg)
        .into_iter()
        .filter(|(_, text)| text.contains(SUB_AGENT_VS_SHELL_YOYO))
        .map(|(name, _)| name)
        .collect()
}

#[test]
fn q3_guidance_names_both_choices_and_the_parent_marker() {
    // Anti-vacuous: the sentence the other tests look for says the thing.
    for needle in [
        "sub-agent runs under this session's permissions",
        "shared_state",
        "`yoyo -p`",
        "different model",
        "YOYO_PARENT_CONFIRMS",
        "`yoyo --yes`",
    ] {
        assert!(
            SUB_AGENT_VS_SHELL_YOYO.contains(needle),
            "guidance lost {needle:?}: {SUB_AGENT_VS_SHELL_YOYO}"
        );
    }
}

#[test]
fn default_tool_set_has_sub_agent_and_its_description_carries_the_q3_guidance() {
    let cfg = config(vec![], false);
    let names: Vec<String> = registered(&cfg)
        .iter()
        .map(|t| t.name().to_string())
        .collect();
    assert!(names.contains(&"sub_agent".to_string()), "{names:?}");
    // Exactly one carrier, and it is the sub_agent tool itself.
    assert_eq!(holders(&cfg), vec!["sub_agent".to_string()]);
}

#[test]
fn q3_guidance_is_absent_when_sub_agent_is_not_registered() {
    let cases: Vec<(&str, AgentConfig)> = vec![
        ("--no-tools", config(vec![], true)),
        (
            "--disallowed-tools sub_agent",
            config(vec!["sub_agent".to_string()], false),
        ),
        (
            "--lite",
            AgentConfig {
                system_prompt: LITE_SYSTEM_PROMPT.to_string(),
                lite: true,
                ..config(crate::cli::compute_lite_disallowed_tools(), false)
            },
        ),
    ];
    for (why, cfg) in cases {
        let names: Vec<String> = registered(&cfg)
            .iter()
            .map(|t| t.name().to_string())
            .collect();
        assert!(
            !names.contains(&"sub_agent".to_string()),
            "{why}: {names:?}"
        );
        assert_eq!(
            holders(&cfg),
            Vec::<String>::new(),
            "{why}: guidance reached the model without the sub_agent tool"
        );
    }
}
