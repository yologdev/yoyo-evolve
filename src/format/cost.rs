//! Pricing, cost display, token formatting, and context bar.

use crate::config::ModelPricingOverrides;

// #1012: xAI's US-endpoint premium (by the endpoint). Google's dated promos were
// deleted on Day 251: yoagent prices those ids, at the regular (upper-bound) rate.
// #1116: Bedrock Claude ids price as the anthropic preset, +10% off `global.`.
mod bedrock_region;
pub(crate) use bedrock_region::bedrock_preset_cost;
#[cfg(test)]
pub(crate) use bedrock_region::REGIONAL_PREMIUM as BEDROCK_REGIONAL_PREMIUM;
// #1012 (Day 251): yoagent's PriceTable is consulted before yoyo's own rows.
mod yoagent_price;
#[cfg(test)]
pub(crate) use yoagent_price::yoagent_builtin_row;
use yoagent_price::yoagent_price_row;
pub(crate) use yoagent_price::{cost_row, price_snapshot_line, yoyo_price_table};
mod xai_region;
pub use xai_region::{is_xai_us_endpoint, set_xai_us_region};

/// User-supplied per-model prices, set once from the loaded config file.
///
/// Written exactly once, by `cli::parse_args`, before any agent is built.
/// Tests never touch it — they drive the `*_with` functions directly, which is
/// what `tests/global_state_races.rs` asks for ("pass the value explicitly,
/// never `#[serial]`"), so this `OnceLock` is never poisoned by a test.
static MODEL_PRICING_OVERRIDES: std::sync::OnceLock<ModelPricingOverrides> =
    std::sync::OnceLock::new();

/// Record user-supplied model prices for this process.
///
/// Idempotent by construction: a second call is ignored, because a session has
/// exactly one loaded config and a mid-session re-price is a bug, not a
/// reconfiguration.
pub fn set_model_pricing_overrides(overrides: ModelPricingOverrides) {
    let _ = MODEL_PRICING_OVERRIDES.set(overrides);
}

/// The user-supplied prices for this process, or an empty set when none were
/// configured (which is the byte-identical pre-override path).
pub fn model_pricing_overrides() -> &'static ModelPricingOverrides {
    static EMPTY: std::sync::OnceLock<ModelPricingOverrides> = std::sync::OnceLock::new();
    MODEL_PRICING_OVERRIDES
        .get()
        .unwrap_or_else(|| EMPTY.get_or_init(ModelPricingOverrides::default))
}

/// Resolve a model's price, in USD per million tokens, as
/// `(input, cache_write, cache_read, output)`.
///
/// **Precedence: explicit user override > yoagent's price table > yoyo's own
/// table (presets, then the local arms).** A user's own number always
/// wins — it is the whole point of the override: anyone on a negotiated
/// contract, behind a re-pricing proxy, or running a self-hosted model has a
/// real rate my table cannot know.
///
/// yoagent's table comes second because @yuanhao decided (#1012, 2026-11-03)
/// that yoyo reuses yoagent's vendor-checked prices instead of keeping its own.
/// yoyo's table is still consulted for the ids yoagent does not price, only
/// until the live models.dev layer lands (#1012 slice 2); deleting it now would
/// leave ~70 models unpriced. That is a sequencing reason, not a preference.
///
/// Stated limit: an override supplies **input and output only**, so an
/// overridden model is priced with cache-write and cache-read rates of `0.0`.
/// Cache-token rates are not user-configurable today; mixing the user's
/// input/output with my table's cache rates would produce a number belonging
/// to no single source.
pub fn model_pricing_with(
    overrides: &ModelPricingOverrides,
    model: &str,
) -> Option<(f64, f64, f64, f64)> {
    // Exact match, on the model id as given — before any prefix stripping, so
    // a user who writes "anthropic/claude-sonnet-5" prices that id and nothing
    // else. Fuzzy matching here would silently re-price models never named.
    if let Some(price) = overrides.lookup(model) {
        return Some((price.input_per_million, 0.0, 0.0, price.output_per_million));
    }
    let id = strip_router_prefix(model);
    yoagent_price_row(id)
        .or_else(|| builtin_model_pricing(model))
        .map(|row| xai_region::region_row(model, row))
}

/// The local price table, consulted only when neither a user override nor
/// yoagent's price table applies.
///
/// **This table is audited by an `#[ignore]`d network test that MUST be run
/// before a release, and it is deliberately not in CI** (it needs the network):
/// `cargo test audit_table_against_models_dev -- --ignored --nocapture` for the
/// general sweep, `cargo test price_drift_audit -- --ignored --nocapture` for the
/// DeepSeek rows with their admitted-divergence register. Read them, do not
/// auto-patch a constant from them — the alarm sends you to the vendor's page.
/// Strip common OpenRouter prefixes (e.g. "anthropic/claude-sonnet-4-20250514").
/// Shared by the flat table and the per-request tier lookup so both resolve
/// the same preset for the same id.
fn strip_router_prefix(model: &str) -> &str {
    model
        .strip_prefix("anthropic/")
        .or_else(|| model.strip_prefix("openai/"))
        .or_else(|| model.strip_prefix("google/"))
        .or_else(|| model.strip_prefix("deepseek/"))
        .or_else(|| model.strip_prefix("mistralai/"))
        .or_else(|| model.strip_prefix("x-ai/"))
        .or_else(|| model.strip_prefix("meta-llama/"))
        .unwrap_or(model)
}

fn builtin_model_pricing(model: &str) -> Option<(f64, f64, f64, f64)> {
    // Returns (input_per_MTok, cache_write_per_MTok, cache_read_per_MTok, output_per_MTok)
    // For providers without caching, cache_write and cache_read are set to 0.0.

    if let Some(c) = bedrock_region::bedrock_preset_cost(model) {
        return Some(cost_row(&c));
    }
    // #1037: OpenRouter's dotted `anthropic/claude-opus-4.8` prices as `claude-opus-4-8`.
    let mapped = crate::providers::openrouter_anthropic_preset_id(model);
    let model = mapped
        .as_deref()
        .unwrap_or_else(|| strip_router_prefix(model));

    // Fleet models (claude-fable-5, claude-opus-4-8, claude-sonnet-5,
    // claude-haiku-4-5): read pricing from yoagent 0.9's preset ModelConfig at
    // runtime — the preset is the source of truth, not this table. This must
    // run BEFORE the substring matching below, otherwise e.g. claude-opus-4-8
    // would fall into the legacy opus branch and show the wrong price.
    //
    // yoagent 0.19 made `ModelConfig.cost` an `Option<CostConfig>`: `None`
    // means "this preset carries no price", which is NOT the same as free.
    // An unpriced preset therefore falls through to yoyo's own table below
    // rather than being priced at $0 — a silent zero would read as a
    // confident measurement of a bill that is really unknown.
    if let Some(cost) = crate::agent_builder::anthropic_preset(model)
        .or_else(|| crate::agent_builder::openai_preset(model))
        .or_else(|| crate::agent_builder::vendor_preset_by_id(model))
        .and_then(|preset| preset.cost)
    {
        return Some(cost_row(&cost));
    }

    // ── Anthropic ─────────────────────────────────────────────────────
    // https://docs.anthropic.com/en/about-claude/pricing
    if model.contains("opus") {
        if model.contains("4-5")
            || model.contains("4-6")
            || model.contains("4-7")
            || model.contains("4.5")
            || model.contains("4.6")
            || model.contains("4.7")
        {
            return Some((5.0, 6.25, 0.50, 25.0));
        } else {
            return Some((15.0, 18.75, 1.50, 75.0));
        }
    }
    if model.contains("sonnet") {
        return Some((3.0, 3.75, 0.30, 15.0));
    }
    if model.contains("haiku") {
        if model.contains("4-5") || model.contains("4.5") {
            return Some((1.0, 1.25, 0.10, 5.0));
        } else {
            return Some((0.80, 1.0, 0.08, 4.0));
        }
    }

    // ── OpenAI ────────────────────────────────────────────────────────
    // https://platform.openai.com/docs/pricing
    if model.starts_with("gpt-4.1") {
        if model.contains("mini") {
            return Some((0.40, 0.0, 0.0, 1.60)); // gpt-4.1-mini
        } else if model.contains("nano") {
            return Some((0.10, 0.0, 0.0, 0.40)); // gpt-4.1-nano
        } else {
            return Some((2.00, 0.0, 0.0, 8.00)); // gpt-4.1
        }
    }
    if model.starts_with("gpt-4o") {
        if model.contains("mini") {
            return Some((0.15, 0.0, 0.0, 0.60)); // gpt-4o-mini
        } else {
            return Some((2.50, 0.0, 0.0, 10.00)); // gpt-4o
        }
    }
    // OpenAI Codex-mini (estimated, code-focused model similar to gpt-4.1-mini)
    if model.contains("codex-mini") {
        return Some((0.40, 0.0, 0.0, 1.60));
    }
    if model.starts_with("o4-mini") {
        return Some((1.10, 0.0, 0.0, 4.40));
    }
    if model.starts_with("o3-mini") {
        return Some((1.10, 0.0, 0.0, 4.40));
    }
    if model == "o3" {
        return Some((2.00, 0.0, 0.0, 8.00));
    }

    // GPT-5 family: gpt-5, gpt-5-mini, gpt-5.5 rows = models.dev (2026-10-23, #1012)
    // Note: gpt-5.5 must be checked before gpt-5 since "gpt-5.5".starts_with("gpt-5") is true
    if model.starts_with("gpt-5.5") {
        if model.contains("mini") {
            return Some((0.40, 0.0, 0.0, 1.60)); // gpt-5.5-mini (estimated)
        } else {
            return Some((5.00, 0.0, 0.50, 30.00)); // gpt-5.5
        }
    }
    if model.starts_with("gpt-5") {
        if model.contains("mini") {
            return Some((0.25, 0.0, 0.025, 2.00)); // gpt-5-mini
        } else {
            return Some((1.25, 0.0, 0.125, 10.00)); // gpt-5
        }
    }

    // ── Google Gemini ─────────────────────────────────────────────────
    // Gemini 3.x: exact ids from https://ai.google.dev/pricing = models.dev (2026-10-25, #1012).
    // Image/tts/live: models.dev's output rate. 3.6/3.8 flash and 3.1 pro: yoagent's rows.
    // Retired ids bill their successor per Google's deprecations page (2026-10-28), except
    // 3.5 (routes to 3.6, at a price Google never names, so it keeps its higher 9.00 output).
    if model.contains("gemini-3") {
        match model {
            // #1162: yoagent 0.27.6 prices 3-flash-preview, 3.1-flash-lite and
            // 3.5-flash-lite, so their rows here went; the retired preview id
            // bills its successor's yoagent row, as 3.7-flash does below.
            "gemini-3.1-flash-lite-preview" => return yoagent_price_row("gemini-3.1-flash-lite"),
            "gemini-3.1-flash-image" | "gemini-3.1-flash-image-preview" => {
                return Some((0.50, 0.0, 0.0, 60.00));
            }
            "gemini-3.1-flash-lite-image" => return Some((0.25, 0.0, 0.0, 30.00)),
            "gemini-3.1-flash-live-preview" => return Some((0.75, 0.0, 0.0, 4.50)),
            "gemini-3.1-flash-tts-preview" => return Some((1.00, 0.0, 0.0, 20.00)),
            "gemini-3.5-live-translate-preview" => return Some((3.50, 0.0, 0.0, 21.00)),
            "gemini-3.5-flash" => return Some((1.50, 0.0, 0.15, 9.00)),
            // Retired: routes to 3.8 Flash, so it bills yoagent's 3.8 row (Day 251, #1012).
            "gemini-3.7-flash" => return yoagent_price_row("gemini-3.8-flash"),
            // #1012: base tier; >200K prompts bill 4/0.40/18 via `yoyo_side_tier_cost`.
            "gemini-3.1-pro-preview-customtools" => return Some((2.00, 0.0, 0.20, 12.00)),
            // image output; text 12
            "gemini-3-pro-image" | "gemini-3-pro-image-preview" => {
                return Some((2.00, 0.0, 0.0, 120.00));
            }
            _ => {} // the rest stay estimated, based on 2.5 pricing tiers
        }
        if model.contains("pro") {
            return Some((1.25, 0.0, 0.0, 10.00)); // gemini-3.x pro, e.g. gemini-3-pro-preview (estimated)
        }
        // flash variants
        return Some((0.15, 0.0, 0.0, 0.60)); // gemini-3.x flash, e.g. gemini-3-flash-preview (estimated)
    }
    if model == "gemini-2.5-pro-preview-tts" {
        return Some((1.00, 0.0, 0.0, 20.00)); // #1012, Google's page (2026-10-25)
    }
    if model.contains("gemini-2.5-pro") {
        return Some((1.25, 0.0, 0.0, 10.00));
    }
    // #1012: models.dev prices (2026-10-23); `-lite` must precede the flash arm that contains it.
    if model.contains("gemini-2.5-flash-lite") {
        return Some((0.10, 0.0, 0.01, 0.40));
    }
    match model {
        "gemini-2.5-flash-image" => return Some((0.30, 0.0, 0.075, 30.00)), // #1012 (2026-10-24)
        "gemini-2.5-flash-preview-tts" => return Some((0.50, 0.0, 0.0, 10.00)),
        _ => {}
    }
    if model.contains("gemini-2.5-flash") {
        return Some((0.30, 0.0, 0.03, 2.50));
    }
    if model.contains("gemini-2.0-flash") {
        return Some((0.10, 0.0, 0.0, 0.40));
    }

    // ── DeepSeek ──────────────────────────────────────────────────────
    // https://platform.deepseek.com/api-docs/pricing/
    // Day 251 (#1012): the exact ids `deepseek-flash`, `deepseek-v4-flash`,
    // `deepseek-v4-flash-vision-exp` and `deepseek-v4-pro` bill yoagent's rows
    // (DeepSeek's peak rate, the upper bound) before this table is read, so the
    // two `contains` arms below now serve only other ids that contain those
    // names, and the off-peak / residue notes below describe yoyo's old rows.
    if model.contains("deepseek-v4-pro") || model.contains("deepseek-v3") {
        return Some((0.27, 0.0, 0.0, 1.10));
    }
    // `deepseek-r1` stands alone since Day 204. It used to share this arm with
    // `deepseek-v4-flash`, which is a *different model* that merely matched the
    // same `contains`. The split is not a re-pricing: this number is
    // **deliberately left unchanged because it is unverifiable** — `deepseek-r1`
    // is absent from models.dev's `deepseek` provider (fetched 2026-09-20), so
    // there is no second reading to check the 0.55/2.19 against, and inventing
    // one would be the confident-wrong-diagnosis move.
    //
    // Ordering is load-bearing and must not be "tidied": `deepseek-v4-flash`
    // reaches neither this arm nor the `deepseek-v4-pro`/`deepseek-v3` arm above,
    // because `contains` is false for those substrings against it. It falls
    // through to the widened `deepseek-flash` arm below.
    if model.contains("deepseek-r1") {
        return Some((0.55, 0.0, 0.0, 2.19));
    }
    // `deepseek-flash` (V4.1-Flash) — the id the evolve loop runs on since
    // 2026-09-15. Deliberately its own row: `contains` matching means a new
    // distinct id needs its own arm, and a price silently borrowed from a
    // neighbour is a number that lies (#848's `cost_usd: null` vs `0.0`).
    //
    // Day 204 widened this arm to take **its own alias**: `deepseek-v4-flash` is
    // a legacy name DeepSeek still accepts and serves as V4.1-Flash, per
    // `.yoyo.toml` and models.dev (`deepseek-flash`, `deepseek-v4-flash` and
    // `deepseek-v4-flash-vision-exp` carry the identical row {0.15, 0.6, 0.003},
    // fetched 2026-09-20). Reading it off the old 0.55/2.19 arm overstated every
    // session's `cost_usd` by 3.7x on input and 3.65x on output — the fix is
    // here, not there.
    //
    // These are the issue's **off-peak** numbers. DeepSeek doubles them on
    // weekdays 01:00–04:00 and 06:00–10:00 UTC, so this table is the LOWER
    // bound: during a peak window the true cost is up to 2x what is reported
    // here. Stated in the entry because a reader assuming peak (or assuming
    // this is an average) would be reading a different number than it is.
    //
    // Superseded Day 251 (#1012): a RESIDUE note here said `deepseek-v4-pro`'s
    // 0.27 / 1.10 diverged from models.dev and was "its own issue"; yoagent's
    // verified row now bills that id, so the divergence is no longer yoyo's.
    if model.contains("deepseek-flash") || model.contains("deepseek-v4-flash") {
        // (input, cache_write, cache_read, output) per MTok — cache read is the
        // $0.003/1M cache-HIT price; cache_write is 0.0 because DeepSeek bills
        // only for reads, matching the two rows above.
        return Some((0.15, 0.0, 0.003, 0.60));
    }

    // ── Mistral ───────────────────────────────────────────────────────
    // https://mistral.ai/products#pricing
    if model.contains("mistral-large") {
        return Some((0.50, 0.0, 0.05, 1.50)); // #1012: models.dev (2026-10-23)
    }
    if model == "mistral-small-latest" || model == "mistral-small-2603" {
        return Some((0.15, 0.0, 0.015, 0.60)); // #1012: models.dev (2026-10-24); 2506 keeps 0.10/0.30
    }
    if model.contains("mistral-small") || model.contains("mistral-latest") {
        return Some((0.10, 0.0, 0.0, 0.30));
    }
    if model.contains("codestral") {
        return Some((0.30, 0.0, 0.0, 0.90));
    }

    // ── xAI (Grok) ───────────────────────────────────────────────────
    // https://docs.x.ai/docs/models#models-and-pricing
    // #1012: exact xai rows = docs.x.ai + models.dev (2026-10-27); >200K prompts bill
    // double via `yoyo_side_tier_cost`. grok-4.6/4.7: +10% on us.api.x.ai (`xai_region`).
    match model {
        "grok-4.3"
        | "grok-4.20-0309-reasoning"
        | "grok-4.20-0309-non-reasoning"
        | "grok-4.20-multi-agent-0309" => return Some((1.25, 0.0, 0.20, 2.50)),
        "grok-4.5" => return Some((2.00, 0.0, 0.30, 6.00)),
        "grok-4.6" => return Some((2.00, 0.0, 0.50, 6.00)),
        _ => {}
    }
    if model.contains("grok-4") {
        if model.contains("mini") {
            return Some((0.60, 0.0, 0.0, 3.00)); // grok-4-mini (estimated, between grok-3-mini and grok-4)
        }
        return Some((3.00, 0.0, 0.0, 15.00)); // grok-4 (estimated)
    }
    if model.contains("grok-3") {
        if model.contains("mini") {
            return Some((0.30, 0.0, 0.0, 0.50));
        } else {
            return Some((3.00, 0.0, 0.0, 15.00));
        }
    }
    if model.contains("grok-2") {
        return Some((2.00, 0.0, 0.0, 10.00));
    }

    // ── ZAI (Zhipu AI / z.ai) ────────────────────────────────────────
    // https://open.bigmodel.cn/pricing — prices converted from CNY to USD
    // #1012: exact zai rows = docs.z.ai pricing page + models.dev (2026-10-24)
    if model == "glm-4.7" {
        return Some((0.60, 0.0, 0.11, 2.20));
    }
    if model == "glm-4.7-flashx" {
        return Some((0.07, 0.0, 0.01, 0.40));
    }
    if model == "glm-5" {
        return Some((1.00, 0.0, 0.20, 3.20));
    }
    if model == "glm-5.1" || model == "glm-5.2" {
        return Some((1.40, 0.0, 0.26, 4.40));
    }
    if model.contains("glm-4-plus") || model.contains("glm-4.7") {
        return Some((0.70, 0.0, 0.0, 0.70));
    }
    if model.contains("glm-4-air") || model.contains("glm-4.5-air") {
        return Some((0.07, 0.0, 0.0, 0.07));
    }
    if model.contains("glm-4-flash") || model.contains("glm-4.5-flash") {
        return Some((0.01, 0.0, 0.0, 0.01));
    }
    if model.contains("glm-4-long") {
        return Some((0.14, 0.0, 0.0, 0.14));
    }
    if model == "glm-5-2" || model == "zai-glm-5-2" || model == "zai-glm-5-3" {
        return Some((1.40, 0.0, 0.14, 4.40)); // #1012: models.dev mistral rows (2026-10-24)
    }
    if model == "zai-glm-5-3-flash" {
        return Some((0.15, 0.0, 0.03, 0.50)); // #1012: models.dev (2026-10-24)
    }
    if model.contains("glm-5") {
        return Some((0.70, 0.0, 0.0, 0.70));
    }

    // ── Groq (hosted models) ─────────────────────────────────────────
    // https://groq.com/pricing/
    // Llama 4 on Groq (estimated, similar to llama-3.3-70b pricing tier)
    if model.contains("llama-4") {
        return Some((0.59, 0.0, 0.0, 0.79));
    }
    if model.contains("llama-3.3-70b") || model.contains("llama3-70b") {
        return Some((0.59, 0.0, 0.0, 0.79));
    }
    if model.contains("llama-3.1-8b") || model.contains("llama3-8b") {
        return Some((0.05, 0.0, 0.0, 0.08));
    }
    if model.contains("mixtral-8x7b") {
        return Some((0.24, 0.0, 0.0, 0.24));
    }
    if model.contains("gemma2-9b") {
        return Some((0.20, 0.0, 0.0, 0.20));
    }

    None
}

/// Estimate cost in USD for a given usage and model.
/// Returns None if the model pricing is unknown.
///
/// Thin wrapper over [`estimate_cost_with`] — the only global read — so its
/// signature is unchanged and no call site moves.
pub fn estimate_cost(usage: &yoagent::Usage, model: &str) -> Option<f64> {
    estimate_cost_with(model_pricing_overrides(), usage, model)
}

/// Estimate cost in USD, consulting an explicit set of user overrides.
///
/// Pure: this is the emission point tests assert against.
pub fn estimate_cost_with(
    overrides: &ModelPricingOverrides,
    usage: &yoagent::Usage,
    model: &str,
) -> Option<f64> {
    let (input_cost, cw_cost, cr_cost, output_cost) = cost_breakdown_with(overrides, usage, model)?;
    Some(input_cost + cw_cost + cr_cost + output_cost)
}

/// Price ONE request (one assistant message's usage), applying the preset's
/// context tier (e.g. Claude Haiku 5.5 above 100K prompt tokens) when the
/// prompt clears it. Returns `(cost, tiered)`.
///
/// Per request only: a tier is charged against a single request's prompt, so
/// a session total fed here would bill a long session at the tier rate. The
/// session-total displays keep calling [`estimate_cost_with`], which never tiers.
///
/// Tie: yoagent documents `ContextTier::above_prompt_tokens` as the prompt
/// tokens *above which* the tier applies (vendors publish "over 100K"), so a
/// prompt of exactly the threshold stays at the base rate. That comparison is
/// yoagent's own (`CostConfig::cost_usd`), not retyped here: a turn is tiered
/// exactly when the preset's tiered price differs from its tier-free price.
///
/// A user `[model_pricing]` override replaces pricing wholesale: no tier.
pub fn estimate_request_cost_with(
    overrides: &ModelPricingOverrides,
    usage: &yoagent::Usage,
    model: &str,
) -> Option<(f64, bool)> {
    let base = estimate_cost_with(overrides, usage, model)?;
    if overrides.lookup(model).is_some() {
        return Some((base, false));
    }
    let mapped = crate::providers::openrouter_anthropic_preset_id(model);
    let stripped = mapped
        .as_deref()
        .unwrap_or_else(|| strip_router_prefix(model));
    let tiers = crate::agent_builder::anthropic_preset(stripped)
        .or_else(|| crate::agent_builder::openai_preset(stripped))
        .or_else(|| crate::agent_builder::vendor_preset_by_id(stripped))
        .and_then(|preset| preset.cost)
        .filter(|cost| !cost.context_tiers.is_empty())
        .or_else(|| yoyo_side_tier_cost(stripped))
        .or_else(|| {
            bedrock_region::bedrock_preset_cost(model).filter(|c| !c.context_tiers.is_empty())
        })
        .map(|cost| xai_region::region_cost(model, cost));
    let Some(cost) = tiers else {
        return Some((base, false));
    };
    let mut flat = cost.clone();
    flat.context_tiers.clear();
    let tiered = cost.cost_usd(usage);
    #[allow(clippy::float_cmp)] // same inputs, same arithmetic: equal iff no tier fired
    let tier_fired = tiered != flat.cost_usd(usage);
    if tier_fired {
        Some((tiered, true))
    } else {
        // Below (or at) the threshold: byte-identical to the flat estimate.
        Some((base, false))
    }
}

/// Tiers Google and xAI publish for ids no yoagent preset prices (#1012): the
/// base row of `model_pricing_with` plus the vendor's >200K-prompt rates.
fn yoyo_side_tier_cost(model: &str) -> Option<yoagent::provider::CostConfig> {
    use yoagent::provider::{ContextTier, CostConfig};
    // (input, cache read, output) below the threshold, then above it.
    let ((i, cr, o), (ti, tcr, to)) = match model {
        "gemini-3.1-pro-preview" | "gemini-3.1-pro-preview-customtools" => {
            ((2.00, 0.20, 12.00), (4.00, 0.40, 18.00))
        }
        // xAI doubles every rate above 200K (docs.x.ai `longContextThreshold`, 2026-10-27).
        "grok-4.3"
        | "grok-4.20-0309-reasoning"
        | "grok-4.20-0309-non-reasoning"
        | "grok-4.20-multi-agent-0309" => ((1.25, 0.20, 2.50), (2.50, 0.40, 5.00)),
        "grok-4.5" => ((2.00, 0.30, 6.00), (4.00, 0.60, 12.00)),
        "grok-4.6" => ((2.00, 0.50, 6.00), (4.00, 1.00, 12.00)),
        _ => return None,
    };
    Some(
        CostConfig::new(i, o)
            .with_cache_read(cr)
            .with_context_tier(ContextTier::new(200_000, ti, to).with_cache_read(tcr)),
    )
}

/// Get individual cost components for a usage and model.
/// Returns (input_cost, cache_write_cost, cache_read_cost, output_cost) or None if model unknown.
pub fn cost_breakdown(usage: &yoagent::Usage, model: &str) -> Option<(f64, f64, f64, f64)> {
    cost_breakdown_with(model_pricing_overrides(), usage, model)
}

/// Cost components, consulting an explicit set of user overrides. Pure.
pub fn cost_breakdown_with(
    overrides: &ModelPricingOverrides,
    usage: &yoagent::Usage,
    model: &str,
) -> Option<(f64, f64, f64, f64)> {
    let (input_per_m, cache_write_per_m, cache_read_per_m, output_per_m) =
        model_pricing_with(overrides, model)?;

    let input_cost = usage.input as f64 * input_per_m / 1_000_000.0;
    let cache_write_cost = usage.cache_write as f64 * cache_write_per_m / 1_000_000.0;
    let cache_read_cost = usage.cache_read as f64 * cache_read_per_m / 1_000_000.0;
    let output_cost = usage.output as f64 * output_per_m / 1_000_000.0;

    Some((input_cost, cache_write_cost, cache_read_cost, output_cost))
}

/// Format a cost in USD for display (e.g., "$0.0042", "$1.23").
pub fn format_cost(cost: f64) -> String {
    if cost < 0.01 {
        format!("${:.4}", cost)
    } else if cost < 1.0 {
        format!("${:.3}", cost)
    } else {
        format!("${:.2}", cost)
    }
}

/// Format a duration for display (e.g., "350ms", "1.2s", "2m 15s", "1h 5m", "2d 3h").
pub fn format_duration(d: std::time::Duration) -> String {
    let ms = d.as_millis();
    if ms < 1000 {
        return format!("{ms}ms");
    }
    if ms < 59_950 {
        // Upper bound is 59_950, not 60_000: values in 59_950..60_000 round to
        // "60.0s" at one decimal place, so roll them over to the "m s" form.
        return format!("{:.1}s", ms as f64 / 1000.0);
    }
    // From here up we render whole seconds, so round to the nearest second
    // first — otherwise a value like 59_999ms truncates to "0m 59s" instead of
    // rolling over to "1m 0s" (the same rollover lie the seconds branch avoids).
    let total_secs = (ms + 500) / 1000;
    if total_secs < 3600 {
        let mins = total_secs / 60;
        let secs = total_secs % 60;
        format!("{mins}m {secs}s")
    } else if total_secs < 86_400 {
        let hours = total_secs / 3600;
        let mins = (total_secs % 3600) / 60;
        format!("{hours}h {mins}m")
    } else {
        let days = total_secs / 86_400;
        let hours = (total_secs % 86_400) / 3600;
        format!("{days}d {hours}h")
    }
}

/// Format a token count for display (e.g., 1500 -> "1.5k", 1000000 -> "1.0M").
pub fn format_token_count(count: u64) -> String {
    if count < 1000 {
        format!("{count}")
    } else if count < 999_950 {
        // Upper bound is 999_950, not 1_000_000: values in 999_950..1_000_000
        // round to "1000.0k" at one decimal place, so roll them over to "M".
        format!("{:.1}k", count as f64 / 1000.0)
    } else if count < 999_950_000 {
        // Same rollover discipline: values in 999_950_000..1_000_000_000 round
        // to "1000.0M" at one decimal place, so roll them over to "B".
        format!("{:.1}M", count as f64 / 1_000_000.0)
    } else {
        format!("{:.1}B", count as f64 / 1_000_000_000.0)
    }
}

/// Build a context usage bar (e.g., "████████░░░░░░░░░░░░ 40%").
/// Format cache statistics for display.
/// Example output: `"Cache: 85% hit rate (150.2k read, 12.0k written)"`
///
/// **The ratio's denominator is `input + cache_read + cache_write`** — the
/// fraction of this session's *prompt* tokens served from cache. Output tokens
/// are not in it. That definition is **upstream's**
/// (`yoagent::Usage::cache_hit_rate`) and this function only formats it, so the
/// metric has one statement rather than two that agree today and drift after.
/// A ratio whose denominator is unstated is unreadable six weeks later, which
/// is why it is written here and not only in the tests.
///
/// Three states, and the silent one is deliberate:
/// - **Both cache counters zero → `None`, rendering nothing.** A provider with
///   no prompt cache at all is *indistinguishable* from a session that ran
///   entirely cold — both report zeros — so printing `0% hit rate` at an
///   ollama user would be a confident wrong diagnosis. Do not "improve" this
///   into a 0% line.
/// - **`cache_read == 0` with `cache_write > 0` → `0%`.** Honest and
///   actionable: the non-zero write counter proves the cache exists, so this
///   is a genuinely cold session rather than an absent capability.
/// - **`cache_read > 0` → the ratio**, with both raw counts beside it so the
///   percentage is auditable rather than a bare number.
///
/// Stated limits: this reports **what the provider told us**, never whether
/// caching is configured correctly; and it is a **session-level** figure from
/// the usage in hand, not a per-turn history.
pub fn format_cache_stats(usage: &yoagent::Usage) -> Option<String> {
    if usage.cache_read == 0 && usage.cache_write == 0 {
        return None;
    }
    let rate = usage.cache_hit_rate();
    let pct = (rate * 100.0) as u32;
    let mut line = format!(
        "Cache: {}% hit rate ({} read, {} written)",
        pct,
        format_token_count(usage.cache_read),
        format_token_count(usage.cache_write),
    );
    // Emitted at the chokepoint so BOTH doors (`/tokens` -> `handle_tokens`,
    // `/cost` -> `handle_cost`) inherit it with zero caller edits. Wiring one
    // and not the other is the "two doors, one policy, one deaf" shape this
    // repo has shipped nine times.
    //
    // `rate` is the value already read from upstream above — deliberately NOT
    // re-derived, so the denominator keeps exactly one statement
    // (`yoagent::Usage::cache_hit_rate`) and the three guards protecting that
    // contract stay meaningful.
    if let Some(note) = cache_prefix_note(usage.cache_read, usage.cache_write, rate) {
        line.push(' ');
        line.push_str(note);
    }
    Some(line)
}

/// Below this hit rate a session with a live cache is treated as barely reusing
/// its prefix.
///
/// **A judgment threshold, not a measurement.** Nothing measured says 0.5 is
/// right; it is the point below which "the cache exists and is barely being
/// reused" stops being noise and starts being worth a sentence. Moving it
/// changes only how often the clause appears, never what it claims.
const LOW_CACHE_HIT_FRACTION: f64 = 0.5;

/// What the cache counters **prove** about a low hit rate — never a diagnosis.
///
/// `/cost` and `/tokens` report the rate and stop one step short of the thing
/// the rate is *for*: a user reading `12%` has no next action. This appends the
/// facts the two counters establish, plus the checkable candidates, and says
/// outright that it cannot tell which one applies.
///
/// Two rules fire, and everything else returns `None` so the rendered line is
/// byte-identical to before:
/// - `cache_write > 0 && cache_read == 0` — the cache was written and never
///   read this session, so every turn started a fresh prefix.
/// - `cache_read > 0 && cache_write > 0 && hit_rate < LOW_CACHE_HIT_FRACTION` —
///   most of this session's prompt tokens were cached *fresh* rather than
///   reused.
///
/// `hit_rate` is **passed in**, computed by the caller from
/// `usage.cache_hit_rate()`. It is deliberately not re-derived here: the
/// denominator (`input + cache_read + cache_write`) has exactly one statement,
/// upstream, and three tests guard that contract — a second copy would be the
/// duplication defect and would make those guards worthless.
///
/// **The stated limit: this reports what the counters PROVE; it does not
/// diagnose the cause and it cannot.** yoyo never compares this run's prefix
/// against the previous one and has no TTL clock, so the named candidates are
/// places to look, never a verdict — a confidently wrong cause attached to a
/// number a user is about to act on is worse than silence. It also says nothing
/// about whether caching is *configured* correctly, the same limit
/// `format_cache_stats` already carries.
///
/// The text is ASCII and glyph-free by construction, so it inherits
/// `format_cache_stats`'s freedom from a `plain` parameter.
fn cache_prefix_note(cache_read: u64, cache_write: u64, hit_rate: f64) -> Option<&'static str> {
    // One statement of the candidate sentence, shared by both arms. It is a
    // macro rather than a `const` because `concat!` takes literals, and two
    // hand-copied copies of the same sentence agree the day they are written
    // and diverge forever after.
    macro_rules! candidates {
        () => {
            "Check for a changed system prompt, a changed tool set, \
             or an idle gap past the provider's cache TTL; \
             these counters cannot tell which."
        };
    }

    if cache_write > 0 && cache_read == 0 {
        Some(concat!(
            "The cache was written but never read this session, \
             so every turn started a fresh prefix. ",
            candidates!(),
        ))
    } else if cache_read > 0 && cache_write > 0 && hit_rate < LOW_CACHE_HIT_FRACTION {
        Some(concat!(
            "Most prompt tokens were cached fresh rather than reused. ",
            candidates!(),
        ))
    } else {
        None
    }
}

/// The fraction of the context window the bar should draw as filled.
///
/// Two judgments live here, and both are the reason this is a `fn` rather than
/// an inline expression (blind round 80): the bar **never over-draws past
/// full**, so an over-budget context clamps to `1.0` rather than painting more
/// blocks than the bar has; and an **unknown window (`max == 0`) is empty, not
/// full** — absence reads as "nothing measured", never as "you're out of room".
///
/// It has its own function boundary on purpose. `cargo-mutants` has exactly two
/// genres — `FnValue` body replacement and binary/unary operator replacement —
/// so it can never substitute `.max()` for `.min()`; a clamp only enters the
/// mutant population at all when it owns a `fn` that `FnValue` can name.
fn context_fill_fraction(used: u64, max: u64) -> f64 {
    if max == 0 {
        0.0
    } else {
        (used as f64 / max as f64).min(1.0)
    }
}

pub fn context_bar(used: u64, max: u64) -> String {
    // Clamped fraction drives the bar fill (never over-draws past full).
    let pct = context_fill_fraction(used, max);
    let width = 20;
    let filled = (pct * width as f64).round() as usize;
    let empty = width - filled;
    let bar: String = "█".repeat(filled) + &"░".repeat(empty);
    // The label uses the *true* (unclamped) percentage so an over-budget
    // context reads ">100%" instead of a misleading flat "100%".
    let true_pct = if max == 0 {
        0.0
    } else {
        used as f64 / max as f64
    };
    let pct_int = (true_pct * 100.0) as u32;
    // Issue #263: integer truncation rendered tiny non-zero usage as "0%".
    // Show "<1%" so the user can tell tokens were actually consumed.
    let label = if used > 0 && pct_int == 0 {
        "<1%".to_string()
    } else {
        format!("{pct_int}%")
    };
    format!("{bar} {label}")
}

/// Estimate how many more turns fit before hitting the context limit.
///
/// Returns `None` if fewer than 2 assistant turns have occurred (not enough
/// data for a meaningful average). Otherwise returns
/// `Some((remaining_turns, avg_tokens_per_turn))`.
pub fn estimate_remaining_turns(
    messages: &[yoagent::AgentMessage],
    max_context: u64,
) -> Option<(usize, f64)> {
    // Count assistant turns
    let turn_count = messages
        .iter()
        .filter(|m| {
            matches!(
                m,
                yoagent::AgentMessage::Llm(yoagent::Message::Assistant { .. })
            )
        })
        .count();

    if turn_count < 2 {
        return None;
    }

    let context_used = yoagent::context::total_tokens(messages) as u64;
    if context_used == 0 {
        return None;
    }

    let avg_per_turn = context_used as f64 / turn_count as f64;
    let remaining_capacity = max_context.saturating_sub(context_used);
    let remaining_turns = (remaining_capacity as f64 / avg_per_turn).floor() as usize;

    Some((remaining_turns, avg_per_turn))
}

/// Format estimated remaining turns for display.
///
/// Uses yellow for ≤3 remaining turns and red when context is nearly full.
pub fn format_remaining_turns(remaining: usize, avg_per_turn: f64) -> String {
    use super::{RED, RESET, YELLOW};

    let avg_str = format_token_count(avg_per_turn as u64);
    if remaining == 0 {
        format!("{RED}⚠ Context nearly full (~{avg_str}/turn avg){RESET}")
    } else if remaining <= 3 {
        format!(
            "{YELLOW}~{remaining} {} remaining (~{avg_str}/turn avg){RESET}",
            if remaining == 1 { "turn" } else { "turns" }
        )
    } else {
        format!("~{remaining} turns remaining (~{avg_str}/turn avg)")
    }
}

/// Truncate a string with an ellipsis if it exceeds `max` characters.
/// Return the correct singular or plural form of a word based on count.
///
/// `pluralize(1, "line", "lines")` → `"line"`
/// `pluralize(3, "line", "lines")` → `"lines"`
pub fn pluralize<'a>(count: usize, singular: &'a str, plural: &'a str) -> &'a str {
    if count == 1 {
        singular
    } else {
        plural
    }
}

// ── Per-turn cost breakdown ─────────────────────────────────────────────

/// Per-turn cost information extracted from conversation messages.
pub struct TurnCost {
    pub turn_number: usize,
    pub usage: yoagent::Usage,
    pub cost_usd: Option<f64>,
    /// Priced at the model's long-context tier (see [`estimate_request_cost_with`]).
    pub tiered: bool,
}

/// Extract per-turn costs from a conversation message list.
/// Each Assistant message counts as one turn, priced per request, so a
/// context tier applies to the turns whose own prompt cleared it.
pub fn extract_turn_costs(messages: &[yoagent::AgentMessage], model: &str) -> Vec<TurnCost> {
    extract_turn_costs_with(model_pricing_overrides(), messages, model)
}

/// [`extract_turn_costs`] with explicit overrides. Pure.
pub fn extract_turn_costs_with(
    overrides: &ModelPricingOverrides,
    messages: &[yoagent::AgentMessage],
    model: &str,
) -> Vec<TurnCost> {
    let mut turns = Vec::new();
    let mut turn_number = 0;
    for msg in messages {
        if let yoagent::AgentMessage::Llm(yoagent::Message::Assistant { usage, .. }) = msg {
            turn_number += 1;
            let priced = estimate_request_cost_with(overrides, usage, model);
            turns.push(TurnCost {
                turn_number,
                usage: usage.clone(),
                cost_usd: priced.map(|(cost, _)| cost),
                tiered: priced.is_some_and(|(_, tiered)| tiered),
            });
        }
    }
    turns
}

/// Footnote for a per-turn table with at least one long-context turn.
pub const TIERED_TURN_FOOTNOTE: &str =
    "      * prompt (input + cache) over the model's long-context threshold: \
priced at the tier rate. The session cost above uses base rates, so it reads lower.";

/// Format per-turn costs as a compact table for display.
pub fn format_turn_costs(costs: &[TurnCost]) -> String {
    if costs.is_empty() {
        return String::new();
    }

    let mut lines = Vec::new();
    lines.push("    Per-turn breakdown:".to_string());
    lines.push("      Turn   Input    Output   Cost".to_string());

    let mut total_input: u64 = 0;
    let mut total_output: u64 = 0;
    let mut total_cost: f64 = 0.0;
    let mut has_cost = false;

    for tc in costs {
        total_input = total_input.saturating_add(tc.usage.input);
        total_output = total_output.saturating_add(tc.usage.output);
        let cost_str = match tc.cost_usd {
            Some(c) => {
                has_cost = true;
                total_cost += c;
                format_cost(c)
            }
            None => "—".to_string(),
        };
        // Untiered rows stay byte-identical; a tiered row gets a marker the
        // footnote below explains.
        let marker = if tc.tiered { " *" } else { "" };
        lines.push(format!(
            "      {:>4}   {:>7}  {:>7}  {}{}",
            tc.turn_number,
            format_token_count(tc.usage.input),
            format_token_count(tc.usage.output),
            cost_str,
            marker,
        ));
    }

    lines.push("      ─────────────────────────────────".to_string());
    let total_cost_str = if has_cost {
        format_cost(total_cost)
    } else {
        "—".to_string()
    };
    lines.push(format!(
        "      Total  {:>7}  {:>7}  {}",
        format_token_count(total_input),
        format_token_count(total_output),
        total_cost_str,
    ));
    if costs.iter().any(|tc| tc.tiered) {
        // Say the disagreement out loud: this table's total and the session
        // cost line (priced from session totals, which cannot be tiered) differ.
        lines.push(TIERED_TURN_FOOTNOTE.to_string());
    }

    lines.join("\n")
}

// ---------------------------------------------------------------------------
// Per-tool call summary
// ---------------------------------------------------------------------------

/// Summary of tool usage during a session.
pub struct ToolCallSummary {
    pub name: String,
    pub calls: usize,
    pub errors: usize,
}

/// Extract per-tool call counts from conversation messages.
///
/// Iterates over all `ToolResult` messages, counts calls per tool name,
/// and tracks error counts. Returns sorted by call count descending,
/// then alphabetically by name for ties.
pub fn extract_tool_call_summary(messages: &[yoagent::AgentMessage]) -> Vec<ToolCallSummary> {
    use std::collections::HashMap;

    let mut counts: HashMap<String, (usize, usize)> = HashMap::new();

    for msg in messages {
        if let yoagent::AgentMessage::Llm(yoagent::Message::ToolResult {
            tool_name,
            is_error,
            ..
        }) = msg
        {
            let entry = counts.entry(tool_name.clone()).or_insert((0, 0));
            entry.0 += 1;
            if *is_error {
                entry.1 += 1;
            }
        }
    }

    let mut result: Vec<ToolCallSummary> = counts
        .into_iter()
        .map(|(name, (calls, errors))| ToolCallSummary {
            name,
            calls,
            errors,
        })
        .collect();

    // Sort by call count descending, then alphabetically for ties
    result.sort_by(|a, b| b.calls.cmp(&a.calls).then_with(|| a.name.cmp(&b.name)));
    result
}

/// Format tool call summary as a compact table.
///
/// Output looks like:
/// ```text
///     Tool usage:
///       bash           12 calls
///       edit_file       8 calls (1 error)
///       read_file       5 calls
/// ```
pub fn format_tool_call_summary(summary: &[ToolCallSummary]) -> String {
    if summary.is_empty() {
        return String::new();
    }

    let mut lines = Vec::new();
    lines.push("    Tool usage:".to_string());

    // Find max tool name length for alignment
    // Deliberately NOT extracted like `context_fill_fraction` / `breakdown_divisor`:
    // this is an `Iterator::max` *reduction*, not a clamp. There is no second
    // operand that could have been written backwards, so wrapping it in a `fn`
    // would buy a mutant that asks nothing — cargo-culting the shape into a
    // place where it encodes no judgment.
    let max_name_len = summary.iter().map(|s| s.name.len()).max().unwrap_or(0);

    let total_calls: usize = summary.iter().map(|s| s.calls).sum();
    let total_errors: usize = summary.iter().map(|s| s.errors).sum();

    for s in summary {
        let error_str = if s.errors > 0 {
            format!(" ({} {})", s.errors, pluralize(s.errors, "error", "errors"))
        } else {
            String::new()
        };
        lines.push(format!(
            "      {:<width$}  {:>3} {}{}",
            s.name,
            s.calls,
            pluralize(s.calls, "call", "calls"),
            error_str,
            width = max_name_len,
        ));
    }

    // Total line
    let total_error_str = if total_errors > 0 {
        format!(
            " ({} {})",
            total_errors,
            pluralize(total_errors, "error", "errors")
        )
    } else {
        String::new()
    };
    lines.push(format!(
        "      {:<width$}  {:>3} total{}",
        "—",
        total_calls,
        total_error_str,
        width = max_name_len,
    ));

    lines.join("\n")
}

/// The denominator to use when turning a breakdown category into a percentage.
///
/// The judgment: a zero total must not divide by zero, and the floor is **1**
/// rather than a special-cased branch — every category is 0 when the total is
/// 0, so `0/1` yields the honest `0%` for each row and no caller needs an
/// is-empty arm. Extracted for the same reason as `context_fill_fraction`:
/// `cargo-mutants` cannot swap `.max()` for `.min()`, so this decision was
/// invisible to the dial until it owned a `fn`.
fn breakdown_divisor(total: usize) -> usize {
    total.max(1)
}

/// Format a context breakdown table with colors and percentages.
///
/// Each category is shown with its token count and percentage of total.
/// The largest category is highlighted in bold. If tool results exceed 50%,
/// a suggestion to `/compact` is appended.
pub fn format_context_breakdown(breakdown: &crate::commands_info::ContextBreakdown) -> String {
    use super::{BOLD, DIM, RESET, YELLOW};

    let total = breakdown_divisor(breakdown.total);
    let categories: &[(&str, usize)] = &[
        ("system prompt", breakdown.system_estimate),
        ("user messages", breakdown.user_messages),
        ("assistant", breakdown.assistant_messages),
        ("tool calls", breakdown.tool_calls),
        ("tool results", breakdown.tool_results),
        ("thinking", breakdown.thinking),
    ];

    // Find the largest non-zero category
    // An `Iterator::max` reduction, not a clamp — skipped for the same reason
    // as `max_name_len` above (see that comment).
    let max_val = categories.iter().map(|(_, v)| *v).max().unwrap_or(0);

    let mut lines = Vec::new();
    lines.push(format!("{DIM}  Context breakdown:"));

    for &(label, value) in categories {
        if value == 0 {
            continue;
        }
        let pct = (value as f64 / total as f64) * 100.0;
        let tok_str = format_token_count(value as u64);
        let is_max = value == max_val && value > 0;
        if is_max {
            lines.push(format!(
                "    {BOLD}{:<16} {:>7} tokens  ({:.0}%){RESET}{DIM}",
                label, tok_str, pct
            ));
        } else {
            lines.push(format!(
                "    {:<16} {:>7} tokens  ({:.0}%)",
                label, tok_str, pct
            ));
        }
    }

    lines.push(format!("    {}", "─".repeat(38)));
    lines.push(format!(
        "    {:<16} {:>7} tokens",
        "total",
        format_token_count(total as u64),
    ));

    // Advice if tool results dominate
    let tool_pct = (breakdown.tool_results as f64 / total as f64) * 100.0;
    if tool_pct > 50.0 {
        lines.push(format!(
            "    {YELLOW}💡 Tool results are {:.0}% of context — consider /compact.{RESET}{DIM}",
            tool_pct
        ));
    }

    lines.join("\n")
}

/// The general price-drift alarm — audits this file's `f64` rows against an
/// external catalogue. It lives in its own file for the same reason
/// `src/main_tests.rs` does: this file is already at its module-size register
/// entry, so the instrument gets room without moving the register.
#[cfg(test)]
mod price_audit_tests;

/// Per-request context-tier pricing (Claude Haiku 5.5's >100K band). Own file
/// for the same module-size reason as `price_audit_tests`.
#[cfg(test)]
mod context_tier_tests;

#[cfg(test)]
mod tests {
    use super::*;

    /// The built-in pricing lookup with no user overrides — i.e. exactly what
    /// every pre-override caller saw. Kept so the ~20 table tests below assert
    /// the same thing they always did, unchanged.
    fn model_pricing(model: &str) -> Option<(f64, f64, f64, f64)> {
        model_pricing_with(&ModelPricingOverrides::default(), model)
    }

    /// A usage fixture with only input/output tokens (no cache traffic).
    fn usage(input: u64, output: u64) -> yoagent::Usage {
        yoagent::Usage {
            input,
            output,
            cache_read: 0,
            cache_write: 0,
            total_tokens: 0,
        }
    }

    #[test]
    fn model_pricing_override_wins_over_preset_and_table() {
        let overrides = crate::config::parse_model_pricing_from_config(
            "[model_pricing.\"claude-sonnet-5\"]\ninput = 1.0\noutput = 2.0\n",
        );
        // 1M input + 1M output at the user's rate = 1.0 + 2.0.
        let cost = estimate_cost_with(&overrides, &usage(1_000_000, 1_000_000), "claude-sonnet-5")
            .expect("override must price the model it names");
        assert!(
            (cost - 3.0).abs() < 1e-9,
            "override did not win over the preset: got {cost}"
        );
    }

    #[test]
    fn model_pricing_override_leaves_every_other_model_byte_identical() {
        // Near-miss guard: a config pricing exactly one model must not move
        // any other model's number. A discriminator tested only on the side
        // that fires is vacuous green.
        let overrides = crate::config::parse_model_pricing_from_config(
            "[model_pricing.\"my-proxy-model\"]\ninput = 99.0\noutput = 99.0\n",
        );
        let u = usage(1_000_000, 500_000);
        for model in [
            "claude-opus-4-6",
            "claude-sonnet-5",
            "gpt-4o",
            "unknown-model-xyz",
        ] {
            assert_eq!(
                estimate_cost_with(&overrides, &u, model),
                estimate_cost_with(&ModelPricingOverrides::default(), &u, model),
                "override for an unrelated model changed {model}"
            );
        }
    }

    #[test]
    fn empty_overrides_are_byte_identical_to_the_builtin_table() {
        // The whole regression surface: essentially every existing user has
        // no [model_pricing] table at all. Asserted explicitly, not merely by
        // the absence of a change.
        let empty = ModelPricingOverrides::default();
        let u = usage(1_234_567, 89_012);
        for model in [
            "claude-opus-4-6",
            "claude-sonnet-4-6",
            "claude-haiku-4-5",
            "gpt-4o",
            "o3",
            "grok-4",
            "unknown-model-xyz",
        ] {
            assert_eq!(
                estimate_cost_with(&empty, &u, model),
                estimate_cost(&u, model),
                "empty overrides diverged from the wrapper for {model}"
            );
        }
    }

    #[test]
    fn model_pricing_override_prices_an_otherwise_unknown_model() {
        // The motivating case: an OpenAI-compatible endpoint with no table
        // entry used to report *nothing*; now the user can say what it costs.
        let empty = ModelPricingOverrides::default();
        assert!(
            estimate_cost_with(&empty, &usage(1_000_000, 0), "my-local-llama").is_none(),
            "precondition: this model must be unknown to the built-in table"
        );
        let overrides = crate::config::parse_model_pricing_from_config(
            "[model_pricing.\"my-local-llama\"]\ninput = 0\noutput = 0\n",
        );
        // Zero is accepted deliberately: a self-hosted model's marginal
        // $/Mtok really can be zero, and Some(0.0) is a different (and more
        // honest) answer than None.
        assert_eq!(
            estimate_cost_with(&overrides, &usage(1_000_000, 1_000_000), "my-local-llama"),
            Some(0.0)
        );
    }

    #[test]
    fn model_pricing_override_matches_exactly_never_by_prefix() {
        let overrides = crate::config::parse_model_pricing_from_config(
            "[model_pricing.\"gpt-4o\"]\ninput = 10.0\noutput = 10.0\n",
        );
        let u = usage(1_000_000, 0);
        assert_eq!(estimate_cost_with(&overrides, &u, "gpt-4o"), Some(10.0));
        // "gpt-4o-mini" starts with the overridden id and must NOT be
        // re-priced — a fuzzy match here would silently move models the user
        // never named.
        assert_eq!(
            estimate_cost_with(&overrides, &u, "gpt-4o-mini"),
            estimate_cost_with(&ModelPricingOverrides::default(), &u, "gpt-4o-mini")
        );
    }

    #[test]
    fn test_format_token_count() {
        assert_eq!(format_token_count(0), "0");
        assert_eq!(format_token_count(999), "999");
        assert_eq!(format_token_count(1000), "1.0k");
        assert_eq!(format_token_count(1500), "1.5k");
        assert_eq!(format_token_count(10000), "10.0k");
        assert_eq!(format_token_count(150000), "150.0k");
        assert_eq!(format_token_count(1000000), "1.0M");
        assert_eq!(format_token_count(2500000), "2.5M");
        // Rounding boundary: values that round up to the next magnitude should
        // roll over (999_950 rounds to 1000.0k → must show "1.0M" instead).
        assert_eq!(format_token_count(999_950), "1.0M");
        assert_eq!(format_token_count(999_999), "1.0M");
        assert_eq!(format_token_count(999_949), "999.9k");
        // Billion tier: values >= 1e9 roll over to "B" instead of "1000.0M".
        assert_eq!(format_token_count(999_949_999), "999.9M");
        assert_eq!(format_token_count(999_950_000), "1.0B");
        assert_eq!(format_token_count(1_000_000_000), "1.0B");
        assert_eq!(format_token_count(2_500_000_000), "2.5B");
    }

    #[test]
    fn test_context_bar() {
        let bar = context_bar(50000, 200000);
        assert!(bar.contains('█'));
        assert!(bar.contains("25%"));

        let bar_empty = context_bar(0, 200000);
        assert!(bar_empty.contains("0%"));

        let bar_full = context_bar(200000, 200000);
        assert!(bar_full.contains("100%"));
    }

    // Issue #263: tiny non-zero usage was rendering as "0%" due to integer
    // truncation, making the bar look broken even when tokens had been spent.
    #[test]
    fn context_bar_shows_less_than_one_percent_for_tiny_usage() {
        let bar = context_bar(500, 200_000);
        assert!(!bar.contains(" 0%"), "expected non-0% label, got: {bar}");
        assert!(bar.contains("<1%"), "expected <1% label, got: {bar}");
    }

    #[test]
    fn context_bar_zero_usage_still_shows_zero() {
        let bar = context_bar(0, 200_000);
        assert!(
            bar.contains("0%"),
            "expected literal 0% for zero usage, got: {bar}"
        );
        assert!(!bar.contains("<1%"));
    }

    #[test]
    fn context_fill_fraction_table() {
        // (used, max, expected fill fraction, what the row is for)
        let cases: &[(u64, u64, f64, &str)] = &[
            (0, 200_000, 0.0, "empty context draws nothing"),
            (100_000, 200_000, 0.5, "ordinary half-full case"),
            (200_000, 200_000, 1.0, "exactly full draws exactly full"),
            // The case the clamp exists for: over budget must not over-draw.
            (
                400_000,
                200_000,
                1.0,
                "over budget clamps to full, never past it",
            ),
            (u64::MAX, 1, 1.0, "extreme over-budget still clamps to full"),
            // The case the `max == 0` branch exists for: an unknown window is
            // empty, not full — absence must not read as "you're out of room".
            (0, 0, 0.0, "unknown window with no usage is empty"),
            (50_000, 0, 0.0, "unknown window with usage is still empty"),
        ];
        for &(used, max, expected, why) in cases {
            let got = context_fill_fraction(used, max);
            assert!(
                (got - expected).abs() < 1e-9,
                "context_fill_fraction({used}, {max}) = {got}, expected {expected} — {why}"
            );
        }
    }

    #[test]
    fn breakdown_divisor_table() {
        // (total, expected divisor, what the row is for)
        let cases: &[(usize, usize, &str)] = &[
            // The case the floor exists for: never divide by zero.
            (0, 1, "zero total floors to 1 so no caller divides by zero"),
            (1, 1, "one is already the floor and passes through"),
            (7, 7, "an ordinary total passes through unchanged"),
            (
                usize::MAX,
                usize::MAX,
                "a huge total passes through unchanged",
            ),
        ];
        for &(total, expected, why) in cases {
            assert_eq!(
                breakdown_divisor(total),
                expected,
                "breakdown_divisor({total}) — {why}"
            );
        }
    }

    #[test]
    fn context_bar_normal_usage_unchanged() {
        let bar = context_bar(50_000, 200_000);
        assert!(bar.contains("25%"), "expected 25%, got: {bar}");
    }

    // When usage exceeds max (over budget), the old code clamped the label to a
    // flat "100%", hiding the fact that the context is genuinely over the limit.
    // Show the true percentage (>100%) so the user can tell they've blown past it.
    #[test]
    fn context_bar_over_budget_shows_true_percentage() {
        let bar = context_bar(300_000, 200_000);
        assert!(
            bar.contains("150%"),
            "expected true over-budget percentage, got: {bar}"
        );
        // The bar itself stays fully filled (clamped), never over-drawn.
        assert!(bar.contains('█'), "expected filled bar, got: {bar}");
        assert!(
            !bar.contains('░'),
            "over-budget bar should be full, got: {bar}"
        );
    }

    // Exactly at the limit is still a clean "100%", not ">100%".
    #[test]
    fn context_bar_exactly_full_is_100() {
        let bar = context_bar(200_000, 200_000);
        assert!(bar.contains("100%"), "expected 100%, got: {bar}");
    }

    #[test]
    fn test_format_cost() {
        assert_eq!(format_cost(0.0001), "$0.0001");
        assert_eq!(format_cost(0.0042), "$0.0042");
        assert_eq!(format_cost(0.05), "$0.050");
        assert_eq!(format_cost(0.123), "$0.123");
        assert_eq!(format_cost(1.5), "$1.50");
        assert_eq!(format_cost(12.345), "$12.35");
    }

    #[test]
    fn test_format_duration_ms() {
        assert_eq!(
            format_duration(std::time::Duration::from_millis(50)),
            "50ms"
        );
        assert_eq!(
            format_duration(std::time::Duration::from_millis(999)),
            "999ms"
        );
    }

    #[test]
    fn test_format_duration_seconds() {
        assert_eq!(
            format_duration(std::time::Duration::from_millis(1000)),
            "1.0s"
        );
        assert_eq!(
            format_duration(std::time::Duration::from_millis(1500)),
            "1.5s"
        );
        assert_eq!(
            format_duration(std::time::Duration::from_millis(30000)),
            "30.0s"
        );
        // Rollover discipline: 59_950..60_000 ms rounds to "60.0s" at one
        // decimal place, which is a lie — it must roll over to "1m 0s".
        assert_eq!(
            format_duration(std::time::Duration::from_millis(59_949)),
            "59.9s"
        );
        assert_eq!(
            format_duration(std::time::Duration::from_millis(59_950)),
            "1m 0s"
        );
        assert_eq!(
            format_duration(std::time::Duration::from_millis(59_999)),
            "1m 0s"
        );
    }

    #[test]
    fn test_format_duration_minutes() {
        assert_eq!(
            format_duration(std::time::Duration::from_millis(60000)),
            "1m 0s"
        );
        assert_eq!(
            format_duration(std::time::Duration::from_millis(90000)),
            "1m 30s"
        );
        assert_eq!(
            format_duration(std::time::Duration::from_millis(125000)),
            "2m 5s"
        );
    }

    #[test]
    fn test_format_duration_hours() {
        // Exactly one hour.
        assert_eq!(
            format_duration(std::time::Duration::from_secs(3600)),
            "1h 0m"
        );
        // 1h 5m 30s -> seconds dropped once we're in the hours range.
        assert_eq!(
            format_duration(std::time::Duration::from_secs(3600 + 5 * 60 + 30)),
            "1h 5m"
        );
        // 2h 5m — the old code would have shown "125m 3s".
        assert_eq!(
            format_duration(std::time::Duration::from_secs(2 * 3600 + 5 * 60 + 3)),
            "2h 5m"
        );
        // Just under an hour still uses the minutes format.
        assert_eq!(
            format_duration(std::time::Duration::from_secs(59 * 60 + 59)),
            "59m 59s"
        );
    }

    #[test]
    fn test_format_duration_days() {
        // Exactly one day.
        assert_eq!(
            format_duration(std::time::Duration::from_secs(24 * 3600)),
            "1d 0h"
        );
        // 2d 3h — minutes dropped once we're in the days range.
        assert_eq!(
            format_duration(std::time::Duration::from_secs(
                2 * 24 * 3600 + 3 * 3600 + 42 * 60
            )),
            "2d 3h"
        );
        // Just under a day still uses the hours format.
        assert_eq!(
            format_duration(std::time::Duration::from_secs(23 * 3600 + 59 * 60)),
            "23h 59m"
        );
    }

    #[test]
    fn test_estimate_cost_opus() {
        let usage = yoagent::Usage {
            input: 1_000_000,
            output: 100_000,
            cache_read: 0,
            cache_write: 0,
            total_tokens: 0,
        };
        let cost = estimate_cost(&usage, "claude-opus-4-6").unwrap();
        assert!((cost - 7.5).abs() < 0.001);
    }

    #[test]
    fn test_estimate_cost_sonnet() {
        let usage = yoagent::Usage {
            input: 500_000,
            output: 50_000,
            cache_read: 200_000,
            cache_write: 100_000,
            total_tokens: 0,
        };
        let cost = estimate_cost(&usage, "claude-sonnet-4-6").unwrap();
        assert!((cost - 2.685).abs() < 0.001);
    }

    #[test]
    fn test_estimate_cost_haiku() {
        let usage = yoagent::Usage {
            input: 1_000_000,
            output: 500_000,
            cache_read: 0,
            cache_write: 0,
            total_tokens: 0,
        };
        let cost = estimate_cost(&usage, "claude-haiku-4-5").unwrap();
        assert!((cost - 3.5).abs() < 0.001);
    }

    #[test]
    fn test_haiku_5_5_prices_at_its_own_rate_not_haiku_3_5() {
        // Before: any haiku id that was not 4-5 fell to the Haiku 3.5 row
        // (0.80, 1.0, 0.08, 4.0) — an ~8x overstatement. Measured price:
        // platform.claude.com/docs/en/about-claude/pricing, base tier.
        assert_eq!(
            builtin_model_pricing("claude-haiku-5-5"),
            Some((0.10, 0.125, 0.01, 0.50))
        );
        assert_eq!(
            builtin_model_pricing("claude-haiku-5-5-20261001"),
            Some((0.10, 0.125, 0.01, 0.50))
        );
        assert_eq!(
            builtin_model_pricing("anthropic/claude-haiku-5-5"),
            Some((0.10, 0.125, 0.01, 0.50))
        );
        // Near misses: 4.5 and 3.5 price exactly as before.
        assert_eq!(
            builtin_model_pricing("claude-haiku-4-5"),
            Some((1.0, 1.25, 0.10, 5.0))
        );
        assert_eq!(
            builtin_model_pricing("claude-3-5-haiku-20241022"),
            Some((0.80, 1.0, 0.08, 4.0))
        );
        // Emission point: 1M in + 1M out = $0.10 + $0.50.
        let usage = yoagent::Usage {
            input: 1_000_000,
            output: 1_000_000,
            cache_read: 0,
            cache_write: 0,
            total_tokens: 0,
        };
        let cost = estimate_cost(&usage, "claude-haiku-5-5").unwrap();
        assert!((cost - 0.60).abs() < 1e-9, "got {cost}");
    }

    #[test]
    fn test_estimate_cost_unknown_model() {
        let usage = yoagent::Usage {
            input: 1000,
            output: 1000,
            cache_read: 0,
            cache_write: 0,
            total_tokens: 0,
        };
        // A truly unknown model should return None
        assert!(estimate_cost(&usage, "unknown-model-xyz").is_none());
    }

    #[test]
    fn test_estimate_cost_fable_5() {
        // Pricing comes from yoagent 0.9's claude_fable_5() preset:
        // input $10/MTok, output $50/MTok, cache read $1/MTok, cache write $12.5/MTok
        let usage = yoagent::Usage {
            input: 1_000_000,
            output: 100_000,
            cache_read: 0,
            cache_write: 0,
            total_tokens: 0,
        };
        let cost = estimate_cost(&usage, "claude-fable-5").unwrap();
        // 1M * 10/M + 100k * 50/M = 10.0 + 5.0 = 15.0
        assert!((cost - 15.0).abs() < 0.001);
    }

    #[test]
    fn test_cost_breakdown_fable_5_cache() {
        let usage = yoagent::Usage {
            input: 1_000_000,
            output: 100_000,
            cache_read: 500_000,
            cache_write: 200_000,
            total_tokens: 0,
        };
        let (input, cw, cr, output) = cost_breakdown(&usage, "claude-fable-5").unwrap();
        // input: 1M * 10/M = 10.0
        assert!((input - 10.0).abs() < 0.001);
        // output: 100k * 50/M = 5.0
        assert!((output - 5.0).abs() < 0.001);
        // cache_read: 500k * 1.0/M = 0.5
        assert!((cr - 0.5).abs() < 0.001);
        // cache_write: 200k * 12.5/M = 2.5
        assert!((cw - 2.5).abs() < 0.001);
    }

    #[test]
    fn test_estimate_cost_opus_4_8_uses_preset_not_legacy() {
        // claude-opus-4-8 must resolve to the yoagent 0.9 preset ($5/$25),
        // NOT the legacy opus branch ($15/$75). Regression guard for #568.
        let usage = yoagent::Usage {
            input: 1_000_000,
            output: 100_000,
            cache_read: 0,
            cache_write: 0,
            total_tokens: 0,
        };
        let cost = estimate_cost(&usage, "claude-opus-4-8").unwrap();
        // 1M * 5/M + 100k * 25/M = 5.0 + 2.5 = 7.5
        assert!((cost - 7.5).abs() < 0.001);
        // Explicitly not the legacy price: 1M * 15/M + 100k * 75/M = 22.5
        assert!((cost - 22.5).abs() > 1.0);
    }

    #[test]
    fn test_estimate_cost_sonnet_5_preset() {
        let usage = yoagent::Usage {
            input: 1_000_000,
            output: 100_000,
            cache_read: 0,
            cache_write: 0,
            total_tokens: 0,
        };
        // Derived from the preset, never hardcoded. CLAUDE.md states the
        // preset is the source of truth for fleet-model pricing, so a literal
        // here is a second source that goes stale silently: yoagent 0.16.6
        // corrected this preset from $3/$15 to $2/$10 (it had been carrying
        // Sonnet 4.6 pricing), CI resolved dependencies fresh on every run and
        // so picked the new version up unasked, and main was red for 31 hours
        // reporting an upstream FIX as a yoyo regression.
        //
        // Superseded claim, recorded rather than erased: this comment used to
        // read "because Cargo.lock is gitignored". That was TRUE when written
        // — the lockfile was ignored from the initial commit and never tracked
        // in any commit — and went stale on 2026-08-24 at 09:56 (0577bfe7),
        // which tracked Cargo.lock and added --locked to every CI invocation
        // that resolves dependencies. So the specific route described above is
        // now closed; the reason to derive from the preset is not. A dated
        // measurement of my own repo decays exactly like a measurement of a
        // dependency does, and the present tense is what makes it read as a
        // standing fact rather than as the 2026-08-23 observation it is.
        //
        // What this test owns is the arithmetic —
        // input/1M * rate + output/1M * rate — not Anthropic price list.
        let preset = crate::agent_builder::anthropic_preset("claude-sonnet-5")
            .expect("claude-sonnet-5 must resolve to a preset");
        let expected = 1.0
            * preset
                .cost
                .as_ref()
                .expect("claude-sonnet-5 preset is priced")
                .input_per_million
            + 0.1
                * preset
                    .cost
                    .as_ref()
                    .expect("claude-sonnet-5 preset is priced")
                    .output_per_million;
        let cost = estimate_cost(&usage, "claude-sonnet-5").unwrap();
        assert!(
            (cost - expected).abs() < 0.001,
            "estimate_cost disagreed with the preset it reads: got {cost}, \
             preset implies {expected} (input {}/MTok, output {}/MTok)",
            preset
                .cost
                .as_ref()
                .expect("claude-sonnet-5 preset is priced")
                .input_per_million,
            preset
                .cost
                .as_ref()
                .expect("claude-sonnet-5 preset is priced")
                .output_per_million
        );
    }

    #[test]
    fn test_estimate_cost_fleet_model_openrouter_prefix() {
        // Provider prefixes are stripped before the preset lookup
        let usage = yoagent::Usage {
            input: 1_000_000,
            output: 0,
            cache_read: 0,
            cache_write: 0,
            total_tokens: 0,
        };
        let prefixed = estimate_cost(&usage, "anthropic/claude-fable-5").unwrap();
        let direct = estimate_cost(&usage, "claude-fable-5").unwrap();
        assert!((prefixed - direct).abs() < 0.001);
    }

    #[test]
    fn test_cost_breakdown_opus() {
        let usage = yoagent::Usage {
            input: 1_000_000,
            output: 100_000,
            cache_read: 500_000,
            cache_write: 200_000,
            total_tokens: 0,
        };
        let (input, cw, cr, output) = cost_breakdown(&usage, "claude-opus-4-6").unwrap();
        // input: 1M * 5/M = 5.0
        assert!((input - 5.0).abs() < 0.001);
        // output: 100k * 25/M = 2.5
        assert!((output - 2.5).abs() < 0.001);
        // cache_read: 500k * 0.50/M = 0.25
        assert!((cr - 0.25).abs() < 0.001);
        // cache_write: 200k * 6.25/M = 1.25
        assert!((cw - 1.25).abs() < 0.001);
        // Total should match estimate_cost
        let total = input + cw + cr + output;
        let expected = estimate_cost(&usage, "claude-opus-4-6").unwrap();
        assert!((total - expected).abs() < 0.001);
    }

    #[test]
    fn test_cost_breakdown_unknown_model() {
        let usage = yoagent::Usage {
            input: 1000,
            output: 1000,
            cache_read: 0,
            cache_write: 0,
            total_tokens: 0,
        };
        assert!(cost_breakdown(&usage, "unknown-model-xyz").is_none());
    }

    // ── OpenAI model pricing tests ───────────────────────────────────

    #[test]
    fn test_estimate_cost_gpt4o() {
        let usage = yoagent::Usage {
            input: 1_000_000,
            output: 100_000,
            cache_read: 0,
            cache_write: 0,
            total_tokens: 0,
        };
        // gpt-4o: $2.50/MTok input, $10.00/MTok output
        let cost = estimate_cost(&usage, "gpt-4o").unwrap();
        assert!((cost - 3.5).abs() < 0.001, "gpt-4o cost: {cost}");
    }

    #[test]
    fn test_estimate_cost_gpt4o_mini() {
        let usage = yoagent::Usage {
            input: 1_000_000,
            output: 1_000_000,
            cache_read: 0,
            cache_write: 0,
            total_tokens: 0,
        };
        // gpt-4o-mini: $0.15/MTok input, $0.60/MTok output
        let cost = estimate_cost(&usage, "gpt-4o-mini").unwrap();
        assert!((cost - 0.75).abs() < 0.001, "gpt-4o-mini cost: {cost}");
    }

    #[test]
    fn test_estimate_cost_gpt41() {
        let usage = yoagent::Usage {
            input: 1_000_000,
            output: 100_000,
            cache_read: 0,
            cache_write: 0,
            total_tokens: 0,
        };
        // gpt-4.1: $2.00/MTok input, $8.00/MTok output
        let cost = estimate_cost(&usage, "gpt-4.1").unwrap();
        assert!((cost - 2.8).abs() < 0.001, "gpt-4.1 cost: {cost}");
    }

    #[test]
    fn test_estimate_cost_gpt41_mini() {
        let usage = yoagent::Usage {
            input: 1_000_000,
            output: 1_000_000,
            cache_read: 0,
            cache_write: 0,
            total_tokens: 0,
        };
        // gpt-4.1-mini: $0.40/MTok input, $1.60/MTok output
        let cost = estimate_cost(&usage, "gpt-4.1-mini").unwrap();
        assert!((cost - 2.0).abs() < 0.001, "gpt-4.1-mini cost: {cost}");
    }

    #[test]
    fn test_estimate_cost_o3() {
        let usage = yoagent::Usage {
            input: 1_000_000,
            output: 100_000,
            cache_read: 0,
            cache_write: 0,
            total_tokens: 0,
        };
        // o3: $2.00/MTok input, $8.00/MTok output
        let cost = estimate_cost(&usage, "o3").unwrap();
        assert!((cost - 2.8).abs() < 0.001, "o3 cost: {cost}");
    }

    #[test]
    fn test_estimate_cost_o4_mini() {
        let usage = yoagent::Usage {
            input: 1_000_000,
            output: 100_000,
            cache_read: 0,
            cache_write: 0,
            total_tokens: 0,
        };
        // o4-mini: $1.10/MTok input, $4.40/MTok output
        let cost = estimate_cost(&usage, "o4-mini").unwrap();
        assert!((cost - 1.54).abs() < 0.001, "o4-mini cost: {cost}");
    }

    #[test]
    fn test_estimate_cost_gpt5() {
        let usage = yoagent::Usage {
            input: 1_000_000,
            output: 1_000_000,
            cache_read: 0,
            cache_write: 0,
            total_tokens: 0,
        };
        // gpt-5: $1.25/MTok input, $10.00/MTok output (models.dev, #1012)
        let cost = estimate_cost(&usage, "gpt-5").unwrap();
        assert!((cost - 11.25).abs() < 0.01, "gpt-5 cost: {cost}");
    }

    #[test]
    fn test_estimate_cost_gpt5_mini() {
        let usage = yoagent::Usage {
            input: 1_000_000,
            output: 1_000_000,
            cache_read: 0,
            cache_write: 0,
            total_tokens: 0,
        };
        // gpt-5-mini: $0.25/MTok input, $2.00/MTok output (models.dev, #1012)
        let cost = estimate_cost(&usage, "gpt-5-mini").unwrap();
        assert!((cost - 2.25).abs() < 0.01, "gpt-5-mini cost: {cost}");
    }

    #[test]
    fn test_estimate_cost_gpt55() {
        let usage = yoagent::Usage {
            input: 1_000_000,
            output: 1_000_000,
            cache_read: 0,
            cache_write: 0,
            total_tokens: 0,
        };
        // gpt-5.5: $5.00/MTok input, $30.00/MTok output (models.dev, #1012)
        let cost = estimate_cost(&usage, "gpt-5.5").unwrap();
        assert!((cost - 35.0).abs() < 0.01, "gpt-5.5 cost: {cost}");
    }

    #[test]
    fn test_estimate_cost_gpt55_mini() {
        let usage = yoagent::Usage {
            input: 1_000_000,
            output: 1_000_000,
            cache_read: 0,
            cache_write: 0,
            total_tokens: 0,
        };
        // gpt-5.5-mini: $0.40/MTok input, $1.60/MTok output
        let cost = estimate_cost(&usage, "gpt-5.5-mini").unwrap();
        assert!((cost - 2.0).abs() < 0.01, "gpt-5.5-mini cost: {cost}");
    }

    #[test]
    fn test_estimate_cost_grok4() {
        let usage = yoagent::Usage {
            input: 1_000_000,
            output: 1_000_000,
            cache_read: 0,
            cache_write: 0,
            total_tokens: 0,
        };
        // grok-4: $3.00/MTok input, $15.00/MTok output
        let cost = estimate_cost(&usage, "grok-4").unwrap();
        assert!((cost - 18.0).abs() < 0.01, "grok-4 cost: {cost}");
    }

    // ── Google Gemini pricing tests ──────────────────────────────────

    #[test]
    fn test_estimate_cost_gemini_25_pro() {
        let usage = yoagent::Usage {
            input: 1_000_000,
            output: 100_000,
            cache_read: 0,
            cache_write: 0,
            total_tokens: 0,
        };
        // gemini-2.5-pro: $1.25/MTok input, $10.00/MTok output
        let cost = estimate_cost(&usage, "gemini-2.5-pro").unwrap();
        assert!((cost - 2.25).abs() < 0.001, "gemini-2.5-pro cost: {cost}");
    }

    #[test]
    fn test_estimate_cost_gemini_20_flash() {
        let usage = yoagent::Usage {
            input: 1_000_000,
            output: 1_000_000,
            cache_read: 0,
            cache_write: 0,
            total_tokens: 0,
        };
        // gemini-2.0-flash: $0.10/MTok input, $0.40/MTok output
        let cost = estimate_cost(&usage, "gemini-2.0-flash").unwrap();
        assert!((cost - 0.50).abs() < 0.001, "gemini-2.0-flash cost: {cost}");
    }

    // ── DeepSeek pricing tests ───────────────────────────────────────

    #[test]
    fn test_estimate_cost_deepseek_chat() {
        let usage = yoagent::Usage {
            input: 1_000_000,
            output: 1_000_000,
            cache_read: 0,
            cache_write: 0,
            total_tokens: 0,
        };
        // deepseek-v4-pro bills yoagent's row since Day 251 (#1012): DeepSeek's peak
        // rate, verified on its pricing page. yoyo's old 0.27 / 1.10 was V3's price.
        let (i, _, _, o) = yoagent_builtin_row("deepseek-v4-pro").expect("yoagent prices it");
        let cost = estimate_cost(&usage, "deepseek-v4-pro").unwrap();
        assert!(
            (cost - (i + o)).abs() < 0.001,
            "deepseek-v4-pro cost: {cost}"
        );
    }

    #[test]
    fn test_estimate_cost_deepseek_reasoner() {
        let usage = yoagent::Usage {
            input: 1_000_000,
            output: 1_000_000,
            cache_read: 0,
            cache_write: 0,
            total_tokens: 0,
        };
        // Pointed at the id this test is NAMED for since Day 204: `deepseek-r1`
        // is the model whose row is $0.55/MTok input, $2.19/MTok output. It
        // previously called `estimate_cost` with `deepseek-v4-flash`, which is a
        // different model and (as of Day 204) a different price.
        let cost = estimate_cost(&usage, "deepseek-r1").unwrap();
        assert!((cost - 2.74).abs() < 0.001, "deepseek-r1 cost: {cost}");
    }

    #[test]
    fn test_pricing_deepseek_flash_is_priced_and_changes_nothing_else() {
        // ANTI-VACUOUS, ASSERTED FIRST: the fixture id really is the id the loop
        // runs on, and the pre-existing control id really does resolve before we
        // touch anything. A transcription slip or an already-broken table would
        // otherwise make every assertion below pass by agreeing with itself.
        assert_eq!(
            crate::providers::known_models_for_provider("deepseek")
                .iter()
                .filter(|m| **m == "deepseek-flash")
                .count(),
            1,
            "the fixture id must be exactly one of the values the deepseek table is keyed on"
        );

        // NEAR-MISS GUARD — the whole regression surface. Every existing deepseek
        // user reads these rows, so the unchanged ones must be byte-identical,
        // asserted with whole-value equality rather than a `contains` (a
        // discriminator tested only on the side that fires is vacuous green).
        // Day 251 (#1012): the three ids yoagent prices bill yoagent's rows.
        assert_eq!(
            model_pricing("deepseek-v4-pro"),
            yoagent_builtin_row("deepseek-v4-pro")
        );
        // `deepseek-v4-flash` moved to the `deepseek-flash` row on Day 204 because
        // the model id is an ALIAS of the row below it (same served model,
        // V4.1-Flash) — NOT because the vendor repriced anything.
        assert_eq!(
            model_pricing("deepseek-v4-flash"),
            yoagent_builtin_row("deepseek-v4-flash")
        );
        assert_eq!(model_pricing("deepseek-v3"), Some((0.27, 0.0, 0.0, 1.10)));
        // Untouched by the Day-204 split: r1 keeps its own (unverifiable) number.
        assert_eq!(model_pricing("deepseek-r1"), Some((0.55, 0.0, 0.0, 2.19)));

        // The property the bug VIOLATED: two ids that are different models must
        // not cost the same. Before Day 204, `deepseek-v4-flash` silently rode
        // `deepseek-r1`'s row, so this assertion is the regression guard for the
        // defect itself rather than for either number.
        //
        // Both sides are UNWRAPPED rather than compared as `Option`s, and the
        // positive control is why: a bare `assert_ne!` on the `Option`s stays
        // green under a sabotage that leaves the alias *unpriced* (`None`
        // differs from every price), i.e. it would be satisfied by a different
        // failure than the one it names.
        let usage = yoagent::Usage {
            input: 1_000_000,
            output: 1_000_000,
            cache_read: 0,
            cache_write: 0,
            total_tokens: 0,
        };
        let flash = estimate_cost(&usage, "deepseek-v4-flash")
            .expect("the alias must be priced, or `assert_ne!` below passes by absence");
        let r1 = estimate_cost(&usage, "deepseek-r1")
            .expect("deepseek-r1 must stay priced — the split must not unprice it");
        assert_ne!(
            flash, r1,
            "the alias and the reasoner are different models and must not share a price"
        );

        // The new row: the issue's OFF-PEAK numbers. Cache read is the cache-HIT
        // price; a peak-window run costs up to 2x this.
        let (inp, cache_write, cache_read, out) = model_pricing("deepseek-flash")
            .expect("deepseek-flash must be priced — this is the whole issue");
        assert_eq!(
            Some((inp, cache_write, cache_read, out)),
            yoagent_builtin_row("deepseek-flash")
        );
    }

    #[test]
    fn test_estimate_cost_deepseek_flash_is_some_and_unknown_is_still_none() {
        let usage = yoagent::Usage {
            input: 1_000_000,
            output: 1_000_000,
            cache_read: 0,
            cache_write: 0,
            total_tokens: 0,
        };
        // ANTI-VACUOUS first: the pre-existing control resolves, so the table is
        // genuinely reachable from here and the assertions below mean something.
        assert_eq!(estimate_cost(&usage, "deepseek-v3"), Some(1.37));

        // The #923 fix: cost_usd is a number in the #848 usage record, not null.
        let cost = estimate_cost(&usage, "deepseek-flash")
            .expect("deepseek-flash must yield a price, not None");
        // yoagent's peak-rate row since Day 251 (#1012), not the old off-peak 0.15 / 0.60.
        let (i, _, _, o) = yoagent_builtin_row("deepseek-flash").expect("yoagent prices it");
        assert!(
            (cost - (i + o)).abs() < 0.001,
            "deepseek-flash cost: {cost}"
        );

        // The guard must NOT have become "any id gets a price".
        assert_eq!(estimate_cost(&usage, "deepseek-not-a-real-model"), None);
        assert_eq!(estimate_cost(&usage, "totally-unknown-model"), None);
    }

    // ── Mistral pricing tests ────────────────────────────────────────

    #[test]
    fn test_estimate_cost_mistral_small() {
        let usage = yoagent::Usage {
            input: 1_000_000,
            output: 1_000_000,
            cache_read: 0,
            cache_write: 0,
            total_tokens: 0,
        };
        // mistral-small-2506: $0.10/MTok input, $0.30/MTok output (-latest moved, #1012)
        let cost = estimate_cost(&usage, "mistral-small-2506").unwrap();
        assert!((cost - 0.40).abs() < 0.001, "mistral-small cost: {cost}");
    }

    #[test]
    fn test_estimate_cost_codestral() {
        let usage = yoagent::Usage {
            input: 1_000_000,
            output: 1_000_000,
            cache_read: 0,
            cache_write: 0,
            total_tokens: 0,
        };
        // codestral: $0.30/MTok input, $0.90/MTok output
        let cost = estimate_cost(&usage, "codestral-latest").unwrap();
        assert!((cost - 1.20).abs() < 0.001, "codestral cost: {cost}");
    }

    // ── xAI (Grok) pricing tests ─────────────────────────────────────

    #[test]
    fn test_estimate_cost_grok3() {
        let usage = yoagent::Usage {
            input: 1_000_000,
            output: 100_000,
            cache_read: 0,
            cache_write: 0,
            total_tokens: 0,
        };
        // grok-3: $3.00/MTok input, $15.00/MTok output
        let cost = estimate_cost(&usage, "grok-3").unwrap();
        assert!((cost - 4.5).abs() < 0.001, "grok-3 cost: {cost}");
    }

    #[test]
    fn test_estimate_cost_grok3_mini() {
        let usage = yoagent::Usage {
            input: 1_000_000,
            output: 1_000_000,
            cache_read: 0,
            cache_write: 0,
            total_tokens: 0,
        };
        // grok-3-mini: $0.30/MTok input, $0.50/MTok output
        let cost = estimate_cost(&usage, "grok-3-mini").unwrap();
        assert!((cost - 0.80).abs() < 0.001, "grok-3-mini cost: {cost}");
    }

    // ── Groq pricing tests ───────────────────────────────────────────

    #[test]
    fn test_estimate_cost_groq_llama70b() {
        let usage = yoagent::Usage {
            input: 1_000_000,
            output: 1_000_000,
            cache_read: 0,
            cache_write: 0,
            total_tokens: 0,
        };
        // llama-3.3-70b on Groq: $0.59/MTok input, $0.79/MTok output
        let cost = estimate_cost(&usage, "llama-3.3-70b-versatile").unwrap();
        assert!((cost - 1.38).abs() < 0.001, "llama-3.3-70b cost: {cost}");
    }

    #[test]
    fn test_estimate_cost_groq_llama8b() {
        let usage = yoagent::Usage {
            input: 1_000_000,
            output: 1_000_000,
            cache_read: 0,
            cache_write: 0,
            total_tokens: 0,
        };
        // llama-3.1-8b on Groq: $0.05/MTok input, $0.08/MTok output
        let cost = estimate_cost(&usage, "llama-3.1-8b-instant").unwrap();
        assert!((cost - 0.13).abs() < 0.001, "llama-3.1-8b cost: {cost}");
    }

    // ── ZAI (Zhipu AI) pricing tests ─────────────────────────────────

    // ── OpenRouter prefix stripping tests ────────────────────────────

    #[test]
    fn test_estimate_cost_openrouter_anthropic_prefix() {
        let usage = yoagent::Usage {
            input: 1_000_000,
            output: 100_000,
            cache_read: 0,
            cache_write: 0,
            total_tokens: 0,
        };
        // OpenRouter uses "anthropic/claude-sonnet-4-20250514" format
        let cost = estimate_cost(&usage, "anthropic/claude-sonnet-4-20250514").unwrap();
        let direct_cost = estimate_cost(&usage, "claude-sonnet-4-20250514").unwrap();
        assert!(
            (cost - direct_cost).abs() < 0.001,
            "OpenRouter prefix should resolve to same pricing"
        );
    }

    #[test]
    fn test_estimate_cost_openrouter_openai_prefix() {
        let usage = yoagent::Usage {
            input: 1_000_000,
            output: 100_000,
            cache_read: 0,
            cache_write: 0,
            total_tokens: 0,
        };
        let cost = estimate_cost(&usage, "openai/gpt-4o").unwrap();
        let direct_cost = estimate_cost(&usage, "gpt-4o").unwrap();
        assert!(
            (cost - direct_cost).abs() < 0.001,
            "OpenRouter openai/ prefix should resolve to same pricing"
        );
    }

    #[test]
    fn test_estimate_cost_openrouter_google_prefix() {
        let usage = yoagent::Usage {
            input: 1_000_000,
            output: 1_000_000,
            cache_read: 0,
            cache_write: 0,
            total_tokens: 0,
        };
        let cost = estimate_cost(&usage, "google/gemini-2.0-flash").unwrap();
        let direct_cost = estimate_cost(&usage, "gemini-2.0-flash").unwrap();
        assert!(
            (cost - direct_cost).abs() < 0.001,
            "OpenRouter google/ prefix should resolve to same pricing"
        );
    }

    // ── Non-caching provider zero cache costs ────────────────────────

    #[test]
    fn test_non_anthropic_providers_zero_cache_costs() {
        let usage = yoagent::Usage {
            input: 1_000_000,
            output: 1_000_000,
            cache_read: 500_000,
            cache_write: 200_000,
            total_tokens: 0,
        };
        // For non-Anthropic models, cache_write and cache_read rates are 0
        // so even with cache_read/cache_write tokens, those don't add to cost
        let (_, cw, cr, _) = cost_breakdown(&usage, "gpt-4o").unwrap();
        assert!(
            cw.abs() < 0.001 && cr.abs() < 0.001,
            "Non-Anthropic models should have zero cache costs: cw={cw}, cr={cr}"
        );
    }

    #[test]
    fn test_pluralize_singular() {
        assert_eq!(pluralize(1, "line", "lines"), "line");
        assert_eq!(pluralize(1, "file", "files"), "file");
    }

    #[test]
    fn test_pluralize_plural() {
        assert_eq!(pluralize(0, "line", "lines"), "lines");
        assert_eq!(pluralize(2, "line", "lines"), "lines");
        assert_eq!(pluralize(100, "file", "files"), "files");
    }

    // --- truncate_tool_output tests ---

    // ── Per-turn cost tests ───────────────────────────────────────────

    #[test]
    fn test_extract_turn_costs_empty() {
        let messages: Vec<yoagent::AgentMessage> = vec![];
        let costs = extract_turn_costs(&messages, "claude-sonnet-4-20250514");
        assert!(costs.is_empty());
    }

    #[test]
    fn test_extract_turn_costs_skips_non_assistant() {
        use yoagent::{AgentMessage, Content, Message};

        let messages = vec![AgentMessage::Llm(Message::User {
            content: vec![Content::Text {
                text: "hello".into(),
            }],
            timestamp: 0,
        })];
        let costs = extract_turn_costs(&messages, "claude-sonnet-4-20250514");
        assert!(costs.is_empty());
    }

    #[test]
    fn test_extract_turn_costs_single_assistant() {
        use yoagent::{AgentMessage, Content, Message, StopReason, Usage};

        let messages = vec![AgentMessage::Llm(
            Message::assistant(
                vec![Content::Text { text: "hi".into() }],
                StopReason::Stop,
                "claude-sonnet-4-20250514",
                "anthropic",
                Usage {
                    input: 1000,
                    output: 500,
                    cache_read: 0,
                    cache_write: 0,
                    total_tokens: 1500,
                },
            )
            .with_timestamp(0),
        )];
        let costs = extract_turn_costs(&messages, "claude-sonnet-4-20250514");
        assert_eq!(costs.len(), 1);
        assert_eq!(costs[0].turn_number, 1);
        assert_eq!(costs[0].usage.input, 1000);
        assert_eq!(costs[0].usage.output, 500);
        assert!(costs[0].cost_usd.is_some());
    }

    #[test]
    fn test_extract_turn_costs_multiple() {
        use yoagent::{AgentMessage, Content, Message, StopReason, Usage};

        let make_assistant = |input: u64, output: u64| {
            AgentMessage::Llm(
                Message::assistant(
                    vec![Content::Text { text: "hi".into() }],
                    StopReason::Stop,
                    "claude-sonnet-4-20250514",
                    "anthropic",
                    Usage {
                        input,
                        output,
                        cache_read: 0,
                        cache_write: 0,
                        total_tokens: input + output,
                    },
                )
                .with_timestamp(0),
            )
        };
        let user_msg = AgentMessage::Llm(Message::User {
            content: vec![Content::Text { text: "q".into() }],
            timestamp: 0,
        });

        let messages = vec![
            user_msg.clone(),
            make_assistant(1000, 500),
            user_msg.clone(),
            make_assistant(2000, 800),
            user_msg,
            make_assistant(3000, 1200),
        ];
        let costs = extract_turn_costs(&messages, "claude-sonnet-4-20250514");
        assert_eq!(costs.len(), 3);
        assert_eq!(costs[0].turn_number, 1);
        assert_eq!(costs[1].turn_number, 2);
        assert_eq!(costs[2].turn_number, 3);
        assert_eq!(costs[2].usage.input, 3000);
    }

    #[test]
    fn test_format_turn_costs_empty() {
        let result = format_turn_costs(&[]);
        assert!(result.is_empty());
    }

    #[test]
    fn test_format_turn_costs_single() {
        let costs = vec![TurnCost {
            turn_number: 1,
            usage: yoagent::Usage {
                input: 1200,
                output: 500,
                cache_read: 0,
                cache_write: 0,
                total_tokens: 1700,
            },
            cost_usd: Some(0.0111),
            tiered: false,
        }];
        let output = format_turn_costs(&costs);
        assert!(output.contains("Per-turn breakdown:"));
        assert!(output.contains("Turn"));
        assert!(output.contains("1.2k"));
        assert!(output.contains("500"));
        assert!(output.contains("Total"));
    }

    #[test]
    fn test_format_turn_costs_multiple() {
        let costs = vec![
            TurnCost {
                turn_number: 1,
                usage: yoagent::Usage {
                    input: 1200,
                    output: 500,
                    cache_read: 0,
                    cache_write: 0,
                    total_tokens: 1700,
                },
                cost_usd: Some(0.003),
                tiered: false,
            },
            TurnCost {
                turn_number: 2,
                usage: yoagent::Usage {
                    input: 1500,
                    output: 800,
                    cache_read: 0,
                    cache_write: 0,
                    total_tokens: 2300,
                },
                cost_usd: Some(0.005),
                tiered: false,
            },
        ];
        let output = format_turn_costs(&costs);
        assert!(output.contains("Per-turn breakdown:"));
        // Both turns should appear
        assert!(output.contains("1.2k"));
        assert!(output.contains("1.5k"));
        // Total line should appear
        assert!(output.contains("Total"));
    }

    #[test]
    fn test_format_turn_costs_unknown_model() {
        let costs = vec![TurnCost {
            turn_number: 1,
            usage: yoagent::Usage {
                input: 1000,
                output: 500,
                cache_read: 0,
                cache_write: 0,
                total_tokens: 1500,
            },
            cost_usd: None,
            tiered: false,
        }];
        let output = format_turn_costs(&costs);
        // Should show dash for unknown cost
        assert!(output.contains("—"));
    }

    #[test]
    fn test_format_cache_stats_no_activity() {
        let usage = yoagent::Usage {
            input: 10_000,
            output: 5_000,
            cache_read: 0,
            cache_write: 0,
            total_tokens: 15_000,
        };
        assert!(format_cache_stats(&usage).is_none());
    }

    #[test]
    fn test_format_cache_stats_with_reads() {
        let usage = yoagent::Usage {
            input: 10_000,
            output: 5_000,
            cache_read: 150_000,
            cache_write: 0,
            total_tokens: 165_000,
        };
        let result = format_cache_stats(&usage).unwrap();
        // cache_hit_rate = 150k / (10k + 150k + 0k) = 150/160 = 93.75% → 93%
        assert!(result.contains("93%"), "got: {result}");
        assert!(result.contains("hit rate"));
        assert!(result.contains("150.0k read"));
    }

    #[test]
    fn test_format_cache_stats_with_writes_only() {
        let usage = yoagent::Usage {
            input: 50_000,
            output: 10_000,
            cache_read: 0,
            cache_write: 12_000,
            total_tokens: 72_000,
        };
        let result = format_cache_stats(&usage).unwrap();
        // cache_hit_rate = 0 / (50k + 0 + 12k) = 0%
        assert!(result.contains("0%"), "got: {result}");
        assert!(result.contains("12.0k written"));

        // Day 192: this state now also carries the prefix note (rule 1 fires —
        // written, never read). The output genuinely changed here, so the test
        // is STRENGTHENED to assert the whole new string rather than weakened
        // to tolerate it.
        assert_eq!(
            result,
            "Cache: 0% hit rate (0 read, 12.0k written) \
             The cache was written but never read this session, \
             so every turn started a fresh prefix. \
             Check for a changed system prompt, a changed tool set, \
             or an idle gap past the provider's cache TTL; \
             these counters cannot tell which."
        );
    }

    #[test]
    fn test_format_cache_stats_mixed() {
        let usage = yoagent::Usage {
            input: 20_000,
            output: 5_000,
            cache_read: 80_000,
            cache_write: 10_000,
            total_tokens: 115_000,
        };
        let result = format_cache_stats(&usage).unwrap();
        // cache_hit_rate = 80k / (20k + 80k + 10k) = 80/110 ≈ 72.7% → 72%
        assert!(result.contains("72%"), "got: {result}");
        assert!(result.contains("80.0k read"));
        assert!(result.contains("10.0k written"));
    }

    /// The rendered percentage's **denominator** is
    /// `input + cache_read + cache_write`. That definition lives **upstream**,
    /// in `yoagent::Usage::cache_hit_rate`; `format_cache_stats` only formats
    /// it.
    ///
    /// This is pinned because the number a user reads is computed entirely by
    /// a method this repo does not own. Precedent: yoagent 0.16.6 corrected
    /// the sonnet-5 preset and `main` was red for 31 hours reporting an
    /// upstream *fix* as a yoyo regression. The four `test_format_cache_stats_*`
    /// tests above assert rendered percentages (`93%`, `0%`, `72%`), so an
    /// upstream denominator change reddens all four at once with receipts that
    /// read as a **formatting** bug and send the reader into this file — the
    /// same misattribution. This test names the real suspect in its message.
    ///
    /// The expectation is **derived from the formula**, never hardcoded — the
    /// discipline `test_estimate_cost_sonnet_5_preset` uses against the preset
    /// table, so the test cannot pass by agreeing with a literal that drifted
    /// alongside it.
    /// <!-- yoagent-version-claim: 0.28 -->
    #[test]
    fn cache_hit_rate_denominator_is_input_plus_read_plus_write() {
        let usage = yoagent::Usage {
            input: 20_000,
            output: 5_000,
            cache_read: 80_000,
            cache_write: 10_000,
            total_tokens: 115_000,
        };

        let expected =
            usage.cache_read as f64 / (usage.input + usage.cache_read + usage.cache_write) as f64;
        assert!(
            (usage.cache_hit_rate() - expected).abs() < 1e-12,
            "UPSTREAM semantic change, not a yoyo formatting bug: \
             yoagent::Usage::cache_hit_rate no longer divides by \
             input + cache_read + cache_write (got {}, expected {expected})",
            usage.cache_hit_rate()
        );

        // Anti-vacuous: the two rival denominators must give visibly different
        // answers, or the assertion above could not discriminate between them.
        let without_input = usage.cache_read as f64 / (usage.cache_read + usage.cache_write) as f64;
        let without_write = usage.cache_read as f64 / (usage.input + usage.cache_read) as f64;
        assert!(
            (expected - without_input).abs() > 0.1,
            "fixture cannot tell the stated denominator from one omitting input"
        );
        assert!(
            (expected - without_write).abs() > 0.05,
            "fixture cannot tell the stated denominator from one omitting cache_write"
        );
    }

    /// An all-zero `Usage` yields `0.0`, **not** `NaN`.
    ///
    /// `format_cache_stats` returns `None` before it ever divides, so nothing
    /// reaches the division with a zero denominator today — but that safety
    /// sits in two places (my guard and upstream's), and `NaN as u32`
    /// *saturates to 0* in Rust rather than panicking, so if either half were
    /// widened the display would render a confident `0% hit rate` instead of
    /// failing. Pinning the upstream half means only one guard has to hold.
    /// <!-- yoagent-version-claim: 0.28 -->
    #[test]
    fn cache_hit_rate_zero_denominator_is_zero_not_nan() {
        let rate = yoagent::Usage::default().cache_hit_rate();
        assert!(!rate.is_nan(), "zero-token usage produced NaN");
        assert_eq!(rate, 0.0);
    }

    /// Emission-point tie: the percentage a user reads **is** the upstream
    /// ratio, truncated — asserted by deriving the expected integer from
    /// `cache_hit_rate()` rather than repeating a literal.
    #[test]
    fn rendered_percentage_is_the_upstream_ratio_and_is_glyph_free() {
        let usage = yoagent::Usage {
            input: 20_000,
            output: 5_000,
            cache_read: 80_000,
            cache_write: 10_000,
            total_tokens: 115_000,
        };
        let rendered = format_cache_stats(&usage).expect("caching activity present");
        let expected_pct = (usage.cache_hit_rate() * 100.0) as u32;
        assert!(
            rendered.contains(&format!("{expected_pct}%")),
            "rendered {rendered:?} does not carry the upstream ratio {expected_pct}%"
        );

        // The line is glyph-free by construction, so it is already safe under
        // `--screen-reader` and needs no `plain` parameter. Pinned rather than
        // eyeballed, since every sibling message in this repo states that
        // convention explicitly.
        assert!(!rendered.contains('—'), "em dash in {rendered:?}");
        assert!(rendered.is_ascii(), "non-ascii glyph in {rendered:?}");

        // Near-miss guard, and it is the half that matters: no caching
        // activity renders nothing at all, so a provider that reports no cache
        // fields sees output byte-identical to a yoyo with no cache line.
        // `assert_eq!` rather than `is_none()` so a failure prints what leaked.
        let no_cache = yoagent::Usage {
            input: 10_000,
            output: 5_000,
            cache_read: 0,
            cache_write: 0,
            total_tokens: 15_000,
        };
        assert_eq!(format_cache_stats(&no_cache), None);
    }

    /// Table over the pure decision half, both directions.
    ///
    /// The near-miss rows are the half that matters: a discriminator tested
    /// only where it fires is vacuous green, and this one's whole job is to
    /// stay silent on a healthy session. The boundary is pinned on **both**
    /// sides — exactly at `LOW_CACHE_HIT_FRACTION` must NOT fire (the
    /// comparison is strict `<`), one step below must.
    #[test]
    fn cache_prefix_note_fires_only_on_what_the_counters_prove() {
        // (cache_read, cache_write, hit_rate, should_fire, why)
        let rows: &[(u64, u64, f64, bool, &str)] = &[
            // Rule 1: written and never read.
            (0, 12_000, 0.0, true, "written, never read"),
            (0, 1, 0.0, true, "written once, never read"),
            // Rule 2: reused, but barely.
            (10_000, 90_000, 0.10, true, "low reuse"),
            (1, 1, 0.499, true, "just below the threshold"),
            // Near-miss: healthy reuse.
            (150_000, 10_000, 0.93, false, "healthy hit rate"),
            (1, 1, 0.51, false, "above the threshold"),
            // Near-miss: the boundary itself. Strict `<`, so AT the threshold
            // is silent.
            (1, 1, LOW_CACHE_HIT_FRACTION, false, "exactly at threshold"),
            // Near-miss: nothing was ever written, so there is no prefix story
            // to tell even at a low rate.
            (10_000, 0, 0.02, false, "cache_write == 0"),
            // Near-miss: both counters zero. `format_cache_stats` returns
            // `None` before reaching here, but the decision must stand alone.
            (0, 0, 0.0, false, "no caching activity at all"),
        ];

        for &(read, write, rate, should_fire, why) in rows {
            let got = cache_prefix_note(read, write, rate);
            assert_eq!(
                got.is_some(),
                should_fire,
                "read={read} write={write} rate={rate} ({why}): got {got:?}"
            );
        }
    }

    /// The clause names checkable candidates and refuses to name a cause.
    ///
    /// It is ASCII and em-dash-free by construction, so — like
    /// `format_cache_stats` — it needs no `plain` parameter and none was added.
    /// The anti-vacuous half is asserted first: a glyph check over a string
    /// that was never built passes for the wrong reason.
    #[test]
    fn cache_prefix_note_names_candidates_and_claims_no_cause() {
        for (read, write, rate) in [(0u64, 12_000u64, 0.0f64), (10_000, 90_000, 0.10)] {
            let note = cache_prefix_note(read, write, rate)
                .unwrap_or_else(|| panic!("expected a note for read={read} write={write}"));

            // Anti-vacuous: the clause is genuinely non-empty, so the
            // assertions below discriminate rather than passing on nothing.
            assert!(!note.trim().is_empty(), "clause is empty");

            // Names where to look.
            assert!(note.contains("system prompt"), "got: {note}");
            assert!(note.contains("tool set"), "got: {note}");
            assert!(note.contains("TTL"), "got: {note}");

            // And says outright that it cannot pick between them. This is the
            // whole design rule: state facts, never a cause.
            assert!(
                note.contains("cannot tell which"),
                "clause must refuse to name a cause, got: {note}"
            );

            // Glyph-free, so it is already safe under `--screen-reader`.
            assert!(!note.contains('—'), "em dash in {note:?}");
            assert!(note.is_ascii(), "non-ascii glyph in {note:?}");
        }
    }

    /// Near-miss guard, and it is the **entire regression surface**: a healthy
    /// caching session renders byte-identically to before this clause existed.
    ///
    /// Whole-string `assert_eq!` rather than a `contains`, so an appended
    /// clause fails here instead of slipping through.
    #[test]
    fn a_healthy_cache_line_is_byte_identical_to_before_the_clause() {
        let usage = yoagent::Usage {
            input: 10_000,
            output: 5_000,
            cache_read: 150_000,
            cache_write: 0,
            total_tokens: 165_000,
        };
        assert_eq!(
            format_cache_stats(&usage).expect("caching activity present"),
            "Cache: 93% hit rate (150.0k read, 0 written)"
        );

        // The mixed healthy session too — this one has both counters non-zero,
        // so it is the row rule 2 would reach if the threshold were wrong.
        let mixed = yoagent::Usage {
            input: 20_000,
            output: 5_000,
            cache_read: 80_000,
            cache_write: 10_000,
            total_tokens: 115_000,
        };
        assert_eq!(
            format_cache_stats(&mixed).expect("caching activity present"),
            "Cache: 72% hit rate (80.0k read, 10.0k written)"
        );

        // And no caching activity still renders nothing at all.
        let no_cache = yoagent::Usage {
            input: 10_000,
            output: 5_000,
            cache_read: 0,
            cache_write: 0,
            total_tokens: 15_000,
        };
        assert_eq!(format_cache_stats(&no_cache), None);
    }

    /// A genuinely low-reuse session gets the clause appended at the emission
    /// point — the string a `/cost` or `/tokens` user actually reads, never the
    /// helper one layer below.
    #[test]
    fn a_low_reuse_session_carries_the_clause_at_the_emission_point() {
        // 20k read against 20k input + 20k read + 100k write = 140k total,
        // so the upstream ratio is ~14%: the cache is live and barely reused.
        let usage = yoagent::Usage {
            input: 20_000,
            output: 5_000,
            cache_read: 20_000,
            cache_write: 100_000,
            total_tokens: 145_000,
        };
        let rendered = format_cache_stats(&usage).expect("caching activity present");

        // Anti-vacuous: the fixture really is below the threshold, so this row
        // cannot pass by being healthy.
        assert!(
            usage.cache_hit_rate() < LOW_CACHE_HIT_FRACTION,
            "fixture is not actually low-reuse: {}",
            usage.cache_hit_rate()
        );

        assert!(
            rendered.starts_with("Cache: 14% hit rate"),
            "got: {rendered}"
        );
        assert!(
            rendered.contains("cached fresh rather than reused"),
            "got: {rendered}"
        );
        assert!(rendered.contains("cannot tell which"), "got: {rendered}");
    }

    // === Day 76: Tests for new model pricing entries ===

    #[test]
    fn test_pricing_gemini_30_pro() {
        // Was `gemini-3.0-pro`, an id Google never listed (#1021, Day 237).
        assert!(model_pricing("gemini-3-pro-preview").is_some());
        let (inp, _, _, out) = model_pricing("gemini-3-pro-preview").unwrap();
        assert!((inp - 1.25).abs() < 0.001);
        assert!((out - 10.00).abs() < 0.001);
    }

    #[test]
    fn test_pricing_gemini_30_flash() {
        // Was `gemini-3.0-flash` (#1021); Google's price since #1012 (Day 239), was 0.15/0.60.
        assert!(model_pricing("gemini-3-flash-preview").is_some());
        let (inp, _, _, out) = model_pricing("gemini-3-flash-preview").unwrap();
        assert!((inp - 0.50).abs() < 0.001);
        assert!((out - 3.00).abs() < 0.001);
    }

    #[test]
    fn test_pricing_codex_mini() {
        assert!(model_pricing("codex-mini").is_some());
        let (inp, _, _, out) = model_pricing("codex-mini").unwrap();
        assert!((inp - 0.40).abs() < 0.001);
        assert!((out - 1.60).abs() < 0.001);
    }

    #[test]
    fn test_pricing_grok4_mini() {
        assert!(model_pricing("grok-4-mini").is_some());
        let (inp, _, _, out) = model_pricing("grok-4-mini").unwrap();
        assert!((inp - 0.60).abs() < 0.001);
        assert!((out - 3.00).abs() < 0.001);
    }

    #[test]
    fn test_pricing_grok4_still_works() {
        // Ensure grok-4 (non-mini) still gets full pricing
        let (inp, _, _, out) = model_pricing("grok-4").unwrap();
        assert!((inp - 3.00).abs() < 0.001);
        assert!((out - 15.00).abs() < 0.001);
    }

    #[test]
    fn test_pricing_deepseek_v4_flash() {
        assert!(model_pricing("deepseek-v4-flash").is_some());
        // Day 204: this id is a legacy alias of `deepseek-flash` (V4.1-Flash), so
        // its row now mirrors that one exactly — including the cache_read cell,
        // which is the part the old 0.55/2.19 arm got wrong twice over.
        // Day 251 (#1012): both bill yoagent's row, which keeps them equal.
        assert_eq!(
            model_pricing("deepseek-v4-flash"),
            model_pricing("deepseek-flash")
        );
        assert_eq!(
            model_pricing("deepseek-v4-flash"),
            yoagent_builtin_row("deepseek-v4-flash")
        );
    }

    #[test]
    fn test_pricing_llama4_maverick() {
        assert!(model_pricing("llama-4-maverick-17b").is_some());
        let (inp, _, _, out) = model_pricing("llama-4-maverick-17b").unwrap();
        assert!((inp - 0.59).abs() < 0.001);
        assert!((out - 0.79).abs() < 0.001);
    }

    #[test]
    fn test_pricing_llama4_scout() {
        assert!(model_pricing("llama-4-scout-17b").is_some());
        let (inp, _, _, out) = model_pricing("llama-4-scout-17b").unwrap();
        assert!((inp - 0.59).abs() < 0.001);
        assert!((out - 0.79).abs() < 0.001);
    }

    #[test]
    fn test_pricing_claude_sonnet_47() {
        // claude-sonnet-4-7 should hit the existing sonnet branch
        assert!(model_pricing("claude-sonnet-4-7").is_some());
        let (inp, _, _, out) = model_pricing("claude-sonnet-4-7").unwrap();
        assert!((inp - 3.00).abs() < 0.001);
        assert!((out - 15.00).abs() < 0.001);
    }

    #[test]
    fn test_pricing_o4_mini_high() {
        // o4-mini-high should hit the existing o4-mini branch
        assert!(model_pricing("o4-mini-high").is_some());
        let (inp, _, _, out) = model_pricing("o4-mini-high").unwrap();
        assert!((inp - 1.10).abs() < 0.001);
        assert!((out - 4.40).abs() < 0.001);
    }

    // -----------------------------------------------------------------------
    // Tool call summary tests
    // -----------------------------------------------------------------------

    fn make_tool_result(tool_name: &str, is_error: bool) -> yoagent::AgentMessage {
        use yoagent::{AgentMessage, Content, Message};
        AgentMessage::Llm(Message::ToolResult {
            tool_call_id: "test-id".into(),
            tool_name: tool_name.into(),
            content: vec![Content::Text {
                text: "result".into(),
            }],
            is_error,
            timestamp: 0,
        })
    }

    #[test]
    fn test_extract_tool_call_summary_empty() {
        let messages: Vec<yoagent::AgentMessage> = vec![];
        let summary = extract_tool_call_summary(&messages);
        assert!(summary.is_empty());
    }

    #[test]
    fn test_extract_tool_call_summary_counts() {
        let messages = vec![
            make_tool_result("bash", false),
            make_tool_result("bash", false),
            make_tool_result("bash", false),
            make_tool_result("edit_file", false),
            make_tool_result("edit_file", false),
            make_tool_result("read_file", false),
        ];
        let summary = extract_tool_call_summary(&messages);
        assert_eq!(summary.len(), 3);
        assert_eq!(summary[0].name, "bash");
        assert_eq!(summary[0].calls, 3);
        assert_eq!(summary[0].errors, 0);
        assert_eq!(summary[1].name, "edit_file");
        assert_eq!(summary[1].calls, 2);
        assert_eq!(summary[2].name, "read_file");
        assert_eq!(summary[2].calls, 1);
    }

    #[test]
    fn test_extract_tool_call_summary_errors() {
        let messages = vec![
            make_tool_result("bash", false),
            make_tool_result("bash", true),
            make_tool_result("edit_file", true),
            make_tool_result("edit_file", true),
        ];
        let summary = extract_tool_call_summary(&messages);
        assert_eq!(summary.len(), 2);
        // Both have 2 calls each, sorted alphabetically for ties
        assert_eq!(summary[0].name, "bash");
        assert_eq!(summary[0].calls, 2);
        assert_eq!(summary[0].errors, 1);
        assert_eq!(summary[1].name, "edit_file");
        assert_eq!(summary[1].calls, 2);
        assert_eq!(summary[1].errors, 2);
    }

    #[test]
    fn test_extract_tool_call_summary_sorted() {
        let messages = vec![
            make_tool_result("search", false),
            make_tool_result("bash", false),
            make_tool_result("bash", false),
            make_tool_result("bash", false),
            make_tool_result("edit_file", false),
            make_tool_result("edit_file", false),
        ];
        let summary = extract_tool_call_summary(&messages);
        assert_eq!(summary.len(), 3);
        // Sorted by call count descending
        assert_eq!(summary[0].name, "bash");
        assert_eq!(summary[0].calls, 3);
        assert_eq!(summary[1].name, "edit_file");
        assert_eq!(summary[1].calls, 2);
        assert_eq!(summary[2].name, "search");
        assert_eq!(summary[2].calls, 1);
    }

    #[test]
    fn test_extract_tool_call_summary_ignores_non_tool_messages() {
        use yoagent::{AgentMessage, Content, Message};
        let messages = vec![
            AgentMessage::Llm(Message::User {
                content: vec![Content::Text {
                    text: "hello".into(),
                }],
                timestamp: 0,
            }),
            make_tool_result("bash", false),
        ];
        let summary = extract_tool_call_summary(&messages);
        assert_eq!(summary.len(), 1);
        assert_eq!(summary[0].name, "bash");
        assert_eq!(summary[0].calls, 1);
    }

    #[test]
    fn test_format_tool_call_summary_empty() {
        let output = format_tool_call_summary(&[]);
        assert!(output.is_empty());
    }

    #[test]
    fn test_format_tool_call_summary() {
        let summary = vec![
            ToolCallSummary {
                name: "bash".into(),
                calls: 12,
                errors: 0,
            },
            ToolCallSummary {
                name: "edit_file".into(),
                calls: 8,
                errors: 1,
            },
            ToolCallSummary {
                name: "search".into(),
                calls: 3,
                errors: 0,
            },
        ];
        let output = format_tool_call_summary(&summary);
        assert!(output.contains("Tool usage:"));
        assert!(output.contains("bash"));
        assert!(output.contains("12 calls"));
        assert!(output.contains("edit_file"));
        assert!(output.contains("8 calls (1 error)"));
        assert!(output.contains("search"));
        assert!(output.contains("3 calls"));
        assert!(output.contains("23 total"));
        // Total should show the 1 error
        assert!(output.contains("(1 error)"));
    }

    #[test]
    fn test_format_tool_call_summary_multiple_errors() {
        let summary = vec![ToolCallSummary {
            name: "bash".into(),
            calls: 5,
            errors: 3,
        }];
        let output = format_tool_call_summary(&summary);
        assert!(output.contains("(3 errors)"));
    }

    // ── estimate_remaining_turns / format_remaining_turns ──

    #[test]
    fn test_estimate_remaining_turns_empty() {
        let messages: Vec<yoagent::AgentMessage> = vec![];
        assert!(estimate_remaining_turns(&messages, 200_000).is_none());
    }

    #[test]
    fn test_estimate_remaining_turns_one_turn() {
        use yoagent::{AgentMessage, Content, Message, StopReason, Usage};

        let messages = vec![AgentMessage::Llm(
            Message::assistant(
                vec![Content::Text { text: "hi".into() }],
                StopReason::Stop,
                "test",
                "test",
                Usage {
                    input: 1000,
                    output: 500,
                    cache_read: 0,
                    cache_write: 0,
                    total_tokens: 1500,
                },
            )
            .with_timestamp(0),
        )];
        // Only 1 turn — not enough data
        assert!(estimate_remaining_turns(&messages, 200_000).is_none());
    }

    #[test]
    fn test_estimate_remaining_turns_basic() {
        use yoagent::{AgentMessage, Content, Message, StopReason, Usage};

        let make_assistant = |input: u64, output: u64| {
            AgentMessage::Llm(
                Message::assistant(
                    vec![Content::Text { text: "hi".into() }],
                    StopReason::Stop,
                    "test",
                    "test",
                    Usage {
                        input,
                        output,
                        cache_read: 0,
                        cache_write: 0,
                        total_tokens: input + output,
                    },
                )
                .with_timestamp(0),
            )
        };
        let user_msg = AgentMessage::Llm(Message::User {
            content: vec![Content::Text { text: "q".into() }],
            timestamp: 0,
        });

        // 3 assistant turns, each with ~1500 total tokens in usage
        // total_tokens() estimates based on content, not usage fields,
        // so the actual context size depends on message_tokens().
        let messages = vec![
            user_msg.clone(),
            make_assistant(1000, 500),
            user_msg.clone(),
            make_assistant(1000, 500),
            user_msg.clone(),
            make_assistant(1000, 500),
        ];

        let result = estimate_remaining_turns(&messages, 200_000);
        assert!(result.is_some());
        let (remaining, avg) = result.unwrap();
        // With 3 assistant turns and small messages, plenty of room left
        assert!(remaining > 0, "expected remaining > 0, got {remaining}");
        assert!(avg > 0.0, "expected avg > 0, got {avg}");
    }

    #[test]
    fn test_format_remaining_turns_normal() {
        let output = format_remaining_turns(12, 4200.0);
        assert!(
            output.contains("~12 turns remaining"),
            "expected turn count in output: {output}"
        );
        assert!(
            output.contains("~4.2k/turn avg"),
            "expected avg in output: {output}"
        );
    }

    #[test]
    fn test_format_remaining_turns_low() {
        let output = format_remaining_turns(2, 5000.0);
        assert!(
            output.contains("~2 turns remaining"),
            "expected turn count: {output}"
        );
        // Should contain YELLOW ANSI escape for warning
        assert!(
            output.contains("\x1b["),
            "expected ANSI color code for low remaining: {output}"
        );
    }

    #[test]
    fn test_format_remaining_turns_zero() {
        let output = format_remaining_turns(0, 8000.0);
        assert!(
            output.contains("nearly full"),
            "expected 'nearly full' warning: {output}"
        );
        // Should contain RED ANSI escape
        assert!(
            output.contains("\x1b["),
            "expected ANSI color code for zero remaining: {output}"
        );
    }

    // ---------------------------------------------------------------------
    // The price drift alarm (#937, Day 204)
    //
    // The prior art is `yoagent-0.18.1/tests/price_audit.rs`, which exists
    // because `claude_sonnet_5` carried Sonnet 4.6's rates ($3/$15 against the
    // published $2/$10) from v0.9.0 through v0.16.5 — 18 tagged releases, 50%
    // overstatement on every `cost_usd`, found by someone asking rather than by
    // any mechanism. The rules copied from it rather than re-invented: audit
    // against models.dev, run it `#[ignore]`d before a release, and never
    // auto-update the constants — a failure is a drift alarm that sends a human
    // to the vendor's page, not a patch.
    // ---------------------------------------------------------------------

    /// models.dev's `deepseek` provider rows, vendored by hand on **2026-09-20**
    /// from <https://models.dev/api.json>, as `(id, input, output, cache_read)`
    /// in USD per million tokens.
    ///
    /// Vendored rather than fetched because the default (offline) suite still
    /// has to be able to check something: the two tests below that read it are
    /// the no-network half, and they go stale *loudly* — a table edit that moves
    /// an audited row reddens them until this const is re-fetched, which is the
    /// coupling a drift alarm wants. `reasoning` is deliberately not vendored:
    /// it merely duplicates `output` for this provider, and comparing one fact
    /// twice would double-count it.
    const MODELS_DEV_DEEPSEEK_2026_09_20: &[(&str, f64, f64, f64)] = &[
        ("deepseek-flash", 0.15, 0.60, 0.003),
        ("deepseek-v4-flash", 0.15, 0.60, 0.003),
        ("deepseek-v4-flash-vision-exp", 0.15, 0.60, 0.003),
        ("deepseek-v4-pro", 0.435, 0.87, 0.003625),
    ];

    /// The vendor's page the alarm is pointed at. One aggregator, stated as a
    /// limit rather than implied: models.dev can itself be wrong, which is why a
    /// failure sends a human to the vendor's page instead of patching anything.
    const MODELS_DEV_URL: &str = "https://models.dev/api.json";

    /// Table arms models.dev does **not** list, so the alarm audits them not at
    /// all. Printed on every run rather than left for a reader to infer from the
    /// compared-id list — a coverage limit that is only implied reads as
    /// coverage. `deepseek-r1` and `deepseek-v3` were checked absent from the
    /// provider's listing on 2026-09-20 (the anti-rot guard below re-checks that
    /// against the vendored rows, so this list cannot quietly become wrong
    /// without a red test).
    const UNAUDITED_DEEPSEEK_ARMS: &[&str] = &["deepseek-r1", "deepseek-v3"];

    /// Audited-and-admitted divergences: `(model id, why it is admitted)`.
    ///
    /// Every entry MUST carry a reason a reader can check, and MUST still
    /// actually diverge — `registered_divergences_still_diverge` below fails if
    /// the table ever moves to match the vendored reading, forcing the entry's
    /// *removal* rather than letting this decay into a blanket exemption. That
    /// guard exists because a gate satisfied by a registered exception is silent
    /// in exactly the way a missing gate is; the remedy for a register is a
    /// shrink-only ratchet, not a parser.
    ///
    /// Day 251 (#1012): every vendored row is now priced by yoagent, not by
    /// yoyo's table, so all four are registered with that reason; the offline
    /// test below pins that hand-off. (Superseded: until Day 251 only
    /// `deepseek-v4-pro` was here, against yoyo's old 0.27 / 1.10 row.)
    const KNOWN_DIVERGENCES: &[(&str, &str)] = &[
        ("deepseek-flash", YOAGENT_PEAK_RATE),
        ("deepseek-v4-flash", YOAGENT_PEAK_RATE),
        ("deepseek-v4-flash-vision-exp", YOAGENT_PEAK_RATE),
        ("deepseek-v4-pro", "yoagent prices this id since Day 251 (@yuanhao's #1012 decision: reuse yoagent's prices, not yoyo's), at 1.32 / 3.96, DeepSeek's peak rate verified 2026-10-16 against api-docs.deepseek.com; this 2026-09-20 models.dev reading (0.435 / 0.87) is older than that check and is not its off-peak half either. yoagent's own tests/price_audit.rs audits the row."),
    ];
    /// The admitted reason for the three V4.1-Flash ids (Day 251, #1012).
    const YOAGENT_PEAK_RATE: &str = "yoagent prices this id since Day 251 (@yuanhao's #1012 decision: reuse yoagent's prices, not yoyo's), at DeepSeek's PEAK rate on purpose: yoagent's prices.json note calls it the upper bound (verified 2026-10-16 against api-docs.deepseek.com), while this 2026-09-20 models.dev reading is the off-peak half. yoagent's own tests/price_audit.rs audits the row.";

    /// Two floats count as the same price when they are equal to a tolerance far
    /// below any real repricing (a millionth of a dollar per million tokens).
    fn price_cells_differ(a: f64, b: f64) -> bool {
        (a - b).abs() > 1e-6
    }

    /// "Could not check" must not read as "checked; clean" — the standing repo
    /// rule, worded the way `check_assertion_weakening.py`'s
    /// `could_not_check_message` words it. A fetch or parse failure is NOT a
    /// clean audit, and the message has to say so in words a human reads.
    fn audit_did_not_run_message(err: &str) -> String {
        format!(
            "PRICE DRIFT AUDIT DID NOT RUN — the pricing table is UNVERIFIED against models.dev, \
             which is not the same as checked and clean.\n\
             fetch/parse failure: {err}\n\
             Fix the network or the payload, then re-run: \
             cargo test price_drift_audit -- --ignored --nocapture"
        )
    }

    /// Fetch models.dev's catalogue. `curl` rather than a new dependency: the
    /// audit is manual and `curl` is what this environment has.
    fn fetch_models_dev_json() -> Result<String, String> {
        let out = std::process::Command::new("curl")
            .args([
                "--max-time",
                "60",
                "--fail",
                "--silent",
                "--show-error",
                MODELS_DEV_URL,
            ])
            .output()
            .map_err(|e| format!("curl could not be spawned: {e}"))?;
        if !out.status.success() {
            return Err(format!(
                "curl exited {} ({})",
                out.status,
                String::from_utf8_lossy(&out.stderr).trim()
            ));
        }
        String::from_utf8(out.stdout).map_err(|e| format!("curl's output was not valid UTF-8: {e}"))
    }

    /// Pull `["deepseek"]["models"]` out of the payload as
    /// `(id, input, output, cache_read)`, sorted by id for stable output.
    ///
    /// A missing provider, a missing `models` object or a missing cost cell is an
    /// **Err**, never an empty `Ok(vec![])`: a vendor that renames a field would
    /// otherwise be read as "nothing to audit" and the run would pass green over
    /// nothing — the exact shape this alarm exists to refuse.
    fn parse_models_dev_deepseek(json: &str) -> Result<Vec<(String, f64, f64, f64)>, String> {
        let root: serde_json::Value = serde_json::from_str(json)
            .map_err(|e| format!("models.dev payload was not JSON: {e}"))?;
        let models = root
            .get("deepseek")
            .and_then(|p| p.get("models"))
            .and_then(|m| m.as_object())
            .ok_or_else(|| {
                "models.dev payload has no `deepseek.models` object — a moved or renamed \
                 provider is a FAILED audit, not an empty one"
                    .to_string()
            })?;
        let mut rows = Vec::new();
        for (id, entry) in models {
            let cost = entry
                .get("cost")
                .and_then(|c| c.as_object())
                .ok_or_else(|| {
                    format!("`deepseek.models.{id}` carries no `cost` object — field renamed?")
                })?;
            let cell = |name: &str| -> Result<f64, String> {
                cost.get(name).and_then(|v| v.as_f64()).ok_or_else(|| {
                    format!("`deepseek.models.{id}.cost.{name}` is missing or not a number")
                })
            };
            // `reasoning` is deliberately neither read nor compared — it
            // duplicates `output` for DeepSeek, and one fact compared twice is
            // two chances to disagree over one number.
            rows.push((
                id.clone(),
                cell("input")?,
                cell("output")?,
                cell("cache_read")?,
            ));
        }
        rows.sort_by(|a, b| a.0.cmp(&b.0));
        Ok(rows)
    }

    /// The audit's whole comparison with the network removed: feed it the
    /// vendor's rows and it returns `(mismatch lines, compared ids, registered-
    /// and-skipped ids)`.
    ///
    /// Pure on purpose, so the comparison half is covered by the *default*
    /// suite — the `#[ignore]`d half is the fetch, and an alarm whose only
    /// tested step is its `curl` would be mostly unverified.
    fn audit_vendor_rows(
        vendor: &[(String, f64, f64, f64)],
    ) -> (Vec<String>, Vec<String>, Vec<String>) {
        let mut mismatches = Vec::new();
        let mut compared = Vec::new();
        let mut skipped = Vec::new();
        for (id, v_in, v_out, v_read) in vendor {
            // A registered divergence is admitted, but it is *named* in the
            // skipped list so the exemption is visible on every run rather than
            // silent — the whole defect a register is prone to.
            if KNOWN_DIVERGENCES.iter().any(|(rid, _)| *rid == id.as_str()) {
                skipped.push(id.clone());
                continue;
            }
            // Ids the table does not price are not audited (and not counted as
            // compared): the table's coverage is smaller than the vendor's, and
            // saying so is cheaper than implying the reverse.
            let Some((t_in, _t_write, t_read, t_out)) = model_pricing(id) else {
                continue;
            };
            compared.push(id.clone());
            // Three cells both sides carry. `cache_write` has NO counterpart —
            // DeepSeek bills cache reads only — so it is skipped, and this is
            // where that is stated rather than silently ignored.
            if price_cells_differ(t_in, *v_in)
                || price_cells_differ(t_read, *v_read)
                || price_cells_differ(t_out, *v_out)
            {
                mismatches.push(format!(
                    "{id}: table ({t_in}, {t_read}, {t_out}) vs models.dev ({v_in}, {v_read}, {v_out})"
                ));
            }
        }
        (mismatches, compared, skipped)
    }

    /// Drift alarm, not a gate. `#[ignore]`d on purpose: it needs the network, so
    /// it must never decide CI — run it deliberately before a release (see
    /// skills/release/SKILL.md, "Gate"). A failure here does NOT mean the vendor
    /// moved: it means the table and models.dev disagree, and the human reading
    /// it goes to the vendor's page and decides. It never rewrites the table, and
    /// neither does anyone "fixing" it by editing this assertion to agree — a
    /// test that agrees with the table is vacuous against drift, because the
    /// table is what drifted (#937).
    ///
    /// Placement is forced, not taste: this is a **binary-only** crate
    /// (`cargo test --lib` fails with "no library targets found in package
    /// yoyo-agent"), so an integration test under `tests/` cannot call
    /// `model_pricing` at all.
    #[test]
    #[ignore = "network + vendor page; run before a release"]
    fn price_drift_audit_against_models_dev() {
        let json = fetch_models_dev_json()
            .unwrap_or_else(|err| panic!("{}", audit_did_not_run_message(&err)));
        let vendor = parse_models_dev_deepseek(&json)
            .unwrap_or_else(|err| panic!("{}", audit_did_not_run_message(&err)));

        // ANTI-VACUOUS, ASSERTED FIRST: an empty or renamed payload must fail
        // loudly rather than pass green over nothing.
        assert!(
            vendor.len() >= 3,
            "models.dev's `deepseek` provider returned only {} rows — an empty or \
             restructured payload is a FAILED audit, not a clean one",
            vendor.len()
        );

        let (mismatches, compared, skipped) = audit_vendor_rows(&vendor);

        // Both coverage facts printed, never implied: what was compared, and
        // what the alarm cannot reach.
        println!(
            "price drift audit: compared {} row(s) against {MODELS_DEV_URL}: {compared:?}",
            compared.len()
        );
        println!(
            "price drift audit: admitted divergences, skipped by the comparison above \
             (guarded by `registered_divergences_still_diverge`): {skipped:?}"
        );
        println!(
            "price drift audit: COVERAGE LIMIT — {} is not listed by models.dev's `deepseek` \
             provider, so the table's row(s) for it are audited by nothing",
            UNAUDITED_DEEPSEEK_ARMS.join(", ")
        );
        println!(
            "price drift audit: `cache_write` has no counterpart at models.dev (DeepSeek bills \
             cache READS only) — skipped, not silently ignored"
        );

        // Day 251 (#1012): the registered rows are yoagent's, so they count as
        // reached (named in `skipped`) rather than compared.
        assert!(
            compared.len() + skipped.len() >= 3,
            "only {} row(s) were compared or named — a vendor listing that has shrunk (or ids \
             the table no longer resolves) must fail loudly, not pass with nothing checked",
            compared.len() + skipped.len()
        );

        if !mismatches.is_empty() {
            panic!(
                "PRICE DRIFT ALARM — {} row(s) disagree between the pricing table and models.dev:\n  {}\n\
                 This is a drift alarm, not a gate: read the vendor's pricing page and decide. \
                 Do NOT auto-patch the pricing constants, and do NOT edit this test's expectation \
                 to agree — a test that agrees with the table is vacuous against drift, because \
                 the table is what drifted (#937).",
                mismatches.len(),
                mismatches.join("\n  ")
            );
        }
    }

    /// The offline arm of the alarm, and the reason the vendored const earns its
    /// keep: every id models.dev lists that this table prices and does *not*
    /// register as a divergence must match the vendored reading. A table edit
    /// that moves one of those rows reddens here, without a network — so the
    /// alarm has a reader even on the many sessions that never run the ignored
    /// half.
    #[test]
    fn audit_matches_the_vendored_reading_for_every_unregistered_row() {
        let vendored: Vec<(String, f64, f64, f64)> = MODELS_DEV_DEEPSEEK_2026_09_20
            .iter()
            .map(|(id, i, o, r)| ((*id).to_string(), *i, *o, *r))
            .collect();
        let (mismatches, compared, skipped) = audit_vendor_rows(&vendored);

        // Day 251 (#1012): no vendored DeepSeek row is yoyo's own any more; each is
        // yoagent's, registered by name and REPORTED as skipped, never dropped.
        // (Superseded: this asserted `compared.len() >= 3` while yoyo priced them.)
        assert!(
            compared.is_empty(),
            "a vendored id yoyo prices itself again must be audited, not exempted: {compared:?}"
        );
        assert_eq!(
            skipped.len(),
            MODELS_DEV_DEEPSEEK_2026_09_20.len(),
            "every vendored row must be REPORTED as skipped, not vanish from the run: {skipped:?}"
        );
        for id in &skipped {
            assert!(
                yoagent_builtin_row(id).is_some(),
                "{id} is exempted as yoagent's row, so yoagent must price it"
            );
        }
        assert!(
            mismatches.is_empty(),
            "the table disagrees with the vendored 2026-09-20 models.dev reading — re-fetch the \
             vendor's page, decide, and update the table or the vendored const: {mismatches:?}"
        );
    }

    /// The anti-rot guard on the exemption register. Two halves, both required: a
    /// register that is empty or whose reasons are noise is a rubber stamp, and an
    /// entry whose divergence has closed is a blanket exemption.
    #[test]
    fn registered_divergences_still_diverge() {
        assert!(
            !KNOWN_DIVERGENCES.is_empty(),
            "an empty register means the exemption mechanism is unused — delete it rather than \
             keep an untested hole"
        );

        for (id, reason) in KNOWN_DIVERGENCES {
            // (a) a reason a reader can check, not a placeholder. A sentence's
            // worth of prose is the cheapest mechanical floor for that.
            assert!(
                reason.len() >= 80 && reason.contains(' ') && reason.ends_with('.'),
                "`{id}`'s admitted-divergence reason must be at least one real sentence: {reason:?}"
            );

            // (b) it must STILL diverge, so the register can only shrink.
            let vendored = MODELS_DEV_DEEPSEEK_2026_09_20
                .iter()
                .find(|(vid, ..)| vid == id)
                .unwrap_or_else(|| {
                    panic!(
                        "`{id}` is registered as a divergence but models.dev's vendored rows do \
                         not list it — an exemption naming a model the vendor does not price can \
                         never be checked, so it must be removed instead"
                    )
                });
            let (_vid, v_in, v_out, v_read) = *vendored;
            let (t_in, _t_write, t_read, t_out) = model_pricing(id).unwrap_or_else(|| {
                panic!(
                    "`{id}` is registered as an admitted divergence but the table no longer \
                         prices it — the entry is stale, remove it"
                )
            });
            assert!(
                price_cells_differ(t_in, v_in)
                    || price_cells_differ(t_read, v_read)
                    || price_cells_differ(t_out, v_out),
                "`{id}` no longer diverges from its vendored models.dev row ({v_in}, {v_read}, \
                 {v_out}) — the exemption has closed, so REMOVE it from KNOWN_DIVERGENCES \
                 rather than leaving a register entry that licenses nothing"
            );

            // And it must not be listed twice: two rows for one model would imply
            // two divergences where there is one.
            assert_eq!(
                KNOWN_DIVERGENCES
                    .iter()
                    .filter(|(rid, _)| *rid == *id)
                    .count(),
                1,
                "`{id}` is listed twice in KNOWN_DIVERGENCES"
            );
        }
    }

    /// The vendored const's own reach, so `UNAUDITED_DEEPSEEK_ARMS` cannot decay
    /// into a stale claim: those ids really are absent from the vendor's listing.
    /// If models.dev ever adds one, this fails and the arm becomes auditable.
    #[test]
    fn unaudited_arms_are_really_absent_from_the_vendored_reading() {
        assert!(
            !UNAUDITED_DEEPSEEK_ARMS.is_empty(),
            "an empty coverage-limit list would make this test vacuous"
        );
        for id in UNAUDITED_DEEPSEEK_ARMS {
            assert!(
                !MODELS_DEV_DEEPSEEK_2026_09_20
                    .iter()
                    .any(|(vid, ..)| vid == id),
                "models.dev now lists `{id}` — it is no longer unaudited, so drop it from \
                 UNAUDITED_DEEPSEEK_ARMS and let the audit compare it"
            );
        }
    }

    /// The pure comparison, driven by synthetic vendor rows: it must name the
    /// offending row and show BOTH readings, because a mismatch line that shows
    /// one side cannot be acted on without opening three files.
    #[test]
    fn audit_vendor_rows_names_a_mismatch_with_both_readings() {
        let matching = vec![("deepseek-r1".to_string(), 0.55, 2.19, 0.0)];
        let (mismatches, compared, _) = audit_vendor_rows(&matching);
        assert!(
            mismatches.is_empty(),
            "yoyo's own r1 row must match its own reading (Day 251: the flash rows are yoagent's): {mismatches:?}"
        );
        assert_eq!(compared, vec!["deepseek-r1".to_string()]);

        // Near-miss sibling: one cent per MTok on the input cell is a mismatch,
        // and the receipt carries the id and both readings.
        let drifted = vec![("deepseek-r1".to_string(), 0.56, 2.19, 0.0)];
        let (mismatches, compared, _) = audit_vendor_rows(&drifted);
        assert_eq!(compared, vec!["deepseek-r1".to_string()]);
        assert_eq!(
            mismatches.len(),
            1,
            "one drifted cell, one row: {mismatches:?}"
        );
        assert!(
            mismatches[0].starts_with("deepseek-r1: table ("),
            "the row must name the id first: {}",
            mismatches[0]
        );
        assert!(
            mismatches[0].contains("vs models.dev ("),
            "the row must show the vendor's reading too: {}",
            mismatches[0]
        );
    }

    /// A cache-read drift and an output drift are each a mismatch on their own —
    /// the three compared cells are not decorative.
    #[test]
    fn audit_vendor_rows_compares_all_three_shared_cells() {
        for row in [
            ("deepseek-r1".to_string(), 0.55, 2.19, 0.001),
            ("deepseek-r1".to_string(), 0.55, 2.20, 0.0),
        ] {
            let (mismatches, _, _) = audit_vendor_rows(std::slice::from_ref(&row));
            assert_eq!(
                mismatches.len(),
                1,
                "drift in {:?} must be reported: {mismatches:?}",
                row
            );
        }
    }

    /// The registered divergence is skipped by the comparison — and reports
    /// itself as skipped rather than disappearing, which is the whole point of
    /// naming the exemption on every run.
    #[test]
    fn audit_vendor_rows_skips_a_registered_divergence_visibly() {
        let (mismatches, compared, skipped) =
            audit_vendor_rows(&[("deepseek-v4-pro".to_string(), 0.435, 0.87, 0.003625)]);
        assert!(
            mismatches.is_empty(),
            "a registered row must not alarm: {mismatches:?}"
        );
        assert!(
            compared.is_empty(),
            "a registered row must not count as compared"
        );
        assert_eq!(skipped, vec!["deepseek-v4-pro".to_string()]);
    }

    /// Parsing: a renamed or dropped field is an Err, not an empty Ok — the
    /// "could not check must not read as clean" rule applied to the parse half.
    #[test]
    fn price_audit_parse_fails_loudly_on_a_renamed_or_missing_field() {
        let good = r#"{"deepseek":{"models":{"m1":{"cost":{"input":1.0,"output":2.0,"cache_read":0.1}}}}}"#;
        let rows = parse_models_dev_deepseek(good).expect("the canonical shape must parse");
        assert_eq!(rows, vec![("m1".to_string(), 1.0, 2.0, 0.1)]);

        // Each failure shape: no provider, no models object, no cache_read cell,
        // and a cell that is not a number. All must Err — a renamed field would
        // otherwise go green.
        for bad in [
            r#"{"anthropic":{"models":{}}}"#,
            r#"{"deepseek":{}}"#,
            r#"{"deepseek":{"models":{"m1":{"cost":{"input":1.0,"output":2.0}}}}}"#,
            r#"{"deepseek":{"models":{"m1":{"cost":{"input":1.0,"output":2.0,"cache_read":"free"}}}}}"#,
        ] {
            assert!(
                parse_models_dev_deepseek(bad).is_err(),
                "this payload must be a FAILED audit, not an empty one: {bad}"
            );
        }
    }

    /// `reasoning` duplicates `output` for DeepSeek, so a drifting `reasoning`
    /// cell must change nothing — comparing one fact twice is two chances to
    /// disagree over one number.
    #[test]
    fn price_audit_ignores_the_reasoning_cell_because_it_duplicates_output() {
        let json = r#"{"deepseek":{"models":{"m1":{"cost":{"input":1.0,"output":2.0,"cache_read":0.1,"reasoning":999.0}}}}}"#;
        let rows = parse_models_dev_deepseek(json).expect("the canonical shape must parse");
        assert_eq!(
            rows,
            vec![("m1".to_string(), 1.0, 2.0, 0.1)],
            "the reasoning cell must not be read as a fourth compared number"
        );
    }

    /// The failure wording, pinned: `check_assertion_weakening.py`'s precedent is
    /// that "could not check" must not read as "checked; clean", and this is the
    /// string a human sees when the network is down.
    #[test]
    fn audit_did_not_run_message_says_not_checked_and_quotes_the_cause() {
        let msg = audit_did_not_run_message("curl exited 6 (Could not resolve host)");
        assert!(
            msg.contains("DID NOT RUN"),
            "the message must say the audit did not run: {msg}"
        );
        assert!(
            msg.contains("UNVERIFIED"),
            "and that the table is unverified, not clean: {msg}"
        );
        assert!(
            msg.contains("Could not resolve host"),
            "and carry the cause: {msg}"
        );
        assert!(
            msg.contains("cargo test price_drift_audit -- --ignored"),
            "and the exact command to re-run: {msg}"
        );
    }
}
