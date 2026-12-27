//! #1382: the thinking level yoyo actually puts on the wire, per model.
//!
//! The creator's decision on #1382: defaults protect, and an explicit request
//! is honoured or refused out loud. So `xhigh` and `max` are sent when asked,
//! except where the model is known not to accept them; then the highest level
//! it does accept is sent and one note says so.
//!
//! Three sources of truth, never copied:
//! - **OpenAI-compatible arms** (Chat Completions, Responses, Azure): the
//!   ceiling is the built config's `OpenAiCompat::max_reasoning_effort`, read
//!   here from the same `ModelConfig` the request is built from. yoagent
//!   clamps to it too, but says so only through `tracing::warn!`, which no
//!   yoyo user sees; this module is the visible half.
//! - **DeepSeek-style arms** (`supports_thinking_control` +
//!   `supports_reasoning_effort`): yoagent's ladder is low/high/max, so
//!   `xhigh` goes out as `high` (types.rs, footnote ²).
//! - **Gemini**: tops out at `high`/24,576 (footnote ³), except Gemini 4.0
//!   Neon/Hydrogen, which take `XHIGH` (yoagent google.rs).
//! - **Anthropic adaptive**: read from the config's `AnthropicCompat` (or
//!   the provider default when it has none, as yoagent's request builder
//!   does) through yoagent's own `AnthropicCompat::effort(level)` (0.28.4,
//!   #1387): `xhigh` from Claude 4.7, `max` from 4.6 and Mythos Preview,
//!   inferred from a `claude-` id; a missing rung goes down, never up. yoagent
//!   clamps too, but says so only through `tracing::warn!`. A config with no
//!   `AnthropicCompat` (a gateway's own id, a vendor-prefixed Claude id) gets
//!   every level as asked, here and on the wire. yoyo's id ladder (Day 298)
//!   was deleted on Day 301 (#1410); its census is in the architecture entry.
//!
//! Bedrock and Anthropic's legacy budget mode take `XHigh`/`Max` as budgets
//! (16,384 / 30,720) and are sent as asked.

use std::sync::atomic::{AtomicBool, Ordering};
use yoagent::provider::{ApiProtocol, ModelConfig, OpenAiCompat, ReasoningEffortCeiling};
use yoagent::ThinkingLevel;

fn level_name(level: ThinkingLevel) -> &'static str {
    match level {
        ThinkingLevel::XHigh => "xhigh",
        ThinkingLevel::Max => "max",
        _ => "high",
    }
}

fn note(asked: ThinkingLevel, sent: ThinkingLevel, why: String) -> Option<String> {
    Some(format!(
        "thinking: {} asked; sent as {} ({why})",
        level_name(asked),
        level_name(sent)
    ))
}

/// The level to hand yoagent for `asked` on the model `mc` describes, and the
/// one-line note when that is not what was asked. Only `XHigh` and `Max` are
/// ever changed; every lower level comes back as asked with no note, so a
/// `high` or default request builds the same body as before #1382.
pub fn effective_thinking_level(
    mc: &ModelConfig,
    asked: ThinkingLevel,
) -> (ThinkingLevel, Option<String>) {
    if !matches!(asked, ThinkingLevel::XHigh | ThinkingLevel::Max) {
        return (asked, None);
    }
    let model = &mc.id;
    match mc.api {
        ApiProtocol::AnthropicMessages => {
            // #1410: the same `AnthropicCompat` yoagent's request builder
            // reads (`anthropic_compat` in provider/anthropic.rs: the
            // config's, or the provider default when it has none), asked
            // through yoagent's own `effort`. `None` is legacy budget mode
            // (Haiku 4.5, older ids): budgets, sent as asked.
            let compat = mc.anthropic.clone().unwrap_or_default();
            let sent = match compat.effort(asked) {
                None => return (asked, None),
                Some("max") => ThinkingLevel::Max,
                Some("xhigh") => ThinkingLevel::XHigh,
                // `effort` never goes up, so for XHigh/Max the rest is "high".
                Some(_) => ThinkingLevel::High,
            };
            if sent == asked {
                return (asked, None);
            }
            let why = if sent == ThinkingLevel::High && compat.supports_max_effort {
                format!("{model} accepts max but not xhigh")
            } else {
                format!("{model} accepts up to {}", level_name(sent))
            };
            (sent, note(asked, sent, why))
        }
        ApiProtocol::OpenAiCompletions
        | ApiProtocol::OpenAiResponses
        | ApiProtocol::AzureOpenAiResponses => {
            let default_compat = OpenAiCompat::default();
            let compat = mc.compat.as_ref().unwrap_or(&default_compat);
            let completions = mc.api == ApiProtocol::OpenAiCompletions;
            // Chat Completions without the flag sends no effort field at all.
            if completions && !compat.supports_reasoning_effort {
                return (asked, None);
            }
            if completions && compat.supports_thinking_control {
                // DeepSeek's ladder: low/high/max (yoagent maps xhigh to high).
                return if asked == ThinkingLevel::XHigh {
                    let sent = ThinkingLevel::High;
                    (
                        sent,
                        note(
                            asked,
                            sent,
                            format!("{model} accepts high or max, not xhigh"),
                        ),
                    )
                } else {
                    (asked, None)
                };
            }
            let (ceiling, ceiling_name) = match compat.max_reasoning_effort {
                ReasoningEffortCeiling::Max => (ThinkingLevel::Max, "max"),
                ReasoningEffortCeiling::XHigh => (ThinkingLevel::XHigh, "xhigh"),
                _ => (ThinkingLevel::High, "high"),
            };
            let over = asked == ThinkingLevel::Max && ceiling != ThinkingLevel::Max
                || asked == ThinkingLevel::XHigh && ceiling == ThinkingLevel::High;
            if over {
                // `High` is `OpenAiCompat`'s default: every yoagent 0.28.3
                // preset that declares a ceiling declares XHigh or Max (xai,
                // gpt-5.5, gpt-6), so a High here is the default, not a fact
                // about the model. Say what yoyo knows; only a declared
                // ceiling may be worded as what the model accepts.
                let why = if ceiling == ThinkingLevel::High {
                    format!("yoyo has no entry for {model} and sends at most high")
                } else {
                    format!("{model} accepts up to {ceiling_name}")
                };
                (ceiling, note(asked, ceiling, why))
            } else {
                (asked, None)
            }
        }
        ApiProtocol::GoogleGenerativeAi | ApiProtocol::GoogleVertex => {
            // Gemini 4.0 Neon/Hydrogen take XHIGH (yoagent sends XHigh and
            // Max there as `XHIGH`); every other Gemini tops out at high.
            let (top, top_name) = if gemini_takes_xhigh(model) {
                (ThinkingLevel::XHigh, "xhigh")
            } else {
                (ThinkingLevel::High, "high")
            };
            if asked == top {
                (asked, None)
            } else {
                (
                    top,
                    note(asked, top, format!("{model} accepts up to {top_name}")),
                )
            }
        }
        // Bedrock (and any protocol a later yoagent adds): sent as asked.
        _ => (asked, None),
    }
}

/// Whether yoagent 0.28.3 sends Gemini's `XHIGH` rung to `model`: Gemini
/// 4.0 Neon and Hydrogen, not their image models. Mirrors the private
/// `gemini_thinking_param` (provider/google.rs: last `/` segment, `@` version
/// dropped, `gemini-4` with no minor or `.0`, variant `-neon`/`-hydrogen`).
/// yoagent 0.28.4 still keeps that mapping private (#1387 shipped the
/// Anthropic flags only), so this mirror stays until it is public.
fn gemini_takes_xhigh(model: &str) -> bool {
    let name = model.rsplit('/').next().unwrap_or(model);
    let name = name.split('@').next().unwrap_or(name).to_ascii_lowercase();
    let Some(rest) = name.strip_prefix("gemini-4") else {
        return false;
    };
    let variant = match rest.strip_prefix('.') {
        Some(tail) => {
            let len = tail.bytes().take_while(u8::is_ascii_digit).count();
            if len == 0 || tail[..len].parse::<u32>() != Ok(0) {
                return false;
            }
            &tail[len..]
        }
        None => rest,
    };
    !variant.contains("-image")
        && (variant.starts_with("-neon") || variant.starts_with("-hydrogen"))
}

/// The note for `asked` on the arm `provider`/`model`/`base_url` builds,
/// through the same `create_model_config` every chat request is built from:
/// for any level but `off` on an arm that sends no reasoning field (#1398),
/// otherwise only for an `xhigh`/`max` that is clamped.
pub fn clamp_note(
    provider: &str,
    model: &str,
    base_url: Option<&str>,
    asked: ThinkingLevel,
) -> Option<String> {
    if asked == ThinkingLevel::Off {
        return None;
    }
    let mc = crate::agent_builder::create_model_config(provider, model, base_url);
    // #1398: no field at all is said for every level, not only xhigh/max.
    if sends_no_reasoning_field(&mc) {
        return Some(format!(
            "thinking: {} asked; this provider arm ({}) sends no reasoning field, \
             so the model's default applies",
            crate::commands::thinking_level_name(asked),
            provider
        ));
    }
    if !matches!(asked, ThinkingLevel::XHigh | ThinkingLevel::Max) {
        return None;
    }
    effective_thinking_level(&mc, asked).1
}

/// #1398: whether a request built from `mc` carries no thinking field of any
/// kind, read from what yoagent 0.28.3's `build_request_body`
/// (provider/openai_compat.rs) writes: on Chat Completions `reasoning_effort`
/// only when `supports_reasoning_effort`, and `thinking: {type}` only when
/// `supports_thinking_control`. With neither, the asked level reaches no
/// byte of the body. Keyed on the wire, not on a provider name, so `custom`,
/// an unknown provider (both `ModelConfig::local`) and any preset without
/// the flags are covered by the same predicate.
fn sends_no_reasoning_field(mc: &ModelConfig) -> bool {
    let default_compat = OpenAiCompat::default();
    let compat = mc.compat.as_ref().unwrap_or(&default_compat);
    mc.api == ApiProtocol::OpenAiCompletions
        && !compat.supports_reasoning_effort
        && !compat.supports_thinking_control
}

/// #1395: set when a thinking level was asked (`--thinking` or a config-file
/// `thinking = ...` at startup; `/think <level>` or `/config set thinking`
/// mid-session, #1396), so a later switch door can tell an
/// asked `off` from the nothing-asked default, which is also `off`.
#[cfg(not(test))]
static THINKING_ASKED: AtomicBool = AtomicBool::new(false);

// In a test binary the bit is per thread (same reasoning as
// `prompt_budget::AUDIT_BASE_DIR`): every test that parses `--thinking`
// would otherwise flip what the `/model` and `/provider` door tests see,
// in whatever order the harness runs them. The decision itself is the pure
// `switch_notes_wanted`, tested without any global.
#[cfg(test)]
thread_local! {
    static THINKING_ASKED: AtomicBool = const { AtomicBool::new(false) };
}

/// Record that the user asked for a thinking level (`src/cli.rs` at startup;
/// `src/dispatch.rs`'s `/think` and `src/commands_config.rs`'s `/config set
/// thinking` mid-session, #1396).
pub(crate) fn record_thinking_asked() {
    #[cfg(not(test))]
    THINKING_ASKED.store(true, Ordering::Relaxed);
    #[cfg(test)]
    THINKING_ASKED.with(|b| b.store(true, Ordering::Relaxed));
}

/// Whether [`record_thinking_asked`] ran in this process (in a test
/// binary: on this thread).
pub(crate) fn thinking_was_asked() -> bool {
    #[cfg(not(test))]
    return THINKING_ASKED.load(Ordering::Relaxed);
    #[cfg(test)]
    THINKING_ASKED.with(|b| b.load(Ordering::Relaxed))
}

/// Whether a switch door (`/model`, `/provider`, fallback) should compute
/// the "not sent as asked" notes: always when a level was asked, and for
/// `xhigh`/`max` even when it was not (`/think max` sets no bit; #1390).
pub(crate) fn switch_notes_wanted(level: ThinkingLevel, asked: bool) -> bool {
    asked || matches!(level, ThinkingLevel::XHigh | ThinkingLevel::Max)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent_builder::create_model_config;
    use ThinkingLevel::{High, Max, XHigh};

    /// #1410 census: every id the deleted `anthropic_ladder` pinned, through
    /// the config yoyo builds for it, and what is now handed to yoagent.
    /// `as_asked` rows send `xhigh` and `max` unchanged; `max_not_xhigh`
    /// rows send `max` but `xhigh` as `high`.
    #[test]
    fn anthropic_effort_census_over_the_ladder_rows() {
        let max_not_xhigh = [
            "claude-opus-4-6",
            "claude-sonnet-4-6",
            // Suffix on the minor token: still 4.6.
            "claude-opus-4-6[1m]",
            "claude-mythos-preview",
            // #1421: a vendor prefix (split on the last `/`) is stripped
            // before inference, so these take their bare id's row; the
            // note still names the id as configured.
            "anthropic/claude-opus-4-6",
            "anthropic/claude-mythos-preview",
            "Anthropic/Claude-Opus-4-6",
        ];
        let as_asked = [
            "claude-opus-5-5",
            "claude-opus-5",
            "claude-opus-4-7",
            "claude-sonnet-4-7-20260101",
            "claude-opus-5[1m]",
            // Below 4.6: legacy budget mode, budgets sent as asked (the
            // ladder's `HighOnly` was never reached on these configs).
            "claude-opus-4-5-20251101",
            "claude-opus-4-5",
            // Near-miss: the 8-digit date is not a minor version.
            "claude-sonnet-4-20250514",
            "claude-3-7-sonnet-20250219",
            // No `AnthropicCompat` (not a `claude-` id): provider default,
            // every level sent as asked, as the ladder's `None` did.
            "my-proxy-model",
            "gpt-5.5",
            // A prefix whose remainder is not a `claude-` id stays as asked.
            "anthropic/my-proxy-model",
            // Changed by #1410: the ladder matched `mythos` anywhere;
            // yoagent's inference knows only `mythos-preview` behind a
            // `claude-` id, and these are what yoagent now sends.
            // claude-mythos: not checked whether this id exists; left as
            // asked (yoagent 0.28.4 infers no version and no
            // `mythos-preview` from it).
            "claude-mythos",
            "anthropic/claude-mythos",
        ];
        for id in max_not_xhigh {
            assert_eq!(sent("anthropic", id, Max), (Max, None), "{id}");
            let (level, note) = sent("anthropic", id, XHigh);
            assert_eq!(level, High, "{id}");
            assert_eq!(
                note.as_deref(),
                Some(
                    format!("thinking: xhigh asked; sent as high ({id} accepts max but not xhigh)")
                        .as_str()
                ),
                "{id}"
            );
        }
        for id in as_asked {
            for level in [XHigh, Max] {
                assert_eq!(sent("anthropic", id, level), (level, None), "{id}");
            }
        }
    }

    fn sent(provider: &str, model: &str, asked: ThinkingLevel) -> (ThinkingLevel, Option<String>) {
        effective_thinking_level(&create_model_config(provider, model, None), asked)
    }

    #[test]
    fn anthropic_clamps_per_ladder() {
        assert_eq!(sent("anthropic", "claude-opus-4-7", Max), (Max, None));
        assert_eq!(sent("anthropic", "claude-opus-4-7", XHigh), (XHigh, None));
        assert_eq!(sent("anthropic", "claude-opus-4-6", Max), (Max, None));
        assert_eq!(
            sent("anthropic", "claude-opus-4-6", XHigh),
            (
                High,
                Some(
                    "thinking: xhigh asked; sent as high (claude-opus-4-6 accepts max but not xhigh)"
                        .into()
                )
            )
        );
        // Below 4.6 yoagent uses legacy budget thinking (max = 30,720
        // budget tokens, max_tokens raised past it): sent as asked.
        assert_eq!(sent("anthropic", "claude-opus-4-5", Max), (Max, None));
        // An adaptive config whose flags take neither rung (not one yoyo
        // builds; #1410 reads the flags, not the id) clamps both to high.
        let mut adaptive = create_model_config("anthropic", "claude-opus-4-5", None);
        adaptive.anthropic = Some(
            yoagent::provider::AnthropicCompat::default()
                .with_xhigh_effort(false)
                .with_max_effort(false),
        );
        assert_eq!(
            effective_thinking_level(&adaptive, Max),
            (
                High,
                Some(
                    "thinking: max asked; sent as high (claude-opus-4-5 accepts up to high)".into()
                )
            )
        );
        // `xhigh` without `max`: max goes out as xhigh, and the note says so.
        adaptive.anthropic =
            Some(yoagent::provider::AnthropicCompat::default().with_max_effort(false));
        assert_eq!(
            effective_thinking_level(&adaptive, Max),
            (
                XHigh,
                Some(
                    "thinking: max asked; sent as xhigh (claude-opus-4-5 accepts up to xhigh)"
                        .into()
                )
            )
        );
        assert_eq!(effective_thinking_level(&adaptive, XHigh), (XHigh, None));
        // A proxy's own id: sent as asked, no note.
        let proxy = create_model_config("anthropic", "house-model", Some("http://127.0.0.1:9"));
        assert_eq!(effective_thinking_level(&proxy, Max), (Max, None));
    }

    #[test]
    fn lower_levels_are_never_touched() {
        for level in [
            ThinkingLevel::Off,
            ThinkingLevel::Minimal,
            ThinkingLevel::Low,
            ThinkingLevel::Medium,
            High,
        ] {
            for (p, m) in [
                ("anthropic", "claude-opus-4-5"),
                ("openrouter", "anthropic/claude-opus-4-5"),
                ("google", "gemini-2.5-pro"),
                ("deepseek", "deepseek-v4-flash"),
            ] {
                assert_eq!(sent(p, m, level), (level, None), "{p} {m} {level:?}");
            }
        }
    }

    #[test]
    fn openai_compat_reads_the_built_ceiling() {
        // The ceiling comes from the built config, not a copied table: a
        // config whose compat says Max sends max, the default (High) clamps,
        // and the note for the default says what yoyo knows, not what the
        // model accepts (#1382, reopened 2026-12-24).
        let mut mc = create_model_config("openai", "house-reasoner", Some("http://127.0.0.1:9"));
        let (lvl, note) = effective_thinking_level(&mc, Max);
        assert_eq!(lvl, High);
        assert_eq!(
            note.as_deref(),
            Some(
                "thinking: max asked; sent as high \
                 (yoyo has no entry for house-reasoner and sends at most high)"
            )
        );
        let compat = mc.compat.as_mut().unwrap();
        compat.max_reasoning_effort = ReasoningEffortCeiling::XHigh;
        // A declared ceiling (xai, gpt-5.5) may say what the model accepts.
        assert_eq!(
            effective_thinking_level(&mc, Max).1.as_deref(),
            Some("thinking: max asked; sent as xhigh (house-reasoner accepts up to xhigh)")
        );
        assert_eq!(effective_thinking_level(&mc, XHigh), (XHigh, None));
        mc.compat.as_mut().unwrap().max_reasoning_effort = ReasoningEffortCeiling::Max;
        assert_eq!(effective_thinking_level(&mc, Max), (Max, None));
    }

    /// OpenRouter translates xhigh/max to each model's supported efforts, so
    /// its arm's ceiling is Max: both are sent as asked, for any routed id.
    #[test]
    fn openrouter_sends_xhigh_and_max_as_asked() {
        for model in [
            "deepseek/deepseek-v4.1-flash-1017",
            "openai/gpt-5.5",
            "anthropic/claude-opus-4-5",
            "some-lab/unknown-model",
        ] {
            assert_eq!(sent("openrouter", model, Max), (Max, None), "{model}");
            assert_eq!(sent("openrouter", model, XHigh), (XHigh, None), "{model}");
        }
    }

    #[test]
    fn deepseek_and_gemini_rows() {
        assert_eq!(sent("deepseek", "deepseek-v4-flash", Max), (Max, None));
        let (lvl, note) = sent("deepseek", "deepseek-v4-flash", XHigh);
        assert_eq!(lvl, High);
        assert!(note.unwrap().contains("accepts high or max, not xhigh"));
        let (lvl, note) = sent("google", "gemini-2.5-pro", Max);
        assert_eq!(lvl, High);
        assert!(note.unwrap().contains("gemini-2.5-pro accepts up to high"));
    }

    /// yoagent 0.28.3 sends `XHIGH` to Gemini 4.0 Neon and Hydrogen
    /// (google.rs `gemini_4_neon_and_hydrogen_reach_xhigh`); clamping them to
    /// high here would under-send what the model accepts.
    #[test]
    fn gemini_4_neon_and_hydrogen_keep_xhigh() {
        for model in [
            "gemini-4-neon",
            "gemini-4-hydrogen",
            "models/gemini-4-neon",
            "gemini-4-neon@001",
            "gemini-4-neon-cyber-permissive",
        ] {
            assert_eq!(sent("google", model, XHigh), (XHigh, None), "{model}");
            let (lvl, note) = sent("google", model, Max);
            assert_eq!(lvl, XHigh, "{model}");
            let note = note.unwrap();
            assert!(note.contains("max asked; sent as xhigh"), "{note}");
            assert!(note.contains("accepts up to xhigh"), "{note}");
        }
        // Near misses yoagent caps at HIGH.
        for model in [
            "gemini-4-neon-image",
            "gemini-4.1-neon",
            "gemini-3.8-neon",
            "gemini-4-carbon",
        ] {
            let (lvl, note) = sent("google", model, XHigh);
            assert_eq!(lvl, High, "{model}");
            assert!(note.unwrap().contains("accepts up to high"), "{model}");
        }
    }

    #[test]
    fn clamp_note_matches_the_built_arm() {
        assert!(clamp_note("anthropic", "claude-opus-4-7", None, Max).is_none());
        assert!(clamp_note("anthropic", "claude-opus-4-6", None, XHigh).is_some());
        assert!(clamp_note("anthropic", "claude-opus-4-6", None, Max).is_none());
        assert!(clamp_note("anthropic", "claude-opus-4-5", None, Max).is_none());
    }

    #[test]
    fn census_of_arms_that_send_no_reasoning_field() {
        // #1398: every arm `create_model_config` builds, with its default
        // model, plus an unknown provider (the `_` arm). Pinned so a yoagent
        // preset gaining (or losing) the flag shows up here by name.
        // Every listed model of each arm is checked, and an arm counts only
        // if all of them agree, so a per-model preset flag cannot hide.
        let mut no_field: Vec<String> = Vec::new();
        for p in crate::cli::KNOWN_PROVIDERS
            .iter()
            .copied()
            .chain(["my-gateway"])
        {
            let mut models: Vec<String> = crate::cli::known_models_for_provider(p)
                .iter()
                .map(|m| m.to_string())
                .collect();
            models.push(crate::cli::default_model_for_provider(p));
            let verdicts: Vec<bool> = models
                .iter()
                .map(|m| sends_no_reasoning_field(&create_model_config(p, m, None)))
                .collect();
            assert!(
                verdicts.iter().all(|v| *v == verdicts[0]),
                "{p}: models disagree: {models:?} {verdicts:?}"
            );
            if verdicts[0] {
                no_field.push(p.to_string());
            }
        }
        no_field.sort();
        assert_eq!(no_field, CENSUS_NO_FIELD, "update the census in the commit");
    }

    // yoagent 0.28.3 presets, measured Day 299: none of these arms sets
    // `supports_reasoning_effort` or `supports_thinking_control`.
    const CENSUS_NO_FIELD: &[&str] = &[
        "cerebras",
        "custom",
        "groq",
        "minimax",
        "mistral",
        "my-gateway",
        "ollama",
        "zai",
    ];

    #[test]
    fn no_field_arm_says_so_for_every_asked_level() {
        use ThinkingLevel::{Low, Medium, Minimal, Off};
        let url = Some("http://127.0.0.1:9/v1");
        for level in [Minimal, Low, Medium, High, XHigh, Max] {
            let name = crate::commands::thinking_level_name(level);
            assert_eq!(
                clamp_note("custom", "qwen/qwen4-coder", url, level),
                Some(format!(
                    "thinking: {name} asked; this provider arm (custom) sends no \
                     reasoning field, so the model's default applies"
                )),
                "{name}"
            );
        }
        // Near-miss: off asks for nothing, so nothing to say.
        assert_eq!(clamp_note("custom", "qwen/qwen4-coder", url, Off), None);
        // Near-misses: arms that do send a field keep their old notes.
        assert_eq!(clamp_note("openai", "gpt-5.5", None, High), None);
        assert_eq!(clamp_note("deepseek", "deepseek-chat", None, High), None);
        assert_eq!(clamp_note("openrouter", "x/y", None, High), None);
    }

    #[test]
    fn switch_notes_wanted_rows() {
        // #1395: an asked level always computes notes; unasked only xhigh/max.
        assert!(switch_notes_wanted(ThinkingLevel::Off, true));
        assert!(!switch_notes_wanted(ThinkingLevel::Off, false));
        assert!(!switch_notes_wanted(High, false));
        assert!(switch_notes_wanted(XHigh, false));
        assert!(switch_notes_wanted(Max, false));
    }

    #[test]
    #[serial_test::serial]
    fn startup_thinking_flag_and_config_key_record_the_ask() {
        // #1395: the one cli.rs line, through the real parser, each parse on
        // a fresh thread (the bit is per thread in tests, so each starts
        // clear). Serial and keyed like cli_flag_slot_tests: with no key the
        // parser reaches the exit door.
        std::env::set_var("ANTHROPIC_API_KEY", "test-key");
        let parse = |args: &[&str], cfg: &[(&str, &str)]| {
            let args: Vec<String> = std::iter::once("yoyo")
                .chain(args.iter().copied())
                .map(String::from)
                .collect();
            let file = cfg
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect();
            std::thread::spawn(move || {
                crate::cli::parse_args_with_config(&args, file, String::new())
                    .expect("should parse");
                thinking_was_asked()
            })
            .join()
            .unwrap()
        };
        assert!(parse(&["--thinking", "off", "-p", "hi"], &[]));
        assert!(parse(&["-p", "hi"], &[("thinking", "off")]));
        assert!(!parse(&["-p", "hi"], &[])); // near-miss: nothing asked
    }
}
