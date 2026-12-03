//! #1184 slice 1: the `toml` crate is the gate for every loaded config file.
//! These are gate tests only. What each reader does with a valid file stays
//! pinned by the readers' own tests in `config.rs`.

use super::toml_parse_error;

/// The refusal for `content`, which these tests expect to exist.
fn refusal(content: &str) -> String {
    toml_parse_error(".yoyo.toml", content)
        .unwrap_or_else(|| panic!("expected a refusal for {content:?}"))
}

#[test]
fn bare_value_is_refused_with_path_line_and_column() {
    // Before #1184 this ran as model `m1`: the hand parser accepted it.
    let msg = refusal("model = m1\n");
    assert!(
        msg.starts_with(".yoyo.toml:1:9: config file is not valid TOML: "),
        "{msg}"
    );
    assert!(msg.contains("string values must be quoted"), "{msg}");
    // The offending line and a caret under the value.
    assert!(msg.contains("1 | model = m1"), "{msg}");
    assert!(msg.contains("  |         ^^"), "{msg}");
    assert!(msg.contains("nothing ran and nothing was sent"), "{msg}");
    assert!(
        msg.contains("To fix: correct line 1 of .yoyo.toml"),
        "{msg}"
    );
}

#[test]
fn duplicate_key_is_refused_not_last_wins() {
    // Named behaviour change: the hand parser silently took the last value.
    let msg = refusal("model = \"a\"\nmodel = \"b\"\n");
    assert!(msg.starts_with(".yoyo.toml:2:1: "), "{msg}");
    assert!(msg.contains("duplicate key"), "{msg}");
    assert!(msg.contains("2 | model = \"b\""), "{msg}");
}

#[test]
fn shapes_the_old_syntax_check_caught_are_refused_too() {
    // #1034/#1036 shapes: an unterminated quote and an unclosed header.
    let msg = refusal("provider = \"anthropic\"\nmodel = \"claude-haiku-5-5\n");
    assert!(msg.starts_with(".yoyo.toml:2:"), "{msg}");
    let msg = refusal("model = \"x\"\n\n[permissions\nallow = [\"a\"]\n");
    assert!(msg.starts_with(".yoyo.toml:3:"), "{msg}");
}

#[test]
fn column_counts_characters_not_bytes() {
    // é and ✓ are 2 and 3 bytes; the column must still be the 11th char.
    let msg = refusal("k = \"é✓ ab\n");
    assert!(msg.starts_with(".yoyo.toml:1:11: "), "{msg}");
}

#[test]
fn line_col_at_never_splits_a_char() {
    // Offsets inside a multi-byte char clamp down to its start.
    let text = "a\n✓b";
    assert_eq!(super::line_col_at(text, 0), (1, 1));
    assert_eq!(super::line_col_at(text, 2), (2, 1));
    assert_eq!(super::line_col_at(text, 3), (2, 1));
    assert_eq!(super::line_col_at(text, 5), (2, 2));
    assert_eq!(super::line_col_at(text, 99), (2, 3));
}

#[test]
fn path_and_echoed_line_are_sanitized() {
    let msg = toml_parse_error("evil\x1b[31m.toml", "model = m1\x1b\n").unwrap();
    assert!(!msg.contains('\x1b'), "{msg:?}");
    assert!(msg.starts_with("evil\\x1b[31m.toml:1:"), "{msg}");
}

#[test]
fn valid_shapes_from_the_closed_tickets_pass_the_gate() {
    let valid = [
        // #1174: header with a trailing comment.
        "[permissions] # mine\nallow = [\"git *\"]\n",
        // #1177: array value with a trailing comment.
        "[permissions]\ndeny = [\"rm -rf *\"] # never\n",
        // #1178: spaced header and a dotted key.
        "[ directories ]\ndeny = [\"secrets\"]\n",
        "directories.deny = [\"secrets\"]\n",
        // #1180: inline table.
        "directories = { deny = [\"secrets\"] }\n",
        // #1182: an mcp server as an inline table under [mcp_servers].
        "[mcp_servers]\nfs = { command = \"npx\" }\n",
        // Empty and comment-only files.
        "",
        "# nothing here\n",
    ];
    for content in valid {
        assert_eq!(toml_parse_error(".yoyo.toml", content), None, "{content:?}");
    }
}

#[test]
fn the_repos_own_config_passes_the_gate() {
    // The protected harness scripts read this file; it must stay loadable.
    let own = include_str!("../.yoyo.toml");
    assert_eq!(toml_parse_error(".yoyo.toml", own), None);
}

/// #1184 slice: `[permissions]` and `[directories]` are read through the
/// `toml` crate. One row per TOML spelling, both tables, both keys, each
/// asserted as the whole rule list.
#[test]
fn every_spelling_of_a_fence_list_builds_the_same_rules() {
    use super::{parse_directories_from_config, parse_permissions_from_config};
    let rows: &[(&str, &str)] = &[
        ("header, one line", "[T]\nallow = [\"a\"]\ndeny = [\"d *\", \"e\"]\n"),
        (
            // The assessment's probe (Day 262): warned and NOT in force before.
            "header, array over several lines",
            "[T]\nallow = [\n  \"a\",\n]\ndeny = [\n  \"d *\",\n  \"e\",\n]\n",
        ),
        (
            "comments inside the array and after it",
            "[T] # fence\nallow = [\"a\"] # c\ndeny = [\n  \"d *\", # why\n  # gone\n  \"e\"\n] # end\n",
        ),
        (
            // #1177's shape: a comment after the value.
            "comment after a one-line array",
            "[T]\nallow = [\"a\"] # x\ndeny = [\"d *\", \"e\"] # no\n",
        ),
        (
            "dotted keys at top level",
            "T.allow = [\"a\"]\nT.deny = [\"d *\", \"e\"]\n",
        ),
        (
            "inline table",
            "T = { allow = [\"a\"], deny = [\"d *\", \"e\"] }\n",
        ),
        (
            "spaces inside the header",
            "[ T ]\nallow = [\"a\"]\ndeny = [\"d *\", \"e\"]\n",
        ),
        (
            "literal strings and a trailing comma",
            "[T]\nallow = ['a',]\ndeny = ['d *', \"e\",]\n",
        ),
    ];
    let (allow, deny) = (
        vec!["a".to_string()],
        vec!["d *".to_string(), "e".to_string()],
    );
    for (name, doc) in rows {
        let p = parse_permissions_from_config(&doc.replace('T', "permissions"));
        assert_eq!((&p.allow, &p.deny), (&allow, &deny), "[permissions] {name}");
        let d = parse_directories_from_config(&doc.replace('T', "directories"));
        assert_eq!((&d.allow, &d.deny), (&allow, &deny), "[directories] {name}");
    }
}

/// Near-misses: a key under a fence table that is not `allow`/`deny` builds
/// no rule and is still named as unread; the other table's lists stay its own.
#[test]
fn a_non_fence_key_builds_no_rule_and_is_still_named() {
    use super::{parse_directories_from_config, parse_permissions_from_config};
    let doc = "[permissions]\nfoo = [\"rm *\"]\n[directories]\ndeny = [\"/etc\"]\n";
    let p = parse_permissions_from_config(doc);
    assert_eq!((p.allow.len(), p.deny.len()), (0, 0));
    assert_eq!(
        parse_directories_from_config(doc).deny,
        vec!["/etc".to_string()]
    );
    let w = crate::config_unknown_keys::unknown_config_key_warnings(
        ".yoyo.toml",
        &crate::config_unknown_keys::unknown_config_keys(doc),
    );
    assert_eq!(
        w,
        vec![".yoyo.toml line 2: `foo` (in [permissions]) is not a key yoyo reads, so it has no effect".to_string()]
    );
}

/// `/cd` reads the target's file without the load gate. Its fences now read
/// a non-TOML file as no rules, so the reading must say none of it applies,
/// never "sets nothing" (that would drop the deny list silently).
#[test]
fn a_cd_target_file_that_is_not_toml_reads_as_unreadable() {
    use crate::cd_config_note::{classify_read, CdConfigReading};
    let broken = "[permissions\ndeny = [\"rm *\"]\n".to_string();
    assert_eq!(classify_read(Ok(broken)), CdConfigReading::Unreadable);
    let multi = "[permissions]\ndeny = [\n  \"rm *\",\n]\n".to_string();
    let CdConfigReading::Sets(_, deny, _, _) = classify_read(Ok(multi)) else {
        panic!("a valid file is read");
    };
    assert_eq!(deny, vec!["rm *".to_string()]);
}

// ---------------------------------------------------------------------------
// Day 278 (#1184): the cases below were `src/config_syntax.rs`'s tests for its
// hand line walker. That file is deleted: every caller already ran this gate
// first, so the walker only ever saw valid TOML and could only misfire. Each
// input now asserts on the parser's refusal instead.
// ---------------------------------------------------------------------------

/// The `path:line:` prefix of the refusal for `content`.
fn refused_at_line(content: &str, line: usize) {
    let msg = refusal(content);
    let want = format!(".yoyo.toml:{line}:");
    assert!(msg.starts_with(&want), "want {want} for {content:?}: {msg}");
    assert!(
        msg.contains(&format!("To fix: correct line {line} of .yoyo.toml")),
        "{msg}"
    );
}

#[test]
fn walker_shapes_are_refused_on_the_right_line() {
    // (input, line). The walker listed every problem; the parser reports one,
    // and for the two-problem file it is the header on line 2, not line 1.
    let cases: &[(&str, usize)] = &[
        ("provider = \"anthropic\"\nmodel = \"claude-haiku-5-5\n", 2),
        ("model = 'claude-haiku-5-5\n", 1),
        // An escaped quote is not a closing quote.
        ("model = \"abc\\\"\n", 1),
        ("[permissions]\nallow = [\"a\", \"b]\n", 2),
        ("model = \"x\"\n\n[permissions\nallow = [\"a\"]\n", 3),
        ("model = \"x\n[mcp_servers.fs\n", 2),
        // Unclosed header, hostile path variant's input.
        ("[x\n", 1),
    ];
    for (text, line) in cases {
        refused_at_line(text, *line);
    }
}

#[test]
fn the_parser_catches_what_the_walker_could_not() {
    // A closed string followed by a second one: the walker saw a closed
    // quote and said nothing; TOML refuses the trailing value.
    refused_at_line("model = \"a\" \"b\"\n", 1);
    // An unclosed `"""`: the walker treated every later line as string body
    // and reported nothing at all. The parser names end of file (line 4).
    refused_at_line("model = \"m\"\nprompt = \"\"\"\nnever closed\n", 4);
}

#[test]
fn walker_near_misses_are_valid_toml_and_pass() {
    // Each is its own document: several repeat a key, which TOML refuses.
    let clean = [
        "model = \"claude-haiku-5-5\"",
        "model = 'claude-haiku-5-5'",
        "model = \"x\" # the model I use",
        "model = \"a # not a comment\"",
        "notify_command = \"echo \\\"done\\\"\"",
        "path = 'C:\\dir\\'",
        "allow = [\"a\", \"b\"]",
        "allow = ['a', \"it's\"]",
        "env = { KEY = \"v\" }",
        "max_tokens = 4096",
        "allow = [\n  \"git *\",\n]",
        "[mcp_servers.x]",
        "[permissions] # comment",
        "# model = \"unterminated in a comment",
        "",
        "key = \"✓ multi-byte ✓\"",
    ];
    for content in clean {
        assert_eq!(toml_parse_error(".yoyo.toml", content), None, "{content:?}");
    }
    // The walker's one near-miss that is NOT TOML: a bare value. It passed the
    // walker and is now refused (named behaviour change, like `model = m1`).
    refused_at_line("notify_command = echo it's done\n", 1);
}

#[test]
fn valid_toml_shapes_pass_the_gate() {
    let shapes: &[(&str, &str)] = &[
        (
            "multi-line basic string with a quote inside",
            "prompt = \"\"\"\nsay \"hi\" now\n\"\"\"\n",
        ),
        ("multi-line literal string", "prompt = '''\nit's \"x\n'''\n"),
        (
            "literal string holding a double quote",
            "x = 'a \"quoted\" word'\n",
        ),
        ("literal strings side by side", "x = ['it', 's']\n"),
        ("escaped quotes", "x = \"a \\\"b\\\" c\"\n"),
        (
            "comment holding a lone quote",
            "# say \"hi\nmodel = \"m\"\n",
        ),
        (
            "trailing comment with a quote",
            "model = \"m\" # a \" here\n",
        ),
        ("array of tables", "[[array.of.tables]]\nname = \"a\"\n"),
        ("inline table", "env = { a = \"b\" }\n"),
        (
            "array of strings spanning lines",
            "allow = [\n  \"git *\",\n  \"cargo *\",\n]\n",
        ),
        ("bracket inside a string value", "x = \"[not a header\"\n"),
        ("indented section header", "  [permissions]\n"),
        (
            "multi-line string whose body looks like a header and an open quote",
            "prompt = \"\"\"\n[not a header\nkey = \"half\n\"\"\"\nmodel = \"m\"\n",
        ),
        (
            "multi-line literal string whose body looks malformed",
            "prompt = '''\n[x\na = 'b\n'''\n",
        ),
        (
            "one-line triple-quoted string",
            "x = \"\"\"one line\"\"\"\n[s]\n",
        ),
        // The walker's false positive (Day 278): a nested array puts a lone `[`
        // on its own line, which it read as an unclosed header, and at an agent
        // entry point that refused startup (exit 2) on a valid file.
        (
            "nested array spanning lines",
            "matrix = [\n  [\n    1,\n  ],\n]\n",
        ),
        ("clean file", "model = \"claude-haiku-5-5\"\n"),
        ("section with array", "[permissions]\nallow = [\"a\"]\n"),
    ];
    for (name, text) in shapes {
        assert_eq!(
            toml_parse_error(".yoyo.toml", text),
            None,
            "{name}: {text:?}"
        );
    }
}

#[test]
fn hostile_path_is_sanitized_for_an_unclosed_header() {
    let path = "evil\x1b[31m.toml";
    assert!(path.as_bytes().contains(&0x1b), "fixture must be hostile");
    let out = toml_parse_error(path, "[x\n").unwrap();
    assert!(!out.as_bytes().contains(&0x1b), "got {out:?}");
}
