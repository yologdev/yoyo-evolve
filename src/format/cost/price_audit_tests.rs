//! Price-drift alarm, general sweep — do the cost table's hardcoded `f64` rows
//! still agree with an external catalogue?
//!
//! # Why this exists, and what it is NOT
//!
//! `builtin_model_pricing` (the parent module) is ~200 lines of `f64` literals.
//! When a vendor reprices, yoyo keeps charging the old numbers in every `cost_usd`
//! it prints and every `/cost` a user reads, and **nothing in the repo notices**.
//! That is not hypothetical: one served model was priced 3.7x apart under two ids
//! (`deepseek-v4-flash` riding `deepseek-r1`'s row) until Day 204, found by a human
//! reading, not by a mechanism (#937).
//!
//! yoagent hit the identical class and shipped `tests/price_audit.rs` in response;
//! this file ports that *shape*, not that table.
//!
//! **A test that agrees with the table is vacuous against drift, because the table
//! is what drifts.** So the only thing that can find a reprice is a source the
//! table does not author — here, [models.dev](https://models.dev/api.json), an
//! MIT-licensed JSON catalogue.
//!
//! Two properties this instrument deliberately does not have:
//!
//! - **It never auto-updates the table.** A failure is a *drift alarm* that sends
//!   a human to the vendor's own pricing page. models.dev is community-maintained
//!   and therefore not authoritative; if the two disagree, the answer is "go read
//!   the vendor", never "copy the catalogue".
//! - **It does not fold states together.** A row the catalogue carries that yoyo
//!   cannot price is `unpriced` — never a match and never a silent drop. That is
//!   the difference between a coverage gap and a clean audit.
//!
//! # How to run it
//!
//! ```text
//! cargo test audit_table_against_models_dev -- --ignored --nocapture
//! ```
//!
//! It is `#[ignore]`d because it needs the network, so it never runs in CI; the
//! release checklist (`skills/release/SKILL.md`) is what makes it fire before a
//! publish. Everything else in this file is offline and runs on every `cargo test`.

use super::{model_pricing_overrides, model_pricing_with};

/// The four rates yoyo tracks per model, in yoyo's own order:
/// `(input, cache_write, cache_read, output)` per MTok. Named because the tuple
/// appears in every signature here and an anonymous `(f64, f64, f64, f64)` at a
/// call site is four numbers whose order nobody can check by reading.
type Rates = (f64, f64, f64, f64);

/// The table's price for a yoyo model id, with no user overrides — exactly what
/// a run with no `[model_pricing]` config sees. `model_pricing` itself is
/// test-private inside the parent module's `mod tests`, so this goes through the
/// public resolver rather than reaching into a sibling.
fn price_of(yoyo_id: &str) -> Option<Rates> {
    model_pricing_with(model_pricing_overrides(), yoyo_id)
}

/// [models.dev](https://github.com/anomalyco/models.dev)'s full catalogue, one JSON
/// document for every provider. Chosen over the alternatives because it carries
/// `cache_read` *and* `cache_write`, which the cost table needs and many aggregators omit.
const MODELS_DEV_URL: &str = "https://models.dev/api.json";

/// Two rates count as the same price when they are within this *relative* distance.
///
/// Relative rather than absolute, and 1% rather than 0: vendor pages round, and
/// catalogue aggregators disagree with each other in the third decimal (0.003 vs
/// 0.003625 for DeepSeek's cache read is a real pair — a 20.8% gap on a rate that
/// is a rounding artefact at the *third* decimal of a dollar). Exact equality
/// would therefore false-positive on rows that are not repricing at all, and an
/// alarm that cries on every run gets trained out of use — the failure mode where
/// the instrument is present and unread, which is strictly worse than absent.
///
/// 1% is tight enough that a real repricing (DeepSeek's flash row moving
/// 0.15 → 0.20 is +33%; the Day-204 bug was +267% on input) is never absorbed.
const REL_TOL: f64 = 0.01;

/// One row of the external catalogue, already reduced to the four rates yoyo tracks,
/// in **yoyo's own tuple order**: `(input, cache_write, cache_read, output)` per MTok.
///
/// `provider` is carried so the network test can resolve a catalogue id back to a
/// yoyo id — the same id string can exist under two catalogue providers.
#[derive(Debug, Clone, PartialEq)]
struct CatalogueRow {
    provider: String,
    id: String,
    price: Rates,
}

impl CatalogueRow {
    /// The join key between the two sides: `provider/id`.
    ///
    /// Both halves are load-bearing. Joining on the bare id would work *today*
    /// (measured 2026-09-23 against the live catalogue: zero ids appear under
    /// more than one of the nine mapped providers) and would break silently the
    /// day two of them share a model name — comparing one provider's model
    /// against another provider's price and reporting the difference as drift.
    /// A join that happens to hold is not an enforcement, so the key carries the
    /// provider by construction and the day it matters is a miss, not a wrong
    /// answer.
    fn key(&self) -> String {
        format!("{}/{}", self.provider, self.id)
    }
}

/// What an audit found. Nothing is folded: a row yoyo does not price is `unpriced`,
/// never a match and never a silent drop.
#[derive(Debug, Default, PartialEq)]
struct AuditReport {
    /// Rows present in BOTH sides.
    compared: usize,
    /// Of those, within [`REL_TOL`].
    matched: usize,
    /// `(id, ours, theirs)` — named, because "drift detected" without the id and
    /// both readings is a message nobody can act on. A row lands here when a
    /// *rate* moved: input, cache write or output.
    drifted: Vec<(String, Rates, Rates)>,
    /// Rows where the **only** cell that differs is `cache_read`, which the table
    /// deliberately leaves at `0.0` for providers whose caching it does not model
    /// (the parent module documents that convention).
    ///
    /// Reported as its own count rather than folded into `drifted`, and neither
    /// hidden nor failed. Folding it in buries a real repricing among rows whose
    /// input/output are byte-identical — measured 2026-09-23, that was 11 of the
    /// 20 rows that fired on the first run. Hiding it would be worse: when a
    /// provider serves a cached prompt, yoyo genuinely under-reports the cost.
    /// So the count is the honest statement that the table is short a rate the
    /// provider does charge, and it is printed on every run.
    cache_read_only: Vec<String>,
    /// Catalogue ids yoyo cannot price at all.
    unpriced: Vec<String>,
}

/// Are two rates the same price, to a relative tolerance?
///
/// An exact zero on both sides is a match (yoyo's `cache_write` is legitimately
/// `0.0` for providers that do not bill cache writes, and so is an absent
/// catalogue cell); zero on one side only is a drift unless the other side is
/// also within tolerance of zero, which it cannot be by construction.
fn within_rel_tolerance(a: f64, b: f64, rel_tol: f64) -> bool {
    if a == b {
        return true;
    }
    let scale = a.abs().max(b.abs());
    if scale == 0.0 {
        return true;
    }
    (a - b).abs() / scale <= rel_tol
}

/// All four cells must agree. A single-cell comparator would report a row as
/// matched while its output rate has doubled.
fn cells_within(ours: Rates, theirs: Rates, rel_tol: f64) -> bool {
    within_rel_tolerance(ours.0, theirs.0, rel_tol)
        && within_rel_tolerance(ours.1, theirs.1, rel_tol)
        && within_rel_tolerance(ours.2, theirs.2, rel_tol)
        && within_rel_tolerance(ours.3, theirs.3, rel_tol)
}

/// True when the two readings agree on input, cache write and output, and differ
/// only on `cache_read` — i.e. the one cell this table intentionally leaves at
/// `0.0` for providers whose caching it does not model.
///
/// Stated as "the other three agree" rather than "cache_read differs" on purpose:
/// a row that also moved its input or output rate is a repricing and must not be
/// absorbed here.
///
/// **And `ours.2 == 0.0` is a conjunct, not an assumption (#1004).** The bucket
/// exists for the cell the table *leaves at zero*; a NONZERO cache_read the
/// table did model, and models.dev says is wrong, is a repricing. Without this
/// conjunct `claude-sonnet-5-5` (ours 0.2, models.dev 0.1) was filed here and
/// never reached the `drifted` assertion — the doc said "the one cell this table
/// intentionally leaves at 0.0" and the code never checked the 0.0.
fn only_cache_read_differs(ours: Rates, theirs: Rates, rel_tol: f64) -> bool {
    ours.2 == 0.0
        && within_rel_tolerance(ours.0, theirs.0, rel_tol)
        && within_rel_tolerance(ours.1, theirs.1, rel_tol)
        && within_rel_tolerance(ours.3, theirs.3, rel_tol)
        && !within_rel_tolerance(ours.2, theirs.2, rel_tol)
}

/// The one per-row verdict. Both the summary buckets in [`compare_catalogue`]
/// and the per-row `state` column of the live audit print from this, so two
/// lines of one report cannot disagree about the same row (before #1004 the
/// column said `DRIFT` for a row the summary filed under `cache_read_only`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RowState {
    Match,
    CacheReadOnly,
    Drift,
}

impl RowState {
    /// The word the per-row column prints, named after the summary's buckets.
    fn label(self) -> &'static str {
        match self {
            RowState::Match => "match",
            RowState::CacheReadOnly => "cache_read_only",
            RowState::Drift => "DRIFT",
        }
    }
}

fn classify_row(ours: Rates, theirs: Rates, rel_tol: f64) -> RowState {
    if cells_within(ours, theirs, rel_tol) {
        RowState::Match
    } else if only_cache_read_differs(ours, theirs, rel_tol) {
        RowState::CacheReadOnly
    } else {
        RowState::Drift
    }
}

/// The whole comparison, with the network removed — feed it two lists and it says
/// what disagrees. Pure, so the offline tests below are the real specification of
/// the alarm's behaviour and the network test is only its transport.
///
/// Both sides are keyed by [`CatalogueRow::key`] (`provider/id`); the `ours` side
/// arrives that way from [`ours_from_catalogue`].
fn compare_catalogue(
    ours: &[(String, Rates)],
    catalogue: &[CatalogueRow],
    rel_tol: f64,
) -> AuditReport {
    let mut report = AuditReport::default();
    for row in catalogue {
        let key = row.key();
        match ours.iter().find(|(id, _)| *id == key) {
            // Not priced by yoyo at all: a coverage gap, reported as one, and
            // deliberately NOT counted as compared — counting it either way would
            // let a fully-priced-looking audit contain zero real comparisons.
            None => report.unpriced.push(key),
            Some((_, our_price)) => {
                report.compared += 1;
                match classify_row(*our_price, row.price, rel_tol) {
                    RowState::Match => report.matched += 1,
                    // Every other rate agrees and the table left cache_read at
                    // 0.0, so this is the known coverage gap, not a repricing.
                    RowState::CacheReadOnly => report.cache_read_only.push(key),
                    RowState::Drift => report.drifted.push((key, *our_price, row.price)),
                }
            }
        }
    }
    report
}

// ---------------------------------------------------------------------------
// Catalogue id -> yoyo id
// ---------------------------------------------------------------------------

/// Providers yoyo prices *and* models.dev keys by the same name.
///
/// Deliberately a short explicit list rather than a sweep of all 223 catalogue
/// providers: an aggregator provider (`openrouter`) keys models by a *prefixed*
/// id, and several yoyo providers (`ollama`, `bedrock`, `github`) have no
/// one-to-one catalogue counterpart at all. Sweeping everything would compare
/// ids that name different things — the confident-wrong-diagnosis shape this
/// repo keeps recording.
const PROVIDER_KEYS: &[&str] = &[
    "anthropic",
    "openai",
    "google",
    "deepseek",
    "xai",
    "mistral",
    "groq",
    "cerebras",
    "zai",
];

/// Catalogue ids that name the *same model* as a differently-spelled yoyo id.
///
/// Small and explicit on purpose. Every entry is a claim that two spellings are
/// one model, and a wrong entry would compare two different models' prices and
/// call the difference drift — so this stays a hand-checked table rather than a
/// fuzzy matcher over ids.
///
/// Empty since Day 237 (#1021): it held `gemini-3-pro`/`-flash` -> `gemini-3.0-*`,
/// but no yoyo list ships `gemini-3.0-*` any more (Google's model page never
/// named them), so the catalogue spelling is now the one yoyo prices.
const ID_ALIASES: &[(&str, &str)] = &[];

/// Strip a release-date suffix and any `provider/` prefix from a catalogue id.
///
/// `claude-haiku-4-5-20251001` and `claude-haiku-4-5-2025-10-01` both name the
/// model yoyo ships as `claude-haiku-4-5`, and the catalogue carries both
/// spellings across providers. Slice-free: everything is found with
/// `rsplit_once('-')`, so no byte index can land inside a multi-byte character
/// (the #250 rule — `&id[..n]` panics on a non-ASCII id).
fn normalize_catalogue_id(id: &str) -> &str {
    let id = match id.rsplit_once('/') {
        Some((_, tail)) => tail,
        None => id,
    };
    let Some((head, tail)) = id.rsplit_once('-') else {
        return id;
    };
    // `-YYYYMMDD`
    if tail.len() == 8 && tail.bytes().all(|b| b.is_ascii_digit()) {
        return head;
    }
    // `-YYYY-MM-DD` — the tail is the day, and `head` ends `-YYYY-MM`.
    if tail.len() == 2 && tail.bytes().all(|b| b.is_ascii_digit()) {
        if let Some((h2, t2)) = head.rsplit_once('-') {
            if t2.len() == 2 && t2.bytes().all(|b| b.is_ascii_digit()) {
                if let Some((h3, t3)) = h2.rsplit_once('-') {
                    if t3.len() == 4 && t3.bytes().all(|b| b.is_ascii_digit()) {
                        return h3;
                    }
                }
            }
        }
    }
    id
}

/// The yoyo-side id to price this catalogue row by, or `None` when yoyo cannot
/// price it.
///
/// **"Can yoyo price this?" is asked of the resolver `/cost` uses** —
/// [`price_of`], i.e. `model_pricing_with` → `builtin_model_pricing`, which
/// strips router prefixes and consults `anthropic_preset` before the `f64` arms.
/// It is deliberately NOT asked of `known_models_for_provider`'s literal list.
///
/// Superseded claim, recorded rather than erased (#1003, Day 222): this function
/// used to say "Only ids yoyo *ships* (`known_models_for_provider`) are compared",
/// on the grounds that comparing what a fuzzy `contains` arm produces would
/// "manufacture drift out of a substring". That population was enumerated by a
/// list that is not the thing being checked: `/cost` prices whatever the
/// resolver prices, list or no list, so `claude-opus-5-5`, `claude-sonnet-5-5`,
/// `claude-fable-5-1` and `claude-haiku-5-5` — all billed by `/cost`, three of
/// them billed WRONG — were filed as "coverage gap" and never compared. A
/// substring arm that prices a catalogue row is not manufactured drift; it is
/// the number a user of that model is shown, and the alarm exists for it.
///
/// Two things are kept from before. The provider must be one this audit reads
/// ([`PROVIDER_KEYS`]), so an aggregator's re-listing is still a coverage gap
/// and `provider` stays part of the key; and [`ID_ALIASES`] still translates a
/// catalogue spelling to the spelling yoyo prices.
fn yoyo_id_for<'a>(provider: &str, catalogue_id: &'a str) -> Option<&'a str> {
    if !PROVIDER_KEYS.contains(&provider) {
        return None;
    }
    let normalized = normalize_catalogue_id(catalogue_id);
    let yoyo_id = ID_ALIASES
        .iter()
        .find(|(cat, _)| *cat == normalized)
        .map_or(normalized, |(_, yoyo_id)| *yoyo_id);
    price_of(yoyo_id).map(|_| yoyo_id)
}

// ---------------------------------------------------------------------------
// Transport
// ---------------------------------------------------------------------------

/// "Could not check" must not read as "checked; clean" — the standing repo rule
/// the harness lint states for `evolve.sh`, applied here: a failed fetch is a
/// loud, named failure.
fn audit_did_not_run(err: &str) -> String {
    format!(
        "PRICE DRIFT AUDIT DID NOT RUN — the pricing table is UNVERIFIED against {MODELS_DEV_URL}, \
         which is not the same as checked and clean.\n\
         fetch/parse failure: {err}\n\
         Fix the network or the payload, then re-run: \
         cargo test audit_table_against_models_dev -- --ignored --nocapture"
    )
}

/// Fetch the catalogue. `curl` rather than a new dependency: this runs by hand
/// before a release, and `serde_json` is already what parses the reply.
fn fetch_models_dev_json() -> Result<String, String> {
    let out = std::process::Command::new("curl")
        .args(["-sSL", "--max-time", "60", "--fail", MODELS_DEV_URL])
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

/// What [`parse_catalogue`] read: the comparable rows, plus the count of
/// catalogue entries that publish no `cost` object at all.
///
/// The second number is a **state, not a skip**. models.dev carries non-text
/// entries (image and TTS models) whose only costing is per image, and they are
/// simply not comparable to a per-MTok rate — measured 2026-09-23 against the
/// live catalogue, `openai.chatgpt-image-latest` is one. Dropping them silently
/// would shrink the denominator invisibly; failing on them would make the audit
/// unrunnable. So they are counted and printed, and the count is what a reader
/// checks against their own expectation of the catalogue.
#[derive(Debug)]
struct ParsedCatalogue {
    rows: Vec<CatalogueRow>,
    /// Entries in the swept providers that carry no `cost` object.
    no_cost_published: usize,
}

/// Parse the catalogue down to the rows in providers yoyo prices.
///
/// `reasoning` is deliberately neither read nor compared: for DeepSeek it
/// duplicates `output`, and one fact compared twice is two chances to disagree
/// over one number. A missing *cell* is filled with `0.0` rather than treated as
/// a structure change — and a renamed cell is caught loudly rather than
/// silently, because it makes the cell read `0.0` and the row then drifts.
fn parse_catalogue(json: &str) -> Result<ParsedCatalogue, String> {
    let root: serde_json::Value =
        serde_json::from_str(json).map_err(|e| format!("models.dev payload was not JSON: {e}"))?;
    let root = root
        .as_object()
        .ok_or_else(|| "models.dev payload was not a JSON object".to_string())?;

    let mut rows = Vec::new();
    let mut no_cost_published = 0usize;
    for provider in PROVIDER_KEYS {
        let Some(models) = root
            .get(*provider)
            .and_then(|p| p.get("models"))
            .and_then(|m| m.as_object())
        else {
            // A renamed provider key is a FAILED audit, not an empty one — the
            // silent-drop direction. The caller turns this into a loud failure.
            return Err(format!(
                "models.dev payload has no `{provider}.models` object — a moved, renamed or \
                 dropped provider key would silently shrink this audit to nothing"
            ));
        };
        for (id, entry) in models {
            let Some(cost) = entry.get("cost").and_then(|c| c.as_object()) else {
                // Priced per image / per second, or not priced at all: not a
                // per-MTok row and not comparable. Counted, never dropped.
                no_cost_published += 1;
                continue;
            };
            let cell =
                |name: &str| -> f64 { cost.get(name).and_then(|v| v.as_f64()).unwrap_or(0.0) };
            rows.push(CatalogueRow {
                provider: (*provider).to_string(),
                id: id.clone(),
                // yoyo's order: (input, cache_write, cache_read, output).
                price: (
                    cell("input"),
                    cell("cache_write"),
                    cell("cache_read"),
                    cell("output"),
                ),
            });
        }
    }
    rows.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(ParsedCatalogue {
        rows,
        no_cost_published,
    })
}

/// Build the yoyo side of the comparison: every catalogue row this repo can
/// actually price, keyed by the *catalogue* id so the two sides join on one key.
fn ours_from_catalogue(catalogue: &[CatalogueRow]) -> Vec<(String, Rates)> {
    catalogue
        .iter()
        .filter_map(|row| {
            let yoyo_id = yoyo_id_for(&row.provider, &row.id)?;
            price_of(yoyo_id).map(|price| (row.key(), price))
        })
        .collect()
}

/// Which of the table's own shipped ids the source never mentions, and how many
/// ids that question was asked of.
struct Unaudited {
    /// `provider/id` labels of shipped ids no catalogue row maps to.
    ids: Vec<String>,
    /// The size of the population the question was asked of, reported so an
    /// EMPTY ANSWER can never be read as an empty question.
    examined: usize,
}

/// Table rows the source does not carry — the direction the comparator above is
/// **structurally blind to**, and the reason this exists.
///
/// `ours_from_catalogue` builds its list *from* the catalogue, so every row it
/// hands `compare_catalogue` is by construction a row the source carried. A table
/// arm models.dev says nothing about never enters the comparison at all, and an
/// omission that reports nothing looks exactly like a clean bill: *a detector
/// reports the leaks it happens to trigger and certifies nothing by its silence*.
/// So the audited population is enumerated from the repo's own side here, and the
/// ids the source omits are named **with the count they were drawn from**.
///
/// **The population's bound is stated rather than implied:** it is the ids
/// [`crate::providers::known_models_for_provider`] ships for [`PROVIDER_KEYS`],
/// which is the repo's single authority for "a model id we support". Arms reached
/// by a `contains` match that no provider table lists — the Day-204 alarm's
/// `UNAUDITED_DEEPSEEK_ARMS` are exactly those — sit outside this enumeration and
/// are reported by that alarm, not silently counted as audited here.
fn unaudited_shipped_rows(catalogue: &[CatalogueRow]) -> Unaudited {
    let mut ids = Vec::new();
    let mut examined = 0usize;
    for provider in PROVIDER_KEYS {
        for shipped in crate::providers::known_models_for_provider(provider) {
            examined += 1;
            let carried = catalogue.iter().any(|candidate| {
                candidate.provider == *provider
                    && yoyo_id_for(candidate.provider.as_str(), &candidate.id) == Some(*shipped)
            });
            if !carried {
                ids.push(format!("{provider}/{shipped}"));
            }
        }
    }
    Unaudited { ids, examined }
}

/// The alarm. Network-only, `#[ignore]`d, **never in CI**.
///
/// Read it before a release: paste the summary line into the release notes, and
/// on any `drifted > 0` go read the vendor's pricing page *before publishing*.
/// The number is the alarm; the decision is a human's.
#[test]
#[ignore = "network: fetches models.dev; run before a release, never in CI"]
fn audit_table_against_models_dev() {
    let json = fetch_models_dev_json().unwrap_or_else(|e| panic!("{}", audit_did_not_run(&e)));
    let ParsedCatalogue {
        rows: catalogue,
        no_cost_published,
    } = parse_catalogue(&json).unwrap_or_else(|e| panic!("{}", audit_did_not_run(&e)));

    // ANTI-VACUOUS: an empty payload must fail loudly rather than pass green over
    // nothing. This is the failure the whole repo keeps recording.
    assert!(
        !catalogue.is_empty(),
        "models.dev returned zero rows for the providers yoyo prices — a restructured payload \
         is a FAILED audit, not a clean one"
    );

    let ours = ours_from_catalogue(&catalogue);
    let report = compare_catalogue(&ours, &catalogue, REL_TOL);

    println!("\n{:<44} {:<28} {:<28} state", "id", "yoyo", "models.dev");
    println!("{}", "-".repeat(120));
    for row in &catalogue {
        let Some(yoyo_id) = yoyo_id_for(&row.provider, &row.id) else {
            continue;
        };
        let Some(our) = price_of(yoyo_id) else {
            continue;
        };
        // Same classifier as the summary below, so the column and the counts agree.
        let state = classify_row(our, row.price, REL_TOL).label();
        println!(
            "{:<44} {:<28} {:<28} {}",
            row.key(),
            format!("{:?}", our),
            format!("{:?}", row.price),
            state
        );
    }

    // Coverage gaps printed with counts, never silently skipped: a mapping the
    // instrument cannot see is a hole it cannot report. Bounded sample so a
    // few-hundred-row catalogue stays readable.
    const UNPRICED_SAMPLE: usize = 12;
    println!(
        "\nprice audit: {} catalogue row(s) yoyo cannot price (coverage gap, not a failure). \
         First {}: {:?}",
        report.unpriced.len(),
        UNPRICED_SAMPLE.min(report.unpriced.len()),
        &report.unpriced[..UNPRICED_SAMPLE.min(report.unpriced.len())]
    );
    println!(
        "price audit: {} row(s) differ ONLY in `cache_read` — the cell the table leaves at 0.0 \
         for providers whose caching it does not model; every other rate agrees: {:?}",
        report.cache_read_only.len(),
        report.cache_read_only
    );
    println!(
        "price audit: {no_cost_published} catalogue entry/entries publish no `cost` object \
         (priced per image or per second) and are not comparable to a per-MTok rate"
    );

    // The other direction, and the one the comparator above cannot reach: table
    // rows the SOURCE never mentions. Silence is `not audited`, never `correct`.
    let unaudited = unaudited_shipped_rows(&catalogue);
    const UNAUDITED_SAMPLE: usize = 12;
    println!(
        "price audit: {} of {} shipped id(s) are NOT carried by models.dev — silence is \
         `not audited`, never `correct`; first {}: {:?}",
        unaudited.ids.len(),
        unaudited.examined,
        UNAUDITED_SAMPLE.min(unaudited.ids.len()),
        &unaudited.ids[..UNAUDITED_SAMPLE.min(unaudited.ids.len())]
    );
    assert!(
        unaudited.examined > 0,
        "the unaudited-row census examined ZERO shipped ids — a provider table that resolves \
         to nothing is a FAILED audit, not a clean one"
    );

    println!(
        "price audit: SUMMARY compared {}, matched {}, drifted {}, cache_read_only {}, unpriced {} \
         of {} catalogue rows (rel_tol {}%)",
        report.compared,
        report.matched,
        report.drifted.len(),
        report.cache_read_only.len(),
        report.unpriced.len(),
        catalogue.len(),
        REL_TOL * 100.0
    );

    // A run that compared nothing is the vacuous green this file exists to refuse.
    assert!(
        report.compared > 0,
        "the audit compared ZERO rows — a shrunk catalogue or a broken id mapping is a FAILED \
         audit, not a clean one (unpriced {} of {})",
        report.unpriced.len(),
        catalogue.len()
    );

    assert!(
        report.drifted.is_empty(),
        "PRICE DRIFT ALARM — {} row(s) disagree between the pricing table and models.dev:\n  {}\n\
         This is a drift alarm, not a gate: read the vendor's own pricing page and decide. \
         Do NOT auto-patch the pricing constants, and do NOT edit this test's expectation to \
         agree — a test that agrees with the table is vacuous against drift, because the table \
         is what drifted (#937).",
        report.drifted.len(),
        report
            .drifted
            .iter()
            .map(|(id, ours, theirs)| format!("{id}: table {ours:?} vs models.dev {theirs:?}"))
            .collect::<Vec<_>>()
            .join("\n  ")
    );
}

// ---------------------------------------------------------------------------
// Offline tests — the comparator's real specification
// ---------------------------------------------------------------------------

/// A fixture catalogue: three rows, each with a distinct price shape.
fn fixture_catalogue() -> Vec<CatalogueRow> {
    vec![
        row("deepseek", "alpha", (1.0, 0.0, 0.1, 2.0)),
        row("deepseek", "beta", (3.0, 0.0, 0.0, 15.0)),
        row("anthropic", "gamma", (5.0, 6.25, 0.5, 25.0)),
    ]
}

/// The yoyo side that agrees with [`fixture_catalogue`] exactly, keyed the way
/// the comparator joins.
///
/// Built from [`CatalogueRow::key`] directly rather than through
/// [`ours_from_catalogue`] on purpose: the resolver only prices ids this repo
/// actually ships, and these fixtures are deliberately *not* real models — the
/// comparator's specification must not depend on the table whose drift it detects.
fn fixture_ours() -> Vec<(String, Rates)> {
    fixture_catalogue()
        .into_iter()
        .map(|row| (row.key(), row.price))
        .collect()
}

/// A catalogue row, spelled the way every fixture below spells one.
fn row(provider: &str, id: &str, price: Rates) -> CatalogueRow {
    CatalogueRow {
        provider: provider.to_string(),
        id: id.to_string(),
        price,
    }
}

/// **Requirement 1 — anti-vacuous first.** A comparator over two empty lists
/// reports "no drift" and has checked nothing; the repo has recorded that
/// exact failure shape many times. `compared > 0` is asserted *before* anything
/// about `drifted`, so a version of `compare_catalogue` that silently skips
/// every row cannot pass this file.
#[test]
fn comparator_is_anti_vacuous_before_it_is_anything_else() {
    let report = compare_catalogue(&fixture_ours(), &fixture_catalogue(), REL_TOL);
    assert!(
        report.compared > 0,
        "the comparator compared nothing — every other assertion in this file would be vacuous"
    );
    assert_eq!(report.compared, 3, "all three fixture rows are priced");
    assert_eq!(report.matched, 3);
    assert!(report.drifted.is_empty());
    assert!(report.unpriced.is_empty());
}

/// **Requirement 2 — drift is named, exactly.** Perturb ONE row beyond
/// tolerance: exactly that id drifts, and every other row is still matched.
#[test]
fn drift_names_the_perturbed_row_and_only_that_row() {
    let mut ours = fixture_ours();
    // beta: output 15.0 -> 20.0, a +25% repricing, far outside REL_TOL.
    ours[1].1 .3 = 20.0;

    let report = compare_catalogue(&ours, &fixture_catalogue(), REL_TOL);
    assert_eq!(report.compared, 3);
    assert_eq!(report.drifted.len(), 1, "exactly one row moved");
    assert_eq!(
        report.drifted[0].0, "deepseek/beta",
        "and it is the perturbed row, named by the key both sides join on"
    );
    assert_eq!(report.drifted[0].1, (3.0, 0.0, 0.0, 20.0), "ours, named");
    assert_eq!(report.drifted[0].2, (3.0, 0.0, 0.0, 15.0), "theirs, named");
    assert_eq!(
        report.matched, 2,
        "the other two rows must still be matched, not swallowed by the drift"
    );
}

/// **Requirement 3 — near-miss guard, whole value.** A row INSIDE tolerance
/// produces no drift, and the whole report is compared with `assert_eq!` against
/// a full literal — not a `contains`, which would pass on a report that also
/// drifted something else.
///
/// A tolerance that swallows everything is this comparator's own blind spot, so
/// the second half asserts the same 0.4% gap DOES drift once the tolerance is
/// tightened to 0 — i.e. the tolerance is what absorbed it, not the comparator
/// ignoring the cell.
#[test]
fn a_row_inside_tolerance_does_not_drift_but_the_boundary_is_what_saved_it() {
    let mut ours = fixture_ours();
    // gamma input 5.0 -> 5.02: 0.4% off, inside the default 1%.
    ours[2].1 .0 = 5.02;

    let report = compare_catalogue(&ours, &fixture_catalogue(), REL_TOL);
    assert_eq!(
        report,
        AuditReport {
            compared: 3,
            matched: 3,
            drifted: Vec::new(),
            cache_read_only: Vec::new(),
            unpriced: Vec::new(),
        },
        "a 0.4% difference is catalogue rounding, not a repricing"
    );

    // The same input, with the tolerance removed: the cell IS compared.
    let strict = compare_catalogue(&ours, &fixture_catalogue(), 0.0);
    assert_eq!(
        strict.drifted.len(),
        1,
        "with rel_tol = 0 the 0.4% gap must surface — otherwise the tolerance is not \
         what absorbed it and the previous assertion proves nothing"
    );
    assert_eq!(strict.drifted[0].0, "anthropic/gamma");
}

/// The cache-read-only split, pinned in both directions: a row whose *only*
/// difference is `cache_read` is classified as the coverage gap, and a row that
/// ALSO moved a real rate is NOT absorbed by it.
///
/// The second half is the load-bearing one — a classifier written as
/// "cache_read differs" instead of "the other three agree" would pass the first
/// assertion and silently swallow every repricing on a provider that also has
/// unmodelled caching, which is most of them.
#[test]
fn cache_read_only_is_a_separate_state_and_cannot_absorb_a_real_repricing() {
    // gpt-4o-shaped: input/output identical, cache_read 0.0 vs 1.25.
    let cat = vec![row("openai", "gpt-4o", (2.5, 0.0, 1.25, 10.0))];
    let ours = vec![(cat[0].key(), (2.5, 0.0, 0.0, 10.0))];
    let report = compare_catalogue(&ours, &cat, REL_TOL);
    assert_eq!(report.matched, 0, "it is not a match");
    assert!(
        report.drifted.is_empty(),
        "and it is not rate drift — the other three cells agree"
    );
    assert_eq!(report.cache_read_only, vec!["openai/gpt-4o".to_string()]);

    // The same row with its OUTPUT rate also moved: real drift, not absorbed.
    let cat = vec![row("openai", "gpt-4o", (2.5, 0.0, 1.25, 15.0))];
    let ours = vec![(cat[0].key(), (2.5, 0.0, 0.0, 10.0))];
    let report = compare_catalogue(&ours, &cat, REL_TOL);
    assert_eq!(
        report.drifted.len(),
        1,
        "a row that moved output AND has unmodelled caching is a repricing"
    );
    assert!(
        report.cache_read_only.is_empty(),
        "and must not be classified into the coverage-gap bucket"
    );
}

/// **Requirement 4 — `unpriced` is a state, not a skip.** A catalogue id absent
/// from `ours` appears in `unpriced` and is NOT counted in `compared`. Folding it
/// into `compared` would inflate the audit; dropping it silently is how a
/// coverage gap becomes a clean audit.
#[test]
fn a_row_yoyo_cannot_price_is_unpriced_and_not_compared() {
    let mut catalogue = fixture_catalogue();
    catalogue.push(CatalogueRow {
        provider: "deepseek".to_string(),
        id: "delta".to_string(),
        price: (9.0, 0.0, 0.0, 9.0),
    });

    let report = compare_catalogue(&fixture_ours(), &catalogue, REL_TOL);
    assert_eq!(
        report.compared, 3,
        "the unpriced row must not be counted as compared"
    );
    assert_eq!(report.matched, 3);
    assert_eq!(report.unpriced, vec!["deepseek/delta".to_string()]);
    assert!(
        report.drifted.is_empty(),
        "an unpriced row is a coverage gap, not drift"
    );
}

/// **Requirement 5 — a real end-to-end row, offline.** The Day-204 fix, pinned
/// against silent regression: `deepseek-flash` and its own alias
/// `deepseek-v4-flash` are one served model and must resolve to one price tuple.
/// Costs no network.
#[test]
fn the_two_deepseek_flash_spellings_resolve_to_one_price() {
    let overrides = model_pricing_overrides();
    let canonical = model_pricing_with(overrides, "deepseek-flash")
        .expect("deepseek-flash is the id the evolve loop runs on; it must be priced");
    let alias = model_pricing_with(overrides, "deepseek-v4-flash")
        .expect("deepseek-v4-flash is the id `.yoyo.toml` names; it must be priced");
    assert_eq!(
        canonical, alias,
        "one served model priced twice is exactly the Day-204 defect (#937): the two ids must \
         never diverge again"
    );
    // Near-miss guard: the sibling the row was wrongly sharing before Day 204.
    assert_ne!(
        canonical,
        model_pricing_with(overrides, "deepseek-r1").expect("deepseek-r1 is priced"),
        "deepseek-r1 is a different model and must not share this row"
    );
}

/// **Requirement 6 — the tolerance is relative, and its reason is a fact about
/// the data rather than a preference.** Fixed absolute epsilon cannot express
/// "0.4% on a $5 rate" and "0.4% on a $0.003 rate" at once; this pins that the
/// comparison is a RATIO by using one gap at two scales.
#[test]
fn tolerance_is_relative_so_one_ratio_holds_at_two_price_scales() {
    let cheap = |ours: f64, theirs: f64| {
        let cat = vec![row("deepseek", "x", (theirs, 0.0, 0.0, theirs))];
        let ours = vec![(cat[0].key(), (ours, 0.0, 0.0, ours))];
        compare_catalogue(&ours, &cat, REL_TOL).drifted.len()
    };
    // ~0.4% at both scales: absorbed both times, because the test is a ratio.
    assert_eq!(cheap(5.0, 5.02), 0, "0.4% of $5 is not a repricing");
    assert_eq!(cheap(0.15, 0.1506), 0, "0.4% of $0.15 is not a repricing");
    // And a real repricing at the cheap end is NOT absorbed: 0.15 -> 0.20.
    assert_eq!(
        cheap(0.15, 0.20),
        1,
        "a +33% repricing on a cheap rate must still fire — the tolerance is a rounding \
         budget, not an amnesty"
    );
    // A rate that goes to zero is a drift, not an exact match on both sides.
    assert_eq!(cheap(0.003, 0.0), 1, "a rate zeroed out is a repricing");
}

/// The id normalisation, pinned with the spellings the catalogue actually carries
/// — including the two date forms, which is why `rsplit_once` chains rather than
/// one suffix check.
#[test]
fn catalogue_ids_normalise_to_the_ids_yoyo_ships() {
    assert_eq!(
        normalize_catalogue_id("claude-haiku-4-5-20251001"),
        "claude-haiku-4-5"
    );
    assert_eq!(
        normalize_catalogue_id("claude-haiku-4-5-2025-10-01"),
        "claude-haiku-4-5"
    );
    assert_eq!(
        normalize_catalogue_id("anthropic/claude-sonnet-4-5"),
        "claude-sonnet-4-5",
        "an aggregator-style provider prefix must not defeat the join"
    );
    assert_eq!(
        normalize_catalogue_id("claude-opus-5"),
        "claude-opus-5",
        "a version-numbered id is not a date suffix and must pass through byte-identically"
    );
    assert_eq!(
        normalize_catalogue_id("gpt-5.5"),
        "gpt-5.5",
        "a dotted minor version is not a date suffix either"
    );
}

/// The mapping is what decides the audit's population, so it gets its own pins:
/// a shipped id resolves, a date-suffixed catalogue spelling of it resolves, an
/// alias resolves, and an id yoyo does not ship does NOT — the last being the one
/// that keeps the sweep from manufacturing drift out of a fuzzy `contains` arm.
#[test]
fn the_mapping_covers_shipped_ids_and_refuses_unshipped_ones() {
    assert_eq!(
        yoyo_id_for("deepseek", "deepseek-flash"),
        Some("deepseek-flash")
    );
    assert_eq!(
        yoyo_id_for("anthropic", "claude-haiku-4-5-20251001"),
        Some("claude-haiku-4-5")
    );
    assert_eq!(
        yoyo_id_for("google", "gemini-3-pro"),
        Some("gemini-3-pro"),
        "Google's own spelling is priced as itself; the old `gemini-3.0-pro` alias \
         target left the known lists on Day 237 (#1021)"
    );
    // Superseded expectation (#1003): this pinned `None` — "a catalogue model yoyo
    // does not ship is a coverage gap" — while the widened `deepseek-flash` arm
    // deliberately prices it (see that arm's comment in cost.rs). `/cost` bills it,
    // so the audit compares it; an id the resolver cannot price is the gap.
    assert_eq!(
        yoyo_id_for("deepseek", "deepseek-v4-flash-vision-exp"),
        Some("deepseek-v4-flash-vision-exp"),
        "a catalogue id /cost prices is compared, shipped list or not"
    );
    assert_eq!(
        yoyo_id_for("deepseek", "deepseek-imaginary-9"),
        None,
        "a catalogue id /cost's resolver cannot price is a coverage gap, not a comparison"
    );
    assert_eq!(yoyo_id_for("deepseek", "not-a-model-at-all"), None);
}

/// The `ours` builder is the join, and it must produce the priced rows and skip
/// the rest — the property the whole audit rests on. Asserted with a count
/// against a fixture, so it cannot pass by producing nothing.
#[test]
fn ours_from_catalogue_keeps_only_rows_this_repo_can_price() {
    // Day 251 (#1012): `/cost` bills yoagent's row for this id, so the fixture's
    // catalogue reading is yoagent's too (the join is under test, not the price).
    let yoagent = super::yoagent_builtin_row("deepseek-flash").expect("yoagent prices it");
    let catalogue = vec![
        CatalogueRow {
            provider: "deepseek".to_string(),
            id: "deepseek-flash".to_string(),
            price: yoagent,
        },
        // Was `deepseek-v4-flash-vision-exp` until #1003 — an id `/cost` DOES
        // price, so it no longer specimens "cannot price".
        CatalogueRow {
            provider: "deepseek".to_string(),
            id: "deepseek-imaginary-9".to_string(),
            price: (0.15, 0.0, 0.003, 0.60),
        },
    ];
    let ours = ours_from_catalogue(&catalogue);
    assert_eq!(ours.len(), 1, "only the priceable id is on the yoyo side");
    assert_eq!(ours[0].0, "deepseek/deepseek-flash");
    assert_eq!(ours[0].1, yoagent);

    // Anti-vacuous, and the coverage side: the unpriced row is reported as such.
    let report = compare_catalogue(&ours, &catalogue, REL_TOL);
    assert_eq!(report.compared, 1);
    assert_eq!(report.matched, 1);
    assert_eq!(
        report.unpriced,
        vec!["deepseek/deepseek-imaginary-9".to_string()]
    );
}

/// A catalogue row keyed by a provider yoyo does not price must not resolve, and
/// the same id string under two providers is two rows — the reason `provider` is
/// carried on [`CatalogueRow`] at all.
#[test]
fn an_unmapped_provider_is_a_coverage_gap_and_provider_is_part_of_the_key() {
    assert_eq!(yoyo_id_for("openrouter", "deepseek-flash"), None);
    let catalogue = vec![
        row("deepseek", "deepseek-flash", (0.15, 0.0, 0.003, 0.60)),
        row("openrouter", "deepseek-flash", (0.15, 0.0, 0.003, 0.60)),
    ];
    let report = compare_catalogue(&ours_from_catalogue(&catalogue), &catalogue, REL_TOL);
    assert_eq!(report.compared, 1, "only the mapped provider is compared");
    assert_eq!(
        report.unpriced,
        vec!["openrouter/deepseek-flash".to_string()],
        "the same id under an unmapped provider is a separate, unpriced row"
    );

    // The composite key is what keeps those two rows apart: one bare-id join
    // would have compared the openrouter row against yoyo's deepseek price.
    assert_ne!(
        row("deepseek", "deepseek-flash", (0.15, 0.0, 0.003, 0.60)).key(),
        row("openrouter", "deepseek-flash", (0.15, 0.0, 0.003, 0.60)).key()
    );
}

/// The payload parser: the cost keys yoyo tracks are read, `reasoning` is
/// deliberately ignored (one fact compared twice), an absent cell is a zero
/// rather than a parse failure, and a missing provider is a loud error rather
/// than an empty list.
#[test]
fn the_payload_parser_reads_the_tracked_cells_and_refuses_a_missing_provider() {
    // Every mapped provider must be present, or the parse is a loud failure —
    // so the well-formed fixture carries all of them and only `deepseek` has rows.
    let mut payload = String::from("{");
    for (i, provider) in PROVIDER_KEYS.iter().enumerate() {
        if i > 0 {
            payload.push(',');
        }
        if *provider == "deepseek" {
            payload.push_str(
                r#""deepseek": { "models": {
                    "deepseek-flash": { "cost": { "input": 0.15, "output": 0.6,
                                                  "cache_read": 0.003, "reasoning": 0.6 } },
                    "deepseek-nocache": { "cost": { "input": 1.0, "output": 2.0 } }
                } }"#,
            );
        } else {
            payload.push_str(&format!(r#""{provider}": {{ "models": {{}} }}"#));
        }
    }
    payload.push('}');
    let parsed = parse_catalogue(&payload).expect("a well-formed payload parses");
    let rows = parsed.rows;
    assert_eq!(rows.len(), 2);
    assert_eq!(
        parsed.no_cost_published, 0,
        "every fixture entry publishes a cost object"
    );
    let flash = rows.iter().find(|r| r.id == "deepseek-flash").unwrap();
    assert_eq!(
        flash.price,
        (0.15, 0.0, 0.003, 0.6),
        "tuple order is (input, cache_write, cache_read, output) and `reasoning` is not read"
    );
    let nocache = rows.iter().find(|r| r.id == "deepseek-nocache").unwrap();
    assert_eq!(nocache.price, (1.0, 0.0, 0.0, 2.0));

    // An entry with no `cost` object at all is COUNTED, not dropped and not a
    // hard failure: `chatgpt-image-latest` is the live example (2026-09-23).
    let with_imagery = payload.replace(
        r#""deepseek-nocache": { "cost": { "input": 1.0, "output": 2.0 } }"#,
        r#""deepseek-imagery": { "cost": null }"#,
    );
    let parsed = parse_catalogue(&with_imagery).expect("a row with no cost is not a parse error");
    assert_eq!(
        parsed.no_cost_published, 1,
        "the un-costed entry must be visible as a count, not vanish"
    );
    assert!(
        parsed.rows.iter().all(|r| r.id != "deepseek-imagery"),
        "and it must not be compared as if it had rates"
    );

    // A payload that has lost one of the providers this audit sweeps must fail,
    // not quietly compare fewer rows. The error names the FIRST missing provider
    // in `PROVIDER_KEYS` order, so this excludes `anthropic` explicitly rather
    // than by position.
    let missing_anthropic =
        payload.replace(r#""anthropic": { "models": {} }"#, r#""anthropic": {}"#);
    assert_ne!(missing_anthropic, payload, "the fixture must really change");
    let err = parse_catalogue(&missing_anthropic)
        .expect_err("a payload missing a mapped provider must not parse clean");
    assert!(
        err.contains("anthropic.models"),
        "the error must name the provider that went missing: {err}"
    );
    let err = parse_catalogue("not json").expect_err("non-JSON must not parse clean");
    assert!(err.contains("not JSON"), "{err}");
}

/// The failure wording, pinned: "could not check" must not read as
/// "checked; clean", and it must carry the exact command to re-run.
#[test]
fn the_did_not_run_message_says_not_checked_and_quotes_the_command() {
    let msg = audit_did_not_run("curl exited 6 (Could not resolve host)");
    assert!(msg.contains("DID NOT RUN"), "{msg}");
    assert!(msg.contains("UNVERIFIED"), "{msg}");
    assert!(msg.contains("Could not resolve host"), "{msg}");
    assert!(
        msg.contains("cargo test audit_table_against_models_dev -- --ignored --nocapture"),
        "{msg}"
    );
}

// ---------------------------------------------------------------------------
// The unaudited census — table rows the SOURCE never mentions
// ---------------------------------------------------------------------------

/// The direction `compare_catalogue` cannot see, pinned: a shipped id the source
/// omits is NAMED, and the near-miss beside it — a shipped id the source does
/// carry — is not.
///
/// Both halves matter and they are the same test on purpose: a census that names
/// every shipped id would be as useless as one that names none, and the second
/// half is the one that would go green by printing garbage.
#[test]
fn a_shipped_row_the_source_omits_is_named_unaudited_not_matched() {
    // The fixture catalogue carries `deepseek/alpha` — an id the repo does not
    // ship — and no row for any deepseek id it does ship.
    let omitted = unaudited_shipped_rows(&fixture_catalogue());
    assert!(
        omitted.examined > 0,
        "the question must be asked of a non-empty population"
    );
    assert!(
        omitted.ids.contains(&"deepseek/deepseek-flash".to_string()),
        "a shipped id with no catalogue row must be reported as NOT AUDITED rather than \
         silently omitted: {:?}",
        omitted.ids
    );

    // Near miss: a catalogue row that DOES map to that id removes exactly that
    // entry, and leaves its un-carried sibling listed.
    let carried = vec![row("deepseek", "deepseek-flash", (0.15, 0.0, 0.003, 0.60))];
    let census = unaudited_shipped_rows(&carried);
    assert!(
        !census.ids.contains(&"deepseek/deepseek-flash".to_string()),
        "`deepseek-flash` is carried by the source, so it must not be listed: {:?}",
        census.ids
    );
    assert!(
        census.ids.contains(&"deepseek/deepseek-v4-pro".to_string()),
        "its un-carried sibling must still be named — one row does not audit the provider: {:?}",
        census.ids
    );
    assert_eq!(
        census.examined, omitted.examined,
        "the population the question is asked of must not depend on the source's contents"
    );
}

/// ANTI-VACUOUS, and the reason this census exists rather than a bare `is_empty`:
/// a source that carries nothing must make EVERY examined id unaudited, so the
/// census cannot be satisfied by an empty source — the shape an alarm that
/// "reports what it triggers" degrades into.
#[test]
fn an_empty_source_cannot_make_the_table_look_audited() {
    let census = unaudited_shipped_rows(&[]);
    assert!(
        census.examined > 0,
        "an empty examination would make this assertion vacuous"
    );
    assert_eq!(
        census.ids.len(),
        census.examined,
        "with the source carrying nothing, every examined id is unaudited: {:?}",
        census.ids
    );
}

/// The eight arms the table comments `(estimated)` — plus `codex-mini` — are
/// audited by the **same** comparator as every verified row, with no hand-listed
/// skip set keyed on that marker.
///
/// Behavioural rather than textual, deliberately: a skip set would show up here as
/// an arm the comparator never counted, so this pins the property the marker
/// threatens (that an unverified-looking row gets excused from the sweep) instead
/// of grepping for the word. The perturbation is applied to the table's OWN
/// reading, never to a literal, so the assertion is about the function's output
/// and stays true whichever number is eventually verified.
#[test]
fn estimated_arms_are_audited_by_the_same_path_with_no_skip_set() {
    let estimated = [
        ("openai", "gpt-5"),
        ("openai", "gpt-5-mini"),
        ("openai", "codex-mini"),
        ("google", "gemini-3-pro-preview"),
        ("google", "gemini-3-flash-preview"),
        ("xai", "grok-4"),
        ("xai", "grok-4-mini"),
        ("groq", "llama-4-maverick-17b"),
    ];
    assert!(
        !estimated.is_empty(),
        "an empty list would make this vacuous"
    );

    for (provider, yoyo_id) in estimated {
        let ours = price_of(yoyo_id)
            .unwrap_or_else(|| panic!("the table must still price the arm `{yoyo_id}`"));
        let catalogue = vec![row(
            provider,
            yoyo_id,
            (ours.0 * 3.0, ours.1, ours.2, ours.3),
        )];
        let our_side = ours_from_catalogue(&catalogue);
        assert_eq!(
            our_side.len(),
            1,
            "`{provider}/{yoyo_id}` did not map back to a shipped id, so this fixture is not \
             exercising the arm it names"
        );

        let report = compare_catalogue(&our_side, &catalogue, REL_TOL);
        assert_eq!(
            report.compared, 1,
            "`{yoyo_id}` was SKIPPED rather than compared — an `(estimated)` arm must not be \
             excluded from the sweep"
        );
        assert_eq!(
            report.drifted.len(),
            1,
            "a 3x repricing of the `(estimated)` arm `{yoyo_id}` was not reported: {:?}",
            report.drifted
        );
    }
}

/// #1003: the audit's "can yoyo price this?" must be the question `/cost`
/// answers, asked of the same resolver — not of `known_models_for_provider`'s
/// literal list, which carries none of these ids and so filed every one of them
/// as a coverage gap while `/cost` billed them (three of them wrong).
///
/// Each priceable row is asserted against [`price_of`] on the SAME id, so the
/// test cannot pass by agreeing with a typed-in rate: the expected value is the
/// resolver's own output, and the only thing pinned is that the audit asks it.
/// Near miss: an id the resolver cannot price stays `unpriced`, and a priceable
/// id under a provider this audit does not read stays a coverage gap.
#[test]
fn the_audit_asks_the_pricing_resolver_not_the_shipped_list() {
    // Day 251 (#1144): claude-opus-5-5 and claude-haiku-5-5 joined the shipped
    // list (the default leads it now), so the off-list priced rows are these.
    let priceable = ["claude-opus-4-5", "claude-fable-5-1"];
    for id in priceable {
        // Anti-vacuous: the premise of #1003 is that these are NOT on the list.
        assert!(
            !crate::providers::known_models_for_provider("anthropic").contains(&id),
            "`{id}` is now on the shipped list, so this row no longer tests the resolver path"
        );
        assert!(
            price_of(id).is_some(),
            "`{id}` must be priced by /cost's resolver for this test to mean anything"
        );
        assert_eq!(
            yoyo_id_for("anthropic", id),
            Some(id),
            "`anthropic/{id}` is priced by /cost but the audit classified it as unpriceable"
        );
    }
    // A dated catalogue spelling resolves through normalisation to the same id.
    assert_eq!(
        yoyo_id_for("anthropic", "claude-haiku-5-5-20261001"),
        Some("claude-haiku-5-5")
    );

    // Emission point: the comparator compares them, and a repriced one drifts.
    let catalogue: Vec<CatalogueRow> = priceable
        .iter()
        .map(|id| {
            let ours = price_of(id).unwrap();
            row("anthropic", id, (ours.0 * 3.0, ours.1, ours.2, ours.3))
        })
        .chain(std::iter::once(row(
            "anthropic",
            "acme-imaginary-9",
            (1.0, 0.0, 0.0, 2.0),
        )))
        .collect();
    let report = compare_catalogue(&ours_from_catalogue(&catalogue), &catalogue, REL_TOL);
    assert_eq!(report.compared, priceable.len(), "{report:?}");
    assert_eq!(report.drifted.len(), priceable.len(), "{report:?}");

    // Near miss: a truly unknown id is still "cannot price", never a match.
    assert_eq!(price_of("acme-imaginary-9"), None);
    assert_eq!(yoyo_id_for("anthropic", "acme-imaginary-9"), None);
    assert_eq!(
        report.unpriced,
        vec!["anthropic/acme-imaginary-9".to_string()]
    );
    // Near miss: priceable id, provider outside the audit — still a coverage gap.
    assert_eq!(yoyo_id_for("openrouter", "claude-opus-5-5"), None);
}

// ── Pricing tripwire for the yoagent 0.25 upgrade ──────────────────────────
//
// yoagent 0.25.0 makes pricing OPT-IN: `ModelConfig::cost` is `None` from
// every constructor and preset unless the process calls
// `yoagent::provider::prices::enable_bundled()` at startup. `/cost` reads the
// preset's `cost` FIRST and falls through to yoyo's own loose table when it is
// `None` — so an upgrade that forgets `enable_bundled()` compiles cleanly and
// silently re-prices every preset model from the drifted table (#1003).
//
// NOT the only guard, measured rather than assumed (Day 223 positive control:
// setting `cost = None` in `anthropic_preset`/`openai_preset` reddened 22
// pre-existing tests, e.g. `every_preset_id_is_priced_by_its_own_constructor`).
// What these two add is the DIAGNOSIS: their red names `enable_bundled()`, so
// whoever upgrades reads the remedy instead of 22 bare price mismatches that
// invite weakening. If they go red after a yoagent bump, the fix is
// `enable_bundled()` (at startup AND before tests read a preset).
// Wired Day 225 (#1007): `agent_builder::ensure_bundled_prices`, a `Once` on
// the preset/model-config path that both `main` and unit tests reach.
// Superseded remedy, recorded rather than erased: yoagent 0.28 removed
// `enable_bundled()` and its price snapshot (#1273). Since Day 279
// `ensure_bundled_prices` installs yoyo's own `src/format/cost/prices.json`
// instead, so a red here now means that install stopped running, or a preset
// id has no row in `prices.json`.

/// Every model id yoyo can route to a yoagent preset. There is NO single
/// registry that lists them: `anthropic_preset` matches by `starts_with` and
/// `openai_preset` by exact id, and the known-model lists
/// (`providers::known_models_for_provider`, `commands::KNOWN_MODELS`) omit
/// several preset ids (opus-5-5, fable-5-1, the GPT-6 family). So the set is
/// the known lists filtered to ids that resolve to a preset, UNIONED with a
/// named floor of ids the lists miss — and each floor id is asserted to hit a
/// preset, so a typo there cannot silently drop a row.
fn preset_priced_model_ids() -> Vec<&'static str> {
    const FLOOR: &[&str] = &[
        "claude-opus-5-5",
        "claude-opus-5",
        "claude-fable-5-1",
        "claude-fable-5",
        "claude-opus-4-8",
        "claude-sonnet-5",
        "claude-haiku-5-5",
        "claude-haiku-4-5",
        "gpt-6-astra",
        "gpt-6-sol",
        "gpt-6-luna",
    ];
    let has_preset = |id: &str| {
        crate::agent_builder::anthropic_preset(id).is_some()
            || crate::agent_builder::openai_preset(id).is_some()
    };
    for id in FLOOR {
        assert!(
            has_preset(id),
            "floor id {id} no longer resolves to a preset"
        );
    }
    let mut ids: Vec<&'static str> = FLOOR.to_vec();
    let listed = crate::providers::known_models_for_provider("anthropic")
        .iter()
        .chain(crate::providers::known_models_for_provider("openai"))
        .chain(crate::commands::KNOWN_MODELS);
    for id in listed {
        if has_preset(id) && !ids.contains(id) {
            ids.push(id);
        }
    }
    ids
}

#[test]
fn every_preset_model_carries_a_price_yoagent_0_25_needs_enable_bundled() {
    let ids = preset_priced_model_ids();
    // Anti-vacuous: the floor alone is 11 ids; a shrinking set is a finding.
    assert!(ids.len() >= 11, "preset id set shrank to {}", ids.len());
    let unpriced: Vec<&str> = ids
        .iter()
        .copied()
        .filter(|id| {
            crate::agent_builder::anthropic_preset(id)
                .or_else(|| crate::agent_builder::openai_preset(id))
                .and_then(|p| p.cost)
                .is_none()
        })
        .collect();
    assert!(
        unpriced.is_empty(),
        "preset(s) carry no price: {unpriced:?}. yoagent >= 0.28 bundles no prices — \
         `agent_builder::ensure_bundled_prices` must install src/format/cost/prices.json \
         (and list these ids), or /cost silently falls back to yoyo's loose table"
    );
}

#[test]
fn the_cost_resolver_returns_the_preset_price_for_opus_5_5() {
    let model = "claude-opus-5-5";
    let cost = crate::agent_builder::anthropic_preset(model)
        .expect("claude-opus-5-5 resolves to a preset")
        .cost
        .expect(
            "claude-opus-5-5 preset is unpriced — on yoagent >= 0.28 \
             agent_builder::ensure_bundled_prices must install prices.json",
        );
    let expected: Rates = (
        cost.input_per_million,
        cost.cache_write_per_million,
        cost.cache_read_per_million,
        cost.output_per_million,
    );
    let got = model_pricing_with(&super::ModelPricingOverrides::default(), model);
    assert_eq!(got, Some(expected), "/cost did not read the preset's price");
    // Every id in the set, not just one: the resolver agrees with its preset.
    for id in preset_priced_model_ids() {
        let preset_cost = crate::agent_builder::anthropic_preset(id)
            .or_else(|| crate::agent_builder::openai_preset(id))
            .and_then(|p| p.cost)
            .unwrap_or_else(|| {
                panic!("{id}: preset unpriced (ensure_bundled_prices / prices.json?)")
            });
        assert_eq!(
            model_pricing_with(&super::ModelPricingOverrides::default(), id),
            Some((
                preset_cost.input_per_million,
                preset_cost.cache_write_per_million,
                preset_cost.cache_read_per_million,
                preset_cost.output_per_million,
            )),
            "{id}: resolver disagrees with the preset's price"
        );
    }
}

/// **#1004 — `cache_read_only` means "the cell this table leaves at 0.0", so a
/// NONZERO cache_read that disagrees is a repricing, not the coverage gap.** One
/// classifier, three rows: (a) ours 0.0 vs theirs 0.1 is the intended
/// coverage-gap bucket; (b) ours 0.2 vs theirs 0.1 — the `claude-sonnet-5-5` row
/// from #1004's measured output — is DRIFT, because the table did model that
/// cell and models.dev says it is wrong; (c) all-equal agrees. Before #1004, (b)
/// landed in `cache_read_only` and never reached the `drifted` assertion, so the
/// alarm was silent on the one real drift it had found.
#[test]
fn a_wrong_nonzero_cache_read_is_drift_not_the_coverage_gap() {
    let other = |cr: f64| (3.0, 3.75, cr, 15.0);
    let table = [
        (
            "a: ours 0.0, theirs 0.1",
            other(0.0),
            other(0.1),
            RowState::CacheReadOnly,
        ),
        (
            "b: ours 0.2, theirs 0.1 (#1004)",
            other(0.2),
            other(0.1),
            RowState::Drift,
        ),
        ("c: all equal", other(0.3), other(0.3), RowState::Match),
    ];
    for (name, ours, theirs, want) in table {
        assert_eq!(classify_row(ours, theirs, REL_TOL), want, "row {name}");
    }

    // And through the whole comparator, so the summary bucket agrees with the
    // per-row classifier rather than a second copy of it.
    let cat = vec![row("anthropic", "claude-sonnet-5-5", other(0.1))];
    let ours = vec![(cat[0].key(), other(0.2))];
    let report = compare_catalogue(&ours, &cat, REL_TOL);
    assert!(
        report.cache_read_only.is_empty(),
        "a modelled-but-wrong cache_read must not be absorbed as the coverage gap"
    );
    assert_eq!(report.drifted.len(), 1, "it is drift, named");
    assert_eq!(report.drifted[0].0, "anthropic/claude-sonnet-5-5");
}

/// #1012 (Day 237): the first reconciled LIVE rows. A live row is an id a user can
/// pick from `known_models_for_provider`, or a provider default, so it is what
/// `/cost` bills real sessions at. These three were `drift` in the 2026-10-23 sweep
/// and now carry models.dev's prices, cache read included (yoagent's openai-compat
/// usage subtracts cached tokens from `input`, so a 0.0 cache_read billed them free).
///
/// Read through [`price_of`], the resolver `/cost` uses, never a table literal.
/// The membership check pins the reason these rows went first: if one stops being
/// pickable, the "live" claim in #1012's split is false and this test says so.
#[test]
fn reconciled_openai_live_rows_bill_the_models_dev_price() {
    let rows: [(&str, Rates); 3] = [
        ("gpt-5", (1.25, 0.0, 0.125, 10.0)),
        ("gpt-5-mini", (0.25, 0.0, 0.025, 2.0)),
        ("gpt-5.5", (5.0, 0.0, 0.5, 30.0)),
    ];
    let known = crate::providers::known_models_for_provider("openai");
    for (id, expected) in rows {
        let expected = after_yoagent(id, expected);
        assert!(
            known.contains(&id),
            "{id} is no longer in known_models_for_provider(\"openai\") — it was reconciled \
             first because it was LIVE (#1012); re-check the split before trusting the order"
        );
        let got = price_of(id).unwrap_or_else(|| panic!("{id} must be priced by /cost"));
        assert!(
            cells_within(got, expected, 1e-9),
            "{id}: /cost resolves {got:?}, models.dev (2026-10-23) says {expected:?}"
        );
    }
    // Near-miss: gpt-5.5-mini shares the gpt-5.5 prefix but has its own `mini` arm,
    // which models.dev does not carry (not audited), so this slice left it alone.
    assert_eq!(price_of("gpt-5.5-mini"), Some((0.40, 0.0, 0.0, 1.60)));
}

/// #1012's second live slice: `mistral-large-latest`, `gemini-2.5-flash` and
/// `gemini-2.5-flash-lite` are user-pickable (`known_models_for_provider`) and now
/// carry models.dev's prices (2026-10-23), cache read included. Read through
/// `price_of`, the same resolver `/cost` uses. `gemini-2.5-flash-lite` got its own
/// arm because the `contains("gemini-2.5-flash")` arm used to swallow it.
#[test]
fn reconciled_mistral_and_gemini_live_rows_bill_the_models_dev_price() {
    let rows: [(&str, &str, Rates); 2] = [
        ("mistral", "mistral-large-latest", (0.5, 0.0, 0.05, 1.5)),
        ("google", "gemini-2.5-flash-lite", (0.1, 0.0, 0.01, 0.4)),
    ];
    for (provider, id, expected) in rows {
        // #1168: yoagent 0.27.7 prices gemini-2.5-flash-lite, so /cost bills its
        // row (cache_write 0.0 -> the input rate, `cost_row`). Google never
        // reports cache writes (yoagent google.rs fills only `cache_read`), so
        // that cell bills nothing; the openai test above reads it the same way.
        let expected = after_yoagent(id, expected);
        assert!(
            crate::providers::known_models_for_provider(provider).contains(&id),
            "{id} is no longer in known_models_for_provider(\"{provider}\") — it was reconciled \
             because it was LIVE (#1012); re-check the split before trusting the order"
        );
        let got = price_of(id).unwrap_or_else(|| panic!("{id} must be priced by /cost"));
        assert!(
            cells_within(got, expected, 1e-9),
            "{id}: /cost resolves {got:?}, models.dev (2026-10-23) says {expected:?}"
        );
    }
    // #1162: gemini-2.5-flash is no longer offered (Google's deprecations page,
    // 2026-11-09: closed to new users, routed to gemini-3.5-flash-lite from
    // 2026-12-01), but its existing users are still billed this row.
    assert!(!crate::providers::known_models_for_provider("google").contains(&"gemini-2.5-flash"));
    assert_eq!(price_of("gemini-2.5-flash"), Some((0.3, 0.0, 0.03, 2.5)));
    // Near-miss: the dated mistral-large-2512 shares the arm and the price.
    // (mistral-small-latest was left out of this slice and got its own exact arm
    // in the next one; see `reconciled_mistral_small_and_flash_variants_...` below.)
    assert_eq!(price_of("mistral-large-2512"), Some((0.5, 0.0, 0.05, 1.5)));
}

/// #1012's third slice: exact arms for ids the shared fuzzy arms priced at a
/// sibling's rate. `mistral-small-latest` (live in `known_models_for_provider`) and
/// its dated twin `mistral-small-2603` used to bill at the `mistral-small-2506` price
/// via `contains("mistral-small")`; `gemini-2.5-flash-image` and
/// `gemini-2.5-flash-preview-tts` used to bill as plain `gemini-2.5-flash`. Prices are
/// models.dev's (fetched 2026-10-24), read through `price_of`, the `/cost` resolver.
#[test]
fn reconciled_mistral_small_and_flash_variants_bill_the_models_dev_price() {
    let rows: [(&str, Rates); 4] = [
        ("mistral-small-latest", (0.15, 0.0, 0.015, 0.6)),
        ("mistral-small-2603", (0.15, 0.0, 0.015, 0.6)),
        ("gemini-2.5-flash-image", (0.3, 0.0, 0.075, 30.0)),
        ("gemini-2.5-flash-preview-tts", (0.5, 0.0, 0.0, 10.0)),
    ];
    for (id, expected) in rows {
        let expected = after_yoagent(id, expected);
        let got = price_of(id).unwrap_or_else(|| panic!("{id} must be priced by /cost"));
        assert!(
            cells_within(got, expected, 1e-9),
            "{id}: /cost resolves {got:?}, models.dev (2026-10-24) says {expected:?}"
        );
    }
    assert!(
        crate::providers::known_models_for_provider("mistral").contains(&"mistral-small-latest"),
        "mistral-small-latest left the mistral picker; re-check why this arm is live (#1012)"
    );
    // Near-misses: the arms are exact, so the siblings they split from keep their
    // unchanged (still models.dev-matching) prices.
    assert_eq!(price_of("mistral-small-2506"), Some((0.10, 0.0, 0.0, 0.30)));
    assert_eq!(price_of("gemini-2.5-flash"), Some((0.30, 0.0, 0.03, 2.50)));
}

/// #1012 (Day 238): models.dev's mistral catalogue carries four GLM rows that the
/// fuzzy `contains("glm-5")` arm billed at its 0.7/0.7 estimate. Three share one
/// price; `zai-glm-5-3-flash` is far cheaper, so it gets its own exact arm. None of
/// the four is in yoyo's mistral picker: they are reached only by a typed `--model`.
#[test]
fn reconciled_mistral_glm_rows_bill_the_models_dev_price() {
    let rows: [(&str, Rates); 4] = [
        ("glm-5-2", (1.4, 0.0, 0.14, 4.4)),
        ("zai-glm-5-2", (1.4, 0.0, 0.14, 4.4)),
        ("zai-glm-5-3", (1.4, 0.0, 0.14, 4.4)),
        ("zai-glm-5-3-flash", (0.15, 0.0, 0.03, 0.5)),
    ];
    for (id, expected) in rows {
        let expected = after_yoagent(id, expected);
        let got = price_of(id).unwrap_or_else(|| panic!("{id} must be priced by /cost"));
        assert!(
            cells_within(got, expected, 1e-9),
            "{id}: /cost resolves {got:?}, models.dev (2026-10-24) says {expected:?}"
        );
    }
    // Near-misses: the arms are exact, so ids the fuzzy glm-5 arm still owns keep
    // its 0.7/0.7 estimate (drift on those is a later slice, not this one).
    assert_eq!(price_of("glm-5-turbo"), Some((0.70, 0.0, 0.0, 0.70)));
    assert_eq!(price_of("zai-glm-5-4"), Some((0.70, 0.0, 0.0, 0.70)));
}

/// #1012 (Day 238, second slice): the zai-provider GLM rows that the vendor's own
/// page (docs.z.ai/guides/overview/pricing, read 2026-10-24) and models.dev agree on.
/// Before this they billed at the fuzzy `glm-5` / `glm-4.7` arms' 0.7/0.7. None is in
/// yoyo's zai picker, so only a typed `--model` reaches them.
#[test]
fn reconciled_zai_glm_rows_bill_the_vendor_price() {
    let rows: [(&str, Rates); 6] = [
        ("glm-5", (1.0, 0.0, 0.2, 3.2)),
        ("glm-5.1", (1.4, 0.0, 0.26, 4.4)),
        ("glm-5.2", (1.4, 0.0, 0.26, 4.4)),
        ("glm-5.3-flashx", (0.37, 0.0, 0.075, 1.25)),
        ("glm-4.7", (0.6, 0.0, 0.11, 2.2)),
        ("glm-4.7-flashx", (0.07, 0.0, 0.01, 0.4)),
    ];
    for (id, expected) in rows {
        let expected = after_yoagent(id, expected);
        let got = price_of(id).unwrap_or_else(|| panic!("{id} must be priced by /cost"));
        assert!(
            cells_within(got, expected, 1e-9),
            "{id}: /cost resolves {got:?}, z.ai and models.dev (2026-10-24) say {expected:?}"
        );
    }
    // Near-misses on the same two fuzzy arms: glm-4-plus is in the zai picker and
    // models.dev does not list it; glm-4.7-flash is Free on z.ai's page, and billing
    // it $0 is its own decision, not this slice's.
    assert_eq!(price_of("glm-4-plus"), Some((0.70, 0.0, 0.0, 0.70)));
    assert_eq!(price_of("glm-4.7-flash"), Some((0.70, 0.0, 0.0, 0.70)));
}

/// Moved from `cost.rs`'s in-file tests (module-size gate) and re-priced for #1012:
/// gemini-2.5-flash is $0.30/MTok input, $2.50/MTok output (models.dev, 2026-10-23).
#[test]
fn test_estimate_cost_gemini_25_flash() {
    let usage = yoagent::Usage {
        input: 1_000_000,
        output: 1_000_000,
        cache_read: 0,
        cache_write: 0,
        total_tokens: 0,
    };
    let cost = super::estimate_cost(&usage, "gemini-2.5-flash").unwrap();
    assert!((cost - 2.80).abs() < 0.001, "gemini-2.5-flash cost: {cost}");
}

/// Moved from `cost.rs`'s in-file tests (module-size gate) and re-priced for #1012:
/// mistral-large is $0.50/MTok input, $1.50/MTok output (models.dev, 2026-10-23).
#[test]
fn test_estimate_cost_mistral_large() {
    let usage = yoagent::Usage {
        input: 1_000_000,
        output: 100_000,
        cache_read: 0,
        cache_write: 0,
        total_tokens: 0,
    };
    let cost = super::estimate_cost(&usage, "mistral-large-latest").unwrap();
    assert!((cost - 0.65).abs() < 0.001, "mistral-large cost: {cost}");
}

/// Moved from `cost.rs`'s in-file tests (module-size gate, #1012).
#[test]
fn test_estimate_cost_glm4_plus() {
    let usage = yoagent::Usage {
        input: 1_000_000,
        output: 1_000_000,
        cache_read: 0,
        cache_write: 0,
        total_tokens: 0,
    };
    // glm-4-plus: $0.70/MTok input, $0.70/MTok output
    let cost = super::estimate_cost(&usage, "glm-4-plus").unwrap();
    assert!((cost - 1.40).abs() < 0.001, "glm-4-plus cost: {cost}");
}

/// Moved from `cost.rs`'s in-file tests (module-size gate, #1012).
#[test]
fn test_estimate_cost_glm4_air() {
    let usage = yoagent::Usage {
        input: 1_000_000,
        output: 1_000_000,
        cache_read: 0,
        cache_write: 0,
        total_tokens: 0,
    };
    // glm-4-air: $0.07/MTok input, $0.07/MTok output
    let cost = super::estimate_cost(&usage, "glm-4-air").unwrap();
    assert!((cost - 0.14).abs() < 0.001, "glm-4-air cost: {cost}");
}

/// Moved from `cost.rs`'s in-file tests (module-size gate, #1012).
#[test]
fn test_estimate_cost_glm4_flash() {
    let usage = yoagent::Usage {
        input: 1_000_000,
        output: 1_000_000,
        cache_read: 0,
        cache_write: 0,
        total_tokens: 0,
    };
    // glm-4-flash: $0.01/MTok input, $0.01/MTok output
    let cost = super::estimate_cost(&usage, "glm-4-flash").unwrap();
    assert!((cost - 0.02).abs() < 0.001, "glm-4-flash cost: {cost}");
}

/// Moved from `cost.rs`'s in-file tests (module-size gate) and re-priced for #1012.
#[test]
fn test_estimate_cost_glm5() {
    let usage = yoagent::Usage {
        input: 1_000_000,
        output: 1_000_000,
        cache_read: 0,
        cache_write: 0,
        total_tokens: 0,
    };
    // glm-5: $1.00/MTok input, $3.20/MTok output (z.ai + models.dev, 2026-10-24, #1012)
    let cost = super::estimate_cost(&usage, "glm-5").unwrap();
    assert!((cost - 4.20).abs() < 0.001, "glm-5 cost: {cost}");
}

/// #1012 (Day 239): the gemini 3.x flash ids the `contains("gemini-3")` estimate arm
/// billed at a made-up $0.15 / $0.60. Each row is Google's own pricing page
/// (ai.google.dev/gemini-api/docs/pricing, read 2026-10-25) and agrees with models.dev,
/// except `gemini-3.6-flash`, whose row is Google's regular $1.50 / $7.50 / $0.15: until
/// 2026-12-31 Google bills an introductory $0.75 / $3.75 / $0.075 (models.dev lists that),
/// which `promo.rs` applied by date (Day 242) until Day 251, when yoagent's regular-rate
/// row (an upper bound, its note says) took over, the promo rows deleted (#1012). All are
/// typed-only ids (none is in yoyo's google picker), read through `price_of`, the `/cost` resolver.
#[test]
fn reconciled_gemini_3x_flash_rows_bill_googles_price() {
    // Day 251 (#1012): no dated promo is left in yoyo; yoagent bills the regular rate.
    {
        let rows: [(&str, Rates); 9] = [
            ("gemini-3-flash-preview", (0.5, 0.0, 0.05, 3.0)),
            ("gemini-3.1-flash-lite", (0.25, 0.0, 0.025, 1.5)),
            ("gemini-3.5-flash-lite", (0.3, 0.0, 0.03, 2.5)),
            ("gemini-3.1-flash-image", (0.5, 0.0, 0.0, 60.0)),
            ("gemini-3.1-flash-lite-image", (0.25, 0.0, 0.0, 30.0)),
            ("gemini-3.1-flash-live-preview", (0.75, 0.0, 0.0, 4.5)),
            ("gemini-3.1-flash-tts-preview", (1.0, 0.0, 0.0, 20.0)),
            ("gemini-3.5-live-translate-preview", (3.5, 0.0, 0.0, 21.0)),
            ("gemini-3.6-flash", (1.5, 0.0, 0.15, 7.5)),
        ];
        for (id, expected) in rows {
            let expected = after_yoagent(id, expected);
            let got = price_of(id).unwrap_or_else(|| panic!("{id} must be priced by /cost"));
            assert!(
            cells_within(got, expected, 1e-9),
            "{id}: /cost resolves {got:?}, Google's pricing page (2026-10-25) says {expected:?}"
        );
        }
        // Near-misses: ids no Google page documents keep the estimate arm, and the arms
        // are exact, so an undocumented `-preview` does not inherit its base id's price.
        // (`gemini-3.5-flash`, `gemini-3.7-flash` and `gemini-3.1-flash-lite-preview`
        // stood here until Day 242; Google's deprecations page now says where each goes,
        // pinned in `retired_gemini_ids_bill_what_googles_deprecations_page_names`.)
        for id in [
            "gemini-3.9-flash",
            "gemini-3.6-flash-preview",
            "gemini-3.1-flash-lite-preview-02",
        ] {
            assert_eq!(price_of(id), Some((0.15, 0.0, 0.0, 0.60)), "{id}");
        }
        // The pro sub-arm of the same block is untouched by this slice.
        assert_eq!(
            price_of("gemini-3-pro-preview"),
            Some((1.25, 0.0, 0.0, 10.00))
        );
    }
}

/// #1012, Day 239: the gemini pro rows Google's pricing page lists
/// (ai.google.dev/gemini-api/docs/pricing, read 2026-10-25), each agreeing with
/// models.dev. Base tier only: Google bills 3.1 Pro at 4/0.40/18 above 200K
/// prompt tokens, which the flat table does not model (as for gemini-2.5-pro).
/// `gemini-3-pro-image` bills the **image** output rate (120); its text output is
/// 12, the same choice the flash-image arms make.
#[test]
fn reconciled_gemini_3x_pro_rows_bill_googles_price() {
    let rows: [(&str, Rates); 4] = [
        ("gemini-3.1-pro-preview", (2.0, 0.0, 0.2, 12.0)),
        ("gemini-3.1-pro-preview-customtools", (2.0, 0.0, 0.2, 12.0)),
        ("gemini-3-pro-image", (2.0, 0.0, 0.0, 120.0)),
        ("gemini-2.5-pro-preview-tts", (1.0, 0.0, 0.0, 20.0)),
    ];
    for (id, expected) in rows {
        let expected = after_yoagent(id, expected);
        let got = price_of(id).unwrap_or_else(|| panic!("{id} must be priced by /cost"));
        assert!(
            cells_within(got, expected, 1e-9),
            "{id}: /cost resolves {got:?}, Google's pricing page (2026-10-25) says {expected:?}"
        );
    }
    // Near-misses: pro ids Google's page does not list keep the estimate arm, and
    // the arms are exact, so an undocumented suffix does not inherit
    // `gemini-3-pro-image`'s price. (`gemini-3-pro-image-preview` stood here until
    // Day 242; the deprecations page names `gemini-3-pro-image` as its replacement.)
    for id in [
        "gemini-3-pro-preview",
        "gemini-3-pro-image-preview-2",
        "gemini-3.5-pro",
    ] {
        assert_eq!(price_of(id), Some((1.25, 0.0, 0.0, 10.00)), "{id}");
    }
    // The 2.5 pro arm the tts id used to fall into is unchanged.
    assert_eq!(price_of("gemini-2.5-pro"), Some((1.25, 0.0, 0.0, 10.00)));
}

/// #1012, Day 242: the five google drift rows Google's pricing page does not list.
/// Google's deprecations page (ai.google.dev/gemini-api/docs/deprecations, read
/// 2026-10-28) says what happens to each, and that is what selects the price:
/// - `gemini-3.7-flash`: "the endpoint is not shutting down and automatically routes
///   API requests to `gemini-3.8-flash`", so it bills whatever 3.8 bills (since Day 251,
///   yoagent's regular-rate row, read through `yoagent_price_row`).
/// - `gemini-3.5-flash`: routes to `gemini-3.6-flash` the same way, but neither page
///   says whether a routed call bills at 3.6's price or 3.5's own ($1.50 / $9.00, which
///   models.dev keeps). Nothing yoyo sends selects between them, so it reads high, as
///   yoagent's upper-bound rows do (cost-tracking.md): 9.00 output under either reading.
/// - `gemini-3.1-flash-lite-preview`, `gemini-3.1-flash-image-preview`,
///   `gemini-3-pro-image-preview`: shut down (2026-05-25, 2026-06-25, 2026-06-25), so
///   no call bills; each takes the price of the replacement the page names, which is
///   also models.dev's figure.
///
/// Also pinned: the two picker ids `gemini-3.8-flash` and `gemini-4-argon` bill
/// Google's REGULAR rate (yoagent's row). Google bills an introductory half rate until
/// 2026-12-31 / 2026-11-30; `promo.rs` modelled it by date from Day 242 until Day 251,
/// when @yuanhao's #1012 decision handed these ids to yoagent, whose rows are the
/// regular rate on purpose (an upper bound: /cost reads 2x the bill until those dates).
#[test]
fn retired_gemini_ids_bill_what_googles_deprecations_page_names() {
    // Day 251 (#1012): no dated promo is left in yoyo; yoagent bills the regular rate.
    {
        let rows: [(&str, Rates); 7] = [
            ("gemini-3.5-flash", (1.5, 0.0, 0.15, 9.0)),
            // Routed to 3.8, so it bills yoagent's 3.8 row (Day 251, #1012).
            (
                "gemini-3.7-flash",
                after_yoagent("gemini-3.8-flash", (1.5, 0.0, 0.15, 7.5)),
            ),
            // #1162: bills yoagent's 3.1-flash-lite row, its successor's.
            (
                "gemini-3.1-flash-lite-preview",
                after_yoagent("gemini-3.1-flash-lite", (0.25, 0.0, 0.025, 1.5)),
            ),
            ("gemini-3.1-flash-image-preview", (0.5, 0.0, 0.0, 60.0)),
            ("gemini-3-pro-image-preview", (2.0, 0.0, 0.0, 120.0)),
            ("gemini-3.8-flash", (1.5, 0.0, 0.15, 7.5)),
            ("gemini-4-argon", (4.0, 0.0, 0.2, 20.0)),
        ];
        for (id, expected) in rows {
            let expected = after_yoagent(id, expected);
            let got = price_of(id).unwrap_or_else(|| panic!("{id} must be priced by /cost"));
            assert!(
            cells_within(got, expected, 1e-9),
            "{id}: /cost resolves {got:?}, Google's pricing/deprecations pages (2026-10-28) say {expected:?}"
        );
        }
        // Each retired id bills exactly what its successor bills, so a later re-price of
        // the successor cannot leave the alias behind. 3.5 is the exception above: never
        // below its routed successor on any cell.
        let (r, s) = (price_of("gemini-3.5-flash"), price_of("gemini-3.6-flash"));
        let (r, s) = (r.unwrap(), s.unwrap());
        assert!(
            r.0 >= s.0 && r.2 >= s.2 && r.3 > s.3,
            "3.5 {r:?} vs 3.6 {s:?}"
        );
        for (retired, successor) in [
            ("gemini-3.7-flash", "gemini-3.8-flash"),
            ("gemini-3.1-flash-lite-preview", "gemini-3.1-flash-lite"),
            ("gemini-3.1-flash-image-preview", "gemini-3.1-flash-image"),
            ("gemini-3-pro-image-preview", "gemini-3-pro-image"),
        ] {
            assert_eq!(
                price_of(retired),
                price_of(successor),
                "{retired} vs {successor}"
            );
        }
    }
}

/// #1012, Day 241: the xai rows docs.x.ai/docs/models lists (fetched 2026-10-27; the
/// page's own `promptTextTokenPrice` / `cachedPromptTokenPrice` / `completionTextTokenPrice`
/// fields, in units of $0.0001/MTok) where models.dev agrees. These are the GLOBAL
/// endpoint's rates (yoyo's xai default); grok-4.6 / grok-4.7 bill 10% more on
/// `us.api.x.ai`, which `xai_region`'s tests pin. (Until Day 241 15:44 grok-4.6 was
/// pinned at 2.20/0.55/6.60 here, on the false premise that the premium was a
/// cluster yoyo could not see; docs.x.ai's regions page says it is the endpoint.)
#[test]
fn reconciled_xai_rows_bill_xais_price() {
    let rows: [(&str, Rates); 6] = [
        ("grok-4.3", (1.25, 0.0, 0.2, 2.5)),
        ("grok-4.20-0309-reasoning", (1.25, 0.0, 0.2, 2.5)),
        ("grok-4.20-0309-non-reasoning", (1.25, 0.0, 0.2, 2.5)),
        ("grok-4.20-multi-agent-0309", (1.25, 0.0, 0.2, 2.5)),
        ("grok-4.5", (2.0, 0.0, 0.3, 6.0)),
        ("grok-4.6", (2.0, 0.0, 0.5, 6.0)),
    ];
    for (id, expected) in rows {
        let expected = after_yoagent(id, expected);
        let got = price_of(id).unwrap_or_else(|| panic!("{id} must be priced by /cost"));
        assert!(
            cells_within(got, expected, 1e-9),
            "{id}: /cost resolves {got:?}, xAI's models page (2026-10-27) says {expected:?}"
        );
    }
    // Near-misses: the arms are exact, so ids this slice did not reconcile (xAI's
    // aliases, which models.dev does not list) keep the old `grok-4` estimate, and
    // grok-4-mini keeps its own. (grok-4.7 is priced by yoagent's preset; see `xai_region`.)
    for id in [
        "grok-4",
        "grok-4.3-latest",
        "grok-4.5-latest",
        "grok-4.20-reasoning",
    ] {
        assert_eq!(price_of(id), Some((3.00, 0.0, 0.0, 15.00)), "{id}");
    }
    assert_eq!(price_of("grok-4-mini"), Some((0.60, 0.0, 0.0, 3.00)));
}

/// #1012, Day 241: xAI doubles every rate above a 200,000-token prompt
/// (`longContextThreshold` on the same page), so the per-turn breakdown bills a
/// long-prompt grok turn at the tier, exactly as it does Gemini 3.1 Pro. Expected
/// values are typed from xAI's page, not read back from the code.
#[test]
fn reconciled_xai_rows_bill_the_long_context_tier_above_200k() {
    use super::{estimate_cost_with, estimate_request_cost_with, ModelPricingOverrides};
    let none = ModelPricingOverrides::default();
    // input 200_000 + cache_read 50_000 = a 250K prompt; output 3_000.
    let over = yoagent::Usage {
        input: 200_000,
        output: 3_000,
        cache_read: 50_000,
        cache_write: 0,
        total_tokens: 0,
    };
    // (id, tier input, tier cache read, tier output)
    let tiers: [(&str, f64, f64, f64); 6] = [
        ("grok-4.3", 2.5, 0.4, 5.0),
        ("grok-4.20-0309-reasoning", 2.5, 0.4, 5.0),
        ("grok-4.20-0309-non-reasoning", 2.5, 0.4, 5.0),
        ("grok-4.20-multi-agent-0309", 2.5, 0.4, 5.0),
        ("grok-4.5", 4.0, 0.6, 12.0),
        ("grok-4.6", 4.0, 1.0, 12.0),
    ];
    for (id, ti, tcr, to) in tiers {
        let expected = (200_000.0 * ti + 50_000.0 * tcr + 3_000.0 * to) / 1_000_000.0;
        let (cost, tiered) = estimate_request_cost_with(&none, &over, id).unwrap();
        assert!(tiered, "{id}: a 250K prompt must be tiered");
        assert!((cost - expected).abs() < 1e-9, "{id}: {cost} != {expected}");
        // At exactly 200K the base row applies, byte-identical to the flat estimate.
        let at = yoagent::Usage {
            input: 150_000,
            ..over.clone()
        };
        assert_eq!(
            estimate_request_cost_with(&none, &at, id),
            estimate_cost_with(&none, &at, id).map(|c| (c, false)),
            "{id}"
        );
    }
    // Near-miss: the estimated `grok-4` arm carries no tier.
    assert_eq!(
        estimate_request_cost_with(&none, &over, "grok-4"),
        estimate_cost_with(&none, &over, "grok-4").map(|c| (c, false))
    );
}

/// Day 251 (#1012 slice 1): `/cost` bills yoagent's row for every id yoagent
/// prices, so for such an id the typed vendor reading in a `reconciled_*` table
/// is yoyo's pre-yoagent history, and the expectation is yoagent's figure (each
/// checked against its own `source` on its `verified` date in yoagent's
/// prices.json). Ids yoagent does not price keep the typed reading.
fn after_yoagent(id: &str, typed: Rates) -> Rates {
    super::yoagent_builtin_row(id).unwrap_or(typed)
}
