//! Provider constants and utilities — known providers, API key env vars, default models.

/// Known provider names for the --provider flag.
pub const KNOWN_PROVIDERS: &[&str] = &[
    "anthropic",
    "openai",
    "google",
    "openrouter",
    "ollama",
    "xai",
    "groq",
    "deepseek",
    "mistral",
    "cerebras",
    "zai",
    "minimax",
    "bedrock",
    "custom",
];

/// Providers yoyo still recognises by name but lists nowhere (#1166), each with
/// the refusal shown when one is picked without a base URL. With a base URL the
/// name still runs, against the endpoint the user named: `create_model_config`
/// keeps a `github` arm for exactly that. Not in [`KNOWN_PROVIDERS`], so no
/// list, completion, hint or default reads them.
pub const RETIRED_PROVIDERS: &[(&str, &str)] = &[("github", GITHUB_MODELS_RETIRED)];

/// The refusal for a [retired](RETIRED_PROVIDERS) provider, or `None`.
pub fn retired_provider_refusal(provider: &str) -> Option<&'static str> {
    RETIRED_PROVIDERS
        .iter()
        .find(|(name, _)| *name == provider)
        .map(|(_, msg)| *msg)
}

/// Get the environment variable name that holds the API key for a provider.
pub fn provider_api_key_env(provider: &str) -> Option<&'static str> {
    match provider {
        "openai" => Some("OPENAI_API_KEY"),
        "google" => Some("GOOGLE_API_KEY"),
        "groq" => Some("GROQ_API_KEY"),
        "xai" => Some("XAI_API_KEY"),
        "deepseek" => Some("DEEPSEEK_API_KEY"),
        "openrouter" => Some("OPENROUTER_API_KEY"),
        "mistral" => Some("MISTRAL_API_KEY"),
        "cerebras" => Some("CEREBRAS_API_KEY"),
        "zai" => Some("ZAI_API_KEY"),
        "minimax" => Some("MINIMAX_API_KEY"),
        "bedrock" => Some("AWS_ACCESS_KEY_ID"),
        "anthropic" => Some("ANTHROPIC_API_KEY"),
        _ => None,
    }
}

/// Every variable yoyo reads a provider's own key from, first match wins
/// (#1064). The names are yoagent's `resolve_api_key` table for that provider,
/// in its order: that table is private in yoagent 0.25, so it is mirrored here
/// and `providers_key_tests.rs` checks the mirror against the real resolver in
/// a child process <!-- yoagent-version-claim: 0.28 -->. `provider_api_key_env`
/// still returns one name (the pre-#1064 one) for hints and the wizard.
pub fn provider_api_key_vars(provider: &str) -> &'static [&'static str] {
    match provider {
        "anthropic" => &["ANTHROPIC_API_KEY"],
        "openai" => &["OPENAI_API_KEY"],
        "google" => &["GEMINI_API_KEY", "GOOGLE_API_KEY"],
        "xai" => &["XAI_API_KEY"],
        "groq" => &["GROQ_API_KEY"],
        "deepseek" => &["DEEPSEEK_API_KEY"],
        "mistral" => &["MISTRAL_API_KEY"],
        "zai" => &["ZAI_API_KEY"],
        "minimax" => &["MINIMAX_API_KEY"],
        "openrouter" => &["OPENROUTER_API_KEY"],
        "cerebras" => &["CEREBRAS_API_KEY"],
        // yoyo-own: main.rs `apply_bedrock_credentials` joins this access key with
        // AWS_SECRET_ACCESS_KEY; yoagent's bearer-token name would be misjoined there.
        "bedrock" => &["AWS_ACCESS_KEY_ID"],
        _ => &[],
    }
}

/// The provider's own key from `lookup`, trying `provider_api_key_vars` in
/// order; empty values count as unset. `None` sends the caller to its
/// generic `API_KEY` fallback (never `ANTHROPIC_API_KEY` for another provider, #1170).
pub fn find_provider_key(
    provider: &str,
    lookup: impl Fn(&str) -> Option<String>,
) -> Option<String> {
    provider_api_key_vars(provider)
        .iter()
        .find_map(|var| lookup(var).filter(|k| !k.is_empty()))
}

/// Get well-known model names for a provider (for diagnostic suggestions).
/// Returns a slice of commonly-used model identifiers.
///
/// Membership also silences the "Unknown model" warning, so an id written
/// here from memory hides from the one check that would catch it. Ids
/// checked against vendor pages and dropped are in `IDS_NO_VENDOR_SERVES`
/// (tests below, #1147). Superseded (Day 275): this said "the non-Claude rows
/// are otherwise unsourced yet". Now `every_offered_id_has_an_outside_authority`
/// walks every provider: each offered id needs a yoagent preset or price row
/// or a vendor-docs row in `SOURCED_IDS` (user-run servers exempt by name).
/// Superseded (Day 275, later): a third exit, the shrink-only
/// `PENDING_SOURCE_1147` list, held the minimax and cerebras defaults until
/// they were swapped; it is deleted, and
/// `no_provider_default_is_pending_an_outside_authority` holds every default.
pub fn known_models_for_provider(provider: &str) -> &'static [&'static str] {
    match provider {
        // The default leads: the 404 hint's switch line names `[0]`, and the
        // `Unknown model` warning shows the first five. Every id here must be a
        // yoagent preset or a yoagent price row
        // (`every_offered_claude_id_is_known_to_yoagent`), so a retired or
        // made-up id (#1144: sonnet-4-5, sonnet-4-7, sonnet-4-20250514) fails a
        // test instead of being offered. `claude-fable-5-1` is left off on
        // purpose: the preset path resolves it (cli.rs #941 test).
        "anthropic" => &[
            "claude-opus-5-5",
            "claude-sonnet-5-5",
            "claude-haiku-5-5",
            "claude-opus-5",
            "claude-fable-5",
            "claude-opus-4-8",
            "claude-sonnet-5",
            "claude-opus-4-7",
            "claude-opus-4-6",
            "claude-sonnet-4-6",
            "claude-haiku-4-5",
            "claude-haiku-4-5-20251001",
        ],
        "openai" => &[
            // #1060: named on OpenAI's "Using GPT-6.2" guide
            // (developers.openai.com/api/docs/guides/latest-model); no yoagent
            // preset yet, so limits are generic and `model_limits_note` warns.
            "gpt-6.2-sol",
            "gpt-6.2-astra",
            "gpt-5",
            "gpt-5-mini",
            "gpt-5.5",
            "gpt-4o",
            "gpt-4o-mini",
            "gpt-4.1",
            "gpt-4.1-mini",
            // #1147 (Day 275): gpt-4.1-nano, o3-mini, o4-mini (only snapshot shut
            // down) and codex-mini (no such page) dropped: IDS_NO_VENDOR_SERVES.
            "o3",
        ],
        // #1118: every id here is a yoagent preset or on Google's models page
        // (`every_offered_gemini_id_is_a_yoagent_preset_or_on_googles_page`).
        // #1162: 2.5 Pro/Flash are not offered (deprecated, closed to new
        // users, rerouted 2026-12-01: see IDS_NO_VENDOR_SERVES); current ids
        // come first so the warning's five name them.
        "google" => &[
            "gemini-4-argon",
            "gemini-3.8-flash",
            "gemini-3.6-flash",
            "gemini-3.1-pro-preview",
            "gemini-3.5-flash-lite",
            "gemini-3.1-flash-lite",
            "gemini-3-flash-preview",
            "gemini-2.5-flash-lite",
        ],
        // #1147 (Day 275): the llama-4 short forms were never Groq ids and both
        // long forms are shut down (IDS_NO_VENDOR_SERVES). The two left are on
        // Groq's models page as Enterprise-only since 2026-08-16 (SOURCED_IDS).
        "groq" => &["llama-3.3-70b-versatile", "llama-3.1-8b-instant"],
        // #1147 (Day 273): only grok-4.7 is offered. grok-4, grok-4-mini,
        // grok-3 and grok-3-mini are off: grok-3 was retired 2026-05-15
        // (docs.x.ai/developers/migration/may-15-retirement) and the other
        // three are absent from xAI's models and pricing pages (read
        // 2026-11-28); each row with its source is in IDS_NO_VENDOR_SERVES.
        // grok-4.7 is also the only id with a yoagent preset and price row.
        "xai" => &["grok-4.7"],
        // `deepseek-flash` is the id the evolve loop actually runs on (2026-09-15);
        // `deepseek-v4-pro` remains the legacy id for the same routed backend.
        // Listed first because it is the current one — this slice is only used for
        // membership tests and "did you mean" suggestions, so order is cosmetic.
        "deepseek" => &["deepseek-flash", "deepseek-v4-pro", "deepseek-v4-flash"],
        "mistral" => &[
            "mistral-large-4",
            "mistral-large-latest",
            "mistral-small-latest",
            "codestral-latest",
        ],
        // #1147 (Day 275): llama-3.3-70b was deprecated 2026-02-16
        // (IDS_NO_VENDOR_SERVES); these are the two ids on Cerebras's
        // Shared-inference models overview (SOURCED_IDS).
        "cerebras" => &["gpt-oss-120b", "qwen-3.8-27b"],
        // #1147 (Day 275): glm-4-plus/-air/-flash are absent from Z.ai's
        // pricing page (IDS_NO_VENDOR_SERVES); these two have yoagent presets.
        "zai" => &["glm-5.3", "glm-5.3-flash"],
        // #1147 (Day 275): MiniMax's chat API reference accepts only MiniMax-M3
        // and MiniMax-M3.1-Flash. Every M2.x id and M1 is dropped
        // (IDS_NO_VENDOR_SERVES); M2.7 was retired 2026-11-18 and stopped
        // being the default the same day this list was emptied of it.
        "minimax" => &["MiniMax-M3", "MiniMax-M3.1-Flash"],
        "bedrock" => &[
            "anthropic.claude-sonnet-4-6",
            "anthropic.claude-opus-5-5",
            "anthropic.claude-haiku-4-5-20251001-v1:0",
            "amazon.nova-pro-v1:0",
            "amazon.nova-lite-v1:0",
        ],
        "ollama" => &["llama3.2", "llama3.1", "codellama", "mistral"],
        _ => &[],
    }
}

/// OpenRouter's `anthropic/<id>` as the anthropic preset id (#1037): the
/// prefix dropped and each dot between two digits made a dash, so
/// `anthropic/claude-sonnet-5.5` (OpenRouter's only spelling) and the dashed
/// form both reach `claude-sonnet-5-5`. `None` without the prefix, for an
/// empty id, and for a `:variant` (`:batch` is priced differently).
pub(crate) fn openrouter_anthropic_preset_id(model: &str) -> Option<String> {
    let id = model.strip_prefix("anthropic/")?;
    if id.is_empty() || id.contains(':') {
        return None;
    }
    let b = id.as_bytes();
    let digit = |i: Option<usize>| i.and_then(|i| b.get(i)).is_some_and(u8::is_ascii_digit);
    Some(
        id.char_indices()
            .map(|(i, c)| match c {
                '.' if digit(i.checked_sub(1)) && digit(Some(i + 1)) => '-',
                _ => c,
            })
            .collect(),
    )
}

/// yoagent's OpenRouter preset for `model`, trying an `anthropic/` id's dotted
/// twin when yoagent refuses the dashed spelling (#1117): yoagent 0.27.2 knows
/// `anthropic/claude-opus-4.6` (price-table limits, no named preset) but not
/// `anthropic/claude-opus-4-6`, the spelling a config may carry. The twin is
/// yoagent's own OpenRouter rule (a trailing `-{major}-{minor}` is written
/// `-{major}.{minor}`), so a dashed id resolves exactly when its dotted twin
/// does: no hand-kept list. `:variant`s (`:batch` is half price) are never
/// respelled, and other vendors keep yoagent's refusal.
pub(crate) fn openrouter_routed_preset(model: &str) -> Option<yoagent::provider::ModelConfig> {
    use yoagent::provider::ModelConfig;
    ModelConfig::preset("openrouter", model)
        .or_else(|| {
            let id = model.strip_prefix("anthropic/")?;
            let num = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
            let (head, minor) = id.rsplit_once('-')?;
            if id.contains(':')
                || !num(minor)
                || !head.rsplit_once('-').is_some_and(|(_, m)| num(m))
            {
                return None;
            }
            let mut p = ModelConfig::preset("openrouter", &format!("anthropic/{head}.{minor}"))?;
            (p.id, p.name) = (model.to_string(), model.to_string());
            Some(p)
        })
        .or_else(|| openrouter_deepseek_preset(model))
}

/// The vendor's own id for a model `provider` rejects under a router's
/// spelling (#1275): DeepSeek serves V4.1 Flash as `deepseek-flash`, and a
/// live call with `deepseek-v4.1-flash` (OpenRouter's spelling, minus the
/// prefix) returned 400 on 2026-12-05. The id is never rewritten; the
/// "Unknown model" warning names the real one.
pub(crate) fn vendor_id_for_router_spelling(provider: &str, model: &str) -> Option<&'static str> {
    match (provider, model) {
        ("deepseek", "deepseek-v4.1-flash") => Some("deepseek-flash"),
        _ => None,
    }
}

/// DeepSeek V4.x behind OpenRouter (#1275): yoagent 0.27.9 has no `deepseek`
/// row in its OpenRouter vendor table, so these ids ran on the generic guess
/// (128K window, 4096-token output). The limits are DeepSeek's own, read
/// 2026-12-05: `GET https://api.deepseek.com/models` gives context_window
/// 1,048,576 and max_output_tokens 393,216 (the "1M" / "384K" printed on
/// https://api-docs.deepseek.com/quick_start/pricing) for `deepseek-flash` (V4.1 Flash, which also serves the legacy
/// `deepseek-v4-flash`) and `deepseek-v4-pro`. OpenRouter's own 943,718
/// `max_completion_tokens` is a router figure, not the model's, so it is not
/// used. `max_tokens` follows the provider `deepseek` arm, which sends the
/// model's full output maximum (`ModelConfig::deepseek`). No price is copied:
/// OpenRouter bills its own rate. Any other `deepseek/*` id (and any
/// `:variant`) keeps the guess and its warning. Upstream ask: #1279.
/// Superseded Day 293 (yoagent 0.28.2, yoagent#478): `ModelConfig::preset`
/// now has these three ids and answers first in `openrouter_routed_preset`,
/// with its own 64,000-token output cap, so this fallback no longer decides
/// any id it lists. Kept until deleted on its own.
fn openrouter_deepseek_preset(model: &str) -> Option<yoagent::provider::ModelConfig> {
    const IDS: &[&str] = &[
        "deepseek/deepseek-v4.1-flash",
        "deepseek/deepseek-v4-flash",
        "deepseek/deepseek-v4-pro",
    ];
    if !IDS.contains(&model) {
        return None;
    }
    let mut p = yoagent::provider::ModelConfig::deepseek(model, model);
    p.provider = "openrouter".into();
    p.base_url = "https://openrouter.ai/api/v1".into();
    p.compat = Some(yoagent::provider::OpenAiCompat::openrouter());
    p.cost = None;
    (p.context_window, p.max_tokens) = (1_048_576, 393_216);
    Some(p)
}

/// The `max_tokens` a Bedrock agent sends (#1173, #1198): one rule per
/// thinking state, never two computing the same cell.
///
/// Thinking on: yoagent 0.27.9's `build_bedrock_body` is the only rule. It
/// sends the request's cap, else the `ModelConfig`'s (the preset's output
/// maximum for a Claude id, the 16000 guess otherwise), raised to budget +
/// 1024 when not above the budget, so this returns just the user's cap.
///
/// Thinking off: yoagent sends only an explicit cap, so this is the only
/// rule. For an id yoagent's Bedrock preset covers (a Claude id) it returns
/// the preset's output maximum: the length a reply may reach then does not
/// depend on the thinking level (with thinking on yoagent sends that same
/// value), it matches what yoagent's first-party Anthropic path sends, and an
/// omitted `maxTokens` is left to a Bedrock default AWS documents as the model
/// maximum and one third-party report (litellm) saw as 4096. The cost: Bedrock
/// reserves that cap against the account's tokens-per-minute quota while a
/// request runs. An id with no preset keeps no cap, as `model_limits_note`
/// tells the user. A user cap is returned as given in both states.
pub(crate) fn bedrock_max_tokens(model: &str, user: Option<u32>, thinking_on: bool) -> Option<u32> {
    if thinking_on {
        return user;
    }
    user.or_else(|| yoagent::provider::ModelConfig::preset("bedrock", model).map(|p| p.max_tokens))
}

/// Whether `model` is a **known** id for `provider`.
///
/// One matching rule, consulted by every surface that asks "is this id known?"
/// — the startup warning (`cli::unknown_model_warning`) and the model-config
/// path (`agent_builder::anthropic_preset`) must not disagree, because they
/// take the same input. #941: `--model claude-fable-5-1` resolved to the Fable
/// preset and priced correctly, while the warning used an *exact* list match
/// and told the user the model was unknown on every turn.
///
/// The rule is the union of two sources: the provider's own suggested list, or
/// — **for `anthropic` only** — the fleet preset table, which is prefix-matched
/// so a dated or suffixed id (`claude-haiku-4-5-20251001`, `claude-fable-5-1`)
/// resolves. The prefix list is never copied here; it is read through the same
/// lookup `create_model_config` uses, so the next rename cannot make the two
/// rules drift apart again.
///
/// The provider scoping is the half that matters: a Claude id under
/// `provider = "deepseek"` is **not** known and must keep warning. The presets
/// are Anthropic's, so resolving them under another provider would trade the
/// false positive this fixes for a false negative in its place.
pub fn model_is_known_for_provider(provider: &str, model: &str) -> bool {
    let known = known_models_for_provider(provider);
    if !known.is_empty() && known.contains(&model) {
        return true;
    }
    (provider == "anthropic" && crate::agent_builder::anthropic_preset(model).is_some())
        || (provider == "openai" && crate::agent_builder::openai_preset(model).is_some())
        || crate::agent_builder::vendor_preset(provider, model).is_some()
        || yoagent::provider::ModelConfig::preset(provider, model).is_some()
}

/// [`known_models_for_provider`] plus every yoagent preset id for `provider`
/// that is not already on it, appended so the existing order (and the first
/// five the `Unknown model` warning shows) is unchanged. Derived from
/// `ModelConfig::presets()`, never hand-typed (#1037).
pub fn known_model_ids_with_presets(provider: &str) -> Vec<String> {
    let mut ids: Vec<String> = known_models_for_provider(provider)
        .iter()
        .map(|id| id.to_string())
        .collect();
    for preset in yoagent::provider::ModelConfig::presets() {
        if preset.provider == provider && !ids.contains(&preset.id) {
            ids.push(preset.id);
        }
    }
    ids
}

/// Get the default model for a given provider.
pub fn default_model_for_provider(provider: &str) -> String {
    match provider {
        // The openai default is `gpt-6-sol` (#1037, Day 231), chosen by the same
        // three checks as the anthropic default below: `openai_preset` matches it
        // exactly, it is priced in yoagent's bundled prices, and the preset's
        // max_tokens is within `GPT_6_OUTPUT_MAXIMUM`. So a user who only picks
        // `--provider openai` gets real limits and a real `/cost`. The old `gpt-5`
        // had no preset and tripped yoyo's own guessed-limits warning (4096 output
        // tokens) on every run. `gpt-6.1-sol` (Codex's default) gained a preset and
        // a price in yoagent 0.25.8; switching the default to it is a separate
        // slice of #1037, not yet made.
        // Sol over astra/luna because sol is the tier the reference peer defaults to.
        "openai" => "gpt-6-sol".into(),
        // The google default is `gemini-3.8-flash` (#1021, Day 237) by the same
        // three checks: `vendor_preset` covers it, the bundled table prices it,
        // and its request default fits the declared ceiling (65,536). The old
        // `gemini-2.5-flash` has no yoagent preset, so it ran on guessed limits.
        "google" => "gemini-3.8-flash".into(),
        // #1037 (Day 247): OpenRouter lists Anthropic ids with dots only.
        // Both sonnet-5.5 and sonnet-4.6 now map onto an anthropic preset
        // (#1116), so limits no longer separate them; the reason sonnet-5.5
        // stays is price: OpenRouter lists it at $2/$10 per M in/out against
        // sonnet-4.6's $3/$15 (its /api/v1/models, read 2026-11-05).
        "openrouter" => "anthropic/claude-sonnet-5.5".into(),
        // No preset by nature: a user-run server, limits come from it (#1119,
        // `DEFAULT_WITHOUT_PRESET` in this file's tests holds the reason).
        "ollama" => "llama3.2".into(),
        // #1119 (Day 250): `grok-4.7` over the old `grok-4`, by the three
        // checks: `vendor_preset` matches it exactly (500K window, 64K
        // output; xAI publishes no output cap, so there is no ceiling to
        // exceed), and the bundled table prices it at $2/$6 per M (yoagent's
        // preset; $4/$12 for a prompt of 200K or more, +10% on us.api.x.ai).
        // `grok-4` had no preset: it ran on a guessed 128K / 4096-output
        // config, which cuts a long file write short, and /cost billed it
        // at an estimated $3/$15. So the move is cheaper AND gives real
        // limits. A user with `provider = "xai"` and no `model` silently
        // moves to grok-4.7. Superseded (#1147, Day 273): this said
        // "`--model grok-4` still reaches the old one"; xAI's pages no longer
        // list grok-4, and its dated release grok-4-0709 now redirects to
        // grok-4.3 (docs.x.ai/developers/migration/may-15-retirement).
        "xai" => "grok-4.7".into(),
        // No preset by necessity: yoagent ships none for any groq id, so the
        // default runs on guessed limits and says so (#1119, `DEFAULT_WITHOUT_PRESET`).
        "groq" => "llama-3.3-70b-versatile".into(),
        // The default stays `deepseek-v4-pro` on purpose. `deepseek-flash`
        // (V4.1-Flash) is where requests are routed from 2026-09-14, so promoting
        // it is defensible — but a default is product-visible: anyone who relies
        // on `provider = "deepseek"` with no explicit `model` would silently move
        // to a different model. This task makes the configured model *visible and
        // priced*; changing what an existing user gets is a separate, deliberate
        // decision and is not bundled into a lookup-table fix (the module-size
        // task's own lesson about widening a verified narrow change).
        "deepseek" => "deepseek-v4-pro".into(),
        // #1119 (Day 250): `mistral-large-4` over `mistral-large-latest`.
        // It has a `vendor_preset` (1M window, 32K output; Mistral publishes
        // no output cap) and a bundled price of $0.70/$2.10 per M, against
        // the $0.50/$1.50 yoyo's table bills any `mistral-large*` id. So this
        // costs a no-config user more, and it is a Public Preview model. Why
        // move anyway: the alias ran on a guessed 4096-token output limit,
        // too small for a coding agent's file writes, and Mistral's models
        // page (read 2026-11-05) lists Mistral Large 3 (`mistral-large-2512`)
        // as deprecated since 2026-10-31, retiring 2027-04-30, with Large 4
        // named as its replacement. Users with `provider = "mistral"` and no
        // `model` silently move; `--model mistral-large-latest` still works.
        "mistral" => "mistral-large-4".into(),
        // No preset by necessity: yoagent ships none for any cerebras id, so the
        // default runs on guessed limits and says so (#1119, `DEFAULT_WITHOUT_PRESET`).
        // #1147 (Day 275): `gpt-oss-120b`, the id Cerebras's deprecation page
        // recommends migrating to, over `llama-3.3-70b` (deprecated 2026-02-16).
        // Users with `provider = "cerebras"` and no `model` silently move.
        "cerebras" => "gpt-oss-120b".into(),
        // #1119 (Day 250): `glm-5.3`, Z.ai's current flagship, over the
        // 2024 flagship `glm-4-plus`. It has a `vendor_preset` (1M window,
        // 128K output, Z.ai's published cap) and a bundled price of
        // $1.40/$4.40 per M against glm-4-plus's $0.70/$0.70 in yoyo's table,
        // so output costs a no-config user ~6x more, and GLM-5.3 always
        // reasons. Why move anyway: glm-4-plus ran on a guessed 4096-token
        // output limit, and it is absent from Z.ai's pricing page (read
        // 2026-11-05), so it may not be served at all. A cheaper preset
        // exists (`glm-5.3-flash`, $0.15/$0.50) for users who pick it.
        // Users with `provider = "zai"` and no `model` silently move.
        "zai" => "glm-5.3".into(),
        // No preset by necessity: yoagent ships none for any minimax id, so the
        // default runs on guessed limits and says so (#1119, `DEFAULT_WITHOUT_PRESET`).
        // #1147 (Day 275): `MiniMax-M3` over `MiniMax-M2.7`, which MiniMax
        // retired 2026-11-18 (platform.minimax.io/docs/faq/models: requests
        // "will no longer work"). Users with no `model` silently move.
        "minimax" => "MiniMax-M3".into(),
        "bedrock" => "anthropic.claude-sonnet-4-6".into(),
        // The anthropic (and unknown-provider) default is `claude-opus-5-5` by
        // decision, checked Day 230 (#1037) rather than picked as "newest": it has
        // a yoagent preset (`anthropic_preset`, most-specific arm) with bundled
        // pricing ($4/$20, below the $5/$25 Opus 4.6 it replaces), and a
        // no-config run sends the preset's 64K `max_tokens`, under the 128000
        // `anthropic_output_maximum`. A future change needs the same three checks.
        _ => "claude-opus-5-5".into(),
    }
}

/// #1103: `Some(refusal)` when `provider` is not a known name AND no base URL
/// was given, so startup can refuse (exit 2) before any network call.
///
/// Who reaches the refused branch: anyone who mistypes a provider, on the
/// `--provider` flag or `provider = "..."` in `.yoyo.toml`. Nobody chooses it:
/// before this, the typo silently became an OpenAI-compatible client aimed at
/// `localhost:8080`, carrying whatever key the fallback chain found
/// (`ANTHROPIC_API_KEY`, then `API_KEY`), retried for ~80s and blamed the
/// network. An unknown name WITH a base URL is a choice (the user pointed it
/// somewhere), so it returns `None` and keeps that path.
///
/// Did-you-mean only within edit distance 2, via the one shared
/// `commands::closest_match`; otherwise the known list. The name is
/// sanitized (a project `.yoyo.toml` is repository-authored). Glyph-free
/// except the em dash; callers add colour.
///
/// Also refuses a [retired](RETIRED_PROVIDERS) provider without a base URL
/// (`github`: GitHub Models, see [`GITHUB_MODELS_RETIRED`]), before the
/// unknown-name branch, so the reason is the retirement, not "unknown".
pub fn unknown_provider_refusal(provider: &str, base_url_given: bool) -> Option<String> {
    if let Some(msg) = retired_provider_refusal(provider).filter(|_| !base_url_given) {
        return Some(msg.to_string());
    }
    if KNOWN_PROVIDERS.contains(&provider) || base_url_given {
        return None;
    }
    let shown = crate::cli::sanitize_for_display(provider);
    let mut msg = format!("unknown provider '{shown}'");
    match crate::commands::closest_match(provider, KNOWN_PROVIDERS, 2) {
        Some(near) => msg.push_str(&format!(" — did you mean '{near}'?")),
        None => msg.push_str(&format!(
            ". Known providers: {}",
            KNOWN_PROVIDERS.join(", ")
        )),
    }
    msg.push_str("\nfor an OpenAI-compatible server use: --provider custom --base-url <url>");
    Some(msg)
}

/// #1175: true when `provider` is a user-run OpenAI-compatible server whose
/// models yoyo cannot know: `custom`, or any name outside [`KNOWN_PROVIDERS`]
/// (which `unknown_provider_refusal` lets through only with a base URL). For
/// these, `default_model_for_provider` has no honest answer (its `_` arm is an
/// Anthropic id), so a run with no model named refuses instead of guessing.
/// `ollama` is not here: its default `llama3.2` is a model ollama serves.
pub fn provider_requires_named_model(provider: &str) -> bool {
    provider == "custom" || !KNOWN_PROVIDERS.contains(&provider)
}

/// Where `custom` (and an unknown provider) send requests with no base URL:
/// a copy of `create_model_config`'s fallback in agent_builder.rs, pinned to
/// it by `named_model_refusal_default_url_is_create_model_configs`.
const LOCAL_SERVER_DEFAULT_URL: &str = "http://localhost:8080/v1";

/// #1175: `Some(refusal)` when `provider` [requires a named
/// model](provider_requires_named_model) and `model` (the `--model` flag or
/// config `model`, already trimmed; `None` when neither names one) is absent.
/// `base_url` is the user's; the listing hint is `<base_url>/models`, the
/// OpenAI-compatible model list, so the user can see which ids their server has.
pub fn named_model_required_refusal(
    provider: &str,
    model: Option<&str>,
    base_url: Option<&str>,
) -> Option<String> {
    if model.is_some() || !provider_requires_named_model(provider) {
        return None;
    }
    let shown = crate::cli::sanitize_for_display(provider);
    let url = base_url
        .map(str::trim)
        .filter(|u| !u.is_empty())
        .unwrap_or(LOCAL_SERVER_DEFAULT_URL)
        .trim_end_matches('/');
    let url = crate::cli::sanitize_for_display(url);
    Some(format!(
        "provider '{shown}' needs a model name: yoyo cannot know which models your \
server at {url} serves, so it does not guess one\n\
name the model with: --model <id>   (or model = \"<id>\" in .yoyo.toml)\n\
to list the ids your server serves: curl {url}/models"
    ))
}

/// #1166: GitHub retired GitHub Models on 2026-07-30, and every path on
/// models.github.ai now answers `200 text/plain "OK"`, which surfaced as an
/// opaque `Invalid header value: "text/plain"`. So `github` with no base URL
/// is refused up front with the reason. With `--base-url` (or `base_url` in
/// config) it still runs: the user chose an endpoint, and yoyo sends there.
/// It is in [`RETIRED_PROVIDERS`], not [`KNOWN_PROVIDERS`]: no list offers it,
/// and it has no key variable, default model or known-model list (#1166).
pub const GITHUB_MODELS_RETIRED: &str = "provider 'github' (GitHub Models) was retired by GitHub \
on 2026-07-30 and no longer answers requests \
(https://github.blog/changelog/2026-07-30-github-models-is-now-retired)\n\
for the same model families use: --provider openrouter\n\
for an OpenAI-compatible server use: --provider custom --base-url <url>";

#[cfg(test)]
mod tests {
    use super::*;

    /// #1147 (Day 251): ids yoyo used to offer that no vendor serves, each with
    /// the page that says so (read 2026-11-06 unless the row dates its own read).
    /// #1162 adds ids a vendor still serves to existing users only, on a dated
    /// reroute: not offered to new users, who would be refused. Kept as a
    /// register so a later session re-adding one from memory fails here, by name.
    const IDS_NO_VENDOR_SERVES: &[(&str, &str, &str)] = &[
        (
            "openai",
            "o4-mini-high",
            "not an API id: developers.openai.com/api/docs/models/o4-mini-high is a 404, \
             and /models/all lists o4-mini and o4-mini-deep-research only",
        ),
        (
            "openai",
            "gpt-5.5-mini",
            "developers.openai.com/api/docs/models/gpt-5.5-mini is a 404; /models/all lists \
             gpt-5.5 and gpt-5.5-pro only",
        ),
        (
            "groq",
            "mixtral-8x7b-32768",
            "retired: console.groq.com/docs/deprecations, 'March 20, 2025: Mixtral 8x7B'",
        ),
        (
            "xai",
            "grok-2",
            "retired: absent from docs.x.ai/developers/models; the grok-2 family answers \
             'Model not found - retired by xAI' (reported in BerriAI/litellm#38179)",
        ),
        (
            "xai",
            "grok-3",
            "retired 2026-05-15: docs.x.ai/developers/migration/may-15-retirement (read \
             2026-11-28, #1147); the slug now redirects to grok-4.3 and bills at its rates",
        ),
        (
            "xai",
            "grok-4",
            "absent from docs.x.ai/developers/models.md and /pricing.md (read 2026-11-28, \
             #1147); its dated release grok-4-0709 retired 2026-05-15 (may-15-retirement)",
        ),
        (
            "xai",
            "grok-4-mini",
            "absent from docs.x.ai/developers/models.md and /pricing.md (read 2026-11-28, \
             #1147); no xAI page names it",
        ),
        (
            "xai",
            "grok-3-mini",
            "absent from docs.x.ai/developers/models.md and /pricing.md (read 2026-11-28, \
             #1147)",
        ),
        (
            "minimax",
            "MiniMax-M1-40k",
            "not an API id: platform.minimax.io/docs/api-reference/text-post names \
             MiniMax-M1, never -40k",
        ),
        (
            "google",
            "gemini-2.0-flash",
            "shut down: ai.google.dev/gemini-api/docs/models lists it under Previous \
             models as '(Shut down)' (read 2026-11-08, #1118)",
        ),
        (
            "google",
            "gemini-2.5-pro",
            "deprecated, closed to new users, rerouted: ai.google.dev/gemini-api/docs/deprecations \
             (read 2026-11-09, #1162): 'Access through the API is limited to existing users who \
             have actively used it in the past. Effective December 1, 2026, all API requests to \
             gemini-2.5-pro will automatically route to gemini-3.8-flash'",
        ),
        (
            "google",
            "gemini-2.5-flash",
            "deprecated, closed to new users, rerouted: ai.google.dev/gemini-api/docs/deprecations \
             (read 2026-11-09, #1162): 'Access to the 2.5 models is limited to users who have \
             actively used them in the past', and 'effective December 1, 2026, API requests to \
             gemini-2.5-flash will automatically route to gemini-3.5-flash-lite'",
        ),
        (
            "google",
            "gemini-3.0-pro",
            "not an API id: absent from ai.google.dev/gemini-api/docs/models (read \
             2026-11-08); Google's ids are gemini-3-pro-preview (shut down) and 3.1-pro-preview",
        ),
        (
            "google",
            "gemini-3.0-flash",
            "not an API id: absent from ai.google.dev/gemini-api/docs/models (read \
             2026-11-08); Google's id is gemini-3-flash-preview",
        ),
        // #1147 (Day 275): the every-provider census. Pages read 2026-11-30.
        (
            "openai",
            "gpt-4.1-nano",
            "shut down: developers.openai.com/api/docs/models/gpt-4.1-nano lists its only \
             snapshot gpt-4.1-nano-2025-04-14 as 'Shut down'",
        ),
        (
            "openai",
            "o3-mini",
            "shut down: developers.openai.com/api/docs/models/o3-mini lists its only \
             snapshot o3-mini-2025-01-31 as 'Shut down'",
        ),
        (
            "openai",
            "o4-mini",
            "shut down: developers.openai.com/api/docs/models/o4-mini lists its only \
             snapshot o4-mini-2025-04-16 as 'Shut down'",
        ),
        (
            "openai",
            "codex-mini",
            "not an API id: developers.openai.com/api/docs/models/codex-mini is a 404; \
             the real id, codex-mini-latest, is listed as 'Shut down'",
        ),
        (
            "groq",
            "llama-4-maverick-17b",
            "not an API id and shut down: Groq's id was \
             meta-llama/llama-4-maverick-17b-128e-instruct, shut down 2026-03-09 \
             (console.groq.com/docs/deprecations)",
        ),
        (
            "groq",
            "llama-4-scout-17b",
            "not an API id and shut down: Groq's id was \
             meta-llama/llama-4-scout-17b-16e-instruct, shut down 2026-07-17 \
             (console.groq.com/docs/deprecations)",
        ),
        (
            "zai",
            "glm-4-plus",
            "absent from docs.z.ai/guides/overview/pricing, whose GLM-4 rows are \
             GLM-4-32B-0414-128K and GLM-4.5 onward",
        ),
        (
            "zai",
            "glm-4-air",
            "absent from docs.z.ai/guides/overview/pricing (GLM-4.5-Air is listed, \
             glm-4-air is not)",
        ),
        (
            "zai",
            "glm-4-flash",
            "absent from docs.z.ai/guides/overview/pricing (GLM-4.5-Flash and later \
             are listed, glm-4-flash is not)",
        ),
        (
            "minimax",
            "MiniMax-M2.7-highspeed",
            "not accepted: platform.minimax.io/docs/api-reference/text-post's model \
             enum is [MiniMax-M3.1-Flash, MiniMax-M3]; /docs/guides/pricing lists no M2.x",
        ),
        (
            "minimax",
            "MiniMax-M2.5",
            "not accepted: platform.minimax.io/docs/api-reference/text-post's model \
             enum is [MiniMax-M3.1-Flash, MiniMax-M3]; /docs/guides/pricing lists no M2.x",
        ),
        (
            "minimax",
            "MiniMax-M2.5-highspeed",
            "not accepted: platform.minimax.io/docs/api-reference/text-post's model \
             enum is [MiniMax-M3.1-Flash, MiniMax-M3]; /docs/guides/pricing lists no M2.x",
        ),
        (
            "minimax",
            "MiniMax-M1",
            "not accepted: platform.minimax.io/docs/api-reference/text-post's model \
             enum is [MiniMax-M3.1-Flash, MiniMax-M3]; /docs/guides/pricing lists no M1",
        ),
        (
            "minimax",
            "MiniMax-M2.7",
            "retired 2026-11-18: platform.minimax.io/docs/faq/models says API requests \
             to the M2.5 and M2.7 families 'will no longer work' after that date",
        ),
        (
            "cerebras",
            "llama-3.3-70b",
            "deprecated 2026-02-16: inference-docs.cerebras.ai/support/deprecation \
             ('Deprecated qwen-3-32b and llama-3.3-70b', recommends GPT OSS 120B)",
        ),
    ];

    /// A yoagent preset, bundled limits row, or a row in yoyo's own price table
    /// (the copy of yoagent 0.27.9's price snapshot, #1273) for `google`/`id`.
    /// yoagent 0.28 removed `PriceTable::builtin()`; `ModelLimits::of` is its
    /// named replacement for "does yoagent know this id".
    fn yoagent_knows_gemini(id: &str) -> bool {
        yoagent::provider::ModelConfig::preset("google", id).is_some()
            || yoagent::provider::ModelLimits::of("google", id).is_some()
            || crate::format::yoyo_price_table()
                .entry("google", id)
                .is_some()
    }

    /// #1118: a Gemini id on the picker or the known list silences the
    /// `Unknown model` warning, so each one needs an outside source: a yoagent
    /// preset whose limits are real, not `ModelConfig::google`'s 1,000,000 /
    /// 8192 guess. `gemini-3.0-pro` (offered from memory, never a Google id)
    /// would fail here by name. #1168 (Day 254): yoagent 0.27.7 presets cover
    /// every offered id, so yoyo's own Google-page table is gone.
    #[test]
    fn every_offered_gemini_id_is_a_yoagent_preset_with_real_limits() {
        let guess = yoagent::provider::ModelConfig::google("zz", "zz");
        let picker = crate::commands::KNOWN_MODELS
            .iter()
            .filter(|id| id.starts_with("gemini-"));
        for id in known_models_for_provider("google").iter().chain(picker) {
            let preset = yoagent::provider::ModelConfig::preset("google", id)
                .unwrap_or_else(|| panic!("google offers {id}: no yoagent preset"));
            assert!(yoagent_knows_gemini(id), "{id}");
            assert_ne!(
                (preset.context_window, preset.max_tokens),
                (guess.context_window, guess.max_tokens),
                "{id}: the preset carries ModelConfig::google's guess, not real limits"
            );
        }
        // Every offered id's window: 1,048,576 on each id's Google page.
        for id in known_models_for_provider("google") {
            assert_eq!(
                crate::commands_info::model_context_window(id),
                Some(1_048_576),
                "{id}"
            );
        }
        // Recall control: the dead ids really fail the authority.
        for dead in ["gemini-3.0-pro", "gemini-3.0-flash", "gemini-2.0-flash"] {
            assert!(!yoagent_knows_gemini(dead), "{dead} must fail");
        }
    }

    #[test]
    fn ids_no_vendor_serves_are_not_offered_and_warn_when_typed() {
        for (provider, id, why) in IDS_NO_VENDOR_SERVES {
            for p in KNOWN_PROVIDERS {
                assert!(
                    !known_models_for_provider(p).contains(id),
                    "{p} offers {id} ({why})"
                );
            }
            assert!(
                !crate::commands::KNOWN_MODELS.contains(id),
                "/model completion offers {id} ({why})"
            );
            assert_ne!(
                default_model_for_provider(provider),
                *id,
                "{id} is {provider}'s default"
            );
            let warning = crate::cli::unknown_model_warning(provider, id)
                .unwrap_or_else(|| panic!("typing {id} on {provider} must warn ({why})"));
            assert!(
                warning.contains(&format!("Unknown model '{id}'")),
                "{warning}"
            );
        }
        // Near-miss: the real sibling of each stays offered and silent.
        for (provider, real) in [
            ("openai", "o3"),
            ("openai", "gpt-5.5"),
            ("minimax", "MiniMax-M3"),
            ("groq", "llama-3.3-70b-versatile"),
            ("xai", "grok-4.7"),
            ("google", "gemini-3.1-pro-preview"),
            ("google", "gemini-3-flash-preview"),
        ] {
            assert_eq!(crate::cli::unknown_model_warning(provider, real), None);
        }
    }

    /// #1119: providers whose built-in default runs WITHOUT a preset, each
    /// with the reason in user terms. Every other provider's default must
    /// resolve through one (checked by the guessed-limits warning's own
    /// predicate, so this test and that warning agree on what "has a preset"
    /// means). A row whose provider gains a preset fails too, so a reason
    /// cannot outlive its premise (the openrouter "(had no preset then)" shape).
    const DEFAULT_WITHOUT_PRESET: &[(&str, &str)] = &[
        ("ollama", "user-run server: the model is whatever the user pulled, and limits come from that server"),
        ("custom", "user-run server: the user names the model their endpoint serves; no vendor preset can describe it"),
        ("groq", "yoagent ships no preset for any groq id, so no default could resolve through one"),
        ("cerebras", "yoagent ships no preset for any cerebras id, so no default could resolve through one"),
        ("minimax", "yoagent ships no preset for any minimax id, so no default could resolve through one"),
    ];

    #[test]
    fn every_provider_default_has_a_preset_or_a_stated_reason() {
        use crate::model_limits_note::{runs_on_guessed_limits, USER_RUN_SERVER_PROVIDERS};
        let mut failures = Vec::new();
        for p in KNOWN_PROVIDERS {
            let model = default_model_for_provider(p);
            // The warning's predicate is silent for user-run servers by
            // construction, so they cannot count as "has a preset".
            let has_preset =
                !USER_RUN_SERVER_PROVIDERS.contains(p) && !runs_on_guessed_limits(p, &model);
            let reason = DEFAULT_WITHOUT_PRESET
                .iter()
                .find(|(q, _)| q == p)
                .map(|(_, r)| *r);
            match (has_preset, reason) {
                (true, None) => {}
                (false, Some(r)) if !r.trim().is_empty() => {}
                (false, _) => failures.push(format!(
                    "{p}: default '{model}' has no preset and no stated reason"
                )),
                (true, Some(_)) => failures.push(format!(
                    "{p}: default '{model}' now has a preset; drop its DEFAULT_WITHOUT_PRESET row"
                )),
            }
        }
        // Every table row names a provider the code knows (no dead rows).
        for (q, _) in DEFAULT_WITHOUT_PRESET {
            if !KNOWN_PROVIDERS.contains(q) {
                failures.push(format!("{q}: not in KNOWN_PROVIDERS"));
            }
        }
        assert!(failures.is_empty(), "{failures:#?}");
    }

    /// #1119: each moved default is a model the provider's own known list
    /// names, so the Unknown-model warning never fires on a no-config run.
    #[test]
    fn every_provider_default_is_a_known_model() {
        // `custom` has no known list: any id is the user's own.
        for p in KNOWN_PROVIDERS.iter().filter(|p| **p != "custom") {
            let model = default_model_for_provider(p);
            assert!(
                model_is_known_for_provider(p, &model),
                "{p}: default '{model}' is not a known model"
            );
        }
    }

    #[test]
    fn unknown_provider_refusal_table() {
        // (provider, base_url_given, Some(expected first line) | None)
        let rows: &[(&str, bool, Option<&str>)] = &[
            (
                "anthropc",
                false,
                Some("unknown provider 'anthropc' — did you mean 'anthropic'?"),
            ),
            (
                "opnai",
                false,
                Some("unknown provider 'opnai' — did you mean 'openai'?"),
            ),
            // Near-miss rows: known names are never refused, with or without a URL.
            ("anthropic", false, None),
            ("custom", false, None),
            ("ollama", false, None),
            ("openai", true, None),
            // A typo plus a base URL is a choice: keep the OpenAI-compatible path.
            ("anthropc", true, None),
            ("zzzz", true, None),
        ];
        for (p, url, want) in rows {
            let got = unknown_provider_refusal(p, *url);
            match want {
                None => assert_eq!(got, None, "{p} url={url} must not be refused"),
                Some(first) => {
                    let msg = got.unwrap_or_else(|| panic!("{p} must be refused"));
                    assert_eq!(
                        msg,
                        format!(
                            "{first}\nfor an OpenAI-compatible server use: \
                             --provider custom --base-url <url>"
                        )
                    );
                }
            }
        }
    }

    #[test]
    fn unknown_provider_far_from_everything_lists_the_known_ones() {
        let msg = unknown_provider_refusal("zzzz", false).expect("zzzz is refused");
        assert!(!msg.contains("did you mean"), "{msg}");
        let first = msg.lines().next().unwrap();
        assert_eq!(
            first,
            format!(
                "unknown provider 'zzzz'. Known providers: {}",
                KNOWN_PROVIDERS.join(", ")
            )
        );
        // Anti-vacuous: the list really is the authority, not an empty join.
        assert!(first.contains("anthropic") && first.contains("custom"));
        // #1166: the list a user is told to pick from never offers a retired
        // provider, and still names every listed one.
        for (retired, _) in RETIRED_PROVIDERS {
            assert!(!msg.contains(retired), "offers retired {retired}: {msg}");
        }
        for p in KNOWN_PROVIDERS {
            assert!(first.contains(p), "{p} missing: {first}");
        }
    }

    #[test]
    fn retired_github_provider_is_refused_with_the_retirement_named() {
        let msg = unknown_provider_refusal("github", false).expect("github must be refused");
        assert_eq!(msg, GITHUB_MODELS_RETIRED);
        assert!(msg.contains("retired"), "{msg}");
        assert!(msg.contains("2026-07-30"), "{msg}");
        assert!(msg.contains("--provider openrouter"), "{msg}");
        assert!(msg.contains("--provider custom --base-url <url>"), "{msg}");
        // Near-misses: an explicit endpoint is a choice; other providers untouched.
        assert_eq!(unknown_provider_refusal("github", true), None);
        assert_eq!(unknown_provider_refusal("openai", false), None);
        // `github` is no longer listed (#1166), so the retirement branch must
        // run before the unknown-name one, or the user reads "unknown provider".
        assert!(!KNOWN_PROVIDERS.contains(&"github"));
        assert!(!msg.contains("unknown provider"), "{msg}");
    }

    #[test]
    fn unknown_provider_refusal_escapes_control_bytes() {
        let msg = unknown_provider_refusal("bad\u{1b}[31m", false).expect("refused");
        assert!("bad\u{1b}[31m".as_bytes().contains(&0x1b));
        assert!(!msg.as_bytes().contains(&0x1b), "{msg:?}");
    }

    #[test]
    fn test_known_providers_has_at_least_10() {
        assert!(
            KNOWN_PROVIDERS.len() >= 10,
            "expected at least 10 providers, got {}",
            KNOWN_PROVIDERS.len()
        );
    }

    #[test]
    fn test_every_provider_has_default_model() {
        for provider in KNOWN_PROVIDERS {
            let model = default_model_for_provider(provider);
            assert!(
                !model.is_empty(),
                "provider '{}' should have a non-empty default model",
                provider
            );
        }
    }

    #[test]
    fn test_every_non_custom_provider_has_known_models() {
        for provider in KNOWN_PROVIDERS {
            if *provider == "custom" || *provider == "openrouter" {
                // custom/openrouter don't have a fixed model list
                continue;
            }
            let models = known_models_for_provider(provider);
            assert!(
                !models.is_empty(),
                "provider '{}' should have at least one known model",
                provider
            );
        }
    }

    #[test]
    fn test_minimax_provider_api_key_env() {
        assert_eq!(provider_api_key_env("minimax"), Some("MINIMAX_API_KEY"));
    }

    #[test]
    fn test_minimax_default_model() {
        // #1147 (Day 275): M2.7 was retired 2026-11-18, so the default moved
        // to M3. Superseded pin, recorded: "the default stays M2.7, changing
        // the default is a separate decision" (that decision is this one).
        assert_eq!(default_model_for_provider("minimax"), "MiniMax-M3");
    }

    #[test]
    fn test_deepseek_flash_is_a_known_model_and_the_default_is_unchanged() {
        // ANTI-VACUOUS, ASSERTED FIRST: the fixture id really is the string the
        // table is keyed on, and the pre-existing control id really does resolve
        // before we touch anything — otherwise every assertion below could pass
        // by both sides agreeing on nothing.
        let models = known_models_for_provider("deepseek");
        assert!(
            models.contains(&"deepseek-v4-pro"),
            "control id must resolve before the fix is measured"
        );

        // The #923 fix: the loop's configured model is no longer "unknown", so
        // the `Unknown model ... Proceeding anyway` warning stops firing on it.
        assert!(
            models.contains(&"deepseek-flash"),
            "deepseek-flash must be a known model or the warning keeps firing"
        );

        // NEAR-MISS GUARD: the pre-existing ids stay listed, whole-value equality.
        assert_eq!(
            models
                .iter()
                .copied()
                .filter(|m| m.starts_with("deepseek-v4"))
                .collect::<Vec<_>>(),
            vec!["deepseek-v4-pro", "deepseek-v4-flash"],
            "the pre-existing deepseek ids must be untouched"
        );

        // The default is deliberately NOT changed — pinned so a later reader has
        // to make the choice out loud rather than drifting it. See the comment on
        // `default_model_for_provider`.
        assert_eq!(default_model_for_provider("deepseek"), "deepseek-v4-pro");
    }

    #[test]
    fn test_minimax_known_models() {
        let models = known_models_for_provider("minimax");
        assert!(!models.is_empty(), "minimax should have known models");
        // Newest flagship first (issue #611)
        assert_eq!(models.first(), Some(&"MiniMax-M3"));
        assert!(models.contains(&"MiniMax-M3"));
        // #1147 (Day 275): MiniMax-M1 is no longer accepted by MiniMax's API
        // (see IDS_NO_VENDOR_SERVES); superseded: this asserted it was offered.
        assert!(!models.contains(&"MiniMax-M1"));
        // #1147: `MiniMax-M1-40k` is no API id (see IDS_NO_VENDOR_SERVES).
        assert!(!models.contains(&"MiniMax-M1-40k"));
    }

    #[test]
    fn test_bedrock_in_known_providers() {
        assert!(
            KNOWN_PROVIDERS.contains(&"bedrock"),
            "bedrock should be in KNOWN_PROVIDERS"
        );
    }

    #[test]
    fn test_bedrock_provider_api_key_env() {
        assert_eq!(provider_api_key_env("bedrock"), Some("AWS_ACCESS_KEY_ID"));
    }

    /// The anthropic default is a decision with three checks (#1037, Day 230):
    /// it has a preset, the preset is priced, and the `max_tokens` a no-config
    /// run sends fits the model's output maximum. Asserted against whatever the
    /// default is, so moving it to an unchecked id goes red here.
    #[test]
    fn anthropic_default_model_is_preset_priced_and_within_its_output_maximum() {
        let model = default_model_for_provider("anthropic");
        assert_eq!(model, "claude-opus-5-5");
        let preset = crate::agent_builder::anthropic_preset(&model)
            .expect("the anthropic default must have a preset");
        assert!(
            preset.cost.is_some(),
            "the anthropic default must be priced, or /cost reports nothing"
        );
        let max = crate::agent_builder::anthropic_output_maximum(&model)
            .expect("the anthropic default must declare an output maximum");
        assert!(
            preset.max_tokens <= max,
            "a no-config run sends {} max_tokens, above {model}'s {max}",
            preset.max_tokens
        );
        assert!(
            model_is_known_for_provider("anthropic", &model),
            "the default must not trip the unknown-model warning"
        );
    }

    /// The openai default gets the same three checks as the anthropic one
    /// (#1037, Day 231): preset, priced, within its output maximum.
    #[test]
    fn openai_default_model_is_preset_priced_and_within_its_output_maximum() {
        let model = default_model_for_provider("openai");
        assert_eq!(model, "gpt-6-sol");
        let preset = crate::agent_builder::openai_preset(&model)
            .expect("the openai default must have a preset, or it runs on guessed limits (#1037)");
        assert!(
            preset.cost.is_some(),
            "the openai default must be priced, or /cost reports nothing"
        );
        let max =
            crate::agent_builder::openai_compat_output_ceiling("openai", &model, preset.max_tokens)
                .expect("the openai default must declare an output maximum");
        assert!(
            preset.max_tokens <= max,
            "a no-config run sends {} max_tokens, above {model}'s {max}",
            preset.max_tokens
        );
        assert!(
            model_is_known_for_provider("openai", &model),
            "the default must not trip the unknown-model warning"
        );
    }

    /// The google default gets the same three checks (#1021, Day 237):
    /// vendor preset, priced, within the declared output ceiling. Written
    /// over whatever the default is, so moving it to an unchecked id goes red.
    /// `gemini-2.5-flash` (the old default) fails the first check: yoagent
    /// 0.25 has google presets only for `gemini-4-argon` and `gemini-3.8-flash`.
    #[test]
    fn google_default_model_is_preset_priced_and_within_its_output_maximum() {
        let model = default_model_for_provider("google");
        assert_eq!(model, "gemini-3.8-flash");
        let preset = crate::agent_builder::vendor_preset("google", &model)
            .expect("the google default must have a vendor preset, or it runs on guessed limits");
        assert!(
            preset.cost.is_some(),
            "the google default must be priced, or /cost reports an estimate"
        );
        if let Some(max) =
            crate::agent_builder::declared_output_ceiling("google", &model, preset.max_tokens)
        {
            assert!(
                preset.max_tokens <= max,
                "a no-config run sends {} max_tokens, above {model}'s {max}",
                preset.max_tokens
            );
        }
        assert!(
            model_is_known_for_provider("google", &model),
            "the default must not trip the unknown-model warning"
        );
        // Near miss: the old default really does fail check (a), so the move
        // was forced by the checks, not by taste.
        assert!(crate::agent_builder::vendor_preset("google", "gemini-2.5-flash").is_none());
    }

    #[test]
    fn test_bedrock_default_model() {
        assert_eq!(
            default_model_for_provider("bedrock"),
            "anthropic.claude-sonnet-4-6"
        );
    }

    #[test]
    fn test_bedrock_known_models() {
        let models = known_models_for_provider("bedrock");
        assert!(!models.is_empty(), "bedrock should have known models");
        // The default is listed; the retired 2025-05-14 Sonnet 4 is not (#1121).
        assert!(models.contains(&"anthropic.claude-sonnet-4-6"));
        assert!(!models.contains(&"anthropic.claude-sonnet-4-20250514-v1:0"));
        assert!(models.contains(&"amazon.nova-pro-v1:0"));
    }

    #[test]
    fn test_minimax_in_known_providers() {
        assert!(
            KNOWN_PROVIDERS.contains(&"minimax"),
            "minimax should be in KNOWN_PROVIDERS"
        );
    }

    #[test]
    fn test_openai_known_models_includes_gpt5() {
        let models = known_models_for_provider("openai");
        assert!(models.contains(&"gpt-5"), "openai should include gpt-5");
        assert!(
            models.contains(&"gpt-5-mini"),
            "openai should include gpt-5-mini"
        );
        assert!(models.contains(&"gpt-5.5"), "openai should include gpt-5.5");
        // #1147: OpenAI ships no gpt-5.5-mini (see IDS_NO_VENDOR_SERVES).
        assert!(!models.contains(&"gpt-5.5-mini"));
    }

    #[test]
    fn test_xai_known_models_includes_grok4() {
        // #1147 (Day 273): this pinned grok-4 as offered; xAI's pages no
        // longer list it (IDS_NO_VENDOR_SERVES), so it now pins the served
        // family member and that grok-4 is gone.
        let models = known_models_for_provider("xai");
        assert!(models.contains(&"grok-4.7"), "xai should include grok-4.7");
        assert!(!models.contains(&"grok-4"), "xai must not offer grok-4");
    }

    #[test]
    fn test_google_known_models_includes_flash_lite() {
        let models = known_models_for_provider("google");
        assert!(
            models.contains(&"gemini-2.5-flash-lite"),
            "google should include gemini-2.5-flash-lite"
        );
    }

    #[test]
    fn test_anthropic_known_models_includes_fleet_models() {
        // yoagent 0.9 fleet presets (issue #568)
        let models = known_models_for_provider("anthropic");
        for fleet in ["claude-fable-5", "claude-opus-4-8", "claude-sonnet-5"] {
            assert!(
                models.contains(&fleet),
                "anthropic should include fleet model {fleet}"
            );
        }
    }

    #[test]
    fn test_anthropic_known_models_includes_new_variants() {
        let models = known_models_for_provider("anthropic");
        assert!(
            models.contains(&"claude-opus-4-7"),
            "anthropic should include claude-opus-4-7"
        );
        assert!(
            models.contains(&"claude-sonnet-4-6"),
            "anthropic should include claude-sonnet-4-6"
        );
        // Sonnet 4.5 retires 2026-11-30 and yoagent has no row for it (#1144).
        assert!(
            !models.contains(&"claude-sonnet-4-5"),
            "anthropic must no longer offer claude-sonnet-4-5"
        );
        assert!(
            models.contains(&"claude-haiku-4-5"),
            "anthropic should include claude-haiku-4-5"
        );
        // Older models still present
        assert!(
            models.contains(&"claude-opus-4-6"),
            "anthropic should still include claude-opus-4-6"
        );
        // The 2025-05-14 Sonnet 4 snapshot retired 2026-06-15 (#1144).
        assert!(
            !models.contains(&"claude-sonnet-4-20250514"),
            "anthropic must no longer offer claude-sonnet-4-20250514"
        );
    }

    /// #1173: the cap sent (`bedrock_max_tokens`) and the guessed-limits note
    /// (a limits fingerprint) are two resolvers over one question. They must
    /// agree: an id that gets a preset cap is not warned about, and an id
    /// that is warned about ("yoyo sends no output cap") really sends none,
    /// with thinking off. With thinking on yoyo sets no default at all and
    /// yoagent's rule decides (#1198; the note's thinking-on clause and the
    /// wire are pinned in tests/bedrock_max_tokens_request.rs rows (c), (f), (g)).
    #[test]
    fn bedrock_preset_cap_and_guessed_limits_note_agree() {
        let mut ids: Vec<String> = known_models_for_provider("bedrock")
            .iter()
            .map(|s| s.to_string())
            .collect();
        ids.extend(["amazon.nova-pro-v1:0", "us.anthropic.claude-sonnet-4-6"].map(String::from));
        ids.push("xx.anthropic.claude-sonnet-4-6".into());
        let mut capped = 0;
        for id in &ids {
            let cap = bedrock_max_tokens(id, None, false);
            // Thinking on: yoyo leaves the cap to yoagent's rule (#1198).
            assert_eq!(bedrock_max_tokens(id, None, true), None, "{id}");
            let warned = crate::model_limits_note::runs_on_guessed_limits("bedrock", id);
            assert_ne!(cap.is_some(), warned, "{id}: cap {cap:?}, warned {warned}");
            capped += usize::from(cap.is_some());
        }
        // Both branches are populated, so the agreement is not vacuous.
        assert!(
            capped > 0 && capped < ids.len(),
            "{capped} of {}",
            ids.len()
        );
        assert_eq!(
            bedrock_max_tokens("amazon.nova-pro-v1:0", Some(77), false),
            Some(77)
        );
        assert_eq!(
            bedrock_max_tokens("anthropic.claude-sonnet-4-6", Some(77), true),
            Some(77)
        );
    }

    #[test]
    /// #1121: the Bedrock list offers an Opus that yoagent maps to a Bedrock
    /// preset (opus-5-5), not opus-4-7, which yoagent 0.27.9's Bedrock table
    /// lacks and so ran on guessed limits. The flip from "includes opus-4-7"
    /// is that behaviour change; the class rule is
    /// `every_listed_bedrock_claude_id_resolves_a_yoagent_bedrock_preset`.
    fn test_bedrock_known_models_offer_a_preset_backed_opus_not_opus_4_7() {
        let models = known_models_for_provider("bedrock");
        assert!(
            models.contains(&"anthropic.claude-opus-5-5"),
            "bedrock should include anthropic.claude-opus-5-5"
        );
        assert!(
            !models.contains(&"anthropic.claude-opus-4-7"),
            "bedrock must not offer anthropic.claude-opus-4-7 (no yoagent Bedrock preset)"
        );
        assert!(
            models.contains(&"anthropic.claude-sonnet-4-6"),
            "bedrock should include anthropic.claude-sonnet-4-6"
        );
    }

    #[test]
    fn test_openrouter_default_uses_dotted_sonnet_5_5() {
        assert_eq!(
            default_model_for_provider("openrouter"),
            "anthropic/claude-sonnet-5.5"
        );
    }

    #[test]
    fn test_anthropic_known_models_no_longer_offers_retired_sonnet_4_20250514() {
        let models = known_models_for_provider("anthropic");
        assert!(
            !models.is_empty(),
            "anthropic should have a non-empty known models list"
        );
        assert!(
            !models.contains(&"claude-sonnet-4-20250514"),
            "anthropic known models must not offer the retired claude-sonnet-4-20250514"
        );
    }

    #[test]
    fn test_unknown_provider_returns_empty_known_models() {
        let models = known_models_for_provider("nonexistent-provider");
        assert!(
            models.is_empty(),
            "unknown provider should return empty known models list"
        );
    }

    /// #1166: GitHub Models is retired, so `github` is listed nowhere a user
    /// picks a provider from, and every per-provider row it used to own is gone.
    /// (Was four tests pinning those rows: in KNOWN_PROVIDERS, GITHUB_TOKEN,
    /// default `openai/gpt-4o`, a GitHub Models catalog of known ids.)
    #[test]
    fn retired_github_provider_has_no_listing_or_per_provider_rows() {
        assert!(!KNOWN_PROVIDERS.contains(&"github"));
        assert!(retired_provider_refusal("github").is_some());
        // No ambient GITHUB_TOKEN is sent to the endpoint a `--base-url` run
        // names: that endpoint is not GitHub Models, which no longer exists.
        assert_eq!(provider_api_key_env("github"), None);
        assert!(provider_api_key_vars("github").is_empty());
        assert!(known_models_for_provider("github").is_empty());
        // No guessed default: a `--base-url` run names its model, like custom.
        assert!(provider_requires_named_model("github"));
        // Near-miss: a listed provider keeps every row.
        assert_eq!(provider_api_key_env("openai"), Some("OPENAI_API_KEY"));
        assert!(!provider_requires_named_model("openai"));
    }

    /// #1147: providers whose ids are whatever the user installed on their own
    /// server, so no vendor page or yoagent row can vouch for them. `custom`
    /// offers no ids at all (`known_models_for_provider` is empty for it).
    const USER_RUN_PROVIDERS: &[&str] = &["ollama", "custom"];

    /// The provider a `/model` completion id (`commands::KNOWN_MODELS`) is
    /// offered for, by the vendor's id shape; `None` for `info` / `list`.
    fn picker_provider(id: &str) -> Option<&'static str> {
        let rows: &[(&str, &str)] = &[
            ("claude-", "anthropic"),
            ("gpt-", "openai"),
            ("codex-", "openai"),
            ("o3", "openai"),
            ("o4", "openai"),
            ("gemini-", "google"),
            ("grok-", "xai"),
            ("deepseek-", "deepseek"),
        ];
        rows.iter()
            .find(|(prefix, _)| id.starts_with(prefix))
            .map(|(_, p)| *p)
    }

    /// Every (provider, id) yoyo offers: each provider's known list, then the
    /// `/model` completion list attributed by [`picker_provider`].
    fn offered_ids() -> Vec<(&'static str, &'static str)> {
        let mut out: Vec<(&str, &str)> = Vec::new();
        for p in KNOWN_PROVIDERS {
            for id in known_models_for_provider(p) {
                out.push((p, id));
            }
        }
        for id in crate::commands::KNOWN_MODELS {
            if let Some(p) = picker_provider(id) {
                if !out.contains(&(p, id)) {
                    out.push((p, id));
                }
            }
        }
        out
    }

    /// yoagent vouches for `id` on `provider`: a named preset or a bundled limits
    /// row; or yoyo's own price table vouches (the copy of yoagent 0.27.9's
    /// price snapshot that replaced `PriceTable::builtin()` at 0.28, #1273).
    fn yoagent_vouches(provider: &str, id: &str) -> bool {
        yoagent::provider::ModelConfig::preset(provider, id).is_some()
            || yoagent::provider::ModelLimits::of(provider, id).is_some()
            || crate::format::yoyo_price_table()
                .entry(provider, id)
                .is_some()
    }

    const OPENAI_MODELS: &str = "developers.openai.com/api/docs/models/";

    /// #1147 (Day 275): offered ids yoagent has no preset or price row for,
    /// each checked against the vendor's own page on 2026-11-30. A row says
    /// where; a later session re-checks there, not from memory.
    const SOURCED_IDS: &[(&str, &str, &str)] = &[
        (
            "anthropic",
            "claude-haiku-4-5-20251001",
            "platform.claude.com/docs/en/about-claude/model-deprecations ('Active')",
        ),
        // OpenAI: each id has its own page; the aliases below are served even
        // where the page marks their dated snapshot 'Deprecated' (not 'Shut down').
        ("openai", "gpt-6.2-sol", OPENAI_MODELS),
        ("openai", "gpt-6.2-astra", OPENAI_MODELS),
        ("openai", "gpt-5", OPENAI_MODELS),
        ("openai", "gpt-5-mini", OPENAI_MODELS),
        ("openai", "gpt-4o", OPENAI_MODELS),
        ("openai", "gpt-4o-mini", OPENAI_MODELS),
        ("openai", "gpt-4.1", OPENAI_MODELS),
        ("openai", "gpt-4.1-mini", OPENAI_MODELS),
        ("openai", "o3", OPENAI_MODELS),
        // Listed under Production Models, but as 'Enterprise' (Contact Sales):
        // shut down for free and developer tiers 2026-08-16 (/docs/deprecations).
        (
            "groq",
            "llama-3.3-70b-versatile",
            "console.groq.com/docs/models (Enterprise)",
        ),
        (
            "groq",
            "llama-3.1-8b-instant",
            "console.groq.com/docs/models (Enterprise)",
        ),
        // The model card's modelIds carry the alias; deprecatedAt/retiredAt null.
        (
            "mistral",
            "mistral-large-latest",
            "docs.mistral.ai/getting-started/models/models_overview/",
        ),
        (
            "mistral",
            "mistral-small-latest",
            "docs.mistral.ai/getting-started/models/models_overview/",
        ),
        (
            "mistral",
            "codestral-latest",
            "docs.mistral.ai/getting-started/models/models_overview/",
        ),
        (
            "minimax",
            "MiniMax-M3",
            "platform.minimax.io/docs/api-reference/text-post (model enum)",
        ),
        (
            "minimax",
            "MiniMax-M3.1-Flash",
            "platform.minimax.io/docs/faq/models (Available Models, LLM)",
        ),
        (
            "cerebras",
            "gpt-oss-120b",
            "inference-docs.cerebras.ai/models/overview (Available Models, Model ID)",
        ),
        (
            "cerebras",
            "qwen-3.8-27b",
            "inference-docs.cerebras.ai/models/overview (Available Models, Model ID)",
        ),
        (
            "bedrock",
            "amazon.nova-pro-v1:0",
            "docs.aws.amazon.com/nova/latest/userguide/what-is-nova.html (Model ID)",
        ),
        (
            "bedrock",
            "amazon.nova-lite-v1:0",
            "docs.aws.amazon.com/nova/latest/userguide/what-is-nova.html (Model ID)",
        ),
    ];

    /// #1147: every offered id, on every provider, has an outside authority.
    /// Offered ids silence the `Unknown model` warning, so an id typed from
    /// memory is both suggested and hidden from the check that would catch it.
    #[test]
    fn every_offered_id_has_an_outside_authority() {
        let offered = offered_ids();
        let mut failing = Vec::new();
        for (p, id) in &offered {
            let sourced = SOURCED_IDS.iter().any(|(sp, sid, _)| sp == p && sid == id);
            if USER_RUN_PROVIDERS.contains(p) || yoagent_vouches(p, id) || sourced {
                continue;
            }
            failing.push(format!(
                "{p} offers {id}: no yoagent preset or price row, no SOURCED_IDS row"
            ));
        }
        assert!(failing.is_empty(), "{}", failing.join("\n"));
        // No stale or redundant row. #1147 (Day 275): the shrink-only
        // PENDING_SOURCE_1147 table emptied and was deleted, so an unvouched
        // id now has exactly two exits: a SOURCED_IDS row or removal.
        for (p, id, why) in SOURCED_IDS {
            assert!(
                offered.contains(&(*p, *id)),
                "{p}/{id} is no longer offered: delete its row ({why})"
            );
            assert!(
                !yoagent_vouches(p, id),
                "{p}/{id}: yoagent now vouches; delete its row"
            );
        }
        // Anti-vacuous: the walk saw every non-user-run provider except
        // openrouter, which hand-lists no ids: it offers yoagent's own presets
        // (`known_model_ids_with_presets`), vouched for by construction.
        assert!(known_models_for_provider("openrouter").is_empty());
        for p in KNOWN_PROVIDERS
            .iter()
            .filter(|p| !USER_RUN_PROVIDERS.contains(p) && **p != "openrouter")
        {
            assert!(
                offered.iter().any(|(op, _)| op == p),
                "{p}: no offered id walked"
            );
        }
        // Recall control: an id typed from memory fails the authority.
        assert!(!yoagent_vouches("openai", "gpt-made-up-1"));
        assert!(!yoagent_vouches("groq", "llama-4-maverick-17b"));
    }

    /// #1147 (Day 275): a fresh user with only `provider = ...` set runs on
    /// the default, so the default needs an outside authority more than any
    /// other offered id. Two defaults sat pending on retired/deprecated ids
    /// (minimax MiniMax-M2.7, cerebras llama-3.3-70b) until this test.
    #[test]
    fn no_provider_default_is_pending_an_outside_authority() {
        let mut failing = Vec::new();
        for p in KNOWN_PROVIDERS
            .iter()
            .filter(|p| !USER_RUN_PROVIDERS.contains(p))
        {
            let id = default_model_for_provider(p);
            let sourced = SOURCED_IDS.iter().any(|(sp, sid, _)| sp == p && *sid == id);
            if !(yoagent_vouches(p, &id) || sourced) {
                failing.push(format!(
                    "{p}: default '{id}' has no yoagent row and no SOURCED_IDS row"
                ));
            }
        }
        assert!(failing.is_empty(), "{}", failing.join("\n"));
        // Near-miss pins: the two swapped defaults, whole-value.
        assert_eq!(default_model_for_provider("minimax"), "MiniMax-M3");
        assert_eq!(default_model_for_provider("cerebras"), "gpt-oss-120b");
    }

    /// #1166: a retired provider is never also listed, and every retired row
    /// carries a refusal that names the retirement.
    #[test]
    fn retired_providers_are_disjoint_from_known_providers() {
        assert!(!RETIRED_PROVIDERS.is_empty());
        for (name, msg) in RETIRED_PROVIDERS {
            assert!(!KNOWN_PROVIDERS.contains(name), "{name} is listed");
            assert!(msg.contains("retired"), "{name}: {msg}");
        }
    }
}

#[cfg(test)]
#[path = "google_limits_tests.rs"]
mod google_limits_tests;

#[cfg(test)]
#[path = "providers_key_tests.rs"]
mod providers_key_tests;

#[cfg(test)]
#[path = "openrouter_preset_tests.rs"]
mod openrouter_preset_tests;

/// #1175: `custom` / unknown providers refuse when no model is named.
#[cfg(test)]
mod named_model_tests {
    use super::*;

    #[test]
    fn requires_named_model_only_for_user_run_servers_with_no_honest_default() {
        let rows: &[(&str, bool)] = &[
            ("custom", true),
            ("nosuch", true),
            ("my-vllm", true),
            // ollama's default (llama3.2) is a model ollama serves.
            ("ollama", false),
            ("openai", false),
            ("anthropic", false),
            ("openrouter", false),
            ("bedrock", false),
        ];
        for (p, want) in rows {
            assert_eq!(provider_requires_named_model(p), *want, "{p}");
        }
        // Every known provider except custom has a default that names a
        // model the provider serves.
        for p in KNOWN_PROVIDERS.iter().filter(|p| **p != "custom") {
            assert!(!provider_requires_named_model(p), "{p}");
        }
    }

    #[test]
    fn refusal_full_text_names_provider_and_the_users_base_url() {
        let msg = named_model_required_refusal("custom", None, Some("http://127.0.0.1:9/v1/"))
            .expect("custom with no model refuses");
        assert_eq!(
            msg,
            "provider 'custom' needs a model name: yoyo cannot know which models your \
server at http://127.0.0.1:9/v1 serves, so it does not guess one\n\
name the model with: --model <id>   (or model = \"<id>\" in .yoyo.toml)\n\
to list the ids your server serves: curl http://127.0.0.1:9/v1/models"
        );
        let unknown = named_model_required_refusal("nosuch", None, Some("http://h:1"))
            .expect("unknown provider with no model refuses");
        assert!(
            unknown.starts_with("provider 'nosuch' needs a model name"),
            "{unknown}"
        );
        assert!(unknown.ends_with("curl http://h:1/models"), "{unknown}");
    }

    #[test]
    fn a_named_model_or_a_provider_with_a_real_default_never_refuses() {
        assert_eq!(
            named_model_required_refusal("custom", Some("qwen3"), None),
            None
        );
        assert_eq!(
            named_model_required_refusal("nosuch", Some("m"), Some("http://h")),
            None
        );
        assert_eq!(named_model_required_refusal("ollama", None, None), None);
        assert_eq!(named_model_required_refusal("anthropic", None, None), None);
    }

    #[test]
    fn named_model_refusal_default_url_is_create_model_configs() {
        // With no base URL the hint names where the run would have gone: the
        // same fallback `create_model_config` uses for custom and unknown.
        for p in ["custom", "nosuch"] {
            let cfg = crate::agent_builder::create_model_config(p, "m", None);
            assert_eq!(cfg.base_url, LOCAL_SERVER_DEFAULT_URL, "{p}");
        }
        let msg = named_model_required_refusal("custom", None, Some("  ")).unwrap();
        assert!(
            msg.contains("curl http://localhost:8080/v1/models"),
            "{msg}"
        );
    }

    /// The remedy round-trips: the motivating #1175 argv plus the printed
    /// `--model <id>` puts the id in the model slot (and nowhere else), and
    /// the refusal then lets the run through.
    #[test]
    fn printed_model_remedy_round_trips_through_the_parser() {
        let mut argv: Vec<String> = [
            "yoyo", // argv[0]: flag lookups start at 1
            "--provider",
            "custom",
            "--base-url",
            "http://127.0.0.1:9",
            "-p",
            "hi",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        assert_eq!(crate::dispatch_sub::flag_value(&argv, &["--model"]), None);
        argv.extend(["--model".to_string(), "my-model".to_string()]);
        let model = crate::dispatch_sub::flag_value(&argv, &["--model"]);
        assert_eq!(model.as_deref(), Some("my-model"));
        // The other words keep their slots.
        assert_eq!(
            crate::dispatch_sub::flag_value(&argv, &["--provider"]).as_deref(),
            Some("custom")
        );
        assert_eq!(
            crate::dispatch_sub::flag_value(&argv, &["-p"]).as_deref(),
            Some("hi")
        );
        assert_eq!(
            named_model_required_refusal("custom", model.as_deref(), Some("http://127.0.0.1:9")),
            None
        );
    }
}
