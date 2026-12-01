//! Config values the toml crate parses but no yoyo reader takes (#1177, #1184).
//!
//! Every config value is read from the toml crate's parse of the file
//! (`config::config_toml_read`), and a file that is not TOML is refused at
//! load with the parser's own error, so nothing here re-reads value text.
//! What is left is the TOML a reader drops: an inline table where a value is
//! read, or an array holding arrays or tables. [`warn_unreadable_values_once`]
//! prints one warning per run naming each one, so an ignored value says so.
//!
//! **Superseded, recorded rather than erased (Day 276):** until #1184's last
//! slice this module was a hand line walker with its own value readers
//! (`read_scalar`, `read_array`, `strip_trailing_comment`), checked against
//! python3's `tomllib`, which refused values over several lines, unterminated
//! strings and text after a closing quote. The toml crate reads the first
//! and the loader refuses the others, so those warnings are gone.

/// The model name `--model` or the config's `model` names, or `None` when it
/// is blank: the run trims it and treats an empty name as "not set" (default
/// model). `config get` reads the same rule (#1172), so the two cannot disagree.
pub(crate) fn named_model(raw: &str) -> Option<String> {
    Some(raw.trim().to_string()).filter(|s| !s.is_empty())
}

/// Undo TOML basic-string escapes (`\b \t \n \f \r \" \\ \uXXXX
/// \UXXXXXXXXX`). An escape TOML does not define (a Windows path written
/// `"C:\Users"`) is kept verbatim, backslash included, as yoyo always has.
pub(crate) fn unescape_toml_basic_string(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut chars = value.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        let simple = match chars.peek() {
            Some('\\') => Some('\\'),
            Some('"') => Some('"'),
            Some('n') => Some('\n'),
            Some('r') => Some('\r'),
            Some('t') => Some('\t'),
            Some('b') => Some('\u{8}'),
            Some('f') => Some('\u{c}'),
            _ => None,
        };
        if let Some(s) = simple {
            chars.next();
            out.push(s);
            continue;
        }
        let width = match chars.peek() {
            Some('u') => 4,
            Some('U') => 8,
            _ => 0,
        };
        let hex: String = chars.clone().skip(1).take(width).collect();
        let decoded = (width > 0 && hex.len() == width)
            .then(|| u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32))
            .flatten();
        match decoded {
            Some(ch) => {
                for _ in 0..=width {
                    chars.next();
                }
                out.push(ch);
            }
            None => out.push('\\'),
        }
    }
    out
}

/// The tables the toml crate's readers take whole, in every spelling and
/// value shape (#1182, #1184): nothing under them is "ignored" by this
/// check. `fence_list_problems` judges the two fence tables' lists.
const READ_WHOLE: [&str; 5] = [
    "mcp_servers",
    "model_pricing",
    "permissions",
    "directories",
    "hooks",
];

/// Every value in `content` that is TOML but that yoyo's readers drop, as
/// `(1-based line, "[table] key", reason)`, in line order. Read from the toml
/// crate's parse (`DeTable`, whose spans give the line), so a value spanning
/// lines is one value and a header is read in every spelling. Content that
/// is not TOML gives nothing: the loader refuses the file first.
pub(crate) fn unreadable_values(content: &str) -> Vec<(usize, String, &'static str)> {
    let Ok(doc) = toml::de::DeTable::parse(content) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (k, v) in doc.get_ref() {
        if !READ_WHOLE.contains(&k.get_ref().as_ref()) {
            judge(content, &[], 0, k, v, &mut out);
        }
    }
    out.sort_by_key(|f| f.0);
    out
}

/// Judge one entry at `path` (the tables above it, the first `header` of
/// them spelled as a `[header]`); recurse into tables spelled as headers or
/// dotted keys, whose keys are entries of their own. The name keeps the
/// user's spelling: `[s] a.b` for a dotted key under a header.
fn judge(
    content: &str,
    path: &[String],
    header: usize,
    k: &crate::config_unknown_keys::Key,
    v: &crate::config_unknown_keys::Val,
    out: &mut Vec<(usize, String, &'static str)>,
) {
    use crate::config_unknown_keys::{shape, Shape};
    use toml::de::DeValue;
    let here: Vec<String> = path
        .iter()
        .cloned()
        .chain([k.get_ref().to_string()])
        .collect();
    let nested = |items: &[toml::Spanned<DeValue>]| {
        items
            .iter()
            .any(|i| matches!(i.get_ref(), DeValue::Array(_) | DeValue::Table(_)))
    };
    let reason = match (shape(k, v), v.get_ref()) {
        (Shape::Inline, _) => "an inline table",
        (s, DeValue::Table(t)) => {
            let header = if s == Shape::Header {
                here.len()
            } else {
                header
            };
            for (k, v) in t {
                judge(content, &here, header, k, v, out);
            }
            return;
        }
        // `[[t]]`: an array of header-spelled tables, each judged by key.
        (Shape::Header, DeValue::Array(items)) => {
            for item in items {
                if let DeValue::Table(t) = item.get_ref() {
                    for (k, v) in t {
                        judge(content, &here, here.len(), k, v, out);
                    }
                }
            }
            return;
        }
        (_, DeValue::Array(items)) if nested(items) => "a nested array or table",
        _ => return,
    };
    let at = k.span().start;
    let line = content.get(..at).map_or(1, |s| s.matches('\n').count() + 1);
    let display = crate::config_unknown_keys::display;
    let name = match header {
        0 => display(&here),
        _ => format!(
            "[{}] {}",
            display(&here[..header]),
            display(&here[header..])
        ),
    };
    out.push((line, name, reason));
}

/// One warning line per unreadable value in `content` (read from `shown`).
pub(crate) fn unreadable_value_warnings(shown: &str, content: &str) -> Vec<String> {
    let lines = unreadable_values(content).into_iter().map(|(line, key, reason)| {
        format!(
            "{shown}:{line}: could not read the value of '{key}' ({reason}); it was ignored. Write it as a quoted string or [\"a\", \"b\"]."
        )
    });
    // A fence list the toml crate reads but cannot use all of (#1184).
    let fences = crate::config::config_toml_read::fence_list_problems(content)
        .into_iter()
        .map(|(key, reason)| {
            format!(
                "{shown}: could not read all of '{key}': {reason}. Those rules are NOT in force. Write it as a list of quoted strings, [\"a\", \"b\"]."
            )
        });
    lines.chain(fences).collect()
}

static UNREADABLE_WARNED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Print [`unreadable_value_warnings`] to stderr, at most once per process
/// (`load_config_file` runs several times per run). Not quiet-gated: a value
/// that was ignored, perhaps a fence, is a fault, not startup chatter.
pub(crate) fn warn_unreadable_values_once(shown: &str, content: &str) {
    let warnings = unreadable_value_warnings(shown, content);
    if warnings.is_empty() || UNREADABLE_WARNED.swap(true, std::sync::atomic::Ordering::SeqCst) {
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

    /// Spec-shaped corpus: every row is TOML that `tomllib` reads (the
    /// differential test fails if one is not). The key is always `k`; yoyo's
    /// readers see the first line's text after `=`.
    const CORPUS: &[&str] = &[
        r##"k = "m1""##,
        r##"k = "m1" # c"##,
        r##"k = "m1"# c"##,
        r##"k = "a#b""##,
        r##"k = "a#b" # c"##,
        r##"k = 'a#b' # c"##,
        r##"k = 'm1'"##,
        r##"k = "a\"b" # c"##,
        r##"k = "a\\" # c"##,
        r##"k = """m1""""##,
        r##"k = '''m1'''"##,
        r##"k = """m1""" # c"##,
        r##"k = '''a#b''' # c"##,
        r##"k = """a"b""""##,
        r##"k = """a"""""##,
        r##"k = "tab\there""##,
        r##"k = "\u00e9""##,
        r##"k = "caf\u00E9 \U0001F600""##,
        r##"k = "C:\\Users\\me""##,
        r##"k = 'C:\Users\me'"##,
        r##"k = """##,
        r##"k = "" # c"##,
        r##"k = "ñ ✓" # c"##,
        r##"k = "m1" # it's "quoted""##,
        r##"k = 'a' # "b"##,
        r##"k = "a=b""##,
        "k = 4096 # c",
        "k = 4096",
        "k = 1_000",
        "k = 0x10",
        "k = 0o17",
        "k = 0b11",
        "k = +5",
        "k = -3",
        "k = 0.7 # c",
        "k = 1e3",
        "k = 1_000.5",
        "k = inf",
        "k = true # c",
        "k = false",
        r##"k = ["/tmp"] # x"##,
        r##"k = ["a#b", "c"]"##,
        r##"k = ["a]b"]"##,
        "k = ['x'] # y",
        "k = [] # empty",
        r##"k = ["a",]"##,
        r##"k = ["a", 'b' ,"c" ] # c"##,
        r##"k = ["a,b"]"##,
        r##"k = ["a\"b"]"##,
        r##"k = [""]"##,
        r##"k = ['''a,b''', """c]"""]"##,
        "k = [1, 2]",
        r##"k = [["a"]]"##,
        "k = { a = 1 }",
        "k = [\n  \"/tmp\",\n]",
        "k = [ # list\n  \"a\" ]",
        "k = \"\"\"\nm1\n\"\"\"",
        "k = '''\nm1'''",
    ];

    /// What `tomllib` read for each corpus row, as JSON tagged by type.
    fn oracle(rows: &[&str]) -> Vec<serde_json::Value> {
        const SCRIPT: &str = r#"
import json, sys, tomllib
def enc(v):
    if isinstance(v, bool): return {"bool": v}
    if isinstance(v, int): return {"int": str(v)}
    if isinstance(v, float): return {"float": repr(v)}
    if isinstance(v, str): return {"str": v}
    if isinstance(v, list): return {"list": [enc(x) for x in v]}
    return {"other": type(v).__name__}
out = []
for doc in json.load(sys.stdin):
    try: out.append(enc(tomllib.loads(doc)["k"]))
    except Exception as e: out.append({"error": str(e)})
print(json.dumps(out))
"#;
        use std::io::Write;
        let child = std::process::Command::new("python3")
            .args(["-c", SCRIPT])
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn();
        let mut child = child.unwrap_or_else(|e| {
            panic!("the TOML oracle is absent: could not run python3 ({e}); this test needs python3 >= 3.11 (tomllib)")
        });
        let input = serde_json::to_string(rows).expect("corpus to json");
        child
            .stdin
            .take()
            .expect("stdin")
            .write_all(input.as_bytes())
            .expect("write corpus to python3");
        let out = child.wait_with_output().expect("python3 output");
        assert!(
            out.status.success(),
            "the TOML oracle is absent or failed (python3 >= 3.11 with tomllib is required): {}",
            String::from_utf8_lossy(&out.stderr)
        );
        serde_json::from_slice(&out.stdout).expect("oracle json")
    }

    /// Does yoyo's text for one value match what tomllib read?
    fn scalar_agrees(want: &serde_json::Value, got: &str) -> bool {
        if let Some(s) = want.get("str").and_then(|s| s.as_str()) {
            return got == s;
        }
        if let Some(b) = want.get("bool").and_then(|b| b.as_bool()) {
            return got == b.to_string();
        }
        if let Some(n) = want.get("int").and_then(|n| n.as_str()) {
            return got == n;
        }
        if let Some(f) = want.get("float").and_then(|f| f.as_str()) {
            let (w, g) = (f.parse::<f64>(), got.parse::<f64>());
            return matches!((w, g), (Ok(w), Ok(g)) if w == g || (w.is_nan() && g.is_nan()));
        }
        false
    }

    /// yoyo's reading of one corpus row through the production readers (the
    /// flat map for one value, the `mcp` list reader for a list): `Ok(None)`
    /// = refused, which counts only when the row is also warned about;
    /// `Err` = a disagreement with tomllib, described.
    fn compare(row: &str, want: &serde_json::Value) -> Result<Option<()>, String> {
        let warned = !unreadable_values(row).is_empty();
        if let Some(items) = want.get("list").and_then(|l| l.as_array()) {
            let doc = row.replacen("k =", "mcp =", 1);
            let got = crate::config::parse_mcp_list_from_config(&doc);
            if items.len() == got.len() && items.iter().zip(&got).all(|(w, g)| scalar_agrees(w, g))
            {
                return Ok(Some(()));
            }
            return match (got.is_empty(), unreadable_values(&doc).is_empty()) {
                (true, false) => Ok(None),
                _ => Err(format!("yoyo read {got:?}, tomllib read {want}")),
            };
        }
        match crate::config::parse_config_file(row).get("k") {
            None if warned => Ok(None),
            None => Err(format!("yoyo dropped it silently; tomllib read {want}")),
            Some(got) if scalar_agrees(want, got) => Ok(Some(())),
            Some(got) => Err(format!("yoyo read {got:?}, tomllib read {want}")),
        }
    }

    /// #1177's done-when: over the whole corpus, yoyo reads every row the way
    /// tomllib does, or refuses it. Zero rows may disagree.
    #[test]
    fn every_corpus_row_agrees_with_tomllib_or_is_refused() {
        let wanted = oracle(CORPUS);
        assert_eq!(wanted.len(), CORPUS.len(), "oracle row count");
        let (mut agree, mut refused, mut disagree) = (0, 0, Vec::new());
        for (row, want) in CORPUS.iter().zip(&wanted) {
            assert!(
                want.get("error").is_none(),
                "corpus row {row:?} is not TOML per tomllib: {want}"
            );
            match compare(row, want) {
                Ok(Some(())) => agree += 1,
                Ok(None) => refused += 1,
                Err(why) => disagree.push(format!("{row:?}: {why}")),
            }
        }
        eprintln!(
            "{agree} rows agree, {refused} refused, {} disagree",
            disagree.len()
        );
        assert!(
            disagree.is_empty(),
            "rows that disagree with tomllib:\n{}",
            disagree.join("\n")
        );
        // Refusal is the escape hatch, not the answer: the shapes a user
        // writes daily must be read. Pin the refused count so widening the
        // refusals is a visible decision. Superseded (Day 276): it was 6
        // under the hand readers, which also refused the four rows spanning
        // lines; the toml crate reads those.
        assert_eq!(refused, 2, "refused rows changed");
    }

    /// The three motivating shapes of #1177, pinned without the oracle.
    #[test]
    fn motivating_shapes_read_exactly() {
        let map = crate::config::parse_config_file("model = \"m1\" # c\n");
        assert_eq!(map.get("model").map(String::as_str), Some("m1"));
        let map = crate::config::parse_config_file("model = \"\"\"m1\"\"\"\n");
        assert_eq!(map.get("model").map(String::as_str), Some("m1"));
        let dirs =
            crate::config::parse_directories_from_config("[directories]\ndeny = [\"/tmp\"] # x\n");
        assert_eq!(dirs.deny, vec!["/tmp".to_string()]);
        let perms =
            crate::config::parse_permissions_from_config("[permissions]\ndeny = [\"rm *\"] # no\n");
        assert_eq!(perms.deny, vec!["rm *".to_string()]);
    }

    /// #1184: the fence tables are read through the toml crate, so a list
    /// over several lines (header or dotted) is in force and never "ignored".
    /// Superseded: until Day 262 both rows warned "This rule is NOT in force".
    #[test]
    fn multi_line_fence_lists_are_read_and_raise_no_warning() {
        for text in [
            "model = \"m\"\n[directories]\ndeny = [\n  \"/tmp\",\n]\nallow = [\"/w\"]\n",
            "directories.deny = [\n  \"/etc\",\n]\n",
            "[permissions]\ndeny = [\n  \"rm *\", # no\n  \"FOO=1 make\",\n]\n",
        ] {
            assert_eq!(
                unreadable_value_warnings(".yoyo.toml", text),
                Vec::<String>::new(),
                "{text:?}"
            );
        }
    }

    /// The product guarantee (#1184 step 3): a fence list that is not fully
    /// read is named, with the file and the key, and says it is not in force.
    #[test]
    fn a_fence_list_not_fully_read_is_named_not_silent() {
        let w = unreadable_value_warnings(".yoyo.toml", "[permissions]\ndeny = \"rm *\"\n");
        assert_eq!(
            w,
            vec![".yoyo.toml: could not read all of '[permissions] deny': it is a string, not a list. \
                  Those rules are NOT in force. Write it as a list of quoted strings, [\"a\", \"b\"]."
                .to_string()]
        );
        let w = unreadable_value_warnings(".yoyo.toml", "directories.allow = [\"/w\", 7]\n");
        assert_eq!(w.len(), 1, "{w:?}");
        assert!(
            w[0].starts_with(".yoyo.toml: could not read all of '[directories] allow': 1 of its 2 entries is not a quoted string. Those rules are NOT in force."),
            "{}",
            w[0]
        );
        // The string entries of a mixed list still build their rules.
        let dirs =
            crate::config::parse_directories_from_config("directories.allow = [\"/w\", 7]\n");
        assert_eq!(dirs.allow, vec!["/w".to_string()]);
    }

    #[test]
    fn readable_files_and_mcp_env_tables_raise_no_warning() {
        // Superseded (Day 276): the multi-line `system` string here was
        // refused as "a string over several lines" by the hand walker, while
        // the flat map read it whole, so that warning was false.
        let text = "model = \"m1\" # c\nmax_tokens = 4096 # c\n\
                    system = \"\"\"\nline = [\n\"\"\"\n[permissions]\nallow = [\"git *\"] # x\n\
                    [mcp_servers.fs]\ncommand = \"npx\"\nargs = [\"-y\", \"pkg\"]\nenv = { A = \"1\" }\n";
        assert_eq!(unreadable_values(text), vec![]);
        assert_eq!(
            crate::config::parse_config_file(text)
                .get("system")
                .map(String::as_str),
            Some("line = [\n")
        );
        // #1182 / #1184: the toml crate reads these tables whole, so no
        // value there is "ignored", whatever its TOML shape.
        for doc in [
            "[mcp_servers]\nfs = { command = \"npx\" }\n",
            "mcp_servers = { fs = { command = \"npx\" } }\n",
            "[mcp_servers.fs]\ncommand = \"npx\"\nargs = [\n  \"-y\",\n]\n",
            "[model_pricing]\nm = { input = 1.0, output = 2.0 }\n",
            "model_pricing.m = { input = 1.0, output = 2.0 }\n",
            "[hooks]\npre = { bash = \"x\" }\n",
            "hooks = { pre = { bash = \"x\" } }\n",
        ] {
            assert_eq!(unreadable_values(doc), vec![], "{doc:?}");
        }
    }

    /// Expected-value rows for the parsed-table reader (#1184's last
    /// config_value slice): `(doc, findings)`. Values spanning lines, every
    /// header spelling, and invalid TOML (no per-line guesses: the loader
    /// refuses the file with the parser's error first).
    #[test]
    fn unreadable_values_rows() {
        type Row = (&'static str, &'static [(usize, &'static str, &'static str)]);
        const NESTED: &str = "a nested array or table";
        const INLINE: &str = "an inline table";
        let rows: &[Row] = &[
            ("k = [\n  \"/tmp\",\n]\n", &[]),
            ("k = [ # list\n  \"a\" ]\n", &[]),
            ("system = '''\nhi\n'''\nk = {}\n", &[(4, "k", INLINE)]),
            ("mcp = [\"a\", \"b\"] # c\n", &[]),
            ("mcp = [[\"a\"]]\n", &[(1, "mcp", NESTED)]),
            ("mcp = [\"a\", {x = 1}]\n", &[(1, "mcp", NESTED)]),
            ("k = [\n [1],\n]\n", &[(1, "k", NESTED)]),
            ("k = [{a = 1}]\n", &[(1, "k", NESTED)]),
            ("k = { a = 1 } # c\n", &[(1, "k", INLINE)]),
            ("x = 1\n\n\n# c\nk = {}\n", &[(5, "k", INLINE)]),
            ("\"quoted key\" = {a=1}\n", &[(1, "quoted key", INLINE)]),
            ("\"a.b\" = {a=1}\n", &[(1, "\"a.b\"", INLINE)]),
            ("foo.bar = { a = 1 }\n", &[(1, "foo.bar", INLINE)]),
            ("a.b.c = [[1]]\n", &[(1, "a.b.c", NESTED)]),
            ("[s]\na.b = {x=1}\n", &[(2, "[s] a.b", INLINE)]),
            // Header spellings (the rows of the deleted toml_section_header
            // table, now read by the parser): each is the table `agents`.
            ("[agents]\nx = { a = 1 }\n", &[(2, "[agents] x", INLINE)]),
            (
                "[agents] # c\nx = { a = 1 }\n",
                &[(2, "[agents] x", INLINE)],
            ),
            ("[agents]#tight\nx = {a=1}\n", &[(2, "[agents] x", INLINE)]),
            (
                "[agents] # see [x]\nx = {a=1}\n",
                &[(2, "[agents] x", INLINE)],
            ),
            ("[ agents ]\nx = [[1]]\n", &[(2, "[agents] x", NESTED)]),
            ("[\tagents ] # c\nx = [[1]]\n", &[(2, "[agents] x", NESTED)]),
            ("[\"agents\"]\nx = {a=1}\n", &[(2, "[agents] x", INLINE)]),
            (
                "[agents.'a#b'] # c\nx = {a=1}\n",
                &[(2, "[agents.\"a#b\"] x", INLINE)],
            ),
            (
                "[ agents . 'my fs' ]\nx = {a=1}\n",
                &[(2, "[agents.\"my fs\"] x", INLINE)],
            ),
            (
                "[[arr]]\nx = 1\n[[arr]]\ny = [[2]]\n",
                &[(4, "[arr] y", NESTED)],
            ),
            ("[[arr]] # c\nx = {a=1}\n", &[(2, "[arr] x", INLINE)]),
            (
                "max_tokens = 4096\n[x]\ny = [{a=1}]\n",
                &[(3, "[x] y", NESTED)],
            ),
            // Not TOML: nothing here; the loader refuses the file with the
            // parser's own error (config::toml_parse_error).
            ("k = \"\n", &[]),
            ("k = \"a\" b\n", &[]),
            ("k = [\"a\",, \"b\"]\nj = {}\n", &[]),
            ("model = m1\nj = {}\n", &[]),
            ("[ my table ]\nx = {}\n", &[]),
            ("[ñ] # ✓\nx = {}\n", &[]),
            ("", &[]),
        ];
        for (doc, want) in rows {
            let want: Vec<(usize, String, &str)> = want
                .iter()
                .map(|(l, k, r)| (*l, k.to_string(), *r))
                .collect();
            assert_eq!(unreadable_values(doc), want, "{doc:?}");
        }
        // The whole warning, once: file, line, key, reason, advice.
        assert_eq!(
            unreadable_value_warnings(".yoyo.toml", "model = \"m\"\nk = { a = 1 }\n"),
            vec![
                ".yoyo.toml:2: could not read the value of 'k' (an inline table); it was \
                  ignored. Write it as a quoted string or [\"a\", \"b\"]."
                    .to_string()
            ]
        );
    }
}
