//! Tests for `prompt_banner::prompt_mode_banner_lines` (#1281).

use crate::prompt_banner::prompt_mode_banner_lines;
use unicode_width::UnicodeWidthStr;

fn widest(lines: &[String]) -> usize {
    lines.iter().map(|l| l.width()).max().unwrap_or(0)
}

#[test]
fn ollama_banner_fits_fifty_columns() {
    // The measured defect: the one-line form is 56 columns.
    let lines = prompt_mode_banner_lines(Some("ollama"), "llama3.2", Some(50));
    assert!(widest(&lines) <= 50, "{lines:?}");
    assert_eq!(
        lines,
        vec![
            "  yoyo (prompt mode)".to_string(),
            "  provider: ollama".to_string(),
            "  model: llama3.2".to_string(),
        ]
    );
}

#[test]
fn routed_model_id_fits_forty_columns_on_its_own_line() {
    // `  model: meta-llama/llama-3.3-70b-instruct` is 42 columns; the id
    // alone, indented, is 35, so it moves under its label and still fits.
    let id = "meta-llama/llama-3.3-70b-instruct";
    let lines = prompt_mode_banner_lines(Some("openrouter"), id, Some(40));
    assert!(widest(&lines) <= 40, "{lines:?}");
    assert_eq!(
        lines,
        vec![
            "  yoyo (prompt mode)".to_string(),
            "  provider: openrouter".to_string(),
            "  model:".to_string(),
            format!("  {id}"),
        ]
    );
}

#[test]
fn wide_terminal_keeps_the_old_single_line_byte_identical() {
    assert_eq!(
        prompt_mode_banner_lines(Some("ollama"), "llama3.2", Some(120)),
        vec!["  yoyo (prompt mode) — provider: ollama, model: llama3.2".to_string()]
    );
    assert_eq!(
        prompt_mode_banner_lines(None, "claude-opus-5-5", Some(120)),
        vec!["  yoyo (prompt mode) — model: claude-opus-5-5".to_string()]
    );
}

#[test]
fn not_a_terminal_keeps_the_old_single_line_at_any_length() {
    let id = "anthropic/claude-opus-5-5-very-long-routed-variant";
    assert_eq!(
        prompt_mode_banner_lines(Some("openrouter"), id, None),
        vec![format!(
            "  yoyo (prompt mode) — provider: openrouter, model: {id}"
        )]
    );
}

#[test]
fn anthropic_banner_without_provider_breaks_too() {
    let lines = prompt_mode_banner_lines(None, "claude-opus-5-5-20270101", Some(30));
    assert!(widest(&lines) <= 30, "{lines:?}");
    assert_eq!(
        lines,
        vec![
            "  yoyo (prompt mode)".to_string(),
            "  model:".to_string(),
            "  claude-opus-5-5-20270101".to_string(),
        ]
    );
}

#[test]
fn model_id_longer_than_the_terminal_is_the_only_allowed_overflow_and_is_never_truncated() {
    let id = "anthropic/claude-opus-5-5-very-long-routed-variant"; // 50 columns
    let lines = prompt_mode_banner_lines(Some("openrouter"), id, Some(40));
    // The whole id survives, on a line of its own.
    assert_eq!(lines.last().map(String::as_str), Some(id), "{lines:?}");
    // Every other line fits.
    for l in &lines[..lines.len() - 1] {
        assert!(l.width() <= 40, "{l:?} in {lines:?}");
    }
}
