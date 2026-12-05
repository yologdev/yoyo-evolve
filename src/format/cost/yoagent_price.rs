//! yoagent's price table as `/cost`'s first source (#1012 slice 1, Day 251).
//!
//! @yuanhao decided on 2026-11-03 that yoyo reuses yoagent's vendor-checked
//! prices instead of keeping its own. This module is the lookup; the ids it
//! answers for are deleted from yoyo's table (`no_yoyo_price_row_is_shadowed_by_yoagent`).

/// yoagent's price for `id`, from the process-wide resolved table: yoyo's own
/// `prices.json` (installed as yoagent's fetched layer by
/// `ensure_bundled_prices`, #1273; until Day 279 it was yoagent's bundled
/// snapshot, same rates), with any `YOAGENT_PRICES` user file on top. Read per
/// lookup, nothing cached, so a layer installed later is seen.
///
/// Flat rates only: an entry's `context_tiers` are ignored here exactly as the
/// flat lookup always ignored them. The per-request tier path
/// (`estimate_request_cost_with`) is still yoyo's own (#1012 slice 3).
pub(super) fn yoagent_price_row(id: &str) -> Option<(f64, f64, f64, f64)> {
    crate::agent_builder::ensure_bundled_prices();
    unique_cost_for_id(&yoagent::provider::prices::global::resolved(), id).map(|c| cost_row(&c))
}

/// The one price `table` gives `id`. yoagent keys prices by (provider, id) and
/// yoyo by id alone, so an id listed under several providers is used only when
/// every listing has the same rates. When they differ (on yoagent 0.27.1,
/// `gpt-6-luna` under `openai` and `openai-decisions`) this returns `None` and
/// the lookup falls through to yoyo's own table rather than guess a provider.
pub(super) fn unique_cost_for_id(
    table: &yoagent::provider::PriceTable,
    id: &str,
) -> Option<yoagent::provider::CostConfig> {
    let mut found: Option<&yoagent::provider::CostConfig> = None;
    for (_, model, entry) in table.iter() {
        if model != id {
            continue;
        }
        match found {
            None => found = Some(&entry.cost),
            Some(prev) if *prev == entry.cost => {}
            Some(_) => return None,
        }
    }
    found.cloned()
}

/// A yoagent `CostConfig` as yoyo's `(input, cache_write, cache_read, output)`.
/// yoagent reads a cache rate of `0.0` as "bill at the input rate"
/// (`CostConfig::cost_usd`, and the comment at the top of its prices.json),
/// while yoyo's callers multiply cache tokens by the rate as given, so a `0.0`
/// is replaced by the input rate here to bill what yoagent bills.
pub(crate) fn cost_row(c: &yoagent::provider::CostConfig) -> (f64, f64, f64, f64) {
    let input = c.input_per_million;
    let or_input = |rate: f64| if rate == 0.0 { input } else { rate };
    (
        input,
        or_input(c.cache_write_per_million),
        or_input(c.cache_read_per_million),
        c.output_per_million,
    )
}

/// yoyo's own offline price table (#1273), compiled in from `prices.json`
/// beside this file. yoagent 0.28 removed its bundled snapshot, so yoyo owns
/// the table it bills from; the file began as a byte-for-byte copy of yoagent
/// 0.27.9's snapshot rates on 2026-12-04, so adopting it changed no price.
/// It is the table `ensure_bundled_prices` installs and the one
/// `anthropic_output_maximum` reads limits from.
///
/// Parsed once. The `expect` cannot fire on a shipped build: the file is
/// `include_str!`'d and `yoyo_price_table_parses_and_matches_yoagent_0_27_9`
/// parses it on every `cargo test`.
pub(crate) fn yoyo_price_table() -> &'static yoagent::provider::PriceTable {
    static TABLE: std::sync::OnceLock<yoagent::provider::PriceTable> = std::sync::OnceLock::new();
    TABLE.get_or_init(|| {
        yoagent::provider::PriceTable::from_json_str(include_str!("prices.json"))
            .expect("src/format/cost/prices.json is compiled in and must parse (pinned by a test)")
    })
}

/// The snapshot date of yoyo's own price table: the `YYYY-MM-DD` that leads
/// `prices.json`'s comment as `snapshot YYYY-MM-DD:` (#1273). It lives in the
/// comment, not a key of its own, because yoagent's strict parser refuses
/// unknown keys and the file must stay loadable as a `YOAGENT_PRICES` file.
/// Pinned by `cost_snapshot_line_reads_the_table_date`; the date is written
/// only in `prices.json`, so re-dating the table re-dates `/cost`.
pub(crate) fn yoyo_price_snapshot() -> &'static str {
    static DATE: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    DATE.get_or_init(|| {
        let file: serde_json::Value = serde_json::from_str(include_str!("prices.json"))
            .expect("src/format/cost/prices.json is compiled in and must parse");
        file["comment"]
            .as_str()
            .and_then(|c| c.strip_prefix("snapshot "))
            .and_then(|c| c.split_once(':'))
            .map(|(date, _)| date.to_string())
            .expect("prices.json's comment must lead with 'snapshot YYYY-MM-DD:'")
    })
}

/// The line `/cost` prints beside a figure priced from yoyo's own table, or
/// `None` when that table did not price `model` (#1273): a `[model_pricing]`
/// override, a `YOAGENT_PRICES` rate that differs from ours, an id only the
/// hand rows in cost.rs price, or no price at all. yoagent's resolved table
/// does not say which layer an entry came from, so "ours priced it" is read
/// as "the rate in effect is the one `prices.json` lists for the id".
pub(crate) fn price_snapshot_line_with(
    overrides: &crate::config::ModelPricingOverrides,
    model: &str,
) -> Option<String> {
    if overrides.lookup(model).is_some() {
        return None;
    }
    let id = super::strip_router_prefix(model);
    let ours = unique_cost_for_id(yoyo_price_table(), id).map(|c| cost_row(&c))?;
    (yoagent_price_row(id) == Some(ours)).then(|| {
        format!(
            "rates: yoyo's offline price table, snapshot {} (a YOAGENT_PRICES file or [model_pricing] overrides it)",
            yoyo_price_snapshot()
        )
    })
}

/// `price_snapshot_line_with` under the user's configured overrides.
pub(crate) fn price_snapshot_line(model: &str) -> Option<String> {
    price_snapshot_line_with(super::model_pricing_overrides(), model)
}

/// yoyo's table price for `id` as `/cost` bills it, for tests that pin a
/// table-priced row: read from `yoyo_price_table()`, never hand-typed, so a
/// re-priced row in `prices.json` moves the expectation with it.
#[cfg(test)]
pub(crate) fn yoagent_builtin_row(id: &str) -> Option<(f64, f64, f64, f64)> {
    unique_cost_for_id(yoyo_price_table(), id).map(|c| cost_row(&c))
}

#[cfg(test)]
#[path = "yoagent_price_tests.rs"]
mod yoagent_price_tests;
