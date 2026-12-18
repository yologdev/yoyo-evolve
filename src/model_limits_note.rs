//! The honest half of an OpenAI-compatible model id with no preset (Day 224).
//!
//! Day 223 gave `gpt-6-astra/sol/luna` exact-match presets on provider
//! `openai` (yoagent 0.25.8 added `gpt-6.1-sol`, #1037). Exact matching was
//! right, and it routes every OTHER id into
//! yoagent's base config: a 128K window and `max_tokens = 4096`, which caps
//! reasoning plus answer on every turn and used to say nothing. This module
//! does not invent limits for unknown ids (there is no source for them); it
//! makes the fallback say what it is assuming. `AgentConfig::build_agent`'s
//! arms are the consumers: OpenAI-compatible, google (since Day 238, #1021,
//! when membership moved from values to provenance), anthropic and bedrock
//! (since Day 241).

/// Providers whose server the user runs and configures themselves, so their
/// limits are the user's to set there: never warned about, though
/// `ModelConfig::local`/`ollama` give every id the same numbers.
pub(crate) const USER_RUN_SERVER_PROVIDERS: &[&str] = &["ollama", "custom"];

/// Two ids no provider has a preset for. Whatever a provider resolves them to
/// is, by construction, its guess for an id it does not know.
const PROBE_IDS: [&str; 2] = ["zz-unknown-a", "zz-unknown-b"];
/// The same for the GPT-6 family, which the openai arm sends to Responses
/// with that wire's own guessed limits (#1060); elsewhere it equals the above.
const GPT_6_PROBE_IDS: [&str; 2] = ["gpt-6-zz-unknown-a", "gpt-6-zz-unknown-b"];

/// `true` when `model` on `provider` runs on that provider's guess (#1021,
/// Day 238). Membership is provenance, not value (Day 224): the id resolves
/// to exactly the limits two unknown probe ids resolve to, the probes agree,
/// and nothing declares real limits for it (`declared_output_ceiling`, which
/// covers the anthropic/openai presets and deepseek's provider-wide one, or a
/// `vendor_preset`). Until Day 238 membership was `== 128K && == 4096` on a
/// hand list, which left google's 1M / 8192 guess and minimax's 1M / 4096
/// silent. Unknown providers are never resolved here.
pub(crate) fn runs_on_guessed_limits(provider: &str, model: &str) -> bool {
    !USER_RUN_SERVER_PROVIDERS.contains(&provider) && limits_are_guessed(provider, model)
}

/// The provenance half of [`runs_on_guessed_limits`] without its
/// "never warn about a server the user runs" exemption: `ollama` and `custom`
/// give every id the same guessed numbers, so their limits ARE a guess even
/// though the note stays silent for them. [`output_cap_source`] reads this,
/// because a local reasoning model is exactly who the 4,096 guess cuts off
/// (#1287).
pub(crate) fn limits_are_guessed(provider: &str, model: &str) -> bool {
    use crate::agent_builder::{create_model_config, declared_output_ceiling, vendor_preset};
    // A retired name (#1166) is unlisted but still runs with a base URL, on
    // its own arm's guessed limits, so it keeps the note.
    let resolvable = crate::providers::KNOWN_PROVIDERS.contains(&provider)
        || crate::providers::retired_provider_refusal(provider).is_some();
    if !resolvable {
        return false;
    }
    let limits = |id: &str| {
        let c = create_model_config(provider, id, None);
        (c.context_window, c.max_tokens)
    };
    let mine = limits(model);
    if declared_output_ceiling(provider, model, mine.1).is_some()
        || vendor_preset(provider, model).is_some()
    {
        return false;
    }
    let is_guess = |[a, b]: [&str; 2]| {
        let guess = limits(a);
        guess == limits(b) && mine == guess
    };
    is_guess(PROBE_IDS) || is_guess(GPT_6_PROBE_IDS)
}

/// The most yoyo will derive from a user's context window (#1287). Not a
/// model fact: it is the largest blind value another agent shipped
/// (opencode's 32000), and even that drew 400s from a strict gateway
/// (opencode #1735), so the derivation stops there and a user who knows more
/// sets `max_tokens` themselves.
pub(crate) const WINDOW_SIZED_MAX_TOKENS_CAP: u32 = 32_000;

/// Providers whose `build_agent` arm is NOT the OpenAI-compatible one: their
/// output cap is decided elsewhere (anthropic's generic config; google and
/// bedrock send no guessed cap, #1158/#1160), so a window never sizes it.
const NOT_OPENAI_COMPAT_ARMS: &[&str] = &["anthropic", "google", "bedrock"];

/// `true` when a user-given context window sizes the output cap on this
/// provider's arm. One predicate for the builder and for the note's words.
pub(crate) fn window_sizes_output(provider: &str) -> bool {
    !NOT_OPENAI_COMPAT_ARMS.contains(&provider)
}

/// Below this window a quarter of it is under yoagent's 4,096 guess, and
/// the guess as a floor would hand a reply most (or all) of the window.
pub(crate) const SMALL_WINDOW: u32 = 16_384;

/// A quarter of the window (the user's, or the one a server reported), at
/// most [`WINDOW_SIZED_MAX_TOKENS_CAP`]. From [`SMALL_WINDOW`] up it is never
/// below the provider's own guess; below it, it is always a quarter (at
/// least 1), because the guess as a floor gave a 4,096-token window a
/// 4,096-token cap. Superseded claim, recorded rather than erased: until
/// Day 291 this was "never below the provider's own guess (so nobody gets
/// less than before)", at every window size.
pub(crate) fn window_sized_max_tokens(guessed_max_tokens: u32, window: u32) -> u32 {
    let quarter = (window / 4).min(WINDOW_SIZED_MAX_TOKENS_CAP);
    if window < SMALL_WINDOW {
        quarter.max(1)
    } else {
        quarter.max(guessed_max_tokens)
    }
}

/// What every turn costs before the conversation has a word in it (#1287):
/// the composed system prompt, the registered tools' schemas, and the room
/// reserved for one reply (the output cap).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct FixedLoad {
    pub system_prompt_tokens: usize,
    pub tool_schema_tokens: usize,
    pub output_cap: u32,
}

impl FixedLoad {
    /// Prompt plus tools: what "yoyo's instructions and tools" take.
    pub(crate) fn instructions(&self) -> usize {
        self.system_prompt_tokens + self.tool_schema_tokens
    }
    /// Instructions plus one reply's reserve.
    pub(crate) fn total(&self) -> usize {
        self.instructions() + self.output_cap as usize
    }
}

/// The server's own setting for the window it loaded, by which probe
/// answered. Never yoyo's `context_window`: setting that skips the probe
/// and makes yoyo believe a window the server does not have.
pub(crate) fn server_window_remedy(kind: crate::server_window_probe::ServerKind) -> &'static str {
    use crate::server_window_probe::ServerKind;
    match kind {
        ServerKind::Ollama => {
            "set OLLAMA_CONTEXT_LENGTH on the Ollama server (e.g. 65536) or PARAMETER num_ctx \
in a Modelfile, then restart Ollama or reload the model"
        }
        ServerKind::LmStudio => "raise the context length when loading the model in LM Studio",
        ServerKind::LlamaCpp => "restart llama-server with a larger -c / --ctx-size",
        ServerKind::Vllm => "restart the vLLM server with a larger --max-model-len",
    }
}

/// The startup note for a window a local server reported that cannot hold
/// yoyo's fixed load (#1287). `server` is `Some` only when the window came
/// from the probe; a window the user set, or a model default, is `None` and
/// silent. Compared against the share of the window yoyo budgets for context
/// (`effective_tokens`, 80% in `configure_agent`), because past that the
/// first turn is already over the compaction budget.
pub(crate) fn server_window_too_small_note(
    model: &str,
    window: u32,
    load: FixedLoad,
    server: Option<crate::server_window_probe::ServerKind>,
    plain: bool,
) -> Option<String> {
    let kind = server?;
    let budget = (window as u64) * 80 / 100;
    if (load.total() as u64) <= budget {
        return None;
    }
    let marker = if plain { "warning: " } else { "\u{26a0} " };
    let shown = crate::cli::sanitize_for_display(model);
    let shown = crate::format::safe_truncate(&shown, UNKNOWN_MODEL_ID_MAX_BYTES);
    Some(format!(
        "{marker}the server loaded '{shown}' with a {window}-token context window, and yoyo's \
instructions and tools alone take about {instructions} tokens (plus {cap} reserved for each reply). \
Replies will be cut short or earlier input silently dropped. To fix it, {remedy}.",
        instructions = load.instructions(),
        cap = load.output_cap,
        remedy = server_window_remedy(kind),
    ))
}

/// Model ids already given [`server_window_too_small_note`], so a rebuild
/// (`/model`, `/think`, fallback) does not repeat it. Once per id per process.
static WARNED_SMALL_SERVER_WINDOW: std::sync::Mutex<Vec<(String, String)>> =
    std::sync::Mutex::new(Vec::new());

/// Print [`server_window_too_small_note`] on stderr, once per model id per
/// process. Like [`warn_once_if_guessing`], not quiet-gated: a window that
/// cannot hold the prompt is a failure the user would otherwise never see.
/// `fixed` is (system-prompt tokens, tool-schema tokens); the output cap is
/// read from this model's recorded [`OutputCapSource::FromServerWindow`], so
/// any other cap source (a user window, a guess, a preset) stays silent.
pub(crate) fn warn_once_if_server_window_too_small(
    model: &str,
    window: u32,
    fixed: (usize, usize),
    server: Option<crate::server_window_probe::ServerKind>,
) {
    let Some(OutputCapSource::FromServerWindow { cap, .. }) = output_cap_source_for(model) else {
        return;
    };
    let load = FixedLoad {
        system_prompt_tokens: fixed.0,
        tool_schema_tokens: fixed.1,
        output_cap: cap,
    };
    let plain = crate::format::is_plain_output();
    if let Some(note) = server_window_too_small_note(model, window, load, server, plain) {
        if first_unknown_limits_warning(&WARNED_SMALL_SERVER_WINDOW, "server-window", model) {
            eprintln!("{note}");
        }
    }
}

/// The remedy clause of `agent_builder::system_prompt_over_window_message`:
/// a probed window is raised on the server, any other via `context_window`.
pub(crate) fn over_window_raise(server: Option<crate::server_window_probe::ServerKind>) -> String {
    match server {
        Some(kind) => server_window_remedy(kind).to_string(),
        None => "raise `context_window`".to_string(),
    }
}

/// Tokens the tools' definitions add to every request, estimated as
/// chars / 4 of each tool's name, description and serialized JSON schema
/// (the same rough ratio as `estimate_tokens`; not a tokenizer, #1287).
pub(crate) fn tool_schema_tokens_estimate(tools: &[Box<dyn yoagent::types::AgentTool>]) -> usize {
    tools
        .iter()
        .map(|t| {
            let chars = t.name().chars().count()
                + t.description().chars().count()
                + t.parameters_schema().to_string().chars().count();
            chars / 4
        })
        .sum()
}

/// Where the output cap of a guessed-limits model came from, when nobody set
/// it (#1287). `None`: the user set `max_tokens`, or the model has real limits
/// (a preset), or this arm's cap is not ours to size.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum OutputCapSource {
    /// The provider's blind guess (yoagent's 4,096 on the OpenAI-compatible
    /// constructors): no preset, no window, no `max_tokens` from the user.
    Guessed(u32),
    /// Sized from the context window the user gave: [`window_sized_max_tokens`].
    FromWindow(u32),
    /// Sized the same way from the window a llama.cpp server reported
    /// (`n_ctx`, `server_window_probe`), never described as the user's.
    FromServerWindow { cap: u32, n_ctx: u32 },
}

/// Decide the output cap source for an OpenAI-compatible build.
/// `guessed_max_tokens` is the resolved config's `max_tokens`, read from
/// `create_model_config`, never a typed copy.
pub(crate) fn output_cap_source(
    provider: &str,
    model: &str,
    guessed_max_tokens: u32,
    user_max_tokens: Option<u32>,
    user_context_window: Option<u32>,
) -> Option<OutputCapSource> {
    if user_max_tokens.is_some()
        || !window_sizes_output(provider)
        || !limits_are_guessed(provider, model)
    {
        return None;
    }
    Some(match user_context_window {
        Some(w) => OutputCapSource::FromWindow(window_sized_max_tokens(guessed_max_tokens, w)),
        None => OutputCapSource::Guessed(guessed_max_tokens),
    })
}

/// The cap source of the agent last built for each model id, so the
/// output-limit note (which sees only the model id and `agent.max_tokens`,
/// `Some` only for a user-set cap) can say which cap the reply hit.
static OUTPUT_CAP_SOURCES: std::sync::Mutex<Vec<(String, OutputCapSource)>> =
    std::sync::Mutex::new(Vec::new());

/// Record (or clear, on `None`) the cap source for `model`. Every
/// OpenAI-compatible build calls this, so a rebuild with a user cap or a
/// preset id drops a stale entry.
pub(crate) fn record_output_cap_source(model: &str, source: Option<OutputCapSource>) {
    let mut store = crate::sync_util::lock_or_recover(&OUTPUT_CAP_SOURCES);
    store.retain(|(m, _)| m != model);
    if let Some(s) = source {
        store.push((model.to_string(), s));
    }
}

/// The cap source recorded for `model` by its last build, if any.
pub(crate) fn output_cap_source_for(model: &str) -> Option<OutputCapSource> {
    let store = crate::sync_util::lock_or_recover(&OUTPUT_CAP_SOURCES);
    store.iter().find(|(m, _)| m == model).map(|(_, s)| *s)
}

/// Bytes of a model id shown in [`unknown_model_limits_note`] before the cut.
const UNKNOWN_MODEL_ID_MAX_BYTES: usize = 200;

/// The one-line warning for an OpenAI-compatible model id that has no preset
/// and therefore runs on yoagent's guessed limits, or `None` when there is
/// nothing to say.
///
/// `window` and `max_tokens` are the **resolved** config's values (whatever
/// the base config actually set), never typed copies. Returns `None` when:
/// the user set `max_tokens` themselves (`user_max_tokens`: they chose, do not
/// nag), or [`runs_on_guessed_limits`] is false. When the user set
/// `context_window` but not `max_tokens`, only the output cap is reported,
/// because claiming a guessed window would be false. On google and bedrock
/// (#1158, #1160) the guessed `max_tokens` is never sent, so the note says
/// no output cap goes out instead of naming one.
///
/// The id is user/config-authored, so it is sanitized and capped on a char
/// boundary with an ASCII marker. Glyph-free (pure ASCII apart from the id's
/// own escaped text) under `plain`.
pub(crate) fn unknown_model_limits_note(
    provider: &str,
    model: &str,
    window: u32,
    max_tokens: u32,
    user_max_tokens: Option<u32>,
    user_context_window: Option<u32>,
    plain: bool,
) -> Option<String> {
    if user_max_tokens.is_some() || !runs_on_guessed_limits(provider, model) {
        return None;
    }
    let shown = crate::cli::sanitize_for_display(model);
    let shown = if shown.len() > UNKNOWN_MODEL_ID_MAX_BYTES {
        let head = crate::format::safe_truncate(&shown, UNKNOWN_MODEL_ID_MAX_BYTES);
        format!("{head}...[{} bytes elided]", shown.len() - head.len())
    } else {
        shown
    };
    let marker = if plain { "warning: " } else { "⚠ " };
    // #1158: GoogleProvider sends `maxOutputTokens` only from a user cap
    // (observed in tests/google_max_tokens_request.rs: no `generationConfig`
    // at all without one), so the 8192 guess in ModelConfig never goes
    // out and "capped at {max_tokens}" would be false for google.
    // #1160: BedrockProvider likewise sets `inferenceConfig.maxTokens` only
    // from a user cap with thinking off (tests/bedrock_max_tokens_request.rs
    // row (a): no `inferenceConfig` at all), so bedrock's 16000 guess is held.
    // #1198: with thinking on, yoagent 0.27.9 falls back to that guess and
    // sends it (raised above the budget if needed; row (g)), so the bedrock
    // sentence names both cases. The window guess IS used (compaction).
    let vendor = match provider {
        "google" => Some("Google"),
        "bedrock" => Some("Bedrock"),
        _ => None,
    };
    if let Some(vendor) = vendor {
        let when = if provider == "bedrock" {
            format!(
                "With thinking off, yoyo sends no output cap, so {vendor} applies the model's own \
default output limit; with thinking on, the guessed max_tokens = {max_tokens} goes out as the cap \
(raised above the thinking budget if it is not already above it)"
            )
        } else {
            format!("yoyo sends no output cap, so {vendor} applies the model's own default output limit")
        };
        let no_cap =
            format!("{when}; set max_tokens in .yoyo.toml (or pass --max-tokens) to cap replies");
        return Some(match user_context_window {
            Some(_) => {
                format!("{marker}no preset is known for {provider} model '{shown}'. {no_cap}.")
            }
            None => format!(
                "{marker}no preset is known for {provider} model '{shown}', so yoyo is using a \
guessed {window}-token context window. {no_cap}, and context_window (or --context-window) if \
the model's window differs."
            ),
        });
    }
    let assumed = match user_context_window {
        // #1287: on the OpenAI-compatible arms the cap was sized from the
        // window the user gave; say so rather than call it a bare guess.
        Some(w)
            if window_sizes_output(provider)
                && crate::server_window_probe::reported_window() == Some(w) =>
        {
            format!(
                "max_tokens = {max_tokens}, sized from the server's reported context ({field} = {w}; \
a quarter of it, at most {WINDOW_SIZED_MAX_TOKENS_CAP})",
                field = crate::server_window_probe::reported_window_field()
            )
        }
        Some(_) if window_sizes_output(provider) => format!(
            "max_tokens = {max_tokens}, sized from your context window (a quarter of it, at most \
{WINDOW_SIZED_MAX_TOKENS_CAP})"
        ),
        Some(_) => format!("max_tokens = {max_tokens}"),
        None => format!("a {window}-token context window and max_tokens = {max_tokens}"),
    };
    Some(format!(
        "{marker}no preset is known for {provider} model '{shown}', so yoyo is using guessed \
limits: {assumed}. Every reply (reasoning included) is capped at {max_tokens} output tokens. \
If the model allows more, set max_tokens and context_window in .yoyo.toml \
(or pass --max-tokens / --context-window)."
    ))
}

/// Print [`unknown_model_limits_note`] on stderr, once per `(provider, model)`
/// per process, for a resolved `config`. Not quiet-gated: stdout is untouched,
/// so `-p` consumers parse the same bytes. `build_agent` calls this from every
/// arm: anthropic, google, bedrock and OpenAI-compatible (anthropic and
/// bedrock since Day 241, #1021; bedrock has no presets, so every bedrock id,
/// its default included, is warned about until it gets real limits).
pub(crate) fn warn_once_if_guessing(
    provider: &str,
    model: &str,
    config: &yoagent::provider::ModelConfig,
    user_max_tokens: Option<u32>,
    user_context_window: Option<u32>,
) {
    let plain = crate::format::is_plain_output();
    let (w, m) = (config.context_window, config.max_tokens);
    if let Some(note) = unknown_model_limits_note(
        provider,
        model,
        w,
        m,
        user_max_tokens,
        user_context_window,
        plain,
    ) {
        if first_unknown_limits_warning(&WARNED_UNKNOWN_MODEL_LIMITS, provider, model) {
            eprintln!("{note}");
        }
    }
}

/// Keys `(provider, model)` already warned about by
/// [`unknown_model_limits_note`], so a rebuild (`/model`, `/think`, fallback)
/// does not repeat the line. Once per pair per process.
pub(crate) static WARNED_UNKNOWN_MODEL_LIMITS: std::sync::Mutex<Vec<(String, String)>> =
    std::sync::Mutex::new(Vec::new());

/// Record `(provider, model)` in `store`; `true` only the first time. Takes
/// the store as a parameter so tests drive a local `Mutex`.
pub(crate) fn first_unknown_limits_warning(
    store: &std::sync::Mutex<Vec<(String, String)>>,
    provider: &str,
    model: &str,
) -> bool {
    let mut seen = crate::sync_util::lock_or_recover(store);
    if seen.iter().any(|(p, m)| p == provider && m == model) {
        return false;
    }
    seen.push((provider.to_string(), model.to_string()));
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent_builder::create_model_config;

    /// The base config's real numbers, read from yoagent, never typed copies.
    fn base() -> (u32, u32) {
        let c = yoagent::provider::ModelConfig::openai("x", "x");
        (c.context_window, c.max_tokens)
    }

    /// The note exactly as `build_agent` would compute it for a given id on a
    /// given provider with no user overrides: limits come from the resolved
    /// `create_model_config`, the same producer the call site reads.
    fn note_for(provider: &str, model: &str, plain: bool) -> Option<String> {
        let c = create_model_config(provider, model, None);
        unknown_model_limits_note(
            provider,
            model,
            c.context_window,
            c.max_tokens,
            None,
            None,
            plain,
        )
    }

    /// The note for a provider that is never resolved (the check must refuse
    /// before calling `create_model_config`, which logs unknown providers).
    fn note_for_unresolved(provider: &str) -> Option<String> {
        unknown_model_limits_note(provider, "m", 1, 1, None, None, true)
    }

    #[test]
    fn unknown_openai_id_warns_with_real_base_limits_and_override_keys() {
        let (window, max) = base();
        // Premise, so a yoagent change to the base guess is noticed here.
        assert_eq!((window, max), (128_000, 4096), "base guess changed");
        // #1060 (Day 270): was `gpt-6.9-test`, which now runs on the Responses
        // guess (row below); a non-gpt-6 unknown id keeps the base guess.
        let out = note_for("openai", "gpt-5.9-test", true).expect("gpt-5.9-test must warn");
        assert_eq!(
            out,
            format!(
                "warning: no preset is known for openai model 'gpt-5.9-test', so yoyo is using \
guessed limits: a {window}-token context window and max_tokens = {max}. Every reply (reasoning \
included) is capped at {max} output tokens. If the model allows more, set max_tokens and \
context_window in .yoyo.toml (or pass --max-tokens / --context-window)."
            )
        );
    }

    /// #1060: an unknown gpt-6 id runs on Responses' guessed limits, read from
    /// yoagent, and must still warn with those numbers.
    #[test]
    fn unknown_gpt_6_id_warns_with_the_responses_guess() {
        let r = yoagent::provider::ModelConfig::openai_responses("x", "x");
        let out = note_for("openai", "gpt-6.2-sol", true).expect("gpt-6.2-sol must warn");
        assert!(
            out.contains(&format!(
                "a {}-token context window and max_tokens = {}.",
                r.context_window, r.max_tokens
            )),
            "{out}"
        );
    }

    #[test]
    fn day_223_preset_ids_stay_silent_near_miss() {
        for id in ["gpt-6-astra", "gpt-6-sol", "gpt-6-luna", "gpt-6.1-sol"] {
            assert_eq!(note_for("openai", id, false), None, "{id} has a preset");
        }
        // One character off a preset id: no preset, so it must warn. (Until
        // yoagent 0.25.8 this row was `gpt-6.1-sol`, which now has a preset.)
        assert!(note_for("openai", "gpt-6.9-test", false).is_some());
        assert!(note_for("openai", "gpt-6.1-sol-2", false).is_some());
        assert!(note_for("openai", "gpt-6-sol-2", false).is_some());
    }

    #[test]
    fn explicit_max_tokens_silences_it() {
        let (window, max) = base();
        assert_eq!(
            unknown_model_limits_note(
                "openai",
                "gpt-6.9-test",
                window,
                max,
                Some(4096),
                None,
                true
            ),
            None
        );
    }

    #[test]
    fn explicit_context_window_drops_the_window_claim_only() {
        let (window, max) = base();
        let out = unknown_model_limits_note(
            "openai",
            "gpt-6.9-test",
            window,
            max,
            None,
            Some(400_000),
            true,
        )
        .expect("output cap still applies");
        assert!(!out.contains(&window.to_string()), "{out}");
        assert!(out.contains(&format!("max_tokens = {max}")), "{out}");
    }

    /// #1021, Day 238: a gemini id with no preset gets `ModelConfig::google`'s
    /// per-id-agnostic guess (1M window, max_tokens 8192) and warns with the
    /// numbers it really runs on, read from the resolver, never typed here.
    /// #1157: the offered 2.5 ids now carry Google's published limits, so the
    /// guessing rows are ids Google does not list.
    #[test]
    fn google_ids_on_the_guess_warn_and_preset_ids_stay_silent() {
        let probe = create_model_config("google", PROBE_IDS[0], None);
        for id in ["gemini-zzz", "gemini-3.0-pro", "gemini-2.0-flash"] {
            let out = note_for("google", id, true).unwrap_or_else(|| panic!("{id} must warn"));
            // #1158: the wire carries no maxOutputTokens without a user cap
            // (tests/google_max_tokens_request.rs), so the note names the
            // window guess and says no cap is sent, never "capped at 8192".
            assert_eq!(
                out,
                format!(
                    "warning: no preset is known for google model '{id}', so yoyo is using \
a guessed {w}-token context window. yoyo sends no output cap, so Google applies the model's own \
default output limit; set max_tokens in .yoyo.toml (or pass --max-tokens) to cap replies, and \
context_window (or --context-window) if the model's window differs.",
                    w = probe.context_window,
                )
            );
            assert!(!out.contains(&probe.max_tokens.to_string()), "{out}");
        }
        // With the window set by the user, nothing is guessed that reaches
        // the wire or the budget's window, but the "no cap is sent" fact
        // still holds and is the whole note.
        let out = unknown_model_limits_note(
            "google",
            "gemini-zzz",
            probe.context_window,
            probe.max_tokens,
            None,
            Some(500_000),
            true,
        )
        .expect("google no-cap note still applies");
        assert_eq!(
            out,
            "warning: no preset is known for google model 'gemini-zzz'. yoyo sends no output \
cap, so Google applies the model's own default output limit; set max_tokens in .yoyo.toml (or \
pass --max-tokens) to cap replies."
        );
        // Near-miss: a non-google arm on a guess keeps the "capped at"
        // sentence (openai-compat sends ModelConfig.max_tokens as its
        // fallback, yoagent openai_compat.rs:431; read, not observed here).
        let out = note_for("openrouter", "vendor/some-model", true).unwrap();
        assert!(
            out.contains("Every reply (reasoning included) is capped at"),
            "{out}"
        );
        // Near-miss: the current google default has a vendor preset.
        assert_eq!(note_for("google", "gemini-3.8-flash", true), None);
        assert_eq!(note_for("google", "gemini-4-argon", true), None);
        // #1168: flash-lite is a yoagent preset since 0.27.7, not a guess.
        assert_eq!(note_for("google", "gemini-2.5-flash-lite", true), None);
        // Anthropic default (fleet preset) stays silent.
        assert_eq!(note_for("anthropic", "claude-opus-5-5", true), None);
    }

    /// #1166: `github` is unlisted, but `--provider github --base-url X` still
    /// runs through its own arm on guessed limits, so the note must still fire;
    /// a name that is neither listed nor retired stays unresolved.
    #[test]
    fn retired_provider_with_a_base_url_still_warns_on_guessed_limits() {
        assert!(!crate::providers::KNOWN_PROVIDERS.contains(&"github"));
        assert!(runs_on_guessed_limits("github", "some-model"));
        assert!(note_for("github", "some-model", true).is_some());
        // Near-miss: an unknown name is not resolved here (its own warning says
        // "treating unknown provider ... as OpenAI-compatible").
        assert!(!runs_on_guessed_limits("nosuch", "some-model"));
    }

    /// Anti-vacuous premise of the provenance check: for every provider the
    /// check can return `true` on, the two probe ids really resolve to equal
    /// limits, and for google those are the guess the gemini-2.x ids sit on.
    #[test]
    fn probe_ids_resolve_to_one_guess_per_provider() {
        for p in crate::providers::KNOWN_PROVIDERS {
            let a = create_model_config(p, PROBE_IDS[0], None);
            let b = create_model_config(p, PROBE_IDS[1], None);
            assert_eq!(
                (a.context_window, a.max_tokens),
                (b.context_window, b.max_tokens),
                "{p}: probes disagree, so 'same as an unknown id' means nothing here"
            );
        }
        let g = create_model_config("google", PROBE_IDS[0], None);
        let flash = create_model_config("google", "gemini-3.0-flash", None);
        assert_eq!(
            (g.context_window, g.max_tokens),
            (flash.context_window, flash.max_tokens)
        );
        assert_eq!(g.max_tokens, 8192, "google's guess changed; re-read #1021");
    }

    #[test]
    fn user_run_servers_and_declared_providers_stay_silent() {
        // ollama/custom: the user runs that server and sets its limits there.
        for p in USER_RUN_SERVER_PROVIDERS {
            assert_eq!(note_for(p, "some-unknown-model", true), None, "{p}");
        }
        // deepseek: one provider-wide preset yoyo declares (`declared_output_ceiling`).
        assert_eq!(note_for("deepseek", "some-unknown-model", true), None);
        // An unknown provider is not resolved at all (no stray stderr line).
        assert_eq!(note_for_unresolved("no-such-provider"), None);
        // Another arm on a guess does warn, naming its provider.
        let out = note_for("openrouter", "vendor/some-model", true).unwrap();
        assert!(
            out.contains("openrouter model 'vendor/some-model'"),
            "{out}"
        );
        // Unknown google ids now warn too (they were silent by value test).
        assert!(note_for("google", "some-unknown-model", true).is_some());
    }

    /// Population guard, by provenance (Day 224's lesson: membership is
    /// "this id gets the same limits as any unknown id", not "== 128K/4096").
    /// The set of providers whose unknown ids warn is derived through the
    /// note itself over `KNOWN_PROVIDERS`; the expected list is a counted
    /// register so a change shows up here by name.
    #[test]
    fn providers_whose_unknown_ids_run_on_a_guess_are_a_counted_register() {
        let mut guessing: Vec<&str> = crate::providers::KNOWN_PROVIDERS
            .iter()
            .copied()
            .filter(|p| note_for(p, "no-such-model-xyz", true).is_some())
            .collect();
        guessing.sort_unstable();
        let mut expected = vec![
            "anthropic",
            "bedrock",
            "cerebras",
            "google",
            "groq",
            "minimax",
            "mistral",
            "openai",
            "openrouter",
            "xai",
            "zai",
        ];
        expected.sort_unstable();
        assert_eq!(guessing, expected);
    }

    /// #1160 (Day 255): with thinking off, BedrockProvider sends
    /// `inferenceConfig.maxTokens` only from a user cap; with none the Converse
    /// body has no `inferenceConfig` at all (row (a) of
    /// tests/bedrock_max_tokens_request.rs). #1198 (yoagent 0.27.9): with
    /// thinking on it falls back to the guessed 16000 and sends it (row (g)).
    /// So the note names both cases, and the wire test fails if either drifts.
    #[test]
    fn bedrock_note_names_the_window_and_the_cap_per_thinking_state() {
        let c = create_model_config("bedrock", "amazon.nova-pro-v1:0", None);
        assert_eq!((c.context_window, c.max_tokens), (200_000, 16_000));
        assert_eq!(
            note_for("bedrock", "amazon.nova-pro-v1:0", true).as_deref(),
            Some(
                "warning: no preset is known for bedrock model 'amazon.nova-pro-v1:0', so yoyo \
is using a guessed 200000-token context window. With thinking off, yoyo sends no output cap, so \
Bedrock applies the model's own default output limit; with thinking on, the guessed max_tokens = \
16000 goes out as the cap (raised above the thinking budget if it is not already above it); set \
max_tokens in .yoyo.toml (or pass --max-tokens) to cap replies, and context_window (or \
--context-window) if the model's window differs."
            )
        );
        // With the window set by the user, only the cap facts remain.
        assert_eq!(
            unknown_model_limits_note(
                "bedrock",
                "amazon.nova-pro-v1:0",
                c.context_window,
                c.max_tokens,
                None,
                Some(300_000),
                true,
            )
            .as_deref(),
            Some(
                "warning: no preset is known for bedrock model 'amazon.nova-pro-v1:0'. With \
thinking off, yoyo sends no output cap, so Bedrock applies the model's own default output limit; \
with thinking on, the guessed max_tokens = 16000 goes out as the cap (raised above the thinking \
budget if it is not already above it); set max_tokens in .yoyo.toml (or pass --max-tokens) to cap \
replies."
            )
        );
        // A user cap silences it (that cap IS sent, row (b) of the wire test).
        assert_eq!(
            unknown_model_limits_note(
                "bedrock",
                "amazon.nova-pro-v1:0",
                c.context_window,
                1234,
                Some(1234),
                None,
                true,
            ),
            None
        );
    }

    /// Consumer-side register (#1037, Day 231): which providers' OWN built-in
    /// default model trips this warning. A user who only picks `--provider P`
    /// is warned on every run about a model yoyo chose for them, and capped at
    /// the base max_tokens. Read through the warning's own predicate over
    /// `KNOWN_PROVIDERS`, so the residue can only shrink by the number fixed.
    #[test]
    fn provider_defaults_that_trip_the_guessed_limits_warning_are_a_counted_register() {
        let mut tripping: Vec<&str> = Vec::new();
        for p in crate::providers::KNOWN_PROVIDERS {
            // ollama: local, the model id is whatever the user pulled.
            if *p == "ollama" {
                continue;
            }
            let model = crate::providers::default_model_for_provider(p);
            if note_for(p, &model, true).is_some() {
                tripping.push(p);
            }
        }
        tripping.sort_unstable();
        // Day 238 (#1021): `minimax` and `bedrock` joined when membership
        // moved from "== 128K/4096" to provenance. minimax's default runs on
        // its constructor's per-id guess (1M / 4096, the same harmful cap);
        // bedrock's on 200K / 16000 for every id.
        // Day 247 (#1037): `openrouter` left: its default is now the dotted
        // `anthropic/claude-sonnet-5.5`, mapped onto the anthropic preset.
        // Day 250 (#1119): xai, mistral and zai moved to preset ids and left
        // (shrank by exactly those three). The four left carry their reason
        // in `providers.rs`'s `DEFAULT_WITHOUT_PRESET`: yoagent ships no
        // preset for any of their ids.
        // #1166: `github` left with GitHub Models' retirement; it has no
        // default now (see retired_provider_with_a_base_url_still_warns...).
        let mut expected = vec!["groq", "cerebras", "minimax"];
        expected.sort_unstable();
        assert_eq!(
            tripping, expected,
            "fixing a provider's default removes it from this list; a new provider here \
means its default trips the guessed-limits warning (#1037)"
        );
        // Day 241 (#1021): every `build_agent` arm now calls the note. Day
        // 247 (#1116): bedrock's default maps onto the anthropic preset, so
        // its row left the list (shrank by exactly that one member).
        for silent in [
            "openai",
            "anthropic",
            "google",
            "deepseek",
            "openrouter",
            "bedrock",
            "xai",
            "mistral",
            "zai",
        ] {
            assert!(!tripping.contains(&silent), "{silent}");
        }
    }

    #[test]
    fn plain_mode_is_ascii_and_fancy_mode_has_marker() {
        let plain = note_for("openai", "gpt-6.9-test", true).unwrap();
        assert!(plain.is_ascii(), "{plain}");
        let fancy = note_for("openai", "gpt-6.9-test", false).unwrap();
        assert!(fancy.starts_with("⚠ "), "{fancy}");
    }

    #[test]
    fn hostile_id_is_sanitized_and_capped_on_a_char_boundary() {
        let hostile = "gpt-\x1b[2Jevil";
        assert!(hostile.as_bytes().contains(&0x1b), "fixture premise");
        let out = note_for("openai", hostile, true).unwrap();
        assert!(!out.as_bytes().contains(&0x1b), "{out:?}");

        let long = "é".repeat(300); // 600 bytes, 2-byte chars
        let out = note_for("openai", &long, true).unwrap();
        assert!(out.contains("bytes elided]"), "{out}");
        assert!(out.len() < long.len(), "id was capped");
    }

    #[test]
    fn warns_once_per_provider_model_pair() {
        let store = std::sync::Mutex::new(Vec::new());
        assert!(first_unknown_limits_warning(&store, "openai", "a"));
        assert!(!first_unknown_limits_warning(&store, "openai", "a"));
        assert!(first_unknown_limits_warning(&store, "openai", "b"));
        assert!(first_unknown_limits_warning(&store, "groq", "a"));
    }

    /// #1287: the cap a guessed-limits id gets from a user's window, with the
    /// guess read from the real producer (`create_model_config`), never typed.
    fn sized(
        provider: &str,
        model: &str,
        user_max: Option<u32>,
        window: Option<u32>,
    ) -> Option<OutputCapSource> {
        let guess = create_model_config(provider, model, None).max_tokens;
        output_cap_source(provider, model, guess, user_max, window)
    }

    #[test]
    fn a_user_window_sizes_the_output_cap_of_a_guessed_id() {
        // Premise: the blind guess on these arms is yoagent's 4096.
        for p in ["custom", "ollama", "openai", "groq"] {
            assert_eq!(
                create_model_config(p, "zz-reasoner", None).max_tokens,
                4096,
                "{p}"
            );
        }
        for p in ["custom", "ollama", "openai", "groq"] {
            let m = "zz-reasoner";
            assert_eq!(
                sized(p, m, None, Some(131_072)),
                Some(OutputCapSource::FromWindow(32_000)),
                "{p}"
            );
            assert_eq!(
                sized(p, m, None, Some(32_768)),
                Some(OutputCapSource::FromWindow(8192)),
                "{p}"
            );
            // From SMALL_WINDOW up, unchanged: a quarter, never below the guess.
            assert_eq!(
                sized(p, m, None, Some(16_384)),
                Some(OutputCapSource::FromWindow(4096)),
                "{p}"
            );
            // Below it (Day 291), always a quarter: the guess as a floor gave
            // a 4096-token window a 4096-token cap, the whole window.
            assert_eq!(
                sized(p, m, None, Some(8192)),
                Some(OutputCapSource::FromWindow(2048)),
                "{p}"
            );
            assert_eq!(
                sized(p, m, None, Some(4096)),
                Some(OutputCapSource::FromWindow(1024)),
                "{p}"
            );
            assert_eq!(
                sized(p, m, None, Some(1000)),
                Some(OutputCapSource::FromWindow(250)),
                "{p}"
            );
            // No window: the blind guess stays, and is labelled as one.
            assert_eq!(
                sized(p, m, None, None),
                Some(OutputCapSource::Guessed(4096)),
                "{p}"
            );
            // A user-set max_tokens always wins: nothing is derived.
            assert_eq!(sized(p, m, Some(1000), Some(131_072)), None, "{p}");
        }
    }

    #[test]
    fn a_user_window_leaves_preset_and_non_openai_compat_caps_alone() {
        // Preset ids keep their own numbers (deepseek is provider-wide).
        assert_eq!(
            sized("deepseek", "deepseek-chat", None, Some(131_072)),
            None
        );
        assert_eq!(
            sized("anthropic", "claude-opus-5-5", None, Some(131_072)),
            None
        );
        // Arms whose cap is decided elsewhere, even on a guessed id.
        assert!(limits_are_guessed("google", "gemini-zzz"));
        assert_eq!(sized("google", "gemini-zzz", None, Some(131_072)), None);
        assert_eq!(sized("bedrock", "zz-unknown", None, Some(131_072)), None);
        assert_eq!(sized("anthropic", "zz-unknown", None, Some(131_072)), None);
        // An unresolvable provider is never sized (same refusal as the note).
        assert_eq!(
            output_cap_source("nosuch", "m", 4096, None, Some(131_072)),
            None
        );
    }

    #[test]
    fn guessed_note_says_the_cap_was_sized_from_the_window() {
        let c = create_model_config("openai", "gpt-5.9-test", None);
        let n = window_sized_max_tokens(c.max_tokens, 131_072);
        let out = unknown_model_limits_note(
            "openai",
            "gpt-5.9-test",
            c.context_window,
            n,
            None,
            Some(131_072),
            true,
        )
        .expect("still a guessed id");
        assert!(
            out.contains("max_tokens = 32000, sized from your context window"),
            "{out}"
        );
        // Near-miss: anthropic does not size from the window, so no such claim.
        let c = create_model_config("anthropic", "zz-unknown", None);
        if let Some(out) = unknown_model_limits_note(
            "anthropic",
            "zz-unknown",
            c.context_window,
            c.max_tokens,
            None,
            Some(131_072),
            true,
        ) {
            assert!(!out.contains("sized from"), "{out}");
        }
    }

    #[test]
    fn small_windows_never_give_a_reply_more_than_a_quarter() {
        for w in [1, 4, 100, 4096, 8192, SMALL_WINDOW - 1] {
            let cap = window_sized_max_tokens(4096, w);
            assert!(cap >= 1 && cap <= w.max(4) / 4 + 1, "{w} -> {cap}");
        }
        assert_eq!(window_sized_max_tokens(4096, SMALL_WINDOW), 4096);
        assert_eq!(window_sized_max_tokens(4096, 65_536), 16_384);
        assert_eq!(window_sized_max_tokens(4096, 1_000_000), 32_000);
    }

    /// The load measured on Day 291 against a stub Ollama reporting 4096:
    /// ~2,663 tokens of prompt + tools with yoyo's default tool set (this
    /// split is round numbers of the same total), and the 1,024 cap.
    fn measured_load(cap: u32) -> FixedLoad {
        FixedLoad {
            system_prompt_tokens: 700,
            tool_schema_tokens: 1963,
            output_cap: cap,
        }
    }

    #[test]
    fn small_server_window_note_fires_at_4096_and_names_the_server_knob() {
        use crate::server_window_probe::ServerKind;
        let load = measured_load(window_sized_max_tokens(4096, 4096));
        for plain in [false, true] {
            let ollama =
                server_window_too_small_note("llama3", 4096, load, Some(ServerKind::Ollama), plain)
                    .expect("4096 cannot hold ~3,700 tokens of fixed load");
            assert!(ollama.contains("4096-token context window"), "{ollama}");
            assert!(ollama.contains("about 2663 tokens"), "{ollama}");
            assert!(ollama.contains("1024 reserved"), "{ollama}");
            assert!(ollama.contains("OLLAMA_CONTEXT_LENGTH"), "{ollama}");
            assert!(ollama.contains("PARAMETER num_ctx"), "{ollama}");
            assert_eq!(ollama.starts_with("warning: "), plain, "{ollama}");
        }
        let lms = server_window_too_small_note("m", 4096, load, Some(ServerKind::LmStudio), true)
            .unwrap();
        assert!(lms.contains("context length when loading the model in LM Studio"));
        let llama = server_window_too_small_note("m", 4096, load, Some(ServerKind::LlamaCpp), true)
            .unwrap();
        assert!(llama.contains("llama-server") && llama.contains("--ctx-size"));
        // Each server names its own knob, never another's.
        assert!(!lms.contains("OLLAMA") && !llama.contains("OLLAMA"));
        assert!(!lms.contains("ctx-size") && !lms.contains("num_ctx"));
        assert!(!llama.contains("num_ctx") && !llama.contains("LM Studio"));
        for note in [lms, llama] {
            assert!(!note.contains("context_window"), "{note}");
        }
    }

    #[test]
    fn small_server_window_note_is_silent_on_a_big_or_unprobed_window() {
        use crate::server_window_probe::ServerKind;
        // A roomy server window: silent, with its own (larger) cap.
        let big = measured_load(window_sized_max_tokens(4096, 65_536));
        for kind in [
            ServerKind::Ollama,
            ServerKind::LmStudio,
            ServerKind::LlamaCpp,
            ServerKind::Vllm,
        ] {
            assert_eq!(
                server_window_too_small_note("m", 65_536, big, Some(kind), false),
                None
            );
        }
        // The same tiny window NOT from a probe (user-set, model default):
        // silent, because the server's knob is not the user's lever there.
        let small = measured_load(1024);
        assert_eq!(
            server_window_too_small_note("m", 4096, small, None, false),
            None
        );
        // Near-miss on the threshold: exactly the 80% budget fits.
        let at = FixedLoad {
            system_prompt_tokens: 3276 - 1024,
            tool_schema_tokens: 0,
            output_cap: 1024,
        };
        assert_eq!(
            server_window_too_small_note("m", 4096, at, Some(ServerKind::Ollama), false),
            None
        );
        let over = FixedLoad {
            system_prompt_tokens: at.system_prompt_tokens + 1,
            ..at
        };
        assert!(
            server_window_too_small_note("m", 4096, over, Some(ServerKind::Ollama), false)
                .is_some()
        );
    }

    #[test]
    fn no_server_remedy_mentions_context_window() {
        use crate::server_window_probe::ServerKind;
        for kind in [
            ServerKind::Ollama,
            ServerKind::LmStudio,
            ServerKind::LlamaCpp,
            ServerKind::Vllm,
        ] {
            assert!(!server_window_remedy(kind).contains("context_window"));
        }
    }

    #[test]
    fn over_window_remedy_names_the_server_knob_for_a_probed_window() {
        use crate::server_window_probe::ServerKind;
        for plain in [false, true] {
            let user =
                crate::agent_builder::system_prompt_over_window_message(5000, 3276, None, plain);
            assert!(user.contains("raise `context_window`"), "{user}");
            for (kind, knob) in [
                (ServerKind::Ollama, "OLLAMA_CONTEXT_LENGTH"),
                (ServerKind::LmStudio, "LM Studio"),
                (ServerKind::LlamaCpp, "--ctx-size"),
                (ServerKind::Vllm, "--max-model-len"),
            ] {
                let m = crate::agent_builder::system_prompt_over_window_message(
                    5000,
                    3276,
                    Some(kind),
                    plain,
                );
                assert!(m.contains(knob), "{m}");
                assert!(!m.contains("context_window"), "{m}");
                assert!(m.contains("no room left for messages"), "{m}");
            }
        }
    }

    #[test]
    fn tool_schema_estimate_is_a_quarter_of_the_chars() {
        let perms = crate::cli::PermissionConfig::default();
        let dirs = crate::cli::DirectoryRestrictions::default();
        let tools = crate::tools::build_tools(true, &perms, &dirs, 10_000, false, vec![], None);
        let n = tool_schema_tokens_estimate(&tools);
        let chars: usize = tools
            .iter()
            .map(|t| {
                t.name().len() + t.description().len() + t.parameters_schema().to_string().len()
            })
            .sum();
        assert!(n > 0 && n <= chars / 4 + tools.len(), "{n} vs {chars}");
        assert_eq!(tool_schema_tokens_estimate(&[]), 0);
    }

    #[test]
    fn recorded_cap_source_is_replaced_and_cleared_per_model() {
        let m = "zz-record-test-model";
        record_output_cap_source(m, Some(OutputCapSource::FromWindow(8192)));
        assert_eq!(
            output_cap_source_for(m),
            Some(OutputCapSource::FromWindow(8192))
        );
        record_output_cap_source(m, Some(OutputCapSource::Guessed(4096)));
        assert_eq!(
            output_cap_source_for(m),
            Some(OutputCapSource::Guessed(4096))
        );
        record_output_cap_source(m, None);
        assert_eq!(output_cap_source_for(m), None);
    }

    /// Weak source-level guard: `build_agent` calls the emitter in exactly
    /// two arms (google since Day 238, and the OpenAI-compatible one), and
    /// neither the call sites nor the emitter is gated on `is_quiet()`.
    /// Proves the calls are present in the source, not that they fire.
    #[test]
    fn call_site_is_not_quiet_gated() {
        let quiet = ["is_", "quiet()"].concat();
        let src = include_str!("agent_builder.rs");
        let needle = ["model_limits_note::", "warn_once_if_guessing("].concat();
        assert_eq!(
            src.matches(&needle).count(),
            4,
            "anthropic + google + bedrock + openai-compat arms (Day 241, #1021)"
        );
        for (at, _) in src.match_indices(&needle) {
            let window = &src[src[..at].rfind("let output_ceiling").unwrap()..at + 300];
            assert!(!window.contains(&quiet), "{window}");
        }
        let me = include_str!("model_limits_note.rs");
        let body_at = me
            .find(&["fn ", "warn_once_if_guessing("].concat())
            .unwrap();
        let body = &me[body_at..body_at + me[body_at..].find("\n}\n").unwrap()];
        assert!(!body.contains(&quiet), "{body}");
    }
}
