//! `web_search` against a SearXNG instance the user names in `YOYO_SEARXNG_URL` (#1285).
//!
//! Opt-in and environment-only: every query the model sends goes to this host,
//! so a project `.yoyo.toml` must not be able to choose it (the same class as
//! `base_url`, gated in `project_trust_grants`). When the variable is unset or
//! empty, nothing here runs and `web_search` behaves exactly as before. When it
//! is set and the instance fails, the error is returned as-is: there is no
//! fallback to DuckDuckGo, because a silent switch would send the user's
//! queries somewhere they did not choose.

use super::{encode_query_component, format_search_results, WebSearchResult};

/// The environment variable that names the SearXNG instance.
pub(crate) const SEARXNG_URL_ENV: &str = "YOYO_SEARXNG_URL";

/// The configured SearXNG base URL, read at call time, or `None` when unset/empty.
pub(crate) fn searxng_base_url() -> Option<String> {
    parse_searxng_base(std::env::var(SEARXNG_URL_ENV).ok().as_deref())
}

/// Trimmed, non-empty, with trailing `/` stripped.
fn parse_searxng_base(raw: Option<&str>) -> Option<String> {
    let base = raw?.trim().trim_end_matches('/');
    (!base.is_empty()).then(|| base.to_string())
}

/// `host[:port]` of the base URL, for messages. User info (`user:pass@`) is
/// never echoed; an unparsable value is shown as given.
fn searxng_host(base: &str) -> String {
    match url::Url::parse(base) {
        Ok(u) => match (u.host_str(), u.port()) {
            (Some(h), Some(p)) => format!("{h}:{p}"),
            (Some(h), None) => h.to_string(),
            _ => base.to_string(),
        },
        Err(_) => base.to_string(),
    }
}

/// `<base>/search?q=<query, UTF-8 percent-encoded>&format=json`.
fn searxng_request_url(base: &str, query: &str) -> String {
    let base = base.trim_end_matches('/');
    format!(
        "{base}/search?q={}&format=json",
        encode_query_component(query)
    )
}

/// The message for an HTTP 403: SearXNG's default settings list only `html`
/// under `search.formats`, so this is the first error a new instance gives.
fn searxng_forbidden_message(host: &str) -> String {
    format!(
        "SearXNG at {host} refused format=json (HTTP 403): enable `json` under \
         `search.formats` in its settings.yml"
    )
}

/// Map a non-2xx HTTP status to the error the model and the user read.
fn searxng_status_error(status: u16, host: &str) -> Option<String> {
    match status {
        200..=299 => None,
        403 => Some(searxng_forbidden_message(host)),
        _ => Some(format!(
            "SearXNG at {host} answered HTTP {status}, not search results \
             (check YOYO_SEARXNG_URL)"
        )),
    }
}

/// Parse a SearXNG `format=json` body into results.
fn parse_searxng_json(
    body: &str,
    max_results: usize,
    host: &str,
) -> Result<Vec<WebSearchResult>, String> {
    let v: serde_json::Value = serde_json::from_str(body).map_err(|_| {
        format!(
            "SearXNG at {host} did not answer JSON (is YOYO_SEARXNG_URL the instance's base URL?)"
        )
    })?;
    let str_of = |r: &serde_json::Value, k: &str| r[k].as_str().unwrap_or("").trim().to_string();
    let results: Vec<WebSearchResult> = v["results"]
        .as_array()
        .map(|a| a.as_slice())
        .unwrap_or(&[])
        .iter()
        .map(|r| WebSearchResult {
            title: str_of(r, "title"),
            url: str_of(r, "url"),
            snippet: str_of(r, "content"),
        })
        .filter(|r| !r.url.is_empty())
        .take(max_results)
        .collect();
    if results.is_empty() {
        // Each entry is `[engine, reason]` in SearXNG's output; accept a bare
        // string too rather than drop it.
        let engines: Vec<String> = v["unresponsive_engines"]
            .as_array()
            .map(|a| a.as_slice())
            .unwrap_or(&[])
            .iter()
            .filter_map(|e| match e {
                serde_json::Value::String(s) => Some(s.clone()),
                serde_json::Value::Array(p) => {
                    let name = p.first()?.as_str()?;
                    Some(match p.get(1).and_then(|r| r.as_str()) {
                        Some(reason) => format!("{name} ({reason})"),
                        None => name.to_string(),
                    })
                }
                _ => None,
            })
            .collect();
        if !engines.is_empty() {
            return Err(format!(
                "SearXNG at {host} returned no results; its engines did not answer: {}",
                engines.join(", ")
            ));
        }
    }
    Ok(results)
}

/// Split curl's stdout, written with `-w "\n%{http_code}"`, into body and status.
fn split_body_and_status(out: &str) -> (&str, u16) {
    match out.rsplit_once('\n') {
        Some((body, code)) => (body, code.trim().parse().unwrap_or(0)),
        None => ("", out.trim().parse().unwrap_or(0)),
    }
}

/// Search the SearXNG instance at `base`. Errors name the host; nothing falls back.
pub(crate) fn searxng_search(
    base: &str,
    query: &str,
    max_results: usize,
) -> Result<Vec<WebSearchResult>, String> {
    let host = searxng_host(base);
    if !(base.starts_with("http://") || base.starts_with("https://")) {
        return Err(format!(
            "{SEARXNG_URL_ENV} must start with http:// or https:// (got {host})"
        ));
    }
    let output = std::process::Command::new("curl")
        .args([
            "-sSL", // -S: keep curl's error text for the message
            "--max-time",
            "20",
            "-A",
            "Mozilla/5.0 (compatible; yoyo-agent/0.1)",
            "-H",
            "accept: application/json",
            "-w",
            "\n%{http_code}",
            &searxng_request_url(base, query),
        ])
        .output()
        .map_err(|e| format!("failed to run curl: {e}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!(
            "could not reach SearXNG at {host} (curl exit {}): {}",
            output.status.code().unwrap_or(-1),
            stderr.trim()
        ));
    }
    let out = String::from_utf8_lossy(&output.stdout);
    let (body, status) = split_body_and_status(&out);
    if let Some(e) = searxng_status_error(status, &host) {
        return Err(e);
    }
    parse_searxng_json(body, max_results, &host)
}

/// The `web_search` tool's text for the SearXNG backend: results, or the error.
pub(crate) fn searxng_search_and_read(base: &str, query: &str, max_results: usize) -> String {
    match searxng_search(base, query, max_results) {
        Ok(results) if results.is_empty() => format!(
            "No results found (searched the SearXNG instance at {}).",
            searxng_host(base)
        ),
        Ok(results) => format_search_results(&results),
        Err(e) => format!("Web search failed: {e}"),
    }
}

fn searxng_description_text(base: &str) -> String {
    format!(
        "Search the web using the SearXNG instance at {} ({SEARXNG_URL_ENV} is set). Returns \
         a list of search results with titles, URLs, and snippets. If that instance fails, the \
         error is returned; there is no fallback to another search engine. Use this when you \
         need to look up documentation, find solutions to errors, or research unfamiliar \
         topics. The 'depth' parameter ('auto' or 'deep') applies only to the Exa backend and \
         is ignored here.",
        searxng_host(base)
    )
}

/// The `web_search` description when `base` is configured. `AgentTool::description`
/// returns `&str` borrowed from a unit struct, so the text is leaked once per
/// distinct base URL (in practice once per process) and reused after that.
pub(crate) fn searxng_tool_description(base: &str) -> &'static str {
    use std::sync::Mutex;
    static LAST: Mutex<Option<(String, &'static str)>> = Mutex::new(None);
    let mut last = crate::sync_util::lock_or_recover(&LAST);
    if let Some((b, d)) = last.as_ref() {
        if b == base {
            return d;
        }
    }
    let d: &'static str = Box::leak(searxng_description_text(base).into_boxed_str());
    *last = Some((base.to_string(), d));
    d
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Shape copied from SearXNG's documented `format=json` output (Search API docs).
    const FIXTURE: &str = r#"{
      "query": "rust tree-sitter",
      "number_of_results": 0,
      "results": [
        {"url": "https://tree-sitter.github.io/", "title": "Tree-sitter",
         "content": "Tree-sitter is a parser generator tool", "engine": "duckduckgo",
         "engines": ["duckduckgo", "brave"], "score": 2.0, "category": "general"},
        {"url": "https://docs.rs/tree-sitter", "title": "tree_sitter - Rust",
         "engine": "brave", "engines": ["brave"], "score": 1.0, "category": "general"}
      ],
      "answers": [], "corrections": [], "infoboxes": [], "suggestions": [],
      "unresponsive_engines": [["google", "timeout"]]
    }"#;

    #[test]
    fn base_url_is_trimmed_and_unset_or_empty_is_none() {
        assert_eq!(parse_searxng_base(None), None);
        assert_eq!(parse_searxng_base(Some("")), None);
        assert_eq!(parse_searxng_base(Some("   ")), None);
        assert_eq!(parse_searxng_base(Some("/")), None);
        assert_eq!(
            parse_searxng_base(Some(" http://h:8080/ ")),
            Some("http://h:8080".to_string())
        );
    }

    #[test]
    fn request_url_has_one_slash_json_format_and_utf8_encoding() {
        assert_eq!(
            searxng_request_url("http://h:8080/", "rust 中"),
            "http://h:8080/search?q=rust+%E4%B8%AD&format=json"
        );
        assert_eq!(
            searxng_request_url("https://s.example/searx", "a&b=c"),
            "https://s.example/searx/search?q=a%26b%3Dc&format=json"
        );
    }

    #[test]
    fn parses_results_with_and_without_content() {
        let r = parse_searxng_json(FIXTURE, 10, "h").unwrap();
        assert_eq!(
            r,
            vec![
                WebSearchResult {
                    title: "Tree-sitter".into(),
                    url: "https://tree-sitter.github.io/".into(),
                    snippet: "Tree-sitter is a parser generator tool".into(),
                },
                WebSearchResult {
                    title: "tree_sitter - Rust".into(),
                    url: "https://docs.rs/tree-sitter".into(),
                    snippet: String::new(),
                },
            ]
        );
        assert_eq!(parse_searxng_json(FIXTURE, 1, "h").unwrap().len(), 1);
    }

    #[test]
    fn empty_results_with_unresponsive_engines_is_an_error_naming_them() {
        let body = r#"{"query":"x","results":[],"unresponsive_engines":[["google","timeout"],["bing","CAPTCHA"]]}"#;
        assert_eq!(
            parse_searxng_json(body, 5, "h:8080").unwrap_err(),
            "SearXNG at h:8080 returned no results; its engines did not answer: \
             google (timeout), bing (CAPTCHA)"
        );
        // A genuine empty result set stays Ok(empty).
        let empty = r#"{"query":"x","results":[],"unresponsive_engines":[]}"#;
        assert_eq!(parse_searxng_json(empty, 5, "h").unwrap(), vec![]);
    }

    #[test]
    fn non_json_body_says_the_instance_did_not_answer_json() {
        let e = parse_searxng_json("<html>SearXNG</html>", 5, "h:8080").unwrap_err();
        assert!(
            e.starts_with("SearXNG at h:8080 did not answer JSON"),
            "{e}"
        );
    }

    #[test]
    fn http_403_names_the_json_format_setting() {
        assert_eq!(
            searxng_status_error(403, "localhost:8888").unwrap(),
            "SearXNG at localhost:8888 refused format=json (HTTP 403): enable `json` under \
             `search.formats` in its settings.yml"
        );
        assert_eq!(searxng_status_error(200, "h"), None);
        let e = searxng_status_error(502, "h:1").unwrap();
        assert!(e.contains("h:1") && e.contains("HTTP 502"), "{e}");
    }

    #[test]
    fn status_is_split_from_the_curl_write_out_line() {
        assert_eq!(split_body_and_status("{\"a\":1}\n200"), ("{\"a\":1}", 200));
        assert_eq!(split_body_and_status("x\ny\n403"), ("x\ny", 403));
        assert_eq!(split_body_and_status("000"), ("", 0));
    }

    #[test]
    fn host_hides_user_info_and_keeps_port() {
        assert_eq!(searxng_host("http://u:secret@h:8080/x"), "h:8080");
        assert_eq!(searxng_host("https://search.example"), "search.example");
        assert_eq!(searxng_host("not a url"), "not a url");
    }

    #[test]
    fn non_http_base_is_refused_before_any_request() {
        let e = searxng_search("localhost:8080", "q", 5).unwrap_err();
        assert!(
            e.starts_with("YOYO_SEARXNG_URL must start with http://"),
            "{e}"
        );
    }

    #[test]
    fn description_names_searxng_and_the_host() {
        let d = searxng_tool_description("http://h:8080");
        assert!(
            d.starts_with("Search the web using the SearXNG instance at h:8080"),
            "{d}"
        );
        assert!(d.contains("no fallback"), "{d}");
        assert!(!d.contains("DuckDuckGo") && !d.contains("Exa API"), "{d}");
        // Same base → same leaked string, not a new allocation per call.
        assert!(std::ptr::eq(d, searxng_tool_description("http://h:8080")));
    }

    /// The wiring: the live tool's description follows YOYO_SEARXNG_URL at call time.
    #[test]
    #[serial_test::serial]
    fn web_search_tool_description_follows_the_env_var() {
        use yoagent::types::AgentTool;
        let saved = std::env::var(SEARXNG_URL_ENV).ok();
        std::env::set_var(SEARXNG_URL_ENV, "http://127.0.0.1:9/");
        let set = crate::tools::WebSearchTool.description().to_string();
        std::env::set_var(SEARXNG_URL_ENV, "");
        let empty = crate::tools::WebSearchTool.description().to_string();
        match saved {
            Some(v) => std::env::set_var(SEARXNG_URL_ENV, v),
            None => std::env::remove_var(SEARXNG_URL_ENV),
        }
        assert!(set.contains("SearXNG instance at 127.0.0.1:9"), "{set}");
        assert!(!empty.contains("SearXNG"), "{empty}");
    }
}
