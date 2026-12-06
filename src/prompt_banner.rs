//! The one-line banner `yoyo -p` prints to stderr before the turn (#1281).
//!
//! It used to be a single `eprintln!` of
//! `  yoyo (prompt mode) — provider: X, model: Y`, which is 56 columns for
//! `ollama`/`llama3.2` and far wider for a routed model id, so on a 50-column
//! split pane the terminal folded it mid-word. This module is the pure text
//! half; `main.rs` decides the width and prints.

use unicode_width::UnicodeWidthStr;

const INDENT: &str = "  ";

/// The banner lines for `provider` (None on the Anthropic default, where the
/// banner names only the model) and `model`, laid out for `width` columns.
///
/// `width = None` means "not a terminal": the one-line form, byte-identical to
/// what was printed before #1281. With a width, the one-line form is kept when
/// it fits; otherwise it breaks at the ` — ` and `, ` separators into
/// `  yoyo (prompt mode)` / `  provider: X` / `  model: Y`. A value that still
/// does not fit beside its label moves to its own line, indented when that
/// fits and bare when not. The id is never cut: a single token longer than the
/// terminal is the one allowed overflow, because a truncated model id is wrong.
pub(crate) fn prompt_mode_banner_lines(
    provider: Option<&str>,
    model: &str,
    width: Option<usize>,
) -> Vec<String> {
    let one_line = match provider {
        Some(p) => format!("{INDENT}yoyo (prompt mode) — provider: {p}, model: {model}"),
        None => format!("{INDENT}yoyo (prompt mode) — model: {model}"),
    };
    let width = match width {
        Some(w) if one_line.width() > w => w,
        _ => return vec![one_line],
    };
    let mut lines = vec![format!("{INDENT}yoyo (prompt mode)")];
    let mut field = |label: &str, value: &str| {
        let joined = format!("{INDENT}{label}: {value}");
        if joined.width() <= width {
            lines.push(joined);
            return;
        }
        lines.push(format!("{INDENT}{label}:"));
        let indented = format!("{INDENT}{value}");
        lines.push(if indented.width() <= width {
            indented
        } else {
            value.to_string()
        });
    };
    if let Some(p) = provider {
        field("provider", p);
    }
    field("model", model);
    lines
}
