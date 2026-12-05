//! Tests for `yoagent_price.rs`: `/cost` prices through yoagent's table first,
//! and yoyo keeps no row yoagent shadows (#1012 slice 1, Day 251).

/// Every exact model id in yoyo's own price table (`builtin_model_pricing`'s
/// `==` and match-arm literals), read off the source
/// text with `//` comments dropped. `contains(..)` / `starts_with(..)` literals
/// are patterns, not ids, so they are not returned.
fn yoyo_exact_price_ids() -> Vec<String> {
    let cost_src = include_str!("../cost.rs");
    let start = cost_src
        .find("fn builtin_model_pricing(")
        .expect("builtin_model_pricing is in cost.rs");
    let body = &cost_src[start..];
    let body = &body[..body.find("\n}\n").expect("the fn ends")];
    let mut ids = Vec::new();
    for line in body.lines() {
        let code = line.split("//").next().unwrap_or("");
        let mut rest = code;
        while let Some(open) = rest.find('"') {
            let before = rest[..open].trim_end();
            let after_open = &rest[open + 1..];
            let Some(close) = after_open.find('"') else {
                break;
            };
            let lit = &after_open[..close];
            let pattern_or_call = ["contains(", "starts_with(", "yoagent_price_row("];
            if !pattern_or_call.iter().any(|p| before.ends_with(p)) {
                ids.push(lit.to_string());
            }
            rest = &after_open[close + 1..];
        }
    }
    ids
}

/// #1012 slice 1 (Day 251): yoagent's price wins for every id it prices, so a
/// yoyo row keyed on such an id exactly can never be reached and must be
/// deleted, not left to drift. Superseded claim, recorded rather than erased:
/// this read "Read from `PriceTable::builtin()`, so a yoagent upgrade that starts
/// pricing one of yoyo's ids reddens this test by name". Since Day 279 the first
/// source is yoyo's own `prices.json` (#1273; yoagent 0.28 has no prices), so
/// the test now reddens when a row is added to that file for an id the
/// hand-kept table also keys.
/// An id yoagent lists under several providers at different rates is not
/// shadowed (`unique_cost_for_id` falls through), and is skipped here too.
#[test]
fn no_yoyo_price_row_is_shadowed_by_yoagent() {
    let ids = yoyo_exact_price_ids();
    // Anti-vacuous: the scan must see the exact ids yoyo is known to keep.
    for kept in ["glm-4.7", "grok-4.6", "gemini-3.7-flash"] {
        assert!(ids.iter().any(|i| i == kept), "scan missed {kept}: {ids:?}");
    }
    assert!(
        !ids.iter().any(|i| i == "gpt-5.5"),
        "a starts_with literal is a pattern, not an id"
    );
    let shadowed: Vec<&String> = ids
        .iter()
        .filter(|id| super::yoagent_builtin_row(id).is_some())
        .collect();
    assert!(
        shadowed.is_empty(),
        "yoagent prices these ids, so yoyo's rows for them are unreachable; delete them: {shadowed:?}"
    );
}

/// #1012 slice 1 (Day 251): precedence is user override > yoagent's table >
/// yoyo's table. Expectations come from yoyo's `prices.json` table (yoagent
/// 0.28 removed `PriceTable::builtin()`, read here before #1273), not typed.
#[test]
fn cost_prices_through_yoagent_first_and_yoyo_only_for_the_rest() {
    let none = crate::config::ModelPricingOverrides::default();
    // yoyo's own table (#1273), installed as yoagent's fetched layer: yoagent
    // 0.28 removed `PriceTable::builtin()`, the table this test first read.
    let table = super::yoyo_price_table();
    // Every unambiguous id yoagent prices bills yoagent's row (bare and with a
    // router prefix yoyo strips). Count asserted, so this cannot pass on nothing.
    let mut checked = 0;
    for (_, id, _) in table.iter() {
        let Some(want) = super::yoagent_builtin_row(id) else {
            continue;
        };
        assert_eq!(
            crate::format::model_pricing_with(&none, id),
            Some(want),
            "{id}"
        );
        checked += 1;
    }
    assert!(checked >= 30, "only {checked} yoagent ids checked");
    assert_eq!(
        crate::format::model_pricing_with(&none, "deepseek/deepseek-v4-pro"),
        super::yoagent_builtin_row("deepseek-v4-pro")
    );
    // An id yoagent does not price still gets yoyo's own row.
    assert!(table.iter().all(|(_, id, _)| id != "glm-4.7"));
    assert_eq!(
        crate::format::model_pricing_with(&none, "glm-4.7"),
        Some((0.60, 0.0, 0.11, 2.20))
    );
    // A user override still beats yoagent.
    let overrides = crate::config::parse_model_pricing_from_config(
        "[model_pricing.\"deepseek-flash\"]\ninput = 9.0\noutput = 9.0\n",
    );
    assert!(!overrides.is_empty(), "fixture must parse to one override");
    assert_eq!(
        crate::format::model_pricing_with(&overrides, "deepseek-flash"),
        Some((9.0, 0.0, 0.0, 9.0))
    );
}

/// yoagent keys by (provider, id), yoyo by id: an id listed under two providers
/// at different rates is not guessed at. On yoagent 0.27.1 that is `gpt-6-luna`
/// (`openai` and `openai-decisions`); it falls through to yoyo's preset path.
#[test]
fn an_id_yoagent_prices_differently_per_provider_is_not_guessed() {
    use yoagent::provider::{CostConfig, PriceEntry, PriceTable};
    let mut t = PriceTable::new();
    t.insert("a", "m", PriceEntry::new(CostConfig::new(1.0, 2.0)))
        .expect("a valid fixture row");
    t.insert("b", "m", PriceEntry::new(CostConfig::new(1.0, 2.0)))
        .expect("a valid fixture row");
    assert_eq!(
        super::unique_cost_for_id(&t, "m"),
        Some(CostConfig::new(1.0, 2.0)),
        "equal rates under two providers are one price"
    );
    t.insert("c", "m", PriceEntry::new(CostConfig::new(3.0, 2.0)))
        .expect("a valid fixture row");
    assert_eq!(super::unique_cost_for_id(&t, "m"), None);
    assert_eq!(super::unique_cost_for_id(&t, "absent"), None);
    // The live specimen, so the rule is not only pinned on a fixture.
    let builtin = super::yoyo_price_table();
    let luna = builtin
        .iter()
        .filter(|(_, id, _)| *id == "gpt-6-luna")
        .count();
    assert!(luna >= 2, "gpt-6-luna is no longer multi-provider: {luna}");
    assert_eq!(super::yoagent_builtin_row("gpt-6-luna"), None);
    let none = crate::config::ModelPricingOverrides::default();
    assert!(crate::format::model_pricing_with(&none, "gpt-6-luna").is_some());
}

/// yoagent reads a zero cache rate as "bill at input"; yoyo's callers multiply
/// the rate as given, so the conversion substitutes the input rate.
#[test]
fn a_zero_yoagent_cache_rate_bills_at_the_input_rate() {
    let c = yoagent::provider::CostConfig::new(1.5, 7.5).with_cache_read(0.15);
    assert_eq!(super::cost_row(&c), (1.5, 1.5, 0.15, 7.5));
    // The real row with a zero cache_write (Google's flash), against yoagent's own bill.
    let entry = super::yoyo_price_table()
        .cost("google", "gemini-3.8-flash")
        .expect("yoyo's table prices gemini-3.8-flash");
    assert_eq!(entry.cache_write_per_million, 0.0);
    let usage = yoagent::Usage {
        input: 0,
        output: 0,
        cache_read: 0,
        cache_write: 1_000_000,
        total_tokens: 0,
    };
    let ours = crate::format::estimate_cost(&usage, "gemini-3.8-flash").unwrap();
    assert!((ours - entry.cost_usd(&usage)).abs() < 1e-9, "{ours}");
}

/// #1273: yoyo's own `prices.json` parses and still holds what it held when it
/// was copied from yoagent 0.27.9's bundled snapshot (Day 279), when a test
/// proved every entry equal to `PriceTable::builtin()`. yoagent 0.28 removed
/// `builtin()`, so this test (which replaced `yoyo_price_table_parses_and_
/// matches_yoagent_0_27_9` at the bump, Day 280) has no yoagent reference left:
/// it pins the row count and a few rows at their copied values. Drift from the
/// vendors' real prices is now caught by the price audit (#1012), not here, and
/// a rate change is an edit to `prices.json` named in its own commit (which
/// updates the spot rows below with it).
#[test]
fn yoyo_price_table_parses_and_keeps_the_rows_copied_from_yoagent_0_27_9() {
    use yoagent::provider::CostConfig;
    let ours = super::yoyo_price_table();
    assert_eq!(ours.len(), 47, "row count changed since the copy");
    for (provider, id, want) in [
        (
            "anthropic",
            "claude-opus-5-5",
            CostConfig::new(4.0, 20.0)
                .with_cache_read(0.2)
                .with_cache_write(5.0),
        ),
        (
            "anthropic",
            "claude-haiku-4-5",
            CostConfig::new(1.0, 5.0)
                .with_cache_read(0.1)
                .with_cache_write(1.25),
        ),
        (
            "google",
            "gemini-3.8-flash",
            CostConfig::new(1.5, 7.5).with_cache_read(0.15),
        ),
    ] {
        assert_eq!(ours.cost(provider, id), Some(want), "{provider}/{id}");
    }
    // A tiered row: the base band at the copy, and one tier above 272K prompt tokens.
    let sol = ours.entry("openai", "gpt-6-sol").expect("gpt-6-sol row");
    assert_eq!(sol.cost.input_per_million, 2.0, "{sol:?}");
    assert_eq!(sol.cost.output_per_million, 10.0, "{sol:?}");
    assert_eq!(sol.cost.cache_read_per_million, 0.2, "{sol:?}");
    assert_eq!(sol.cost.cache_write_per_million, 2.5, "{sol:?}");
    assert_eq!(sol.cost.context_tiers.len(), 1, "{sol:?}");
}

/// #1273: after `ensure_bundled_prices` (which now installs yoyo's table, not
/// yoagent's bundled snapshot), a Claude preset is priced, at exactly its row
/// in yoyo's table. Pricing is opt-in since yoagent 0.25, so `None` here would
/// mean the install turned nothing on.
#[test]
fn ensure_bundled_prices_prices_presets_from_yoyos_table() {
    crate::agent_builder::ensure_bundled_prices();
    for (id, config) in [
        (
            "claude-opus-5-5",
            yoagent::provider::ModelConfig::claude_opus_5_5(),
        ),
        (
            "claude-haiku-4-5",
            yoagent::provider::ModelConfig::claude_haiku_4_5(),
        ),
    ] {
        let row = super::yoyo_price_table()
            .entry("anthropic", id)
            .unwrap_or_else(|| panic!("{id}: no row in prices.json"));
        assert_eq!(config.cost.as_ref(), Some(&row.cost), "{id}");
    }
}

/// #1273 (Day 280): the child half of the user-file guard below. A no-op unless
/// the parent set `USER_FILE_CHILD_ENV` (and `YOAGENT_PRICES`) on this process.
const USER_FILE_CHILD_ENV: &str = "YOYO_PRICES_USER_FILE_CHILD";
const USER_FILE_CHILD_TEST: &str =
    "format::cost::yoagent_price::yoagent_price_tests::yoagent_prices_user_file_child";

#[test]
fn yoagent_prices_user_file_child() {
    if std::env::var(USER_FILE_CHILD_ENV).is_err() {
        return;
    }
    crate::agent_builder::ensure_bundled_prices();
    let none = crate::config::ModelPricingOverrides::default();
    let row = |id: &str| crate::format::model_pricing_with(&none, id);
    let preset = yoagent::provider::ModelConfig::claude_opus_5_5().cost;
    let line = |id: &str| super::price_snapshot_line_with(&none, id);
    println!(
        "PRICE\topus\t{:?}\nPRICE\thaiku\t{:?}\nPRICE\tpreset\t{:?}\nPRICE\topus-line\t{:?}\nPRICE\thaiku-line\t{:?}",
        row("claude-opus-5-5"),
        row("claude-haiku-4-5"),
        preset.map(|c| (c.input_per_million, c.output_per_million)),
        line("claude-opus-5-5"),
        line("claude-haiku-4-5"),
    );
}

/// #1273 (Day 280), pinned on yoagent 0.27.9 before the 0.28 bump: a user's
/// `YOAGENT_PRICES` file still wins over yoyo's own table (`ensure_bundled_prices`
/// installs yoyo's table as yoagent's *fetched* layer, under the user layer), for
/// `/cost` and for the preset an agent is built from; an id the file does not
/// name still bills at yoyo's table rate. The price state is process-wide and
/// `YOAGENT_PRICES` is read once, so this runs in a child process with its own
/// env (the `providers_key_tests.rs` pattern). Positive control (Day 280): making
/// `ensure_bundled_prices` call `install_override` instead (which replaces the
/// user layer) fails this test by name.
#[test]
fn a_yoagent_prices_user_file_beats_yoyos_price_table() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("prices.json");
    std::fs::write(
        &path,
        r#"{"schema":1,"providers":{"anthropic":{"claude-opus-5-5":{"input":99.0,"output":199.0}}}}"#,
    )
    .expect("write the user price file");
    let out = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            USER_FILE_CHILD_TEST,
            "--exact",
            "--nocapture",
            "--test-threads=1",
        ])
        .env(USER_FILE_CHILD_ENV, "1")
        .env("YOAGENT_PRICES", &path)
        .output()
        .expect("re-run the test binary as the child");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success(), "child failed:\n{stdout}");
    let field = |key: &str| -> String {
        stdout
            .lines()
            .filter_map(|l| l.split_once("PRICE\t").map(|(_, r)| r))
            .find_map(|r| r.strip_prefix(&format!("{key}\t")).map(str::to_string))
            .unwrap_or_else(|| panic!("child printed no {key} row:\n{stdout}"))
    };
    // The file has no cache rates, so cache bills at the input rate.
    assert_eq!(field("opus"), "Some((99.0, 99.0, 99.0, 199.0))", "{stdout}");
    assert_eq!(field("preset"), "Some((99.0, 199.0))", "{stdout}");
    let haiku = super::yoagent_builtin_row("claude-haiku-4-5").expect("haiku in prices.json");
    assert_eq!(field("haiku"), format!("{:?}", Some(haiku)), "{stdout}");
    // #1273: the dated line follows the layer that priced the id. The user's
    // file priced opus, so /cost must not call its rate yoyo's snapshot;
    // haiku still bills from prices.json, so its figure carries the date.
    assert_eq!(field("opus-line"), "None", "{stdout}");
    let want = super::price_snapshot_line_with(&Default::default(), "claude-haiku-4-5");
    assert!(want.is_some(), "haiku must carry the line in the parent");
    assert_eq!(field("haiku-line"), format!("{want:?}"), "{stdout}");
}

/// #1273 (Day 280): `/cost` dates a figure priced from yoyo's own table, and
/// the date is read from `prices.json` (its comment's leading
/// `snapshot YYYY-MM-DD:`), never typed a second time in src/. The expected
/// date here is parsed from the file with serde_json independently of
/// `yoyo_price_snapshot`, so re-dating the file moves both together, while a
/// parser that drifts from the file's shape fails by name.
#[test]
fn cost_snapshot_line_reads_the_table_date() {
    let file: serde_json::Value =
        serde_json::from_str(include_str!("prices.json")).expect("prices.json is JSON");
    let comment = file["comment"].as_str().expect("prices.json has a comment");
    let (head, _) = comment
        .split_once(':')
        .expect("the comment leads with 'snapshot YYYY-MM-DD:'");
    let date = head
        .strip_prefix("snapshot ")
        .expect("the comment leads with 'snapshot '");
    assert_eq!(super::yoyo_price_snapshot(), date);
    assert_eq!(date.len(), 10, "{date:?} is not YYYY-MM-DD");

    // A table-priced id gets the line, carrying that date and the way out.
    let none = crate::config::ModelPricingOverrides::default();
    let line = super::price_snapshot_line_with(&none, "claude-haiku-4-5")
        .expect("haiku is priced from prices.json");
    assert!(line.contains(&format!("snapshot {date}")), "{line}");
    assert!(line.contains("YOAGENT_PRICES"), "{line}");

    // Near misses that must stay silent: an id nothing prices, an id only
    // yoyo's hand rows in cost.rs price, and a `[model_pricing]` override.
    assert_eq!(
        super::price_snapshot_line_with(&none, "no-such-model-xyz"),
        None
    );
    let hand_only = yoyo_exact_price_ids()
        .into_iter()
        .find(|id| super::yoagent_builtin_row(id).is_none())
        .expect("cost.rs still has a hand row prices.json lacks");
    assert!(
        crate::format::model_pricing_with(&none, &hand_only).is_some(),
        "{hand_only} must be priced (by the hand rows) for this near miss to mean anything"
    );
    assert_eq!(
        super::price_snapshot_line_with(&none, &hand_only),
        None,
        "{hand_only}"
    );
    let overridden = crate::config::parse_model_pricing_from_config(
        "[model_pricing.\"claude-haiku-4-5\"]\ninput = 1.0\noutput = 2.0\n",
    );
    assert_eq!(
        super::price_snapshot_line_with(&overridden, "claude-haiku-4-5"),
        None
    );
}
