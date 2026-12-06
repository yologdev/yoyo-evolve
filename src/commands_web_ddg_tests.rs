//! DuckDuckGo bot-challenge detection (#1266): a challenge page is an error
//! the model can read, never an empty result list that looks like "nothing
//! was found".

use super::*;

/// Trimmed from the body DuckDuckGo served this runner on Day 278 for
/// `curl https://html.duckduckgo.com/html/?q=rust+toml` (HTTP 200, 15033
/// bytes, zero `result__a` anchors). Kept: the two `anomaly.js` forms, the
/// modal title/description and one puzzle tile; cut: the CSS, the other
/// tiles and the long tokens (shortened to `...`).
const DDG_CHALLENGE_FIXTURE: &str = r#"<!DOCTYPE html>
<html lang="en">
<head>
<link rel="canonical" href="https://duckduckgo.com/">
<title> DuckDuckGo </title>
</head>
<body>
<a name="top"></a>
<center id="lite_wrapper">
<a class="header-url" href="/html/"><span class="header">DuckDuckGo</span></a>
<iframe name="ifr" width="0" height="0" border="0" class="hidden"></iframe>
<form id="img-form" action="//duckduckgo.com/anomaly.js?sv=html&cc=botnet&ti=1796337413&gk=...&q=rust toml&r=use" target="ifr" method="POST"></form>
<form id="challenge-form" action="//duckduckgo.com/anomaly.js?sv=html&cc=botnet&st=1796337413&gk=...&q=rust toml&r=use" method="POST">
<div class="anomaly-modal__mask">
<div class="anomaly-modal__modal is-ie" data-testid="anomaly-modal">
<div class="anomaly-modal__title">Unfortunately, bots use DuckDuckGo too.</div>
<div class="anomaly-modal__description">Please complete the following challenge to confirm this search was made by a human.</div>
<input type="hidden" name="ct" value="...">
<div class="anomaly-modal__instructions">Select all squares containing a duck:</div>
<div class="anomaly-modal__puzzle">
<div class="anomaly-modal__box" data-index="0">
<label class="" for="image-check_6f8a" data-testid="anomaly-modal-tile-0">
<input type="checkbox" class="anomaly-modal__check" name="image-check_6f8a" id="image-check_6f8a">
<img class="anomaly-modal__image" alt=" " src="../assets/anomaly/images/challenge/6f8a.jpg"></img>
</label>
</div>
</div>
</div>
</div>
</form>
</center>
</body>
</html>"#;

/// Typed, not captured: this runner only ever gets the challenge page, so
/// no real no-results page was available. Shape follows DuckDuckGo's HTML
/// endpoint (`no-results` div, no `result__a`, no anomaly hooks).
const DDG_NO_RESULTS_FIXTURE: &str = r#"<html><body>
<div class="serp__results"><div id="links" class="results">
<div class="no-results">No results.</div>
</div></div></body></html>"#;

#[test]
fn test_ddg_bot_challenge_is_an_error_not_empty_results() {
    assert!(is_ddg_bot_challenge(DDG_CHALLENGE_FIXTURE));
    assert_eq!(
        ddg_results_from_html(DDG_CHALLENGE_FIXTURE, 5),
        Err(
            "DuckDuckGo refused this automated request with a bot challenge \
             (\"Unfortunately, bots use DuckDuckGo too\"), so the query was never searched: \
             this is NOT an empty result set. DuckDuckGo often does this to requests from \
             datacenter, VPN or shared IPs. For a keyed search backend, set EXA_API_KEY \
             (https://exa.ai)."
                .to_string()
        )
    );
}

#[test]
fn test_ddg_genuine_no_results_page_stays_empty_ok() {
    assert!(!is_ddg_bot_challenge(DDG_NO_RESULTS_FIXTURE));
    assert_eq!(ddg_results_from_html(DDG_NO_RESULTS_FIXTURE, 5), Ok(vec![]));
}

#[test]
fn test_ddg_results_page_mentioning_anomaly_is_not_a_challenge() {
    // Near miss: a real results page whose snippet talks about anomaly.js
    // must still be read as results.
    let html = r#"<div class="result">
      <a class="result__a" href="//duckduckgo.com/l/?uddg=https%3A%2F%2Fexample.com%2F">anomaly-modal docs</a>
      <a class="result__snippet" href="...">How anomaly.js and id="challenge-form" work</a>
    </div>"#;
    assert!(!is_ddg_bot_challenge(html));
    let results = ddg_results_from_html(html, 5).expect("results page is Ok");
    assert_eq!(results.len(), 1);
    assert_eq!(results[0].url, "https://example.com/");
}

// Query encoding: UTF-8 bytes, not code points. Before Day 281 `ddg_search`
// wrote `format!("%{:02X}", c as u32)`, so `é` went out as `%E9` and `中` as
// `%4E2D` (decoded by the server as `N2D`).

#[test]
fn encode_query_component_accented_letter_is_utf8_bytes() {
    assert_eq!(encode_query_component("é"), "%C3%A9");
}

#[test]
fn encode_query_component_cjk_is_utf8_bytes() {
    assert_eq!(encode_query_component("中"), "%E4%B8%AD");
}

#[test]
fn encode_query_component_emoji_is_four_utf8_bytes() {
    assert_eq!(encode_query_component("🐙"), "%F0%9F%90%99");
}

#[test]
fn encode_query_component_escapes_reserved_characters() {
    assert_eq!(encode_query_component("a b&c=d"), "a+b%26c%3Dd");
}

#[test]
fn encode_query_component_leaves_plain_ascii_unchanged() {
    assert_eq!(encode_query_component("rust-toml_1.0"), "rust-toml_1.0");
}

#[test]
fn ddg_search_url_encodes_cjk_query_as_utf8() {
    assert_eq!(
        ddg_search_url("中文"),
        "https://html.duckduckgo.com/html/?q=%E4%B8%AD%E6%96%87"
    );
}
