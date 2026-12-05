//! Word-boundary wrapping of streamed prose to the terminal width (#1274).
//!
//! Without this the terminal itself breaks long lines wherever the column runs
//! out, which cuts words (`NXD` / `OMAIN`) and paths (`/pr` / `oc/net/tcp`).
//! [`ProseWrap`] sits after [`super::MarkdownRenderer`]: it is fed each raw
//! input piece (at most one line, `\n` only at its end) together with what the
//! renderer printed for it, and decides where to break. Paragraphs, list items,
//! headings and blockquotes are wrapped; code blocks (fenced or 4-space
//! indented) and table rows pass through byte-for-byte.
//!
//! A tab in wrapped text advances to the next multiple of 8 columns (the
//! terminal's default tab stop) when measured; it is printed unchanged.
//!
//! Streaming cost: the current word is held until a space or newline ends it,
//! so output lags by at most one word. `MarkdownRenderer::flush` drains it.
//! Lines already printed cannot reflow, so "re-read on resize" means the width
//! is re-read at the start of every output line.

use unicode_width::UnicodeWidthChar;

/// Fallback when neither `$COLUMNS` nor the tty reports a width.
const DEFAULT_WIDTH: usize = 80;

/// Terminal width: `$COLUMNS` when set and numeric (an explicit override), else
/// the stdout tty's width (`TIOCGWINSZ`, unix only), else 80.
pub(crate) fn terminal_width() -> usize {
    std::env::var("COLUMNS")
        .ok()
        .and_then(|s| s.trim().parse::<usize>().ok())
        .filter(|&w| w > 0)
        .or_else(tty_columns)
        .unwrap_or(DEFAULT_WIDTH)
}

#[cfg(unix)]
fn tty_columns() -> Option<usize> {
    // SAFETY: `winsize` is plain old data; TIOCGWINSZ only writes into it, and
    // a failed call (stdout not a tty) leaves it zeroed, which we reject.
    let mut ws: libc::winsize = unsafe { std::mem::zeroed() };
    let rc = unsafe { libc::ioctl(libc::STDOUT_FILENO, libc::TIOCGWINSZ, &mut ws) };
    (rc == 0 && ws.ws_col > 0).then_some(ws.ws_col as usize)
}

#[cfg(not(unix))]
fn tty_columns() -> Option<usize> {
    None
}

/// The decision half of [`ProseWrap::for_stdout`]: wrap only a real terminal,
/// and never under `--screen-reader` (plain, linear output).
pub(crate) fn wrap_enabled(stdout_is_tty: bool, plain_output: bool) -> bool {
    stdout_is_tty && !plain_output
}

/// How a raw markdown line is treated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LineKind {
    /// Wrapped; continuation lines start with this many spaces.
    Prose(usize),
    /// A blockquote, wrapped; its rendered prefix (`│ `, plus any nested `>`
    /// markers the renderer prints literally) is this many columns wide and is
    /// repeated at the start of every continuation line.
    Quote(usize),
    /// Printed untouched (code blocks, table rows).
    Pass,
}

/// Visible width of the prefix `MarkdownRenderer` prints for a quote whose
/// leading-space-trimmed raw text is `trimmed` (starts with `>`): it drops the
/// first `>` and one optional space for a 2-column `│ `, then prints the rest
/// literally, so nested markers (`> > x` shows `│ > x`) count as written.
fn quote_prefix_width(trimmed: &str) -> usize {
    let rest = trimmed.strip_prefix('>').unwrap_or(trimmed);
    let rest = rest.strip_prefix(' ').unwrap_or(rest);
    2 + rest.bytes().take_while(|&b| b == b'>' || b == b' ').count()
}

/// Classify a raw line (possibly still partial) by its start.
fn classify(raw_line: &str) -> LineKind {
    let trimmed = raw_line.trim_start_matches([' ', '\t']);
    let lead = &raw_line[..raw_line.len() - trimmed.len()]; // a suffix split: char boundary
                                                            // A list item at any depth (a nested one may sit 4+ spaces in).
    if ["- ", "* ", "+ "].iter().any(|m| trimmed.starts_with(m)) {
        // Rendered as "{lead}• ": the bullet plus one space.
        return LineKind::Prose(lead.len() + 2);
    }
    let digits = trimmed.bytes().take_while(u8::is_ascii_digit).count();
    if digits > 0 && trimmed[digits..].starts_with(". ") {
        // Rendered as "{lead}{num}. ".
        return LineKind::Prose(lead.len() + digits + 2);
    }
    if lead.contains('\t') || lead.len() >= 4 {
        return LineKind::Pass; // indented code block
    }
    if trimmed.starts_with('>') {
        return LineKind::Quote(quote_prefix_width(trimmed));
    }
    if trimmed.starts_with('#') {
        // A heading wraps flush left: the renderer drops `lead`, and the
        // heading style stays on across the break (a newline resets nothing).
        return LineKind::Prose(0);
    }
    // Table rows pass on purpose: breaking a cell inside the row would knock
    // every later cell out of its column, which reads worse than the
    // terminal's own hard break. A fence line (```) passes like code.
    if trimmed.starts_with(['|', '`']) {
        return LineKind::Pass;
    }
    LineKind::Prose(lead.len())
}

/// Where a width comes from: fixed (tests) or the live terminal.
#[derive(Debug, Clone, Copy)]
enum WidthSource {
    Fixed(usize),
    Terminal,
}

/// Progress through an ANSI escape sequence (zero visible width).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Esc {
    None,
    /// Saw ESC.
    Start,
    /// Inside `ESC [ ...` until a final byte in `@..=~`.
    Csi,
    /// Inside `ESC ] ...` until BEL or `ESC \`.
    Osc,
    /// Saw ESC inside an OSC (expecting `\`).
    OscTail,
}

/// Streaming word wrapper. See the module doc.
#[derive(Debug)]
pub struct ProseWrap {
    source: WidthSource,
    /// Width for the current output line (re-read at each line start).
    width: usize,
    /// Visible column of what has been emitted on the current line.
    col: usize,
    /// Held word (with any escapes inside it) and its visible width.
    word: String,
    word_w: usize,
    /// Held whitespace (with escapes) between the last emitted word and `word`.
    gap: String,
    gap_w: usize,
    /// Raw input of the current line, for classification.
    raw_line: String,
    esc: Esc,
    /// The rendered quote prefix (with its escapes) captured at the start of
    /// the current line, repeated after each break of a blockquote.
    prefix: String,
    /// Escapes emitted on the current line after its quote prefix, replayed
    /// after a repeated quote prefix: the prefix ends in a RESET, and this
    /// restores the italic (and any bold) that was on at the break.
    emitted_esc: String,
}

impl ProseWrap {
    /// A wrapper at a fixed width (tests, and anything that knows its width).
    pub fn fixed(width: usize) -> Self {
        Self::new(WidthSource::Fixed(width))
    }

    /// The wrapper for assistant text printed to stdout, or `None` when stdout
    /// is not a terminal or `--screen-reader` is on (output stays byte-identical).
    /// Always `None` under `cargo test`, so renderer tests never depend on the
    /// developer's terminal.
    pub fn for_stdout() -> Option<Self> {
        if cfg!(test) {
            return None;
        }
        let tty = std::io::IsTerminal::is_terminal(&std::io::stdout());
        wrap_enabled(tty, super::is_plain_output()).then(|| Self::new(WidthSource::Terminal))
    }

    fn new(source: WidthSource) -> Self {
        let mut w = Self {
            source,
            width: DEFAULT_WIDTH,
            col: 0,
            word: String::new(),
            word_w: 0,
            gap: String::new(),
            gap_w: 0,
            raw_line: String::new(),
            esc: Esc::None,
            prefix: String::new(),
            emitted_esc: String::new(),
        };
        w.reread_width();
        w
    }

    fn reread_width(&mut self) {
        self.width = match self.source {
            WidthSource::Fixed(n) => n,
            WidthSource::Terminal => terminal_width(),
        };
    }

    /// Feed one raw input piece (at most one `\n`, only at its end), what the
    /// renderer printed for it, and whether that output was code-block content.
    /// Returns what to actually print.
    pub fn feed(&mut self, raw: &str, rendered: &str, code: bool) -> String {
        self.raw_line.push_str(raw);
        let kind = if code {
            LineKind::Pass
        } else {
            classify(&self.raw_line)
        };
        let out = match kind {
            LineKind::Pass => self.pass(rendered),
            LineKind::Prose(_) | LineKind::Quote(_) => self.wrap_text(rendered, kind),
        };
        if raw.ends_with('\n') {
            self.raw_line.clear();
        }
        out
    }

    /// Emit anything held and reset for a fresh message.
    pub fn finish(&mut self) -> String {
        let mut out = String::new();
        let kind = classify(&self.raw_line);
        if kind != LineKind::Pass {
            self.place_word(&mut out, kind); // the last word may still need a break
        }
        self.release(&mut out);
        self.raw_line.clear();
        self.col = 0;
        self.esc = Esc::None;
        self.reread_width();
        out
    }

    /// Emit the held gap and word unconditionally (no break decision).
    fn release(&mut self, out: &mut String) {
        if self.gap.contains('\x1b') || self.word.contains('\x1b') {
            self.emitted_esc.push_str(&escapes_only(&self.gap));
            self.emitted_esc.push_str(&escapes_only(&self.word));
        }
        out.push_str(&self.gap);
        out.push_str(&self.word);
        self.col += self.gap_w + self.word_w;
        self.gap.clear();
        self.word.clear();
        self.gap_w = 0;
        self.word_w = 0;
    }

    /// Untouched output: release anything held, then track the column.
    fn pass(&mut self, rendered: &str) -> String {
        let mut out = String::new();
        self.release(&mut out);
        for c in rendered.chars() {
            out.push(c);
            if self.step_escape(c) {
                continue;
            }
            if c == '\n' {
                self.new_line();
            } else {
                self.col += char_width(c, self.col);
            }
        }
        out
    }

    fn new_line(&mut self) {
        self.col = 0;
        self.prefix.clear();
        self.emitted_esc.clear();
        self.reread_width();
    }

    /// Advance the escape-sequence state; true if `c` is part of an escape.
    fn step_escape(&mut self, c: char) -> bool {
        self.esc = match (self.esc, c) {
            (Esc::None, '\x1b') => Esc::Start,
            (Esc::None, _) => return false,
            (Esc::Start, '[') => Esc::Csi,
            (Esc::Start, ']') => Esc::Osc,
            (Esc::Start, _) => Esc::None,
            (Esc::Csi, '\x40'..='\x7e') => Esc::None,
            (Esc::Csi, _) => Esc::Csi,
            (Esc::Osc, '\x07') => Esc::None,
            (Esc::Osc, '\x1b') => Esc::OscTail,
            (Esc::Osc, _) => Esc::Osc,
            (Esc::OscTail, _) => Esc::None,
        };
        true
    }

    /// The held word is complete: print it here or on a new line.
    fn place_word(&mut self, out: &mut String, kind: LineKind) {
        if self.word_w == 0 {
            return; // only escapes or nothing: keep holding with the gap
        }
        let indent = match kind {
            LineKind::Prose(n) | LineKind::Quote(n) => n,
            LineKind::Pass => return,
        };
        if self.col > indent && self.col + self.gap_w + self.word_w > self.width {
            out.push('\n');
            let (prefix, replay) = (
                std::mem::take(&mut self.prefix),
                std::mem::take(&mut self.emitted_esc),
            );
            self.new_line();
            if let LineKind::Quote(_) = kind {
                // The quote bar continues: the prefix as rendered, then the
                // style that was on at the break.
                out.push_str(&prefix);
                out.push_str(&replay);
                self.prefix = prefix;
                self.emitted_esc = replay;
            } else {
                out.extend(std::iter::repeat_n(' ', indent));
            }
            self.col = indent;
            // The gap is replaced by the break, but its escapes (style
            // changes) must survive, so keep only those.
            let gap = escapes_only(&std::mem::take(&mut self.gap));
            out.push_str(&gap);
            self.emitted_esc.push_str(&gap);
            self.gap_w = 0;
        }
        self.release(out);
    }

    fn wrap_text(&mut self, rendered: &str, kind: LineKind) -> String {
        let mut out = String::new();
        for c in rendered.chars() {
            // A quote's own prefix is printed as rendered and remembered for
            // continuation lines; it is never a place to break. The width can
            // grow as a nested `> >` streams in after the first `>` rendered,
            // so escapes already held (zero width) join the prefix too.
            if let LineKind::Quote(w) = kind {
                if self.col < w && c != '\n' && self.word.is_empty() && self.gap_w == 0 {
                    let held = std::mem::take(&mut self.gap);
                    out.push_str(&held);
                    self.prefix.push_str(&held);
                    out.push(c);
                    self.prefix.push(c);
                    if !self.step_escape(c) {
                        self.col += char_width(c, self.col);
                    }
                    continue;
                }
            }
            if self.step_escape(c) {
                // Zero width: escapes travel with whatever is being held.
                if self.word.is_empty() {
                    self.gap.push(c);
                } else {
                    self.word.push(c);
                }
                continue;
            }
            match c {
                '\n' => {
                    self.place_word(&mut out, kind);
                    self.release(&mut out); // trailing spaces/escapes kept
                    out.push('\n');
                    self.new_line();
                }
                ' ' | '\t' => {
                    self.place_word(&mut out, kind);
                    self.gap.push(c);
                    self.gap_w += char_width(c, self.col + self.gap_w);
                }
                _ => {
                    self.word.push(c);
                    self.word_w += c.width().unwrap_or(0);
                }
            }
        }
        out
    }
}

/// Tab stop used to measure a tab: the terminal default.
const TAB_STOP: usize = 8;

/// Columns `c` advances when printed at column `col`: a tab moves to the next
/// multiple of [`TAB_STOP`], anything else is its Unicode display width.
fn char_width(c: char, col: usize) -> usize {
    if c == '\t' {
        TAB_STOP - col % TAB_STOP
    } else {
        c.width().unwrap_or(0)
    }
}

/// Keep only the ANSI escape sequences of `s` (drop visible characters).
fn escapes_only(s: &str) -> String {
    let mut probe = ProseWrap::fixed(DEFAULT_WIDTH);
    s.chars().filter(|&c| probe.step_escape(c)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Strip ANSI escapes and measure each output line's visible width.
    fn visible_lines(s: &str) -> Vec<(String, usize)> {
        let mut probe = ProseWrap::fixed(DEFAULT_WIDTH);
        let plain: String = s.chars().filter(|&c| !probe.step_escape(c)).collect();
        plain
            .split('\n')
            .map(|l| {
                let w = l.chars().map(|c| c.width().unwrap_or(0)).sum();
                (l.to_string(), w)
            })
            .collect()
    }

    fn feed_all(w: &mut ProseWrap, chunks: &[&str]) -> String {
        let mut out = String::new();
        for c in chunks {
            out.push_str(&w.feed(c, c, false));
        }
        out.push_str(&w.finish());
        out
    }

    const PARA: &str =
        "the nameserver is reachable but answers NXDOMAIN so no package mirror works";

    #[test]
    fn paragraph_in_odd_chunks_breaks_only_at_spaces() {
        // Mid-word splits everywhere: the wrapper must carry the word across feeds.
        let chunks = [
            "the name",
            "server is reac",
            "hable but answers NXD",
            "OMAIN so",
            " no pack",
            "age mirror wo",
            "rks",
        ];
        assert_eq!(chunks.concat(), PARA);
        let mut w = ProseWrap::fixed(20);
        let out = feed_all(&mut w, &chunks);
        let lines = visible_lines(&out);
        assert!(
            lines.len() > 1,
            "a 76-char paragraph at width 20 must wrap: {out:?}"
        );
        for (l, width) in &lines {
            assert!(*width <= 20, "line wider than 20: {l:?}");
        }
        assert!(out.contains("NXDOMAIN"), "word cut: {out:?}");
        assert_eq!(out.replace('\n', " "), PARA, "only spaces became breaks");
    }

    #[test]
    fn ansi_styled_words_do_not_count_toward_width() {
        // "aaaa bbbb cccc" is 14 visible columns; with bold escapes it is far more bytes.
        let styled = "\x1b[1maaaa\x1b[0m \x1b[1mbbbb\x1b[0m \x1b[1mcccc\x1b[0m";
        let mut w = ProseWrap::fixed(14);
        let out = feed_all(&mut w, &[styled]);
        assert_eq!(out, styled, "fits in 14 columns, so no break");
    }

    #[test]
    fn word_longer_than_line_is_emitted_unbroken() {
        let path = "/proc/net/tcp/some/very/long/path/xyz123"; // 40 chars
        assert_eq!(path.len(), 40);
        let input = format!("see {path} here");
        let mut w = ProseWrap::fixed(20);
        let out = feed_all(&mut w, &[&input]);
        assert_eq!(out, format!("see\n{path}\nhere"));
    }

    #[test]
    fn list_item_continuation_gets_hanging_indent() {
        let raw = "- alpha beta gamma delta\n";
        let rendered = "\x1b[36m•\x1b[0m alpha beta gamma delta\n";
        let mut w = ProseWrap::fixed(14);
        let out = w.feed(raw, rendered, false);
        assert_eq!(out, "\x1b[36m•\x1b[0m alpha beta\n  gamma delta\n");
    }

    #[test]
    fn code_passes_through() {
        // Until the second slice of #1274 this test also asserted that a long
        // heading passed through; headings now wrap (see the heading tests).
        let mut w = ProseWrap::fixed(10);
        let long = "let x = some_function(argument_one, argument_two);\n";
        assert_eq!(w.feed(long, long, true), long);
        let indented = "    indented code that is long\n";
        assert_eq!(w.feed(indented, indented, false), indented);
    }

    #[test]
    fn classify_table() {
        assert_eq!(classify("plain"), LineKind::Prose(0));
        assert_eq!(classify("  - item"), LineKind::Prose(4));
        assert_eq!(classify("12. item"), LineKind::Prose(4));
        assert_eq!(classify("    code"), LineKind::Pass);
        assert_eq!(classify("\tcode"), LineKind::Pass);
        assert_eq!(classify("| a | b |"), LineKind::Pass);
        assert_eq!(classify("> quote"), LineKind::Quote(2));
        assert_eq!(classify(">quote"), LineKind::Quote(2));
        assert_eq!(classify("> > nested"), LineKind::Quote(4));
        assert_eq!(classify("  # heading"), LineKind::Prose(0));
        assert_eq!(classify("```rust"), LineKind::Pass);
        assert_eq!(classify("2026 was a year"), LineKind::Prose(0));
        assert_eq!(classify("    - nested"), LineKind::Prose(6));
    }

    #[test]
    fn wrap_enabled_only_on_a_tty_without_screen_reader() {
        assert!(wrap_enabled(true, false));
        assert!(!wrap_enabled(false, false), "piped output is never wrapped");
        assert!(
            !wrap_enabled(true, true),
            "--screen-reader is never wrapped"
        );
        assert!(!wrap_enabled(false, true));
    }

    fn render(r: &mut super::super::MarkdownRenderer, chunks: &[&str]) -> String {
        let mut out: String = chunks.iter().map(|c| r.render_delta(c)).collect();
        out.push_str(&r.flush());
        out
    }

    const CODE_LINE: &str = "let result = compute_something(alpha, beta, gamma, delta_x);";

    fn doc() -> String {
        format!(
            "Here is a paragraph that is clearly longer than twenty columns.\n\n```rust\n{CODE_LINE}\n```\n- a list item that also runs past the width\n"
        )
    }

    #[test]
    fn renderer_wraps_paragraph_but_leaves_code_block_byte_identical() {
        assert_eq!(CODE_LINE.chars().count(), 60);
        let doc = doc();
        // Odd chunking, including splits inside words and inside the fence.
        let chunks: Vec<String> = doc
            .as_bytes()
            .chunks(7)
            .map(|b| String::from_utf8(b.to_vec()).unwrap())
            .collect();
        let chunks: Vec<&str> = chunks.iter().map(String::as_str).collect();
        let wrapped = render(
            &mut super::super::MarkdownRenderer::with_wrap_width(20),
            &chunks,
        );
        let plain = render(&mut super::super::MarkdownRenderer::new(), &chunks);

        // The code block (opening fence to closing fence) is byte-identical to
        // the unwrapped render of the same stream.
        let code_block = |s: &str| {
            let start = s.find("```rust").expect("opening fence");
            let end = start + 3 + s[start + 3..].find("```").expect("closing fence");
            s[start..end].to_string()
        };
        assert_eq!(
            code_block(&wrapped),
            code_block(&plain),
            "code block was touched"
        );

        // Every prose line fits in 20 columns; only the code line may exceed.
        for (l, width) in visible_lines(&wrapped) {
            if !l.contains("compute_something") {
                assert!(width <= 20, "prose line wider than 20: {l:?}\n{wrapped}");
            }
        }
        assert!(
            visible_lines(&wrapped)
                .iter()
                .any(|(l, _)| l == "Here is a paragraph"),
            "paragraph was not wrapped at a word boundary:\n{wrapped}"
        );
        // List continuation lines hang under the item text.
        assert!(wrapped.contains("\n  also runs past"), "{wrapped:?}");
    }

    #[test]
    fn wide_enough_wrap_is_byte_identical_to_no_wrap() {
        // With nothing to break, the wrapper must not change one byte, however
        // the stream is chunked: it only ever replaces a gap with a break.
        let doc = doc();
        for n in [1, 3, 7, 1000] {
            let chunks: Vec<String> = doc
                .as_bytes()
                .chunks(n)
                .map(|b| String::from_utf8(b.to_vec()).unwrap())
                .collect();
            let chunks: Vec<&str> = chunks.iter().map(String::as_str).collect();
            let plain = render(&mut super::super::MarkdownRenderer::new(), &chunks);
            let out = render(
                &mut super::super::MarkdownRenderer::with_wrap_width(500),
                &chunks,
            );
            assert_eq!(out, plain, "chunk size {n}");
        }
    }

    /// Render `doc` through the real renderer at `width` (one chunk per byte,
    /// the worst streaming case) and return the visible lines.
    fn render_narrow(doc: &str, width: usize) -> (String, Vec<(String, usize)>) {
        let chunks: Vec<String> = doc.chars().map(String::from).collect();
        let chunks: Vec<&str> = chunks.iter().map(String::as_str).collect();
        let out = render(
            &mut super::super::MarkdownRenderer::with_wrap_width(width),
            &chunks,
        );
        let lines = visible_lines(&out);
        (out, lines)
    }

    const QUOTE_TEXT: &str =
        "the nameserver is reachable but answers NXDOMAIN so no package mirror works";

    #[test]
    fn long_blockquote_wraps_and_every_line_keeps_the_quote_bar() {
        let (out, lines) = render_narrow(&format!("> {QUOTE_TEXT}\n"), 30);
        let lines: Vec<_> = lines.into_iter().filter(|(l, _)| !l.is_empty()).collect();
        assert!(
            lines.len() > 2,
            "a 76-char quote at width 30 must wrap: {out:?}"
        );
        for (l, width) in &lines {
            assert!(
                l.starts_with("│ "),
                "line lost the quote bar: {l:?}\n{out:?}"
            );
            assert!(*width <= 30, "line wider than 30: {l:?}");
        }
        let words: Vec<&str> = lines
            .iter()
            .flat_map(|(l, _)| l["│ ".len()..].split(' '))
            .collect();
        assert_eq!(words.join(" "), QUOTE_TEXT, "a word was cut or lost");
        // Each continuation re-opens the italic the RESET in the bar closed.
        assert_eq!(
            out.matches("\n\x1b[2m│\x1b[0m \x1b[3m").count(),
            lines.len() - 1,
            "{out:?}"
        );
    }

    #[test]
    fn nested_blockquote_repeats_its_visible_prefix() {
        let (out, lines) = render_narrow(&format!("> > {QUOTE_TEXT}\n"), 30);
        let lines: Vec<_> = lines.into_iter().filter(|(l, _)| !l.is_empty()).collect();
        assert!(lines.len() > 2, "{out:?}");
        for (l, width) in &lines {
            assert!(l.starts_with("│ > "), "nested prefix lost: {l:?}\n{out:?}");
            assert!(*width <= 30, "line wider than 30: {l:?}");
        }
    }

    #[test]
    fn long_heading_wraps_at_spaces_flush_left() {
        let heading = "## A heading about nameservers that answer NXDOMAIN forever";
        let (out, lines) = render_narrow(&format!("{heading}\n"), 30);
        let lines: Vec<_> = lines.into_iter().filter(|(l, _)| !l.is_empty()).collect();
        assert!(lines.len() > 1, "a long heading must wrap: {out:?}");
        for (l, width) in &lines {
            assert!(*width <= 30, "line wider than 30: {l:?}\n{out:?}");
            assert!(!l.starts_with(' '), "no hanging indent: {l:?}");
        }
        // Only spaces became breaks; the marker is dropped under color (#1029)
        // and kept without it, so compare the text after it.
        let joined = lines
            .iter()
            .map(|(l, _)| l.as_str())
            .collect::<Vec<_>>()
            .join(" ");
        assert!(
            joined.ends_with("A heading about nameservers that answer NXDOMAIN forever"),
            "{joined:?}"
        );
    }

    #[test]
    fn table_row_longer_than_the_width_passes_byte_for_byte() {
        let row = "| a long cell that runs on | another long cell here |\n";
        let mut w = ProseWrap::fixed(30);
        assert_eq!(w.feed(row, row, false), row);
        // And through the renderer: identical to the unwrapped render.
        let (out, _) = render_narrow(row, 30);
        let (plain, _) = {
            let chunks: Vec<String> = row.chars().map(String::from).collect();
            let chunks: Vec<&str> = chunks.iter().map(String::as_str).collect();
            (
                render(&mut super::super::MarkdownRenderer::new(), &chunks),
                (),
            )
        };
        assert_eq!(out, plain);
    }

    #[test]
    fn tab_advances_to_the_next_multiple_of_eight() {
        // "ab\tcd": the tab moves from column 2 to 8, so "cd" ends at 10.
        let mut w = ProseWrap::fixed(10);
        assert_eq!(feed_all(&mut w, &["ab\tcd ef"]), "ab\tcd\nef");
        // Counted as one column (the old behaviour), "ab\tcd ef" is 8 wide and
        // would not break at 9; at the tab stop "ab\tcd" alone is 10 wide.
        let mut w = ProseWrap::fixed(9);
        assert_eq!(feed_all(&mut w, &["ab\tcd ef"]), "ab\ncd ef");
        // A tab that overruns the width is a break point like a space.
        let mut w = ProseWrap::fixed(10);
        assert_eq!(feed_all(&mut w, &["abcdefg\thij"]), "abcdefg\nhij");
    }

    #[test]
    fn for_stdout_is_off_under_test() {
        assert!(ProseWrap::for_stdout().is_none());
    }
}
