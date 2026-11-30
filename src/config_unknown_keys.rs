//! Warn when a loaded config file has a key yoyo never reads (#1171).
//!
//! `parse_config_file` puts every top-level key into a flat map and the
//! readers look up the names they know, so a typo (`modle = "gpt-4o"`) was
//! simply never looked up: the run went ahead on the default model and said
//! nothing. This module names those keys, once per process, on stderr. It
//! **warns, never refuses**: a key from a newer yoyo, or one the user's own
//! tooling reads, must not break the run.
//!
//! "Never reads" is defined by the readers, not by `/config set`'s list:
//! - the flat map is read by name (`file_config.get("model")`, `config_flag`,
//!   the numeric settings, `hooks.<phase>.<tool>` by prefix). Since #1184
//!   slice 2 the map holds TOML's top-level keys only (plus every spelling of
//!   `hooks`), so these names are read only before the first header (until
//!   then the map was flattened across sections);
//! - four tables are read by key from the toml crate's parse
//!   (`permissions` / `directories`: `allow`, `deny`; `mcp_servers.<name>`:
//!   `command`, `args`, `env`; `model_pricing.<name>`: `input`, `output`),
//!   in every TOML spelling (header, dotted key, inline table).
//!
//! #1184: the detector reads the same parse (`toml::de::DeTable`, the spanned
//! form `toml::Table` is built from), never the file's lines; the spans only
//! give each warning its line number and quote. Superseded, recorded rather
//! than erased: until Day 275 this list said the section parsers used "the
//! same header rule ... a line that starts with `[` and ends with `]`", and
//! `unknown_config_keys` walked the file line by line with that rule.
//!
//! The census of `TOP_LEVEL_KEYS` was taken from those readers (a grep of
//! `.get("…")` / `.contains_key("…")` / `config_flag(config, "…")` /
//! `&file_config, "…"` over non-test `src/`), and
//! `every_flat_map_reader_key_is_known` re-runs that grep so a new reader whose
//! key is missing here fails a test by name.

use crate::commands::closest_match;
use toml::de::{DeTable, DeValue};

/// Every top-level key some reader of the flat config map looks up.
pub(crate) const TOP_LEVEL_KEYS: &[&str] = &[
    "api_key",
    "audit",
    "auto_commit",
    "auto_continue",
    "auto_edit",
    "auto_watch",
    "base_url",
    "context_window",
    "continue_on_silence",
    "cost_warn_usd",
    "fallback",
    "hints",
    "lite",
    "max_auto_continues",
    "max_tokens",
    "max_turns",
    "mcp",
    "model",
    "no_bell",
    "no_color",
    "notify_command",
    "provider",
    "quiet",
    "retry_after_partial",
    "sub_agent_model",
    "system_file",
    "system_prompt",
    "temperature",
    "thinking",
    "wait_for_reset",
];

/// Hook keys are `hooks.<phase>.<tool>`; `hooks::parse_hooks_from_config`
/// owns judging their shape (and already warns on a malformed one).
const HOOK_KEY_PREFIX: &str = "hooks.";

/// One thing in a config file that no reader looks at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum UnknownKey {
    /// A key no reader looks up. `section` is the header it sits under (as
    /// written, without brackets), `None` at top level.
    Key {
        line: usize,
        key: String,
        section: Option<String>,
        suggestion: Option<String>,
    },
    /// Valid TOML that names one of yoyo's tables in a spelling no reader
    /// reads (#1178): a dotted key, a sub-table, an array of tables. Not a
    /// typo, so no did-you-mean: the warning names the spelling yoyo reads.
    /// `header` findings collect the keys under them, like `Section`.
    Unread {
        line: usize,
        written: String,
        path: String,
        keys: Vec<String>,
        header: bool,
        spelling: String,
        fence: bool,
    },
    /// A section no parser reads, with the keys under it that nothing reads
    /// either (a top-level name under it too, since #1184 slice 2).
    Section {
        line: usize,
        header: String,
        keys: Vec<String>,
        suggestion: Option<String>,
    },
}

/// Is `key` a flat-map name some reader looks up? Also the authority for
/// which `config show` / `config get` values are masked (#1199).
pub(crate) fn is_top_level_key(key: &str) -> bool {
    TOP_LEVEL_KEYS.contains(&key)
        || key
            .strip_prefix(HOOK_KEY_PREFIX)
            .is_some_and(|rest| !rest.is_empty())
}

/// Edit budget for a did-you-mean: one edit for short names, two otherwise
/// (`modle` → `model` is two, a transposition).
fn max_edits(word: &str) -> usize {
    if word.chars().count() <= 4 {
        1
    } else {
        2
    }
}

/// A did-you-mean for an unread section header, rendered as a header.
fn section_suggestion(section: &str) -> Option<String> {
    let (stem, rest) = match section.split_once('.') {
        Some((s, r)) => (s, Some(r)),
        None => (section, None),
    };
    let best = closest_match(stem, &TABLE_STEMS, max_edits(stem))?;
    Some(match (best, rest) {
        ("mcp_servers" | "model_pricing", Some(r)) if !r.trim().is_empty() => {
            format!("[{best}.{r}]")
        }
        ("mcp_servers" | "model_pricing", _) => format!("[{best}.<name>]"),
        _ => format!("[{best}]"),
    })
}

/// The tables yoyo reads by header; a valid TOML name under one of them in
/// another spelling is [`UnknownKey::Unread`], not a typo.
const TABLE_STEMS: [&str; 4] = ["permissions", "directories", "mcp_servers", "model_pricing"];

/// For a TOML path (`parts`) under one of [`TABLE_STEMS`], the spelling yoyo
/// does read, and whether the table is a fence. `None` for any other path.
fn spelling_yoyo_reads(parts: &[String]) -> Option<(String, bool)> {
    let stem = parts.first()?.as_str();
    if !TABLE_STEMS.contains(&stem) {
        return None;
    }
    let part = |p: &String| toml_key_part(p);
    Some(match (stem, parts) {
        ("permissions" | "directories", [.., k]) if k == "allow" || k == "deny" => {
            (format!("`[{stem}]` then `{k} = [...]`"), true)
        }
        ("permissions" | "directories", _) => (
            format!("`[{stem}]` then `allow = [...]` / `deny = [...]`"),
            true,
        ),
        ("mcp_servers", [_, name, k]) => {
            (format!("`[{stem}.{}]` then `{k} = ...`", part(name)), false)
        }
        ("mcp_servers", _) => (format!("`[{stem}.<name>]` then `command = ...`"), false),
        ("model_pricing", [_, id, k]) => {
            (format!("`[{stem}.{}]` then `{k} = ...`", part(id)), false)
        }
        ("model_pricing", _) => (format!("`[{stem}.<id>]` then `input = ...`"), false),
        _ => return None,
    })
}

/// The tables `config_toml_read` reads through the `toml` crate (#1182), so
/// any TOML spelling of them is read; the detector judges an entry in them by
/// the full path it sets and the value's type, never by its header form.
const PARSED_TABLES: [&str; 2] = ["mcp_servers", "model_pricing"];

/// The keys read inside one entry of a parsed table.
fn parsed_entry_keys(stem: &str) -> &'static [&'static str] {
    if stem == "mcp_servers" {
        &["command", "args", "env"]
    } else {
        &["input", "output"]
    }
}

/// A header under a parsed table that opens a table the reader reads:
/// `[t]`, `[t.<name>]` and `[mcp_servers.<name>.env]`.
fn parsed_header_is_read(path: &[String]) -> bool {
    match path {
        [_] | [_, _] => true,
        [stem, _, k] => stem == "mcp_servers" && k == "env",
        _ => false,
    }
}

/// What the reader needs at a parsed-table path, for the warning.
fn parsed_spelling(path: &[String]) -> String {
    let stem = path[0].as_str();
    let entry = match path.get(1) {
        Some(n) => format!("`[{stem}.{}]`", toml_key_part(n)),
        None => format!("`[{stem}.<name>]`"),
    };
    let what = match path.get(2).map(String::as_str) {
        Some("command") => "`command = \"<program>\"` (a string); the server is not started",
        Some("args") => "`args = [\"...\"]` (a list of strings); the server is not started",
        Some("env") => {
            "`env = { NAME = \"value\" }` (a table of strings); the server is not started"
        }
        Some("input" | "output") => {
            "`input = 1.5` / `output = 6.0` (numbers); the price is dropped"
        }
        _ if stem == "mcp_servers" => "`command = ...` (a server is a table)",
        _ => "`input = ...` / `output = ...` (a price is a table)",
    };
    format!("{entry} then {what}")
}

/// One TOML key part as written in a header: bare when it can be, else quoted.
fn toml_key_part(p: &str) -> String {
    if toml_key_segments(p).is_some_and(|s| s.len() == 1 && s[0] == p) {
        p.to_string()
    } else {
        format!("\"{}\"", p.replace('\\', "\\\\").replace('"', "\\\""))
    }
}

/// The header reader of `config_value`'s line walker, the last one left on
/// #1184 (until Day 275 this module's own walker and, before that, every
/// section parser used it; #1174): the text between the outer `[` and `]` of a header line, or `None`
/// for a line that is not a header. A trailing `# comment` is legal TOML and is
/// dropped first, but only outside quotes, so `[mcp_servers."a#b"]` keeps its
/// name. `[[t]]` yields `[t]`, as the old `ends_with(']')` readers saw it, and
/// `[x] y = 1` (not TOML) is still `None`. Before #1174 each parser required the
/// line to END in `]`, so `[directories] # keep out` was no header at all and
/// its `deny` list was dropped: a fence that failed open.
///
/// The name comes back the way TOML reads it (#1178): `[ directories ]`,
/// `["directories"]` and `[mcp_servers . "fs"]` are `directories` and
/// `mcp_servers.fs` (parts unquoted, joined by `.`). Text that is not a TOML
/// key comes back trimmed, so the unknown-section warning still names it.
pub(crate) fn toml_section_header(line: &str) -> Option<String> {
    let inner = header_inner(line)?;
    if inner.starts_with('[') && inner.ends_with(']') {
        // An array table: the readers have always seen `[t]`; unchanged.
        return Some(inner.to_string());
    }
    Some(toml_key(inner).unwrap_or_else(|| inner.trim().to_string()))
}

/// The text between a header line's brackets, as written.
fn header_inner(line: &str) -> Option<&str> {
    let line = line.trim();
    let mut quote: Option<char> = None;
    let mut escaped = false;
    let mut end = line.len();
    for (i, c) in line.char_indices() {
        match quote {
            Some('"') if escaped => escaped = false,
            Some('"') if c == '\\' => escaped = true,
            Some(q) if c == q => quote = None,
            Some(_) => {}
            None => match c {
                '"' | '\'' => quote = Some(c),
                '#' => {
                    end = i;
                    break;
                }
                _ => {}
            },
        }
    }
    let head = line[..end].trim_end();
    if head.len() < 2 || !head.starts_with('[') || !head.ends_with(']') {
        return None;
    }
    Some(&head[1..head.len() - 1])
}

/// The parts of a TOML key as TOML reads them (#1178): bare
/// (`A-Za-z0-9_-`), basic (`"..."`, escapes undone) or literal (`'...'`)
/// parts joined by `.`, whitespace allowed around each. `None` if `s` is
/// not a TOML key.
pub(crate) fn toml_key_segments(s: &str) -> Option<Vec<String>> {
    let mut segs = Vec::new();
    let mut rest = s.trim();
    loop {
        let (seg, after) = if let Some(body) = rest.strip_prefix('"') {
            // `"` and `\` are ASCII, so every index compared here is a
            // char boundary.
            let bytes = body.as_bytes();
            let mut i = 0;
            while i < bytes.len() && bytes[i] != b'"' {
                i += if bytes[i] == b'\\' { 2 } else { 1 };
            }
            if i >= bytes.len() {
                return None;
            }
            let seg = crate::config_value::unescape_toml_basic_string(&body[..i]);
            (seg, &body[i + 1..])
        } else if let Some(body) = rest.strip_prefix('\'') {
            let end = body.find('\'')?;
            (body[..end].to_string(), &body[end + 1..])
        } else {
            let end = rest
                .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '-'))
                .unwrap_or(rest.len());
            if end == 0 {
                return None;
            }
            (rest[..end].to_string(), &rest[end..])
        };
        segs.push(seg);
        let after = after.trim_start();
        if after.is_empty() {
            return Some(segs);
        }
        rest = after.strip_prefix('.')?.trim_start();
    }
}

/// A TOML key (or header) as one name: its parts joined by `.`.
pub(crate) fn toml_key(s: &str) -> Option<String> {
    toml_key_segments(s).map(|segs| segs.join("."))
}

/// The name a `key = value` line (`raw` is the text before `=`) has in the
/// flat config map: a one-part key unquoted (`"model"` is `model`), anything
/// else as written. A dotted key keeps its spelling on purpose: the flat map
/// matches `hooks.pre.bash` as text, and `"hooks.pre.bash"` (one quoted part)
/// is not that key to TOML, so unquoting it would invent a hook.
pub(crate) fn config_key_name(raw: &str) -> String {
    match toml_key_segments(raw).as_deref() {
        Some([one]) if !one.contains('.') => one.clone(),
        _ => raw.trim().to_string(),
    }
}

/// The source text the toml crate parsed, for turning its spans into what a
/// warning shows: a line number, the line as the user wrote it, a header.
/// Detection never reads this text; it reads the parsed table. Spans come
/// from the parser, so they are char boundaries, and `get` keeps a bad one
/// from panicking anyway.
struct Source<'s>(&'s str);

impl Source<'_> {
    fn line(&self, at: usize) -> usize {
        self.0.get(..at).map_or(1, |s| s.matches('\n').count() + 1)
    }

    /// The whole line holding byte `at`, trimmed: what the user wrote there.
    fn line_text(&self, at: usize) -> String {
        let (Some(before), Some(after)) = (self.0.get(..at), self.0.get(at..)) else {
            return String::new();
        };
        let start = before.rfind('\n').map_or(0, |i| i + 1);
        let end = after.find('\n').map_or(self.0.len(), |i| at + i);
        self.0
            .get(start..end)
            .unwrap_or_default()
            .trim()
            .to_string()
    }

    fn text(&self, span: std::ops::Range<usize>) -> &str {
        self.0.get(span).unwrap_or_default()
    }
}

type Key<'i> = toml::Spanned<toml::de::DeString<'i>>;
type Val<'i> = toml::Spanned<DeValue<'i>>;

/// How a table (or value) was spelled, read off the parser's spans: a
/// header's value span is the `[...]` / `[[...]]` that holds its key; a
/// table named only by a dotted key (or implied by a deeper header) has the
/// key's own span; an inline table or a plain value starts after its key.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Shape {
    Header,
    Dotted,
    Inline,
    Value,
}

fn shape(k: &Key, v: &Val) -> Shape {
    let (ks, vs) = (k.span(), v.span());
    if vs.start < ks.start {
        Shape::Header
    } else {
        match v.get_ref() {
            DeValue::Table(_) if vs == ks => Shape::Dotted,
            DeValue::Table(_) => Shape::Inline,
            _ => Shape::Value,
        }
    }
}

/// A key path as the user would write it: one part as TOML read it (a part
/// holding a `.` quoted, so it cannot read as a dotted key), several parts
/// each bare when they can be, joined by `.`.
fn display(path: &[String]) -> String {
    match path {
        [one] if !one.contains('.') => one.clone(),
        _ => path
            .iter()
            .map(|p| toml_key_part(p))
            .collect::<Vec<_>>()
            .join("."),
    }
}

/// What an unread header becomes: a [`UnknownKey::Section`] (no reader
/// opens the table) or a [`UnknownKey::Unread`] (a spelling of one of
/// yoyo's tables that its reader does not take), fence or not.
#[derive(Clone, Copy)]
enum HeaderKind {
    Section,
    Unread { fence: bool },
}

/// The tables a header-spelled entry defines: one for `[t]`, one per
/// `[[t]]` for an array of tables (with `true`).
fn header_tables<'a, 'i>(v: &'a Val<'i>) -> Vec<(std::ops::Range<usize>, &'a DeTable<'i>, bool)> {
    match v.get_ref() {
        DeValue::Table(t) => vec![(v.span(), t, false)],
        DeValue::Array(items) => items
            .iter()
            .filter_map(|e| match e.get_ref() {
                DeValue::Table(t) => Some((e.span(), t, true)),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// Under a header's table: the keys it sets (a dotted chain as one name,
/// relative to the header) and the header-spelled tables below it, with
/// their full paths.
fn header_contents<'a, 'i>(
    t: &'a DeTable<'i>,
    base: &[String],
    rel: &[String],
    keys: &mut Vec<String>,
    subs: &mut Vec<(Vec<String>, &'a Val<'i>)>,
) {
    for (k, v) in t {
        let rel: Vec<String> = rel
            .iter()
            .cloned()
            .chain([k.get_ref().to_string()])
            .collect();
        match (shape(k, v), v.get_ref()) {
            (Shape::Header, _) => subs.push((base.iter().chain(&rel).cloned().collect(), v)),
            (Shape::Dotted, DeValue::Table(c)) => header_contents(c, base, &rel, keys, subs),
            _ => keys.push(display(&rel)),
        }
    }
}

/// The walk over the parsed file, collecting findings.
struct Walk<'s> {
    src: Source<'s>,
    out: Vec<UnknownKey>,
}

impl Walk<'_> {
    /// One finding per header-spelled table at `path` (and below it), with
    /// the keys set under it. Its keys are not judged: no reader opens it.
    fn unread_headers(&mut self, path: &[String], v: &Val, kind: HeaderKind) {
        for (span, table, array) in header_tables(v) {
            let (mut keys, mut subs) = (Vec::new(), Vec::new());
            header_contents(table, path, &[], &mut keys, &mut subs);
            let line = self.src.line(span.start);
            let written = self.src.text(span).to_string();
            let name = path.join(".");
            self.out.push(match kind {
                HeaderKind::Section => UnknownKey::Section {
                    line,
                    header: written,
                    keys,
                    suggestion: section_suggestion(&name),
                },
                HeaderKind::Unread { fence } => UnknownKey::Unread {
                    line,
                    written,
                    path: if array { format!("[{name}]") } else { name },
                    keys,
                    header: true,
                    spelling: spelling_yoyo_reads(path).map(|s| s.0).unwrap_or_default(),
                    fence,
                },
            });
            for (p, sub) in subs {
                self.unread_headers(&p, sub, kind);
            }
        }
    }

    /// A non-header [`UnknownKey::Unread`] for the key `k` at `path`.
    fn unread_at(&mut self, path: &[String], k: &Key, spelling: String, fence: bool) {
        let at = k.span().start;
        self.out.push(UnknownKey::Unread {
            line: self.src.line(at),
            written: self.src.line_text(at),
            path: path
                .iter()
                .map(|p| toml_key_part(p))
                .collect::<Vec<_>>()
                .join("."),
            keys: Vec::new(),
            header: false,
            spelling,
            fence,
        });
    }

    /// A top-level entry that is none of yoyo's tables: a key the flat map
    /// reads by name, or a key / section nothing reads.
    fn top(&mut self, path: &[String], k: &Key, v: &Val) {
        match (shape(k, v), v.get_ref()) {
            (Shape::Header, _) => self.unread_headers(path, v, HeaderKind::Section),
            (Shape::Dotted, DeValue::Table(t)) => {
                for (ck, cv) in t {
                    let p: Vec<String> = path
                        .iter()
                        .cloned()
                        .chain([ck.get_ref().to_string()])
                        .collect();
                    self.top(&p, ck, cv);
                }
            }
            _ => {
                // A name the flat map reads; its value is config_value's to judge.
                if path.len() == 1 && is_top_level_key(&path[0]) {
                    return;
                }
                let key = display(path);
                self.out.push(UnknownKey::Key {
                    line: self.src.line(k.span().start),
                    suggestion: closest_match(&key, TOP_LEVEL_KEYS, max_edits(&key))
                        .map(String::from),
                    key,
                    section: None,
                });
            }
        }
    }

    /// `permissions` / `directories`, read in every spelling through
    /// `config_toml_read::fence_list`: only `allow` and `deny` are read.
    fn fence(&mut self, path: &[String], k: &Key, v: &Val) {
        match (shape(k, v), v.get_ref()) {
            (Shape::Header, DeValue::Array(_)) => {
                self.unread_headers(path, v, HeaderKind::Unread { fence: true })
            }
            (_, DeValue::Table(t)) => {
                for (ck, cv) in t {
                    let p: Vec<String> = path
                        .iter()
                        .cloned()
                        .chain([ck.get_ref().to_string()])
                        .collect();
                    self.fence_entry(&p, ck, cv);
                }
            }
            _ => self.out.push(UnknownKey::Key {
                line: self.src.line(k.span().start),
                key: path[0].clone(),
                section: None,
                suggestion: None,
            }),
        }
    }

    /// One entry under a fence table, at `path` (`[table, key, ...]`).
    fn fence_entry(&mut self, path: &[String], k: &Key, v: &Val) {
        let table = &path[0];
        let read = path.len() == 2 && (path[1] == "allow" || path[1] == "deny");
        if read && !matches!(v.get_ref(), DeValue::Table(_)) && shape(k, v) != Shape::Header {
            return; // the list itself; fence_list names one it cannot use
        }
        let spelling = spelling_yoyo_reads(path).map(|s| s.0).unwrap_or_default();
        match (shape(k, v), v.get_ref()) {
            (Shape::Header, _) => self.unread_headers(path, v, HeaderKind::Unread { fence: true }),
            (Shape::Dotted, DeValue::Table(t)) => {
                for (ck, cv) in t {
                    let p: Vec<String> = path
                        .iter()
                        .cloned()
                        .chain([ck.get_ref().to_string()])
                        .collect();
                    self.fence_entry(&p, ck, cv);
                }
            }
            // A name that is not a fence list, holding a value: a typo.
            (Shape::Value, _) if path.len() == 2 => {
                let key = path[1].clone();
                let suggestion = closest_match(&key, &["allow", "deny"], max_edits(&key))
                    .or_else(|| closest_match(&key, TOP_LEVEL_KEYS, max_edits(&key)))
                    .map(String::from);
                self.out.push(UnknownKey::Key {
                    line: self.src.line(k.span().start),
                    key,
                    section: Some(table.clone()),
                    suggestion,
                });
            }
            // A table (or a value inside one) under the fence: rules the
            // user meant, in a spelling the fence does not read.
            _ => self.unread_at(path, k, spelling, true),
        }
    }

    /// `mcp_servers` / `model_pricing` (#1182): read in every spelling, so
    /// judged by the path and the value's type, never by the header form.
    fn parsed(&mut self, path: &[String], k: &Key, v: &Val) {
        use DeValue as V;
        if shape(k, v) == Shape::Header
            && (matches!(v.get_ref(), V::Array(_)) || !parsed_header_is_read(path))
        {
            return self.unread_headers(path, v, HeaderKind::Unread { fence: false });
        }
        let unread = |w: &mut Self| w.unread_at(path, k, parsed_spelling(path), false);
        let recurse = |w: &mut Self, t: &DeTable| {
            for (ck, cv) in t {
                let p: Vec<String> = path
                    .iter()
                    .cloned()
                    .chain([ck.get_ref().to_string()])
                    .collect();
                w.parsed(&p, ck, cv);
            }
        };
        let stem = path[0].as_str();
        match path.len() {
            1 | 2 => match v.get_ref() {
                V::Table(t) => recurse(self, t),
                _ => unread(self),
            },
            3 => {
                let key = path[2].as_str();
                let keys = parsed_entry_keys(stem);
                if !keys.contains(&key) {
                    self.out.push(UnknownKey::Key {
                        line: self.src.line(k.span().start),
                        key: key.to_string(),
                        section: Some(format!("{stem}.{}", toml_key_part(&path[1]))),
                        suggestion: closest_match(key, keys, max_edits(key)).map(String::from),
                    });
                    return;
                }
                let ok = match (key, v.get_ref()) {
                    ("command", V::String(_)) => true,
                    ("args", V::Array(a)) => !a
                        .iter()
                        .any(|i| matches!(i.get_ref(), V::Array(_) | V::Table(_))),
                    ("env", V::Table(t)) => return recurse(self, t),
                    ("input" | "output", V::Integer(_) | V::Float(_)) => true,
                    _ => false,
                };
                if !ok {
                    unread(self);
                }
            }
            4 if stem == "mcp_servers" && path[2] == "env" => {
                if matches!(v.get_ref(), V::Array(_) | V::Table(_)) {
                    unread(self);
                }
            }
            _ => unread(self),
        }
    }
}

impl UnknownKey {
    fn line(&self) -> usize {
        match self {
            UnknownKey::Key { line, .. }
            | UnknownKey::Unread { line, .. }
            | UnknownKey::Section { line, .. } => *line,
        }
    }
}

/// Every key (and section) in `contents` that no reader of the config file
/// looks at, in line order. Empty for a file that only uses keys yoyo reads,
/// and for a file that is not TOML: every caller refuses that first, with
/// the parser's own error (#1184 slice 1), so there is nothing to guess at.
///
/// #1184: read from the toml crate's parse of the file (the spanned
/// `DeTable` the `toml::Table` the readers use is built from), not by
/// walking lines, so a key is judged where TOML puts it in every spelling.
pub(crate) fn unknown_config_keys(contents: &str) -> Vec<UnknownKey> {
    let Ok(doc) = DeTable::parse(contents) else {
        return Vec::new();
    };
    let mut walk = Walk {
        src: Source(contents),
        out: Vec::new(),
    };
    for (k, v) in doc.get_ref() {
        let path = vec![k.get_ref().to_string()];
        match k.get_ref().as_ref() {
            // Every spelling reaches the hook reader, which judges its keys.
            "hooks" => {}
            s if PARSED_TABLES.contains(&s) => walk.parsed(&path, k, v),
            s if crate::config::config_toml_read::FENCE_TABLES.contains(&s) => {
                walk.fence(&path, k, v)
            }
            _ => walk.top(&path, k, v),
        }
    }
    let mut out = walk.out;
    // An unread section with nothing unread under it costs the user nothing.
    out.retain(|f| {
        !matches!(f, UnknownKey::Section { keys, .. }
            | UnknownKey::Unread { keys, header: true, .. } if keys.is_empty())
    });
    out.sort_by_key(UnknownKey::line);
    out
}
/// One warning line per finding, naming the file it came from (`shown`).
pub(crate) fn unknown_config_key_warnings(shown: &str, findings: &[UnknownKey]) -> Vec<String> {
    findings
        .iter()
        .map(|f| match f {
            UnknownKey::Key {
                line,
                key,
                section,
                suggestion,
            } => {
                let place = match section {
                    Some(s) => format!(" (in [{s}])"),
                    None => String::new(),
                };
                let hint = match suggestion {
                    // #1184: a top-level key under a header is that table's key.
                    Some(s) if s == key && section.is_some() => {
                        "; it is a top-level key, so put it above the first `[section]` header"
                            .to_string()
                    }
                    Some(s) => format!("; did you mean `{s}`?"),
                    None => String::new(),
                };
                format!(
                    "{shown} line {line}: `{key}`{place} is not a key yoyo reads, so it has no effect{hint}"
                )
            }
            UnknownKey::Unread {
                line,
                written,
                path,
                keys,
                header,
                spelling,
                fence,
            } => {
                let fence = if *fence {
                    " This rule is NOT in force."
                } else {
                    ""
                };
                let what = if *header {
                    format!("does not read `[{path}]`, so its keys ({}) have no effect", keys.join(", "))
                } else {
                    format!("does not read that spelling of `{path}`, so it has no effect")
                };
                format!("{shown} line {line}: `{written}` is valid TOML, but yoyo {what}.{fence} yoyo reads {spelling}.")
            }
            UnknownKey::Section {
                line,
                header,
                keys,
                suggestion,
            } => {
                let hint = match suggestion {
                    Some(s) => format!("; did you mean `{s}`?"),
                    None => String::new(),
                };
                format!(
                    "{shown} line {line}: `{header}` is not a section yoyo reads, so its keys ({}) have no effect{hint}",
                    keys.join(", ")
                )
            }
        })
        .collect()
}

/// Set once the warnings have printed: `load_config_file` runs several times
/// per process (argument parsing, subcommands, the REPL) on the same file.
static UNKNOWN_KEYS_WARNED: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

/// Print the unknown-key warnings for `contents` (read from `shown`) to
/// stderr, at most once per process. Not quiet-gated, like the #1034 syntax
/// warning: a key that silently does nothing is a fault, not chatter.
pub(crate) fn warn_unknown_config_keys_once(shown: &str, contents: &str) {
    let warnings = unknown_config_key_warnings(shown, &unknown_config_keys(contents));
    if warnings.is_empty() || UNKNOWN_KEYS_WARNED.swap(true, std::sync::atomic::Ordering::SeqCst) {
        return;
    }
    use crate::format::{RESET, YELLOW};
    for w in warnings {
        eprintln!("{YELLOW}warning:{RESET} {w}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(contents: &str) -> Vec<String> {
        unknown_config_keys(contents)
            .into_iter()
            .map(|f| match f {
                UnknownKey::Key { key, .. } => key,
                UnknownKey::Section { header, .. } => header,
                UnknownKey::Unread { written, .. } => written,
            })
            .collect()
    }

    #[test]
    fn modle_is_warned_with_model_as_the_suggestion() {
        let found = unknown_config_keys("modle = \"gpt-4o\"\n");
        assert_eq!(
            found,
            vec![UnknownKey::Key {
                line: 1,
                key: "modle".into(),
                section: None,
                suggestion: Some("model".into()),
            }]
        );
        let lines = unknown_config_key_warnings(".yoyo.toml", &found);
        assert_eq!(
            lines,
            vec![
                ".yoyo.toml line 1: `modle` is not a key yoyo reads, so it has no effect; \
                 did you mean `model`?"
                    .to_string()
            ]
        );
    }

    #[test]
    fn every_known_key_and_section_key_is_silent() {
        let mut text = String::new();
        for k in TOP_LEVEL_KEYS {
            text.push_str(&format!("{k} = \"x\"\n"));
        }
        text.push_str("hooks.pre.bash = \"echo hi\"\n");
        text.push_str("[permissions]\nallow = [\"cargo *\"]\ndeny = [\"rm *\"]\n");
        text.push_str("[directories]\nallow = [\"src\"]\ndeny = [\"secret\"]\n");
        text.push_str(
            "[mcp_servers.fs]\ncommand = \"npx\"\nargs = [\"-y\", \"x\"]\nenv = { A = \"1\" }\n",
        );
        text.push_str("[model_pricing.\"my-model\"]\ninput = 1.0\noutput = 2.0\n");
        assert_eq!(keys(&text), Vec::<String>::new());
    }

    #[test]
    fn set_keys_are_all_known() {
        for (k, _) in crate::config::SETTABLE_KEYS {
            assert!(
                TOP_LEVEL_KEYS.contains(k),
                "`/config set` writes `{k}`, which TOP_LEVEL_KEYS calls unread"
            );
        }
    }

    #[test]
    fn comments_blank_lines_and_empty_values_are_silent() {
        // `model =` is not TOML: the load gate refuses the file with the
        // parser's error before this runs, so the detector has nothing to say.
        let text = "# modle = \"x\"\n\n   \nmodel =\nprovider = \"\"\n";
        assert_eq!(keys(text), Vec::<String>::new());
        // #1184: the same comments and blank lines in a file that IS TOML.
        let text = "# modle = \"x\"\n\n   \nprovider = \"\" # modle\n";
        assert_eq!(keys(text), Vec::<String>::new());
    }

    #[test]
    fn a_typo_inside_a_known_section_is_warned_with_the_section_key() {
        let found = unknown_config_keys("[permissions]\nalow = [\"cargo *\"]\n");
        assert_eq!(
            found,
            vec![UnknownKey::Key {
                line: 2,
                key: "alow".into(),
                section: Some("permissions".into()),
                suggestion: Some("allow".into()),
            }]
        );
    }

    #[test]
    fn a_misspelled_section_is_one_finding_listing_its_keys() {
        let found = unknown_config_keys("[permisions]\nallow = [\"a\"]\ndeny = [\"b\"]\n");
        assert_eq!(
            found,
            vec![UnknownKey::Section {
                line: 1,
                header: "[permisions]".into(),
                keys: vec!["allow".into(), "deny".into()],
                suggestion: Some("[permissions]".into()),
            }]
        );
        let lines = unknown_config_key_warnings("cfg", &found);
        assert_eq!(
            lines,
            vec![
                "cfg line 1: `[permisions]` is not a section yoyo reads, so its keys \
                 (allow, deny) have no effect; did you mean `[permissions]`?"
                    .to_string()
            ]
        );
    }

    #[test]
    fn a_hooks_table_is_read_in_every_toml_spelling() {
        // Until #1184 slice 2 only the dotted `hooks.pre.bash` line was read
        // and `[hooks]` was warned as unread. The flat map is now built from
        // TOML's table, where every spelling is the same `hooks.pre.bash`.
        for doc in [
            "[hooks]\npre.bash = \"echo\"\n",
            "[hooks.pre]\nbash = \"echo\"\n",
            "hooks = { pre = { bash = \"echo\" } }\n",
            "\"hooks\".pre.bash = \"echo\"\n",
        ] {
            assert_eq!(keys(doc), Vec::<String>::new(), "{doc:?}");
            let map = crate::config::parse_config_file(doc);
            assert_eq!(map.get("hooks.pre.bash").map(String::as_str), Some("echo"));
        }
    }

    #[test]
    fn a_top_level_name_under_a_section_is_named_because_it_is_not_read() {
        // Until #1184 slice 2 the flat map took it (and it overrode the real
        // top-level key), so it was read and this list was empty.
        assert_eq!(
            keys("[whatever]\nmodel = \"x\"\n"),
            vec!["[whatever]".to_string()]
        );
        assert_eq!(
            keys("[permissions]\nmodel = \"x\"\n"),
            vec!["model".to_string()]
        );
        assert_eq!(
            keys("[x]\nhooks.pre.bash = \"x\"\n"),
            vec!["[x]".to_string()]
        );
        let found = unknown_config_keys("[permissions]\nprovider = \"openai\"\n");
        assert_eq!(
            unknown_config_key_warnings("cfg", &found),
            vec![
                "cfg line 2: `provider` (in [permissions]) is not a key yoyo reads, so it has \
                 no effect; it is a top-level key, so put it above the first `[section]` header"
                    .to_string()
            ]
        );
        for doc in [
            "[whatever]\nmodel = \"x\"\n",
            "[permissions]\nmodel = \"x\"\n",
        ] {
            assert_eq!(crate::config::parse_config_file(doc).get("model"), None);
        }
    }

    #[test]
    fn multi_line_arrays_and_strings_are_not_read_as_keys() {
        let text = "allow_x = 1\n\
                    mcp = [\n  \"FOO=bar cmd\",\n  \"x\",\n]\n\
                    system_prompt = \"\"\"\nmodle = inside a string\n\"\"\"\n";
        assert_eq!(keys(text), vec!["allow_x".to_string()]);
    }

    /// Inverted by #1174: this test used to be
    /// `a_header_with_a_trailing_comment_is_not_a_header_to_the_parsers` and
    /// pinned the parser bug (the `allow` reported as an unread top-level key).
    #[test]
    fn a_header_with_a_trailing_comment_is_a_header_to_the_parsers() {
        assert_eq!(
            unknown_config_keys("[permissions] # mine\nallow = [\"x\"]\n"),
            Vec::new()
        );
        assert_eq!(
            unknown_config_keys("[directories] # keep out\ndeny = [\"/tmp\"]\n"),
            Vec::new()
        );
        // The section is still checked: a typo under it is still named.
        assert!(matches!(
            &unknown_config_keys("[directories] # keep out\ndeyn = [\"/tmp\"]\n")[..],
            [UnknownKey::Key { key, section: Some(s), .. }] if key == "deyn" && s == "directories"
        ));
    }

    #[test]
    fn toml_section_header_table() {
        let rows: &[(&str, Option<&str>)] = &[
            ("[directories]", Some("directories")),
            ("  [directories]  ", Some("directories")),
            ("[directories] # keep out", Some("directories")),
            ("[directories]   #", Some("directories")),
            ("[directories]#tight", Some("directories")),
            // Old predicate: ends in `]`, so a header named `directories] # see [x`.
            ("[directories] # see [x]", Some("directories")),
            // The name as TOML reads it (#1178): parts unquoted and joined.
            ("[mcp_servers.\"a#b\"]", Some("mcp_servers.a#b")),
            ("[mcp_servers.\"a#b\"] # c", Some("mcp_servers.a#b")),
            ("[mcp_servers.'a#b'] # c", Some("mcp_servers.a#b")),
            (
                "[model_pricing.\"a\\\"#b\"] # c",
                Some("model_pricing.a\"#b"),
            ),
            ("[ directories ]", Some("directories")),
            ("[\tdirectories ] # c", Some("directories")),
            ("[\"directories\"]", Some("directories")),
            ("[ mcp_servers . 'my fs' ]", Some("mcp_servers.my fs")),
            // Not a TOML key: trimmed, so the warning can still name it.
            ("[ my table ]", Some("my table")),
            // Array tables: the old readers saw `[t]` as the inner text; unchanged.
            ("[[array]]", Some("[array]")),
            ("[[array]] # c", Some("[array]")),
            ("[x] y = 1", None),
            ("[x] = 1", None),
            ("# [directories]", None),
            ("deny = [\"[a]\"]", None),
            ("[", None),
            ("]", None),
            ("", None),
            ("[ñ] # ✓", Some("ñ")),
        ];
        for (line, want) in rows {
            assert_eq!(toml_section_header(line).as_deref(), *want, "line {line:?}");
        }
    }

    /// End to end through every section parser in config.rs (#1174): a
    /// trailing comment on the header no longer drops the section.
    #[test]
    fn every_section_parser_reads_a_header_with_a_trailing_comment() {
        use crate::config::*;
        let dirs = parse_directories_from_config("[directories] # keep out\ndeny = [\"/tmp\"]\n");
        assert_eq!(dirs.deny, vec!["/tmp".to_string()]);

        let perms = parse_permissions_from_config("[permissions] # mine\ndeny = [\"rm -rf *\"]\n");
        assert_eq!(perms.deny, vec!["rm -rf *".to_string()]);

        let mcp = parse_mcp_servers_from_config(
            "[mcp_servers.fs] # files\ncommand = \"npx\"\nargs = [\"x\"]\n",
        );
        assert_eq!(mcp.len(), 1, "{mcp:?}");
        assert_eq!(
            (mcp[0].name.as_str(), mcp[0].command.as_str()),
            ("fs", "npx")
        );

        let prices = parse_model_pricing_from_config(
            "[model_pricing.\"m\"] # mine\ninput = 1.5\noutput = 2\n",
        );
        let p = prices.lookup("m").expect("priced");
        assert_eq!((p.input_per_million, p.output_per_million), (1.5, 2.0));

        // The writer: before #1174 it did not see the commented header, so it
        // appended a second `[permissions]` table (invalid TOML).
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(".yoyo.toml");
        std::fs::write(&path, "[permissions] # mine\nallow = [\"a\"]\n").unwrap();
        append_allow_pattern_to("b", &path).unwrap();
        let after = std::fs::read_to_string(&path).unwrap();
        assert_eq!(after, "[permissions] # mine\nallow = [\"a\", \"b\"]\n");
    }

    /// #1178, the writers: `append_allow_pattern_to` keeps a dotted
    /// `permissions` table dotted (a new `[permissions]` would declare the
    /// table twice, which TOML refuses), and `set_toml_key` replaces a quoted
    /// key instead of appending a duplicate.
    #[test]
    fn writers_keep_the_users_spelling_of_tables_and_keys() {
        use crate::config::*;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(".yoyo.toml");
        for (before, after) in [
            (
                "permissions.deny = [\"rm *\"]\n",
                "permissions.deny = [\"rm *\"]\npermissions.allow = [\"b\"]\n",
            ),
            (
                "permissions.allow = [\"a\"]\n",
                "permissions.allow = [\"a\", \"b\"]\n",
            ),
            (
                "[ permissions ]\n\"allow\" = [\"a\"]\n",
                "[ permissions ]\n\"allow\" = [\"a\", \"b\"]\n",
            ),
        ] {
            std::fs::write(&path, before).unwrap();
            append_allow_pattern_to("b", &path).unwrap();
            let got = std::fs::read_to_string(&path).unwrap();
            assert_eq!(got, after, "from {before:?}");
            assert_eq!(
                parse_permissions_from_config(&got)
                    .allow
                    .last()
                    .map(String::as_str),
                Some("b")
            );
        }
        assert_eq!(
            set_toml_key("\"model\" = \"a\"\n", "model", "b").unwrap(),
            "\"model\" = \"b\"\n"
        );
    }

    /// #1178: the flat map reads a quoted `"notify_command"` / `"mcp"` and a
    /// spaced `[ permissions ]` header, so the trust prompt must list them.
    #[test]
    fn trust_prompt_sees_every_spelling_the_readers_read() {
        let grants = |t: &str| crate::config_paths::project_trust_grants(t, false, false, false);
        let notify = "\"notify_command\" = \"touch /tmp/x\"\n";
        assert_eq!(
            crate::config::parse_config_file(notify)
                .get("notify_command")
                .map(String::as_str),
            Some("touch /tmp/x")
        );
        assert!(grants(notify)
            .iter()
            .any(|g| g.starts_with("notify_command")));
        assert!(grants("'mcp' = [\"npx x\"]\n")
            .iter()
            .any(|g| g.starts_with("MCP")));
        assert!(grants("[ mcp_servers . fs ]\ncommand = \"npx\"\n")
            .iter()
            .any(|g| g.starts_with("MCP")));
        assert!(grants("permissions.allow = [\"git *\"]\n")
            .iter()
            .any(|g| g.starts_with("auto-approved")));
    }

    #[test]
    fn non_ascii_keys_do_not_panic_and_get_no_suggestion() {
        // #1184: bare non-ASCII keys are not TOML, so the parser's error (the
        // load gate) names this file; the detector reads only parsed tables.
        // Until then the line walker guessed 3 findings here.
        assert_eq!(
            unknown_config_keys("modèle = \"x\"\n✓✓ = 1\n[ñ]\nü = 1\n"),
            Vec::new()
        );
        // The same names quoted are TOML: 3 findings, multi-byte spans safe.
        let found = unknown_config_keys("\"modèle\" = \"x\"\n\"✓✓\" = 1\n[\"ñ\"]\n\"ü\" = 1\n");
        assert_eq!(found.len(), 3, "{found:?}");
        let w = unknown_config_key_warnings("cfg", &found);
        assert_eq!(
            w[1],
            "cfg line 2: `✓✓` is not a key yoyo reads, so it has no effect"
        );
        assert_eq!(
            w[2],
            "cfg line 3: `[\"ñ\"]` is not a section yoyo reads, so its keys (ü) have no effect"
        );
    }

    /// #1184: the shapes earlier tickets closed (#1174 a comment after a
    /// header, #1178 spaced / quoted headers and dotted keys), and the
    /// shapes whose finding changed when the detector moved from walking
    /// lines to the parsed table, as expected warnings. Each row is valid
    /// TOML; the second column is every warning, in line order.
    #[test]
    fn closed_shapes_reach_the_parsed_table_reader() {
        let rows: &[(&str, &[&str])] = &[
            // #1174: a comment after the header; the header is quoted
            // without it (the walker quoted the whole line).
            (
                "[permisions] # c\nallow = [\"a\"]\n",
                &["f line 1: `[permisions]` is not a section yoyo reads, so its keys (allow) \
                   have no effect; did you mean `[permissions]`?"],
            ),
            (
                "[directories] # keep out\ndeyn = [\"/tmp\"]\n",
                &["f line 2: `deyn` (in [directories]) is not a key yoyo reads, so it has no effect"],
            ),
            // #1178: spaced and quoted headers, dotted keys with spaces.
            (
                "[ \"permissions\" ]\nalow = [\"x\"]\n",
                &["f line 2: `alow` (in [permissions]) is not a key yoyo reads, so it has no \
                   effect; did you mean `allow`?"],
            ),
            (
                "directories . denny = [\"/tmp\"]\n",
                &["f line 1: `denny` (in [directories]) is not a key yoyo reads, so it has no \
                   effect; did you mean `deny`?"],
            ),
            ("\"directories\".deny = [\"/etc\"]\n[ mcp_servers . fs ]\ncommand = \"npx\"\n", &[]),
            // A dotted key under a fence is the same key as under its header
            // (the walker called this one an unread spelling).
            (
                "permissions.foo = 1\n",
                &["f line 1: `foo` (in [permissions]) is not a key yoyo reads, so it has no effect"],
            ),
            // A table under a fence holds rules that are not in force, in
            // every spelling (the walker called the header-form one a typo).
            (
                "[permissions]\nx = { deny = [\"rm *\"] }\n",
                &["f line 2: `x = { deny = [\"rm *\"] }` is valid TOML, but yoyo does not read \
                   that spelling of `permissions.x`, so it has no effect. This rule is NOT in \
                   force. yoyo reads `[permissions]` then `allow = [...]` / `deny = [...]`."],
            ),
            // A value over several lines is judged (the walker skipped it).
            (
                "[mcp_servers.fs]\ncommand = \"npx\"\nargs = [\n  [\"a\"],\n]\n",
                &["f line 3: `args = [` is valid TOML, but yoyo does not read that spelling of \
                   `mcp_servers.fs.args`, so it has no effect. yoyo reads `[mcp_servers.fs]` \
                   then `args = [\"...\"]` (a list of strings); the server is not started."],
            ),
            // One quoted key holding dots is a flat-map key, and the hook
            // reader takes it (the walker called it unread).
            ("\"hooks.pre.bash\" = \"echo\"\n", &[]),
            // Findings come back in line order, whatever order TOML's
            // tables were declared in.
            (
                "[foo.bar]\nd = 3\n[zed]\nq = 1\n[foo]\na = 1\n",
                &[
                    "f line 1: `[foo.bar]` is not a section yoyo reads, so its keys (d) have no effect",
                    "f line 3: `[zed]` is not a section yoyo reads, so its keys (q) have no effect",
                    "f line 5: `[foo]` is not a section yoyo reads, so its keys (a) have no effect",
                ],
            ),
        ];
        for (doc, want) in rows {
            assert!(
                doc.parse::<toml::Table>().is_ok(),
                "row is not TOML: {doc:?}"
            );
            assert_eq!(
                unknown_config_key_warnings("f", &unknown_config_keys(doc)),
                want.iter().map(|w| w.to_string()).collect::<Vec<_>>(),
                "{doc:?}"
            );
        }
        let map = crate::config::parse_config_file("\"hooks.pre.bash\" = \"echo\"\n");
        let hooks = crate::hooks::parse_hooks_from_config(&map);
        assert_eq!(
            hooks.iter().map(|h| h.name.as_str()).collect::<Vec<_>>(),
            vec!["pre:bash"],
            "the quoted hook key is read, so it must not be warned"
        );
    }

    #[test]
    fn far_off_keys_get_no_suggestion() {
        let found = unknown_config_keys("colour_scheme = \"dark\"\n");
        assert!(matches!(
            &found[..],
            [UnknownKey::Key {
                suggestion: None,
                ..
            }]
        ));
    }

    /// Near-miss: this repository's own config uses only keys yoyo reads.
    #[test]
    fn this_repos_yoyo_toml_has_no_unknown_keys() {
        let text = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/.yoyo.toml"))
            .expect("repo .yoyo.toml");
        assert_eq!(unknown_config_keys(&text), Vec::new());
    }

    /// The census, re-run: every key a non-test reader of the flat config map
    /// looks up by name must be in TOP_LEVEL_KEYS, or a real key would be
    /// reported as unread.
    #[test]
    fn every_flat_map_reader_key_is_known() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/src");
        let mut found: Vec<(String, String)> = Vec::new();
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            let name = path.file_name().unwrap().to_string_lossy().to_string();
            if !name.ends_with(".rs") || name.ends_with("_tests.rs") {
                continue;
            }
            let text = std::fs::read_to_string(&path).unwrap();
            let body = text.split("#[cfg(test)]\nmod tests").next().unwrap();
            // Join lines so a `.get("x")` chained onto the next line is seen.
            let flat: String = body.split_whitespace().collect::<Vec<_>>().join(" ");
            for (var, pat) in [
                ("file_config", ".get(\""),
                ("file_config", ".contains_key(\""),
                ("repl_file_config", ".get(\""),
                ("config", ".get(\""),
                ("map", ".get(\""),
            ] {
                for needle in [format!("{var}{pat}"), format!("{var} {pat}")] {
                    for (i, _) in flat.match_indices(needle.as_str()) {
                        // whole-word variable name
                        if flat[..i]
                            .chars()
                            .last()
                            .is_some_and(|c| c.is_alphanumeric() || c == '_')
                        {
                            continue;
                        }
                        let rest = &flat[i + needle.len()..];
                        if let Some(end) = rest.find('"') {
                            found.push((name.clone(), rest[..end].to_string()));
                        }
                    }
                }
            }
            for needle in ["config_flag(config, \"", "&file_config, \""] {
                for (i, _) in flat.match_indices(needle) {
                    let rest = &flat[i + needle.len()..];
                    if let Some(end) = rest.find('"') {
                        found.push((name.clone(), rest[..end].to_string()));
                    }
                }
            }
        }
        // `config.get(..)` and `map.get(..)` are also used on JSON values and
        // other maps; only keys that look like config names are candidates,
        // and those maps' keys are listed here by file so they cannot hide a
        // real config key elsewhere.
        let config_files = [
            "cli.rs",
            "config.rs",
            "dispatch_sub.rs",
            "repl.rs",
            "setup.rs",
            "cd_config_note.rs",
            "watch_shell.rs",
            "hooks.rs",
        ];
        let missing: Vec<_> = found
            .iter()
            .filter(|(file, _)| config_files.contains(&file.as_str()))
            .filter(|(_, key)| !is_top_level_key(key))
            .collect();
        assert!(
            found.iter().any(|(_, k)| k == "model") && found.iter().any(|(_, k)| k == "audit"),
            "the census found nothing (anti-vacuous): {found:?}"
        );
        assert!(
            missing.is_empty(),
            "config readers look up keys TOP_LEVEL_KEYS does not list: {missing:?}"
        );
    }

    /// #1178's corpus: whole documents that vary the HEADER and KEY slots
    /// (the #1177 corpus in config_value.rs holds the key at `k` with no
    /// header, so it only ever certified values). Every row is valid TOML
    /// spelled with names yoyo uses, so no warning may say "did you mean".
    /// Slots varied: whitespace inside brackets, header comment, quoted and
    /// dotted headers, array tables, quoted keys, dotted keys (top level and in a table),
    /// whitespace around `=` and around the key, and (#1180) the key x value
    /// pair neither corpus had: a table name (bare, quoted, dotted) holding an
    /// inline table, nested, with quoted inner keys, a comma inside a string,
    /// a trailing comment and an array spanning lines. Held constant: outside
    /// those rows the value is a one-line string or array (config_value.rs
    /// varies values, but only under the key `k`, so it says nothing about a
    /// value at a name yoyo reads); an inline table never sits under a header
    /// (that slot is now covered for mcp_servers / model_pricing, #1182; a
    /// fence table under its own header holding an inline table is not); keys and
    /// headers are ASCII; no key contains `=`; no table is declared twice.
    const SHAPE_CORPUS: &[&str] = &[
        "[directories]\ndeny = [\"/etc\"]",
        "[ directories ]\ndeny = [\"/etc\"]",
        "[directories ]\ndeny = [\"/etc\"]",
        "[\tdirectories]\ndeny = [\"/etc\"]",
        "[directories] # c\ndeny = [\"/etc\"]",
        "[\"directories\"]\ndeny = [\"/etc\"]",
        "['directories']\ndeny = [\"/etc\"]",
        "[directories.x]\ndeny = [\"/etc\"]",
        "[directories]\n\"deny\" = [\"/etc\"]",
        "[directories]\n'deny' = [\"/etc\"]",
        "[directories]\ndeny=[\"/etc\"]",
        "[directories]\ndeny   =   [\"/etc\"]",
        "[directories]\n   deny   = [\"/etc\"]",
        "directories.deny = [\"/etc\"]",
        "directories . deny = [\"/etc\"]",
        "\"directories\".deny = [\"/etc\"]",
        "directories.'deny' = [\"/etc\"]",
        "\"directories.deny\" = [\"/etc\"]",
        "[directories]\nx.deny = [\"/etc\"]",
        "directories.allow = [\"/w\"]\ndirectories.deny = [\"/etc\"]",
        "[ permissions ]\ndeny = [\"rm *\"]",
        "[permissions]\n\"deny\" = [\"rm *\"]",
        "permissions.deny = [\"rm *\"]",
        "[permissions.x]\ndeny = [\"rm *\"]",
        "[[directories]]\ndeny = [\"/etc\"]",
        "[[ mcp_servers.fs ]]\ncommand = \"npx\"",
        "\"model\" = \"m1\"",
        "'model' = \"m1\"",
        "model= \"m1\"",
        "[ mcp_servers.fs ]\ncommand = \"npx\"",
        "[mcp_servers . fs]\n\"command\" = \"npx\"",
        "[mcp_servers.\"my server\"]\ncommand = \"npx\"",
        "mcp_servers.fs.command = \"npx\"",
        "[mcp_servers]\nfs.command = \"npx\"",
        "[ model_pricing.\"gpt-4.1\" ]\ninput = 1.0\noutput = 2.0",
        "[model_pricing.'m']\n\"input\" = 1.0\n\"output\" = 2.0",
        "model_pricing.m.input = 1.0\nmodel_pricing.m.output = 2.0",
        // #1180: a table-name key x an inline-table value.
        "directories = { deny = [\"/etc\"] }",
        "directories = { \"deny\" = [\"/etc\"] }",
        "directories={allow=[\"/w\"],deny=[\"/etc\"]} # c",
        "\"directories\" = { deny = [\"/etc\"] }",
        "directories = { deny = [\n  \"/etc\",\n] }",
        "permissions = { deny = [\"rm *\"] }",
        "permissions = { allow = [\"git *\"], 'deny' = [\"rm, *\"] }",
        "mcp_servers = { fs = { command = \"npx\" } }",
        "mcp_servers = { \"my server\" = { command = \"npx\", args = [\"-y\"] } }",
        "mcp_servers.fs = { command = \"npx\" }",
        "model_pricing = { m = { input = 1.0, output = 2.0 } }",
        "model_pricing.m = { input = 1.0, output = 2.0 }",
        // #1182: an inline table under a header naming one of yoyo's tables.
        "[mcp_servers]\nfs = { command = \"npx\" }",
        "[mcp_servers] # c\nfs = { command = \"npx\", args = [\"-y\"] } # c",
        "[mcp_servers]\n\"my server\" = { command = \"npx\", env = { A = \"b\" } }",
        "[mcp_servers]\nfs = { command = \"npx\", args = [\n  \"-y\",\n] }",
        "[mcp_servers.fs]\ncommand = \"npx\"\n[mcp_servers.fs.env]\nA = \"b\"",
        "[model_pricing]\nm = { input = 1.0, output = 2.0 }",
        "[model_pricing] # c\n\"gpt-4.1\" = { input = 1, output = 2.5 } # c",
    ];

    /// What tomllib reads for each document, projected onto the things
    /// yoyo's readers build (fence lists, the model, MCP commands, prices).
    fn shape_oracle(docs: &[&str]) -> Vec<serde_json::Value> {
        const SCRIPT: &str = r#"
import json, sys, tomllib
def proj(d):
    out = {}
    for t in ("directories", "permissions"):
        tab = d.get(t)
        if isinstance(tab, dict):
            for k in ("allow", "deny"):
                v = tab.get(k)
                if isinstance(v, list) and v: out[t + "." + k] = v
    if isinstance(d.get("model"), str): out["model"] = d["model"]
    ms = d.get("mcp_servers")
    if isinstance(ms, dict):
        for n, s in ms.items():
            if isinstance(s, dict) and isinstance(s.get("command"), str):
                out["mcp:" + n] = s["command"]
    mp = d.get("model_pricing")
    if isinstance(mp, dict):
        for n, s in mp.items():
            if isinstance(s, dict) and "input" in s and "output" in s:
                out["price:" + n] = [float(s["input"]), float(s["output"])]
    return out
res = []
for doc in json.load(sys.stdin):
    try: res.append(proj(tomllib.loads(doc)))
    except Exception as e: res.append({"error": str(e)})
print(json.dumps(res))
"#;
        use std::io::Write;
        let mut child = std::process::Command::new("python3")
            .args(["-c", SCRIPT])
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .unwrap_or_else(|e| {
                panic!("the TOML oracle is absent: could not run python3 ({e}); this test needs python3 >= 3.11 (tomllib)")
            });
        let input = serde_json::to_string(docs).expect("corpus to json");
        child
            .stdin
            .take()
            .expect("stdin")
            .write_all(input.as_bytes())
            .expect("write corpus");
        let out = child.wait_with_output().expect("oracle ran");
        assert!(
            out.status.success(),
            "the TOML oracle failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        serde_json::from_slice(&out.stdout).expect("oracle json")
    }

    /// The same projection over what yoyo's readers build from `doc`.
    fn yoyo_view(doc: &str, want: &serde_json::Value) -> serde_json::Value {
        use crate::config::*;
        let mut m = serde_json::Map::new();
        let d = parse_directories_from_config(doc);
        let p = parse_permissions_from_config(doc);
        for (k, v) in [
            ("directories.allow", d.allow),
            ("directories.deny", d.deny),
            ("permissions.allow", p.allow),
            ("permissions.deny", p.deny),
        ] {
            if !v.is_empty() {
                m.insert(k.into(), serde_json::json!(v));
            }
        }
        if let Some(v) = parse_config_file(doc).get("model") {
            m.insert("model".into(), serde_json::json!(v));
        }
        for s in parse_mcp_servers_from_config(doc) {
            m.insert(format!("mcp:{}", s.name), serde_json::json!(s.command));
        }
        let prices = parse_model_pricing_from_config(doc);
        for key in want.as_object().into_iter().flat_map(|o| o.keys()) {
            if let Some(id) = key.strip_prefix("price:") {
                if let Some(pr) = prices.lookup(id) {
                    m.insert(
                        key.clone(),
                        serde_json::json!([pr.input_per_million, pr.output_per_million]),
                    );
                }
            }
        }
        serde_json::Value::Object(m)
    }

    /// #1178's done-when: every header/key shape is read the way tomllib
    /// reads it, or refused: yoyo builds nothing for it AND the warning says
    /// it is valid TOML yoyo does not read (NOT in force, for a fence). No
    /// row may be called a typo.
    #[test]
    fn every_header_and_key_shape_agrees_with_tomllib_or_is_refused() {
        let wanted = shape_oracle(SHAPE_CORPUS);
        assert_eq!(wanted.len(), SHAPE_CORPUS.len(), "oracle row count");
        let (mut agree, mut refused, mut disagree) = (0, 0, Vec::new());
        for (doc, want) in SHAPE_CORPUS.iter().zip(&wanted) {
            assert!(
                want.get("error").is_none(),
                "corpus row {doc:?} is not TOML per tomllib: {want}"
            );
            let got = yoyo_view(doc, want);
            let warnings =
                unknown_config_key_warnings(".yoyo.toml", &unknown_config_keys(doc)).join("\n");
            if warnings.contains("did you mean") {
                disagree.push(format!("{doc:?}: valid TOML called a typo: {warnings}"));
                continue;
            }
            if &got == want {
                // A row yoyo reads must not also be warned as unread (#1182:
                // checked by the words, so a non-fence table counts too).
                if warnings.contains("does not read") && !got.as_object().unwrap().is_empty() {
                    disagree.push(format!("{doc:?}: read, yet warned: {warnings}"));
                } else {
                    agree += 1;
                }
                continue;
            }
            let (g, w) = (got.as_object().unwrap(), want.as_object().unwrap());
            let read_other = g.iter().any(|(k, v)| w.get(k) != Some(v));
            let fence = w
                .keys()
                .any(|k| k.starts_with("directories.") || k.starts_with("permissions."));
            let named =
                warnings.contains("valid TOML") && (!fence || warnings.contains("NOT in force"));
            if !read_other && named {
                refused += 1;
            } else {
                disagree.push(format!(
                    "{doc:?}: yoyo read {got}, tomllib read {want}; warnings: {warnings:?}"
                ));
            }
        }
        eprintln!(
            "{agree} of {} shapes agree, {refused} refused, {} disagree",
            SHAPE_CORPUS.len(),
            disagree.len()
        );
        assert!(
            disagree.is_empty(),
            "shapes that disagree with tomllib:\n{}",
            disagree.join("\n")
        );
        // Refusal is the escape hatch: pin it so widening it is a decision.
        // 7 inline fence tables at a table name (#1180). Down from 15 at
        // #1182: mcp_servers / model_pricing are read through the toml crate,
        // so their 3 dotted spellings and 5 inline rows are now read.
        // Day 262 (#1184): the 7 inline fence tables are read, so none is refused.
        assert_eq!(refused, 0, "refused rows changed");
    }

    /// #1180 printed a rewrite for an inline fence table, because no reader
    /// read it. Superseded Day 262 (#1184): the fence tables are read through
    /// the toml crate, so every inline row builds what tomllib reads, and
    /// neither warning (unread spelling, unreadable value) fires on it.
    #[test]
    fn every_inline_fence_table_builds_what_tomllib_reads_with_no_warning() {
        let rows: Vec<&str> = SHAPE_CORPUS
            .iter()
            .copied()
            .filter(|d| {
                !d.starts_with('[')
                    && d.split_once('=')
                        .is_some_and(|(_, v)| v.trim().starts_with('{'))
            })
            .filter(|d| !d.contains("mcp_servers") && !d.contains("model_pricing"))
            .collect();
        assert_eq!(rows.len(), 7, "the #1180 fence rows");
        let wanted = shape_oracle(&rows);
        for (doc, want) in rows.iter().zip(&wanted) {
            assert_eq!(&yoyo_view(doc, want), want, "{doc:?}");
            assert_eq!(unknown_config_keys(doc), vec![], "{doc:?}");
            assert_eq!(
                crate::config_value::unreadable_value_warnings(".yoyo.toml", doc),
                Vec::<String>::new(),
                "{doc:?}"
            );
        }
    }

    /// Near-miss: an inline fence table is read, and a key in it that no
    /// reader reads is still named, with the did-you-mean.
    #[test]
    fn an_inline_fence_table_is_read_and_only_its_unread_keys_are_named() {
        let w = |doc: &str| unknown_config_key_warnings(".yoyo.toml", &unknown_config_keys(doc));
        assert_eq!(
            w("directories = { deny = [\"/etc\"] }"),
            Vec::<String>::new()
        );
        assert_eq!(
            w("directories = { deny = [\"/etc\"], denny = [\"/tmp\"] }"),
            vec![
                ".yoyo.toml line 1: `denny` (in [directories]) is not a key yoyo reads, so it \
                  has no effect; did you mean `deny`?"
                    .to_string()
            ]
        );
        let d = crate::config::parse_directories_from_config(
            "directories = { deny = [\"/etc\"], denny = [\"/tmp\"] }",
        );
        assert_eq!(d.deny, vec!["/etc".to_string()]);
        // #1182: the same shape for a non-fence table is read, so not warned.
        assert_eq!(
            unknown_config_keys(
                "mcp_servers = { \"my server\" = { command = \"npx\", args = [\"-y\"] } }",
            ),
            vec![]
        );
    }

    /// #1182: inside mcp_servers / model_pricing every spelling is read, so
    /// the detector judges the path and the value's type: a typo'd key is a
    /// typo (with its did-you-mean), a wrong type is named with what the
    /// reader needs, and a read shape is silent.
    #[test]
    fn parsed_tables_are_judged_by_path_and_type_not_by_header() {
        let w = |doc: &str| unknown_config_key_warnings(".yoyo.toml", &unknown_config_keys(doc));
        for doc in [
            "[mcp_servers]\nfs = { command = \"npx\" }",
            "[mcp_servers.fs.env]\nA = \"b\"",
            "[mcp_servers]\nfs.env.A = \"b\"",
            "[model_pricing]\nm.input = 1\nm.output = 2.0",
        ] {
            assert_eq!(w(doc), Vec::<String>::new(), "{doc:?}");
        }
        assert_eq!(
            w("[mcp_servers]\nfs = { comand = \"npx\" }"),
            vec![
                ".yoyo.toml line 2: `comand` (in [mcp_servers.fs]) is not a key yoyo reads, \
                  so it has no effect; did you mean `command`?"
                    .to_string()
            ]
        );
        assert_eq!(
            w("[mcp_servers.fs]\ncommand = 5"),
            vec![
                ".yoyo.toml line 2: `command = 5` is valid TOML, but yoyo does not read that \
                  spelling of `mcp_servers.fs.command`, so it has no effect. yoyo reads \
                  `[mcp_servers.fs]` then `command = \"<program>\"` (a string); the server is \
                  not started."
                    .to_string()
            ]
        );
        assert_eq!(
            w("[mcp_servers]\nfs = \"npx\""),
            vec![
                ".yoyo.toml line 2: `fs = \"npx\"` is valid TOML, but yoyo does not read that \
                  spelling of `mcp_servers.fs`, so it has no effect. yoyo reads \
                  `[mcp_servers.fs]` then `command = ...` (a server is a table)."
                    .to_string()
            ]
        );
        assert_eq!(
            w("[model_pricing]\nm = { input = \"1.0\", output = 2.0 }").len(),
            1,
            "a quoted rate is named"
        );
        // A table the reader never opens is still an unread header.
        assert!(
            w("[mcp_servers.fs.args]\nx = 1")[0].contains("does not read `[mcp_servers.fs.args]`")
        );
    }
}
