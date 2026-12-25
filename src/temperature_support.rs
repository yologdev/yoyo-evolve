//! Which models still accept a sampling `temperature` (#1145, #1122).
//!
//! Anthropic removed `temperature` (with `top_p` / `top_k`) for Claude 4.7
//! and later: Anthropic's own API answers HTTP 400 "`temperature` is
//! deprecated for this model" to every request that carries one (measured
//! with a real key, #1145). Bedrock's answer is uncaptured; OpenRouter's API
//! reference says it ignores parameters a model doesn't support (#1122). Since yoagent 0.27.3 the
//! rule lives in yoagent: [`ModelConfig::accepts_sampling_params`] is
//! inferred off for those ids by its `anthropic` constructor and presets, and
//! the loop then leaves the temperature out. yoyo no longer parses Claude
//! versions itself (#1145's copy covered only `anthropic` and `bedrock`); it
//! reads the flag off the config each agent is built from, and adds what
//! yoagent doesn't: a note on stderr, once per process, when the user set a
//! temperature that won't be sent (yoagent only logs a `tracing` warning).
//!
//! OpenAI's GPT-6 models are the second family (yoagent 0.27.4, #1152):
//! OpenAI's latest-model guide says to remove `temperature` when reasoning
//! effort is not `none`, and no GPT-6 model defaults to `none`. Since 0.27.4
//! `ModelConfig::openai` / `openai_responses` infer the flag from the id too
//! (a `gpt-6…` id, or a Claude 4.7+ id, after any `vendor/` prefix).
//!
//! Where the flag comes from in yoyo (`create_model_config`): the
//! `anthropic` and `openai` arms take yoagent's own config; the `bedrock` arm
//! is built from `custom()`, which leaves the flag on, so it copies it from
//! yoagent's config for the Anthropic id behind the id; the `openrouter` arm
//! gets it from `openai()` and also copies it for an `anthropic/…` id. `ollama`, `custom` and unknown OpenAI-compatible providers
//! (#1324) set it from yoagent's public id rule,
//! `ModelConfig::takes_sampling_params` (yoagent 0.28.2), since their
//! constructors leave it on. Superseded claim, recorded rather than erased:
//! until 0.28.2 the rule was `pub(crate)` and those arms kept the flag on, so
//! a Claude 4.7+ id behind such a gateway still got the temperature.

use std::sync::atomic::{AtomicBool, Ordering};

/// #1207: the highest temperature yoyo sends to `provider`, the ONE bound read
/// by the run (`cli::clamp_temperature`, every agent build), `/config set` and
/// `config get`. 2.0 only where the vendor's own API reference, read on Day
/// 262, says 0–2; yoagent sends the value unclamped (openai_compat.rs:529,
/// google.rs:787). Everything else keeps the old 1.0:
/// - xai: its reference says a request may send 0–2 but "sampling uses at most
///   temperature 1", so >1 would only be echoed (https://docs.x.ai/docs/api-reference).
/// - zai: "Required range: 0 <= x <= 1" (https://docs.z.ai/api-reference/llm/chat-completion).
/// - openrouter: the gateway takes 0–2, but the routed vendor's range varies
///   (Anthropic's is 0–1) and its handling of >1 was not checked.
/// - mistral: the reference gives a recommendation, not a range. Unsourced.
/// - anthropic, bedrock, minimax: unsourced here, kept at 1.0.
/// - ollama, custom, and any other name: a user-run or unknown server.
pub fn temperature_max_for_provider(provider: &str) -> f32 {
    match provider.to_ascii_lowercase().as_str() {
        // https://github.com/openai/openai-openapi (manual_spec): "between 0 and 2", maximum: 2
        "openai"
        // https://ai.google.dev/api/generate-content: "Values can range from [0.0, 2.0]"
        | "google"
        // https://api-docs.deepseek.com/api/create-chat-completion: ">= 0 and <= 2"
        | "deepseek"
        // https://console.groq.com/docs/api-reference: "Range: 0 - 2"
        | "groq"
        // https://inference-docs.cerebras.ai/api-reference/chat-completions: "between 0 and 2"
        | "cerebras" => 2.0,
        _ => 1.0,
    }
}

/// `t` clamped to `provider`'s range (0.0 to [`temperature_max_for_provider`]),
/// with no warning. A NaN stays NaN, as before.
pub fn clamped_temperature_for(provider: &str, t: f32) -> f32 {
    t.clamp(0.0, temperature_max_for_provider(provider))
}

/// The range as users read it, e.g. "0.0–2.0 for openai".
pub fn temperature_range_label(provider: &str) -> String {
    format!(
        "0.0–{:.1} for {}",
        temperature_max_for_provider(provider),
        provider.to_ascii_lowercase()
    )
}

/// The stderr note printed when a configured temperature is dropped.
///
/// The reason names the vendor whose rule dropped it. The family is read off
/// the id here only to pick the wording; whether to drop is yoagent's call
/// (`accepts_sampling_params`), so an id this match doesn't recognise still
/// gets a true, neutral sentence rather than another vendor's reason. Each
/// reason claims only what is sourced: Anthropic's 400 was measured on
/// Anthropic's own API (#1145), so it names that API; for GPT-6 the source is
/// OpenAI's guide ("remove `temperature`"), with no captured rejection, so
/// the note states the rule and nothing about a 400. A gateway (OpenRouter
/// documents that it ignores unsupported parameters) is not claimed to
/// reject anything.
pub fn temperature_dropped_note(model: &str) -> String {
    let id = model
        .rsplit('/')
        .next()
        .unwrap_or(model)
        .to_ascii_lowercase();
    let reason = if id.starts_with("gpt-6") {
        "OpenAI's guide says to remove temperature from GPT-6 requests unless \
         reasoning effort is `none`, and no GPT-6 model defaults to `none`"
    } else if id.contains("claude") {
        "Anthropic removed temperature for Claude 4.7 and later, and \
         Anthropic's API rejects every request that sets it"
    } else {
        "this model does not accept a temperature"
    };
    format!(
        "note: temperature was not sent to {model}: {reason}. \
         Remove --temperature / `temperature` from your config to silence this note."
    )
}

static NOTE_PRINTED: AtomicBool = AtomicBool::new(false);

/// The temperature an agent for `model` should carry, given its built
/// config's `accepts_sampling_params`: the configured one, or `None` when the
/// model rejects it, in which case the note is printed to stderr (once per
/// process, so `/model` switches and side agents don't repeat it).
pub fn effective_temperature(
    model: &str,
    accepts_sampling_params: bool,
    configured: Option<f32>,
) -> Option<f32> {
    let temp = configured?;
    if accepts_sampling_params {
        return Some(temp);
    }
    if !NOTE_PRINTED.swap(true, Ordering::Relaxed) {
        eprintln!("{}", temperature_dropped_note(model));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli;
    use crate::AgentConfig;
    use yoagent::ThinkingLevel;

    /// The flag on the config yoyo actually builds (`create_model_config`),
    /// per provider x id: yoagent's rule, reached through each arm.
    fn accepts(provider: &str, model: &str) -> bool {
        crate::agent_builder::create_model_config(provider, model, None).accepts_sampling_params
    }

    /// #1207: the bound per provider, over every name in KNOWN_PROVIDERS (a
    /// new provider must get a row here, sourced or 1.0), plus near-misses.
    #[test]
    fn temperature_bound_per_provider_table() {
        let two = ["openai", "google", "deepseek", "groq", "cerebras"];
        for p in crate::providers::KNOWN_PROVIDERS {
            let want = if two.contains(p) { 2.0 } else { 1.0 };
            assert_eq!(temperature_max_for_provider(p), want, "{p}");
        }
        assert_eq!(temperature_max_for_provider("OpenAI"), 2.0);
        assert_eq!(temperature_max_for_provider("github"), 1.0);
        assert_eq!(temperature_max_for_provider("some-proxy"), 1.0);
        assert_eq!(clamped_temperature_for("openai", 1.5), 1.5);
        assert_eq!(clamped_temperature_for("openai", 2.5), 2.0);
        assert_eq!(clamped_temperature_for("anthropic", 1.5), 1.0);
        assert_eq!(clamped_temperature_for("xai", 1.5), 1.0);
        assert_eq!(clamped_temperature_for("google", -0.1), 0.0);
        assert!(clamped_temperature_for("openai", f32::NAN).is_nan());
        assert_eq!(temperature_range_label("openai"), "0.0–2.0 for openai");
        assert_eq!(
            temperature_range_label("anthropic"),
            "0.0–1.0 for anthropic"
        );
    }

    #[test]
    fn built_config_sampling_flag_table() {
        let rejecting = [
            ("anthropic", "claude-opus-5-5"),
            ("anthropic", "claude-haiku-5-5"),
            ("anthropic", "claude-sonnet-5-5"),
            ("anthropic", "claude-opus-4-7"),
            ("anthropic", "claude-opus-4-8"),
            ("anthropic", "claude-opus-5"),
            ("anthropic", "claude-fable-5-1"),
            ("anthropic", "claude-opus-4-7-20260101"),
            ("anthropic", "claude-opus-5-5[1m]"),
            ("bedrock", "us.anthropic.claude-opus-4-8"),
            ("bedrock", "global.anthropic.claude-sonnet-5-5"),
            ("bedrock", "anthropic.claude-haiku-5-5"),
            // #1122: these sent a temperature before. No request was made, so
            // whether OpenRouter answered 400 is unmeasured; its API reference
            // says it ignores parameters a model doesn't support, and
            // /api/v1/models omits `temperature` for these ids. Either way it
            // was never applied, and now the user gets the stderr note.
            ("openrouter", "anthropic/claude-opus-5.5"),
            ("openrouter", "anthropic/claude-opus-5-5"),
            ("openrouter", "anthropic/claude-sonnet-5"),
            // #1152 (yoagent 0.27.4): `ModelConfig::openai` infers the flag
            // from the id, so a Claude 4.7+ id and a GPT-6 id turn it off.
            ("openai", "claude-opus-5-5"),
            ("openai", "gpt-6-sol"),
            ("openai", "gpt-6.1-terra"),
            ("openrouter", "openai/gpt-6-sol"),
            // #1273 (yoagent 0.28.0, yoagent#457): Google says temperature is
            // "no longer supported and silently ignored" on Gemini 3.6 and later
            // and 3.5 Flash-Lite. It was sent and ignored; now the note says so.
            ("google", "gemini-3.6-flash"),
            ("google", "gemini-3.8-flash"),
            ("google", "gemini-4-argon"),
            ("google", "gemini-3.5-flash-lite"),
        ];
        for (provider, model) in rejecting {
            assert!(
                !accepts(provider, model),
                "{provider}/{model} should reject temperature"
            );
        }
        let accepting = [
            ("anthropic", "claude-haiku-4-5"),
            ("anthropic", "claude-haiku-4-5-20251001"),
            ("anthropic", "claude-sonnet-4-6"),
            ("anthropic", "claude-opus-4-6"),
            ("anthropic", "claude-opus-4-20250514"),
            ("anthropic", "claude-3-5-haiku-20241022"),
            ("anthropic", "claude-3-7-sonnet-latest"),
            ("anthropic", "not-a-claude-id"),
            ("anthropic", "claude-"),
            ("bedrock", "us.anthropic.claude-sonnet-4-6"),
            ("bedrock", "anthropic.claude-haiku-4-5-20251001-v1:0"),
            // Not in yoagent's Bedrock map: we can't tell, so we don't touch it.
            ("bedrock", "us.anthropic.claude-unknown-9-9"),
            ("openrouter", "anthropic/claude-sonnet-4.6"),
            ("openrouter", "google/gemini-3.1-pro-preview"),
            // Near-misses for the yoagent 0.28 Gemini rule: earlier models keep it.
            ("google", "gemini-2.5-flash"),
            ("google", "gemini-3.5-pro"),
            ("openrouter", "openai/gpt-5"),
            ("openai", "gpt-5"),
            // OpenAI's other reasoning models keep it (yoagent 0.27.4: their
            // default effort may be `none`).
            ("openai", "o3"),
            // #1324: user-run servers and gateways keep it for ids outside
            // yoagent's rule (per-arm table below).
            ("custom", "qwen3"),
            ("ollama", "llama3"),
        ];
        for (provider, model) in accepting {
            assert!(
                accepts(provider, model),
                "{provider}/{model} should keep temperature"
            );
        }
    }

    /// #1324: the `custom` and `ollama` arms and the OpenAI-compatible
    /// fallthrough (every other name: `local`, `openai_compat`, a gateway's
    /// own) set the flag from yoagent's public rule (0.28.2), so a Claude
    /// 4.7+ or `gpt-6…` id behind a gateway or local server loses its
    /// temperature, and an ordinary local model keeps it. Built through
    /// `create_model_config`, with and without a user `base_url`.
    #[test]
    fn user_run_and_gateway_arms_take_yoagents_sampling_rule() {
        let arms = ["custom", "ollama", "openai_compat", "local"];
        let rejecting = ["claude-opus-4-7", "anthropic/claude-opus-5-5", "gpt-6-sol"];
        let accepting = ["llama3.1:8b", "qwen3", "claude-sonnet-4-6"];
        for provider in arms {
            for url in [None, Some("http://127.0.0.1:4000/v1")] {
                let built = |m| {
                    crate::agent_builder::create_model_config(provider, m, url)
                        .accepts_sampling_params
                };
                for model in rejecting {
                    assert!(!built(model), "{provider}/{model} ({url:?}) should drop it");
                }
                for model in accepting {
                    assert!(built(model), "{provider}/{model} ({url:?}) should keep it");
                }
            }
        }
        // And the run path drops it: the agent built for such a server
        // carries no temperature (the stderr note is `effective_temperature`'s).
        let mut gateway = config("litellm", "claude-opus-4-7", Some(0.5));
        gateway.base_url = Some("http://127.0.0.1:4000/v1".to_string());
        assert_eq!(gateway.build_agent().temperature, None);
        let local = config("ollama", "llama3.1:8b", Some(0.5));
        assert_eq!(local.build_agent().temperature, Some(0.5));
    }

    #[test]
    fn dropped_note_names_model_and_reason() {
        let note = temperature_dropped_note("claude-opus-5-5");
        assert!(note.contains("claude-opus-5-5"), "{note}");
        assert!(note.contains("temperature was not sent"), "{note}");
        assert!(note.contains("Claude 4.7 and later"), "{note}");
        // #1122: the note is also printed for Bedrock and OpenRouter, where a
        // 400 is not measured, so the 400 claim must name whose API it is.
        assert!(note.contains("Anthropic's API rejects"), "{note}");
        assert!(!note.contains("the API rejects"), "{note}");
    }

    /// #1152: since yoagent 0.27.4 a GPT-6 id is dropped too, and its note
    /// must give OpenAI's reason, not Anthropic's.
    #[test]
    fn dropped_note_gives_the_dropping_vendors_reason() {
        for model in ["gpt-6-sol", "openai/gpt-6-sol"] {
            let note = temperature_dropped_note(model);
            assert!(note.contains(model), "{note}");
            assert!(note.contains("OpenAI's guide"), "{note}");
            assert!(note.contains("reasoning effort is `none`"), "{note}");
            // No GPT-6 400 has been captured: the note must not claim one.
            assert!(!note.contains("rejects"), "{note}");
            assert!(!note.contains("Anthropic"), "{note}");
            assert!(!note.contains("Claude"), "{note}");
        }
        let routed = temperature_dropped_note("anthropic/claude-opus-5.5");
        assert!(routed.contains("Claude 4.7 and later"), "{routed}");
        // An id neither family covers gets no vendor's reason at all.
        let other = temperature_dropped_note("some-new-model");
        assert!(other.contains("does not accept a temperature"), "{other}");
        assert!(
            !other.contains("Anthropic") && !other.contains("OpenAI"),
            "{other}"
        );
    }

    fn config(provider: &str, model: &str, temperature: Option<f32>) -> AgentConfig {
        AgentConfig {
            model: model.to_string(),
            api_key: "test-key".to_string(),
            provider: provider.to_string(),
            base_url: None,
            skills: yoagent::skills::SkillSet::empty(),
            system_prompt: "Test.".to_string(),
            thinking: ThinkingLevel::Off,
            max_tokens: None,
            temperature,
            max_turns: None,
            auto_approve: true,
            auto_commit: false,
            permissions: cli::PermissionConfig::default(),
            dir_restrictions: cli::DirectoryRestrictions::default(),
            context_strategy: cli::ContextStrategy::default(),
            context_window: None,
            shell_hooks: vec![],
            fallback_provider: None,
            fallback_model: None,
            auto_watch: false,
            allowed_tools: vec![],
            disallowed_tools: vec![],
            no_tools: true,
            lite: false,
            bash_cwd: None,
            appended_prompt: None,
        }
    }

    /// #1207: each build clamps to its own provider's bound, so a session
    /// started at 1.5 on openai that falls back to anthropic sends 1.0.
    #[test]
    fn builders_clamp_to_their_own_providers_bound() {
        let gpt = config("openai", "gpt-4.1", Some(1.5));
        assert_eq!(gpt.build_agent().temperature, Some(1.5));
        assert_eq!(gpt.build_side_agent().temperature, Some(1.5));
        let mut fell_back = config("openai", "gpt-4.1", Some(1.5));
        fell_back.provider = "anthropic".to_string();
        fell_back.model = "claude-haiku-4-5".to_string();
        assert_eq!(fell_back.build_agent().temperature, Some(1.0));
        assert_eq!(fell_back.build_side_agent().temperature, Some(1.0));
        assert_eq!(
            fell_back
                .build_architect_agent("claude-sonnet-4-6")
                .temperature,
            Some(1.0)
        );
    }

    /// The decision, through every real builder that sets a temperature.
    #[test]
    fn builders_drop_temperature_only_for_rejecting_models() {
        let opus = config("anthropic", "claude-opus-5-5", Some(0.5));
        assert_eq!(opus.build_agent().temperature, None);
        assert_eq!(opus.build_side_agent().temperature, None);
        assert_eq!(
            opus.build_architect_agent("claude-sonnet-5-5").temperature,
            None
        );
        assert_eq!(
            opus.build_editor_agent("claude-haiku-5-5").temperature,
            None
        );

        let haiku = config("anthropic", "claude-haiku-4-5", Some(0.5));
        assert_eq!(haiku.build_agent().temperature, Some(0.5));
        assert_eq!(haiku.build_side_agent().temperature, Some(0.5));
        // The architect runs on its own model: judged by that one, not self.model.
        assert_eq!(
            haiku.build_architect_agent("claude-sonnet-4-6").temperature,
            Some(0.5)
        );
        assert_eq!(
            haiku.build_architect_agent("claude-opus-5-5").temperature,
            None
        );

        let bedrock = config("bedrock", "us.anthropic.claude-opus-5-5", Some(0.5));
        assert_eq!(bedrock.build_agent().temperature, None);

        let openrouter = config("openrouter", "anthropic/claude-opus-5.5", Some(0.5));
        assert_eq!(openrouter.build_agent().temperature, None);
        assert_eq!(openrouter.build_side_agent().temperature, None);
        let openrouter_gemini = config("openrouter", "google/gemini-3.1-pro-preview", Some(0.5));
        assert_eq!(openrouter_gemini.build_agent().temperature, Some(0.5));
        let bedrock_old = config("bedrock", "us.anthropic.claude-sonnet-4-6", Some(0.5));
        assert_eq!(bedrock_old.build_agent().temperature, Some(0.5));

        // The REPL's `/model` path: the flag comes from the rebuilt config.
        let mut switching = config("openrouter", "anthropic/claude-sonnet-4.6", Some(0.5));
        let mut agent = switching.build_agent();
        assert_eq!(agent.temperature, Some(0.5));
        switching.model = "anthropic/claude-opus-5.5".to_string();
        switching.rebuild_preserving_messages(&mut agent);
        assert_eq!(agent.temperature, None);

        let unset_openrouter = config("openrouter", "anthropic/claude-opus-5.5", None);
        assert_eq!(unset_openrouter.build_agent().temperature, None);

        let unset = config("anthropic", "claude-opus-5-5", None);
        assert_eq!(unset.build_agent().temperature, None);
    }
}
