//! Git-spawn guard (#1347): every direct `Command::new("git")` outside `src/git.rs`
//! whose subcommand can change a repository — or whose subcommand this scan cannot
//! read — must be **registered with a reason**, or this test fails by name.
//!
//! ## Why
//!
//! On Day 294 a `cargo test` run committed the real working tree to `main`
//! (15d1cdbc2). #1345 gave `run_git_commit` the `#[cfg(test)]` destructive guard its
//! siblings in `src/git.rs` already had, which closed the door that was found. That
//! guard only covers code that goes through `src/git.rs`. A direct spawn does not,
//! and one unguarded repo-changing spawn whose cwd is the real checkout is enough.
//!
//! ## Relation to `tests/git_chokepoint.rs`
//!
//! That gate (Day 182, #864) asks a different question: does **non-test** code
//! bypass the `git_command()` chokepoint (so misses `-c core.quotepath=off`)? It
//! exempts test regions wholesale. This gate asks *can this spawn change a repo*,
//! and it looks at test code too, because the Day-294 incident happened under
//! `cargo test`.
//!
//! ## Population (census at the sink)
//!
//! Every `.rs` file under `src/` except `src/git.rs`, every occurrence of the
//! literal `Command::new("git")` — which is a substring of the three spellings
//! that start a git process (`Command::new`, `std::process::Command::new`,
//! `tokio::process::Command::new`). Measured on Day 295 (2026-12-20):
//! `grep -rnE 'Command::new\("git"\)' src | grep -v '^src/git.rs:' | wc -l` = **79**,
//! and `scan()` found **79** (asserted in `scanner_count_matches_a_plain_line_grep`
//! against a line count taken by this file, so the two can't drift apart silently).
//!
//! ## Classification
//!
//! The window for a spawn is the text from the match to the end of its statement:
//! the first `;` at the same nesting depth, a closing bracket that leaves the
//! enclosing expression, or the next `Command::new`, whichever comes first. The
//! argv items are read from every `.arg(..)` / `.args([..])` in that window; git
//! globals (`-C <x>`, `-c <x>`, any `-flag`) are skipped and the first remaining
//! item is the subcommand. If that item is not a string literal (a variable, a
//! helper-built argv, a `let mut cmd = Command::new("git");` whose args come in a
//! later statement), the subcommand is `<unknown>`, and **unknown fails closed**.
//! A literal subcommand is read-only only if it is on `READ_ONLY_SUBCOMMANDS`
//! (or is one of the read-only forms of `branch`/`config`/`symbolic-ref`/`stash`/
//! `worktree`); any other literal, listed or not, counts as repo-changing.
//!
//! ## Weak spots, stated so nobody over-trusts this
//!
//! 1. Textual: a helper that wraps `Command::new("git")` under another name, a
//!    `Command::new(GIT)` constant, or a `Command::new(prog)` with `prog == "git"`
//!    is invisible. So is `sh -c "git commit"`.
//! 2. The product/test split is a heuristic: a file is test code if its name ends
//!    `_tests.rs` or is `tests.rs`, or if it is wired by a `#[cfg(test)]`-gated
//!    `mod` (found by scanning every file's `#[cfg(test)]` + `mod name;` /
//!    `#[path = ".."]` pairs), or if the spawn sits after a `#[cfg(test)]` line in
//!    the same file. Production code placed after a test module would be misfiled
//!    as test code.
//! 3. The register is keyed by (file, subcommand, count), never by line, so a new
//!    spawn of an already-registered (file, subcommand) pair fails only through the
//!    count; a moved one does not fail at all, by design.
//! 4. `cwd` in the census is read from the window text (`.current_dir(..)` or a
//!    `-C` global) — it is the expression, not a proof of where it resolves.
//!    Whether a test spawn's directory is a temp one was checked by reading each
//!    test, and is recorded in the register's reason.
//! 5. Unprobed hypothesis: `GIT_DIR` / `GIT_WORK_TREE` in the environment override
//!    `current_dir`, so a temp-dir spawn is only safe if the process env is
//!    hermetic too. No known path runs `cargo test` with `GIT_DIR` set; this scan
//!    does not check env.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Subcommands that only read. Anything literal and not here (and not one of the
/// read-only forms handled in `classify_argv`) counts as repo-changing: an
/// unlisted subcommand fails closed, not open.
const READ_ONLY_SUBCOMMANDS: &[&str] = &[
    "rev-parse",
    "diff",
    "status",
    "log",
    "show",
    "ls-files",
    "ls-tree",
    "cat-file",
    "blame",
    "describe",
    "rev-list",
    "shortlog",
    "grep",
    "merge-base",
    "diff-tree",
    "diff-index",
    "diff-files",
    "name-rev",
    "for-each-ref",
    "show-ref",
    "check-ignore",
    "check-attr",
    "var",
    "version",
    "--version",
    "help",
];

/// Placeholder for a subcommand this scan could not read as a literal.
const UNKNOWN: &str = "<unknown>";

const TEMP_REPO: &str = "temp repo built by the test";

/// Every repo-changing or unknown direct spawn, keyed (file, subcommand, count,
/// reason). Test entries say `TEMP_REPO` only after the test was read and its
/// directory confirmed to be a `tempfile`/`temp_dir()` one, never the inherited
/// cwd (#1347's Limits clause). Product entries say "to be routed through
/// src/git.rs (#1347 step 2)", which makes the remaining routing work countable.
const REGISTER: &[(&str, &str, usize, &str)] = &[
    ("src/commands_file.rs", "add", 5, TEMP_REPO),
    ("src/commands_file.rs", "commit", 5, TEMP_REPO),
    ("src/commands_file.rs", "config", 2, TEMP_REPO),
    ("src/commands_file.rs", "init", 2, TEMP_REPO),
    ("src/commands_git.rs", "<unknown>", 3, TEMP_REPO),
    ("src/commands_git.rs", "add", 5, TEMP_REPO),
    ("src/commands_git.rs", "commit", 2, TEMP_REPO),
    ("src/commands_git.rs", "config", 2, TEMP_REPO),
    ("src/commands_git.rs", "init", 2, TEMP_REPO),
    ("src/commands_info.rs", "<unknown>", 1, TEMP_REPO),
    ("src/commands_info.rs", "add", 1, TEMP_REPO),
    ("src/commands_info.rs", "commit", 1, TEMP_REPO),
    ("src/commands_info.rs", "config", 2, TEMP_REPO),
    ("src/commands_info.rs", "init", 1, TEMP_REPO),
    ("src/commands_project.rs", "<unknown>", 1, TEMP_REPO),
    ("src/commands_search.rs", "<unknown>", 2, TEMP_REPO),
    ("src/commands_search.rs", "add", 1, TEMP_REPO),
    ("src/commands_skill.rs", "add", 1, TEMP_REPO),
    ("src/commands_skill.rs", "commit", 1, TEMP_REPO),
    ("src/commands_skill.rs", "config", 2, TEMP_REPO),
    ("src/commands_skill.rs", "init", 1, TEMP_REPO),
    ("src/commands_spawn.rs", "<unknown>", 2, TEMP_REPO),
    ("src/commands_spawn.rs", "add", 1, TEMP_REPO),
    ("src/commands_spawn.rs", "branch", 3, TEMP_REPO),
    ("src/commands_spawn.rs", "commit", 1, TEMP_REPO),
    ("src/commands_spawn.rs", "config", 2, TEMP_REPO),
    ("src/commands_spawn.rs", "init", 2, TEMP_REPO),
    ("src/commands_spawn.rs", "push", 1, TEMP_REPO),
    ("src/commands_spawn.rs", "remote", 1, TEMP_REPO),
    ("src/context_tests.rs", "<unknown>", 1, TEMP_REPO),
    ("src/context_tests.rs", "add", 6, TEMP_REPO),
    ("src/context_tests.rs", "init", 6, TEMP_REPO),
    ("src/git_branch.rs", "<unknown>", 1, TEMP_REPO),
    (
        "src/safety/read_only_git_config_tests.rs",
        "<unknown>",
        1,
        TEMP_REPO,
    ),
    ("src/spawn_worktree.rs", "<unknown>", 1, TEMP_REPO),
    ("src/spawn_write_tap.rs", "<unknown>", 1, TEMP_REPO),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Class {
    ReadOnly,
    RepoChanging,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Spawn {
    /// Path relative to the scan root, `/`-separated.
    file: String,
    line: usize,
    /// The subcommand literal, or `<unknown>`.
    sub: String,
    class: Class,
    test_code: bool,
    /// `.current_dir(..)` / `-C ..` text from the window, or "inherits cwd".
    cwd: String,
}

impl Spawn {
    fn needs_register(&self) -> bool {
        self.class != Class::ReadOnly
    }
}

fn needle() -> String {
    // Assembled at runtime so this file's own text never matches itself if it is
    // ever scanned (it is under tests/, not src/, but the habit is cheap).
    format!("Command::new({}git{})", '"', '"')
}

fn cfg_test_attr() -> String {
    format!("#[cfg{}test{}]", '(', ')')
}

/// One argv item from the window: a string literal's contents, or other text.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Item {
    Lit(String),
    Expr(String),
}

/// Read a Rust string literal starting at `b[i] == '"'` (or `r"`, `r#"`).
/// Returns (contents, index just after the literal).
fn read_str_lit(b: &[u8], mut i: usize) -> Option<(String, usize)> {
    let mut hashes = 0;
    let raw = b.get(i) == Some(&b'r');
    if raw {
        i += 1;
        while b.get(i) == Some(&b'#') {
            hashes += 1;
            i += 1;
        }
    }
    if b.get(i) != Some(&b'"') {
        return None;
    }
    i += 1;
    let start = i;
    while i < b.len() {
        if !raw && b[i] == b'\\' {
            i += 2;
            continue;
        }
        if b[i] == b'"' {
            let closes = (1..=hashes).all(|k| b.get(i + k) == Some(&b'#'));
            if closes {
                let s = String::from_utf8_lossy(&b[start..i]).into_owned();
                return Some((s, i + 1 + hashes));
            }
        }
        i += 1;
    }
    None
}

/// Skip a char literal (`';'`, `'\n'`) at `b[i] == '\''`; a lifetime is not
/// skipped. Returns the index after it, or `i + 1`.
fn skip_char_lit(b: &[u8], i: usize) -> usize {
    if b.get(i + 1) == Some(&b'\\') {
        if let Some(off) = b[i + 2..].iter().take(10).position(|&c| c == b'\'') {
            return i + 2 + off + 1;
        }
    } else if b.get(i + 2) == Some(&b'\'') {
        return i + 3;
    } else {
        // Multi-byte char literal: find a quote within the next 5 bytes.
        if let Some(off) = b[i + 1..].iter().take(5).position(|&c| c == b'\'') {
            let inner = &b[i + 1..i + 1 + off];
            if std::str::from_utf8(inner).is_ok_and(|s| s.chars().count() == 1) {
                return i + 1 + off + 1;
            }
        }
    }
    i + 1
}

/// Is `b[i..]` the start of a string literal (`"`, `r"`, `r#"`) that is not the
/// tail of an identifier?
fn starts_str(b: &[u8], i: usize) -> bool {
    match b[i] {
        b'"' => true,
        b'r' => {
            let prev_ident = i > 0 && (b[i - 1].is_ascii_alphanumeric() || b[i - 1] == b'_');
            !prev_ident && matches!(b.get(i + 1), Some(b'"') | Some(b'#'))
        }
        _ => false,
    }
}

/// The statement window starting at byte `start` (just after the needle).
fn window(src: &str, start: usize) -> &str {
    let b = src.as_bytes();
    let next = src[start..]
        .find("Command::new")
        .map(|o| start + o)
        .unwrap_or(src.len());
    let mut depth: i32 = 0;
    let mut i = start;
    while i < next {
        if starts_str(b, i) {
            match read_str_lit(b, i) {
                Some((_, j)) => {
                    i = j;
                    continue;
                }
                None => break,
            }
        }
        match b[i] {
            b'\'' => {
                i = skip_char_lit(b, i);
                continue;
            }
            b'/' if b.get(i + 1) == Some(&b'/') => {
                while i < next && b[i] != b'\n' {
                    i += 1;
                }
                continue;
            }
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => {
                depth -= 1;
                if depth < 0 {
                    return &src[start..i];
                }
            }
            b';' | b',' if depth == 0 => return &src[start..i],
            _ => {}
        }
        i += 1;
    }
    &src[start..next.min(src.len())]
}

/// Split `s` (the inside of a bracket) at top-level commas.
fn split_top(s: &str) -> Vec<String> {
    let b = s.as_bytes();
    let mut out = Vec::new();
    let mut depth = 0i32;
    let mut cur = 0;
    let mut i = 0;
    while i < b.len() {
        if starts_str(b, i) {
            if let Some((_, j)) = read_str_lit(b, i) {
                i = j;
                continue;
            }
        }
        match b[i] {
            b'\'' => {
                i = skip_char_lit(b, i);
                continue;
            }
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => depth -= 1,
            b',' if depth == 0 => {
                out.push(s[cur..i].trim().to_string());
                cur = i + 1;
            }
            _ => {}
        }
        i += 1;
    }
    let tail = s[cur..].trim();
    if !tail.is_empty() {
        out.push(tail.to_string());
    }
    out
}

/// The text inside the bracket opening at `b[open]`, and the index after it.
fn bracket_body(s: &str, open: usize) -> Option<(&str, usize)> {
    let b = s.as_bytes();
    let mut depth = 0i32;
    let mut i = open;
    while i < b.len() {
        if starts_str(b, i) {
            if let Some((_, j)) = read_str_lit(b, i) {
                i = j;
                continue;
            }
        }
        match b[i] {
            b'\'' => {
                i = skip_char_lit(b, i);
                continue;
            }
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => {
                depth -= 1;
                if depth == 0 {
                    return Some((&s[open + 1..i], i + 1));
                }
            }
            _ => {}
        }
        i += 1;
    }
    None
}

fn to_item(expr: &str) -> Item {
    let e = expr.trim().trim_start_matches('&');
    let b = e.as_bytes();
    if !b.is_empty() && starts_str(b, 0) {
        if let Some((s, j)) = read_str_lit(b, 0) {
            if e[j..].trim().is_empty() {
                return Item::Lit(s);
            }
        }
    }
    Item::Expr(e.to_string())
}

/// Every argv item from `.arg(..)` / `.args(..)` calls in the window, in order.
fn argv_items(win: &str) -> Vec<Item> {
    let mut items = Vec::new();
    let mut i = 0;
    while let Some(off) = win[i..].find(".arg") {
        let at = i + off + 4;
        let (is_args, paren) = if win[at..].starts_with("s(") {
            (true, at + 1)
        } else if win[at..].starts_with('(') {
            (false, at)
        } else {
            i = at;
            continue;
        };
        let Some((body, after)) = bracket_body(win, paren) else {
            break;
        };
        if is_args {
            let inner = body.trim().trim_start_matches('&');
            let inner = inner.strip_prefix("vec!").unwrap_or(inner).trim();
            if inner.starts_with('[') {
                if let Some((list, _)) = bracket_body(inner, 0) {
                    items.extend(split_top(list).iter().map(|e| to_item(e)));
                } else {
                    items.push(Item::Expr(inner.to_string()));
                }
            } else {
                items.push(Item::Expr(inner.to_string()));
            }
        } else {
            items.push(to_item(body));
        }
        i = after;
    }
    items
}

/// (subcommand, class) for an argv. Globals are skipped; `-C`/`-c`/`--git-dir`/
/// `--work-tree` (bare) also consume the next item.
fn classify_argv(items: &[Item]) -> (String, Class) {
    let mut k = 0;
    while k < items.len() {
        match &items[k] {
            Item::Lit(s) if s.starts_with('-') => {
                if s == "--version" {
                    return (s.clone(), Class::ReadOnly);
                }
                let takes_value = matches!(s.as_str(), "-C" | "-c" | "--git-dir" | "--work-tree");
                k += if takes_value { 2 } else { 1 };
            }
            _ => break,
        }
    }
    let Some(Item::Lit(sub)) = items.get(k) else {
        return (UNKNOWN.to_string(), Class::Unknown);
    };
    let rest = &items[k + 1..];
    let lits: Vec<&str> = rest
        .iter()
        .filter_map(|i| match i {
            Item::Lit(s) => Some(s.as_str()),
            Item::Expr(_) => None,
        })
        .collect();
    let all_lit = lits.len() == rest.len();
    let read_only = match sub.as_str() {
        "branch" => {
            all_lit
                && lits
                    .iter()
                    .all(|a| matches!(*a, "--show-current" | "--list" | "-a" | "-r"))
        }
        "config" => lits
            .iter()
            .any(|a| matches!(*a, "--get" | "--list" | "-l" | "--get-regexp" | "--get-all")),
        "symbolic-ref" => {
            all_lit
                && rest
                    .iter()
                    .filter(|i| !matches!(i, Item::Lit(s) if s.starts_with('-')))
                    .count()
                    <= 1
        }
        // A bare `git stash` stashes, so only `stash list` reads.
        "stash" => all_lit && lits.first() == Some(&"list"),
        "worktree" => all_lit && lits.first() == Some(&"list"),
        // A bare `git remote` lists; `remote -v` too.
        "remote" => all_lit && (lits.is_empty() || lits == ["-v"]),
        s => READ_ONLY_SUBCOMMANDS.contains(&s),
    };
    let class = if read_only {
        Class::ReadOnly
    } else {
        Class::RepoChanging
    };
    (sub.clone(), class)
}

fn cwd_of(win: &str, items: &[Item]) -> String {
    if let Some(off) = win.find(".current_dir(") {
        let open = off + ".current_dir".len();
        if let Some((body, _)) = bracket_body(win, open) {
            return format!("current_dir({})", body.trim());
        }
    }
    for w in items.windows(2) {
        if w[0] == Item::Lit("-C".to_string()) {
            let v = match &w[1] {
                Item::Lit(s) => format!("\"{s}\""),
                Item::Expr(e) => e.clone(),
            };
            return format!("-C {v}");
        }
    }
    "inherits cwd".to_string()
}

/// For `let mut NAME = Command::new("git");`, whose window ends at the `;`, look
/// for `NAME.current_dir(..)` or a `"-C"` in the statements that follow, up to
/// the next `fn`. Census display only; never used to decide a class.
fn later_cwd(src: &str, at: usize, win_end: usize) -> Option<String> {
    let line_start = src[..at].rfind('\n').map_or(0, |i| i + 1);
    let head = src[line_start..at].trim();
    let name = head
        .strip_prefix("let mut ")?
        .split([' ', '=', ':'])
        .next()?;
    let rest = &src[win_end..];
    let stop = rest.find("fn ").unwrap_or(rest.len());
    let rest = &rest[..stop];
    if let Some(off) = rest.find(&format!("{name}.current_dir(")) {
        let open = off + name.len() + ".current_dir".len();
        if let Some((body, _)) = bracket_body(rest, open) {
            return Some(format!(
                "current_dir({}), set in a later statement",
                body.trim()
            ));
        }
    }
    if let Some(off) = rest.find("\"-C\"") {
        let tail = &rest[off + 4..];
        if let Some(open) = tail.find(".arg(") {
            if let Some((body, _)) = bracket_body(tail, open + 4) {
                return Some(format!("-C {}, set in a later statement", body.trim()));
            }
        }
    }
    None
}

/// Names (`mod name;`) and `#[path]` targets of modules declared under a
/// `#[cfg(test)]` attribute block in `source`.
fn cfg_test_modules(source: &str) -> Vec<String> {
    let attr = cfg_test_attr();
    let lines: Vec<&str> = source.lines().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        if !lines[i].trim_start().starts_with("#[") {
            i += 1;
            continue;
        }
        let start = i;
        while i < lines.len() && lines[i].trim_start().starts_with("#[") {
            i += 1;
        }
        let block = &lines[start..i];
        if !block.iter().any(|l| l.trim() == attr) {
            continue;
        }
        let Some(item) = lines.get(i) else { break };
        let item = item.trim();
        let item = item
            .strip_prefix("pub(crate) ")
            .or_else(|| item.strip_prefix("pub(super) "))
            .or_else(|| item.strip_prefix("pub "))
            .unwrap_or(item);
        let Some(name) = item.strip_prefix("mod ").and_then(|r| r.strip_suffix(';')) else {
            continue;
        };
        let path = block.iter().find_map(|l| {
            let l = l.trim();
            l.strip_prefix("#[path = \"")
                .and_then(|r| r.strip_suffix("\"]"))
                .map(str::to_string)
        });
        out.push(path.unwrap_or_else(|| format!("{}.rs", name.trim())));
    }
    out
}

fn rs_files(root: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for e in entries.flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else if p.extension().and_then(|x| x.to_str()) == Some("rs") {
                out.push(p);
            }
        }
    }
    out.sort();
    out
}

/// Scan every `.rs` file under `root/src` except `src/git.rs`.
fn scan(root: &Path) -> Vec<Spawn> {
    let src = root.join("src");
    let files = rs_files(&src);
    let sources: Vec<(PathBuf, String)> = files
        .into_iter()
        .filter_map(|p| std::fs::read_to_string(&p).ok().map(|s| (p, s)))
        .collect();
    let mut test_only = std::collections::HashSet::new();
    for (p, s) in &sources {
        let dir = p.parent().unwrap_or(&src);
        // A `mod foo;` in `src/a.rs` resolves to `src/a/foo.rs`; in `main.rs`,
        // `lib.rs` or `mod.rs` to the sibling. Record both candidates.
        let stem_dir = p.with_extension("");
        for target in cfg_test_modules(s) {
            test_only.insert(dir.join(&target));
            test_only.insert(stem_dir.join(&target));
        }
    }
    let needle = needle();
    let attr = cfg_test_attr();
    let mut out = Vec::new();
    for (p, s) in &sources {
        let rel = p
            .strip_prefix(root)
            .unwrap_or(p)
            .to_string_lossy()
            .replace('\\', "/");
        if rel == "src/git.rs" {
            continue;
        }
        let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
        let file_is_test =
            name.ends_with("_tests.rs") || name == "tests.rs" || test_only.contains(p);
        let first_cfg_test = s.find(&attr);
        let mut from = 0;
        while let Some(off) = s[from..].find(&needle) {
            let at = from + off;
            let end = at + needle.len();
            let win = window(s, end);
            let items = argv_items(win);
            let (sub, class) = classify_argv(&items);
            out.push(Spawn {
                file: rel.clone(),
                line: s[..at].matches('\n').count() + 1,
                sub,
                class,
                test_code: file_is_test || first_cfg_test.is_some_and(|c| c < at),
                cwd: match cwd_of(win, &items) {
                    c if c == "inherits cwd" => later_cwd(s, at, end + win.len()).unwrap_or(c),
                    c => c,
                },
            });
            from = end;
        }
    }
    out
}

/// Everything wrong between what was found and the register, as messages that
/// name file:line, subcommand and remedy.
fn check(found: &[Spawn], register: &[(&str, &str, usize, &str)]) -> Vec<String> {
    // Grouped by (file, subcommand, test_code): a `TEMP_REPO` entry covers only
    // test-code spawns, any other reason only product-code ones, so a product
    // spawn can never hide under a test fixture's entry for the same subcommand.
    let mut groups: BTreeMap<(String, String, bool), Vec<&Spawn>> = BTreeMap::new();
    for s in found.iter().filter(|s| s.needs_register()) {
        groups
            .entry((s.file.clone(), s.sub.clone(), s.test_code))
            .or_default()
            .push(s);
    }
    let covers_test = |reason: &str| reason == TEMP_REPO;
    let mut errs = Vec::new();
    for ((file, sub, test_code), spawns) in &groups {
        let registered = register
            .iter()
            .find(|(f, sb, _, r)| f == file && sb == sub && covers_test(r) == *test_code)
            .map_or(0, |e| e.2);
        if spawns.len() > registered {
            let lines: Vec<String> = spawns
                .iter()
                .map(|s| format!("{}:{} [{}]", s.file, s.line, s.cwd))
                .collect();
            let kind = if *test_code { "test" } else { "product" };
            let reason = if *test_code {
                "TEMP_REPO (only after reading the test and confirming its dir is a tempdir)"
            } else {
                "\"to be routed through src/git.rs (#1347 step 2)\""
            };
            errs.push(format!(
                "unregistered direct git spawn: `git {sub}` in {file} ({kind} code) — found {}, registered {registered}: {}\n  \
                 Remedy: route it through src/git.rs's guarded functions (run_git / run_git_in_dir / \
                 run_git_output / run_git_commit), or register it in tests/git_spawn_guard.rs REGISTER as \
                 (\"{file}\", \"{sub}\", {}, {reason}).",
                spawns.len(),
                lines.join(", "),
                spawns.len(),
            ));
        }
    }
    for (file, sub, count, reason) in register {
        let key = (file.to_string(), sub.to_string(), covers_test(reason));
        let found_n = groups.get(&key).map_or(0, Vec::len);
        if *count > found_n {
            errs.push(format!(
                "stale register entry: (\"{file}\", \"{sub}\", {count}) but only {found_n} such spawn(s) found.\n  \
                 Remedy: lower the count (or delete the entry) in tests/git_spawn_guard.rs REGISTER — \
                 the register shrinks as routing lands."
            ));
        }
        if reason.trim().is_empty() {
            errs.push(format!(
                "register entry (\"{file}\", \"{sub}\") has an empty reason."
            ));
        }
    }
    errs
}

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

#[test]
fn every_repo_changing_or_unknown_git_spawn_is_registered() {
    let found = scan(&repo_root());
    let errs = check(&found, REGISTER);
    assert!(
        errs.is_empty(),
        "{} git-spawn guard violation(s) (#1347):\n{}",
        errs.len(),
        errs.join("\n")
    );
}

#[test]
fn scanner_count_matches_a_plain_line_grep() {
    // The independent count: lines containing the needle (what `grep -c` sees,
    // summed), excluding src/git.rs. No line in src/ holds two matches today; if
    // one ever does, this fails and the comment's "79" needs re-deriving.
    let root = repo_root();
    let needle = needle();
    let mut lines = 0;
    for p in rs_files(&root.join("src")) {
        if p.ends_with("src/git.rs") {
            continue;
        }
        let s = std::fs::read_to_string(&p).unwrap_or_default();
        lines += s.lines().filter(|l| l.contains(&needle)).count();
    }
    let found = scan(&root);
    assert_eq!(found.len(), lines, "scan() and the line grep disagree");
    assert!(
        !found.is_empty(),
        "zero spawns found: the scan root is wrong"
    );
}

/// Print the census table. Run with
/// `cargo test --test git_spawn_guard census -- --nocapture`.
#[test]
fn census() {
    let found = scan(&repo_root());
    let product_changing: Vec<&Spawn> = found
        .iter()
        .filter(|s| s.needs_register() && !s.test_code)
        .collect();
    let test_changing = found
        .iter()
        .filter(|s| s.needs_register() && s.test_code)
        .count();
    let mut out = String::new();
    out.push_str(&format!(
        "**{} product spawns that can change a repo (or whose subcommand is unreadable), still to route (step 2); \
         {} test spawns registered as temp-repo.**\n",
        product_changing.len(),
        test_changing
    ));
    out.push_str(&format!(
        "Census by `tests/git_spawn_guard.rs` (Day 295): {} direct `Command::new(\"git\")` spawns under src/ outside src/git.rs \
         ({} read-only, {} repo-changing, {} unknown; {} in test code, {} in product code).\n\n",
        found.len(),
        found.iter().filter(|s| s.class == Class::ReadOnly).count(),
        found.iter().filter(|s| s.class == Class::RepoChanging).count(),
        found.iter().filter(|s| s.class == Class::Unknown).count(),
        found.iter().filter(|s| s.test_code).count(),
        found.iter().filter(|s| !s.test_code).count(),
    ));
    out.push_str(
        "| file:line | subcommand | class | product/test | cwd |\n|---|---|---|---|---|\n",
    );
    for s in &found {
        out.push_str(&format!(
            "| {}:{} | {} | {:?} | {} | `{}` |\n",
            s.file,
            s.line,
            s.sub,
            s.class,
            if s.test_code { "test" } else { "product" },
            s.cwd.replace('|', "\\|").replace('\n', " ")
        ));
    }
    println!("{out}");
}

// ---- positive controls: a scratch tree, never this repo ----

fn scratch(tag: &str, body: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "yoyo-git-spawn-guard-{tag}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    ));
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(dir.join("src/planted.rs"), body).unwrap();
    dir
}

#[test]
fn control_a_planted_literal_commit_fails_by_file_and_subcommand() {
    let body = format!(
        "fn f() {{\n    let _ = std::process::{}.args([\"commit\", \"-m\", \"x\"]).status();\n}}\n",
        needle()
    );
    let dir = scratch("literal", &body);
    let found = scan(&dir);
    let errs = check(&found, &[]);
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].sub, "commit");
    assert_eq!(found[0].class, Class::RepoChanging);
    assert!(!found[0].test_code);
    assert_eq!(errs.len(), 1, "{errs:?}");
    assert!(
        errs[0].contains("`git commit` in src/planted.rs") && errs[0].contains("src/planted.rs:2"),
        "{}",
        errs[0]
    );
    // And registering it with the right count clears it — the register is the remedy.
    assert!(check(&found, &[("src/planted.rs", "commit", 1, "control")]).is_empty());
    // A stale count fails the other way.
    assert!(
        check(&found, &[("src/planted.rs", "commit", 2, "control")])[0]
            .starts_with("stale register entry")
    );
}

#[test]
fn control_a_variable_subcommand_fails_closed_as_unknown() {
    let body = format!(
        "fn f() {{\n    let sub = \"commit\";\n    let _ = {}.arg(sub).status();\n}}\n",
        needle()
    );
    let dir = scratch("variable", &body);
    let found = scan(&dir);
    let errs = check(&found, &[]);
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].sub, UNKNOWN);
    assert_eq!(found[0].class, Class::Unknown);
    assert_eq!(errs.len(), 1, "{errs:?}");
    assert!(
        errs[0].contains("`git <unknown>` in src/planted.rs"),
        "{}",
        errs[0]
    );
}

#[test]
fn near_misses_read_only_forms_pass_and_globals_are_skipped() {
    let lit = |v: &[&str]| {
        v.iter()
            .map(|s| Item::Lit(s.to_string()))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        classify_argv(&lit(&["rev-parse", "HEAD"])).1,
        Class::ReadOnly
    );
    assert_eq!(
        classify_argv(&lit(&["branch", "--show-current"])).1,
        Class::ReadOnly
    );
    assert_eq!(
        classify_argv(&lit(&["branch", "feature"])).1,
        Class::RepoChanging
    );
    assert_eq!(
        classify_argv(&lit(&["config", "--get", "user.name"])).1,
        Class::ReadOnly
    );
    assert_eq!(
        classify_argv(&lit(&["config", "user.name", "x"])).1,
        Class::RepoChanging
    );
    assert_eq!(
        classify_argv(&lit(&["symbolic-ref", "HEAD"])).1,
        Class::ReadOnly
    );
    assert_eq!(
        classify_argv(&lit(&["symbolic-ref", "HEAD", "refs/heads/x"])).1,
        Class::RepoChanging
    );
    assert_eq!(classify_argv(&lit(&["stash", "list"])).1, Class::ReadOnly);
    assert_eq!(classify_argv(&lit(&["stash"])).1, Class::RepoChanging);
    assert_eq!(
        classify_argv(&lit(&["worktree", "list"])).1,
        Class::ReadOnly
    );
    assert_eq!(
        classify_argv(&lit(&["worktree", "add", "x"])).1,
        Class::RepoChanging
    );
    // An unlisted literal fails closed.
    assert_eq!(classify_argv(&lit(&["gc"])).1, Class::RepoChanging);
    // `-C <expr>` is a global: the subcommand is the item after it.
    let items = vec![
        Item::Lit("-C".into()),
        Item::Expr("dir".into()),
        Item::Lit("commit".into()),
    ];
    assert_eq!(
        classify_argv(&items),
        ("commit".to_string(), Class::RepoChanging)
    );
    // A window stops at the statement's `;` and never reads the next spawn's args.
    let src = format!(
        "{n}.arg(\"status\").output();\n{n}.arg(\"commit\");",
        n = needle()
    );
    let w = window(&src, needle().len());
    assert_eq!(argv_items(w), vec![Item::Lit("status".into())]);
}
