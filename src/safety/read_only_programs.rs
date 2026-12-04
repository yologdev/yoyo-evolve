//! #1202: the /read and /plan bash guard's allowlist.
//!
//! The guard used to be a denylist: it refused what the destructive-pattern
//! and write detectors flagged, and ran everything else. A program those
//! detectors don't know (`python3 -c "open('x','w')…"`, `cargo build`,
//! `npm install`, `patch -p1 < d`) passed, so "look, don't change" was not
//! kept. Here every simple command must name a program on a short list of
//! read programs AND pass that program's argv check, or the guard refuses.
//! The denylist stays in front as a second net (and keeps its own messages).
//!
//! This is a best-effort filter, not a sandbox. Codex's known-safe allowlist,
//! which #1202 cites, was retired upstream (openai/codex 942af844, #39630) in
//! favour of an OS sandbox; its conservative argv rules (e.g. `sed` only as
//! `sed -n N[,M]p`) are still the reference used here. Known gap: repository
//! git config (pager, diff/textconv drivers, fsmonitor) can make an allowed
//! git subcommand run a helper; that is #1202's separate git-helper row.
//!
//! Scope: only the /read and /plan guard (`tool_wrappers::read_guard_refusal`)
//! reads this. The normal bash path is unchanged.

use super::shell_wrappers::{wrapped_command_index, SHELL_WRAPPERS};

/// Programs whose every argument shape only reads (or prints). A program
/// with an argv rule is in [`checked_refusal`] instead.
const PLAIN_READ_PROGRAMS: &[&str] = &[
    "cat", "head", "tail", "ls", "pwd", "echo", "printf", "wc", "grep", "egrep", "fgrep", "cut",
    "tr", "nl", "stat", "du", "df", "which", "type", "basename", "dirname", "realpath", "readlink",
    "diff", "cmp", "jq", "true", "false", "whoami", "uname", "test", "[", "cd",
];

/// Programs allowed only when their argv passes a rule in [`checked_refusal`].
const CHECKED_READ_PROGRAMS: &[&str] = &[
    "find", "sort", "uniq", "sed", "git", "rg", "ag", "tree", "file", "date",
];

/// Shells whose literal `-c` script is read as commands (same set as
/// `bash_parse`'s `-c` recursion).
const DASH_C_SHELLS: &[&str] = &["bash", "sh", "zsh", "dash", "ksh"];

/// `-c` nesting this guard reads; `read_guard_units` refuses deeper first.
const MAX_DEPTH: usize = 8;

/// Wrappers that are not stepped over: `xargs` runs its command with
/// arguments read from stdin (unseen), `nohup` writes `nohup.out`.
const REFUSED_WRAPPERS: &[&str] = &["xargs", "nohup"];

/// Environment names a read command may set in front of itself. Anything
/// else (`GIT_*`, `LD_PRELOAD`, `PAGER`, `BASH_ENV`, …) can make the
/// program run something, so it is refused.
fn safe_env_name(name: &str) -> bool {
    name.starts_with("LC_")
        || matches!(
            name,
            "LANG" | "LANGUAGE" | "TZ" | "COLUMNS" | "LINES" | "NO_COLOR" | "TERM" | "CLICOLOR"
        )
}

/// Directories a program may be spelt from with a path (`/usr/bin/cat`).
/// `./cat` is a local script, not `cat`.
const TRUSTED_BIN_DIRS: &[&str] = &[
    "/bin/",
    "/usr/bin/",
    "/usr/local/bin/",
    "/opt/homebrew/bin/",
];

/// One shell word: its unquoted text and whether any part of it is expanded
/// at run time (`$X`, `$(…)`, backticks), so its value cannot be seen.
#[derive(Debug, Clone)]
struct Word {
    text: String,
    dynamic: bool,
}

/// Consume a `$(…)`, `${…}` or `<(…)` body starting just after the opener,
/// up to its matching `close`, appending raw text. False if unbalanced.
fn consume_balanced(
    chars: &mut std::iter::Peekable<std::str::Chars>,
    open: char,
    close: char,
    out: &mut String,
) -> bool {
    let mut depth = 1;
    let mut quote: Option<char> = None;
    while let Some(c) = chars.next() {
        out.push(c);
        match quote {
            Some(q) if c == q => quote = None,
            Some('"') if c == '\\' => {
                if let Some(n) = chars.next() {
                    out.push(n);
                }
            }
            Some(_) => {}
            None if c == '\'' || c == '"' => quote = Some(c),
            None if c == '\\' => {
                if let Some(n) = chars.next() {
                    out.push(n);
                }
            }
            None if c == open => depth += 1,
            None if c == close => {
                depth -= 1;
                if depth == 0 {
                    return true;
                }
            }
            None => {}
        }
    }
    false
}

/// Split a simple command's source text into words, removing quotes and
/// dropping redirections (writes through them are the denylist's job).
/// `None` when the text cannot be read (an unbalanced quote or `$(`).
fn split_words(src: &str) -> Option<Vec<Word>> {
    let mut words = Vec::new();
    let mut cur = Word {
        text: String::new(),
        dynamic: false,
    };
    let mut in_word = false;
    let mut skip_next_word = false;
    let mut chars = src.chars().peekable();
    let finish = |cur: &mut Word, in_word: &mut bool, skip: &mut bool, words: &mut Vec<Word>| {
        if *in_word {
            if *skip {
                *skip = false;
            } else {
                words.push(cur.clone());
            }
        }
        *cur = Word {
            text: String::new(),
            dynamic: false,
        };
        *in_word = false;
    };
    while let Some(c) = chars.next() {
        match c {
            ' ' | '\t' | '\n' => finish(&mut cur, &mut in_word, &mut skip_next_word, &mut words),
            '\\' => match chars.next() {
                Some('\n') => {}
                Some(n) => {
                    cur.text.push(n);
                    in_word = true;
                }
                None => return None,
            },
            '\'' => {
                in_word = true;
                loop {
                    match chars.next()? {
                        '\'' => break,
                        n => cur.text.push(n),
                    }
                }
            }
            '"' => {
                in_word = true;
                loop {
                    match chars.next()? {
                        '"' => break,
                        '\\' => match chars.next()? {
                            n @ ('"' | '\\' | '$' | '`') => cur.text.push(n),
                            '\n' => {}
                            n => {
                                cur.text.push('\\');
                                cur.text.push(n);
                            }
                        },
                        '$' => {
                            cur.dynamic = true;
                            cur.text.push('$');
                            match chars.peek() {
                                Some('(') => {
                                    chars.next();
                                    cur.text.push('(');
                                    if !consume_balanced(&mut chars, '(', ')', &mut cur.text) {
                                        return None;
                                    }
                                }
                                Some('{') => {
                                    chars.next();
                                    cur.text.push('{');
                                    if !consume_balanced(&mut chars, '{', '}', &mut cur.text) {
                                        return None;
                                    }
                                }
                                _ => {}
                            }
                        }
                        '`' => {
                            cur.dynamic = true;
                            loop {
                                match chars.next()? {
                                    '`' => break,
                                    n => cur.text.push(n),
                                }
                            }
                        }
                        n => cur.text.push(n),
                    }
                }
            }
            '$' => {
                in_word = true;
                cur.dynamic = true;
                cur.text.push('$');
                match chars.peek() {
                    Some('(') => {
                        chars.next();
                        cur.text.push('(');
                        if !consume_balanced(&mut chars, '(', ')', &mut cur.text) {
                            return None;
                        }
                    }
                    Some('{') => {
                        chars.next();
                        cur.text.push('{');
                        if !consume_balanced(&mut chars, '{', '}', &mut cur.text) {
                            return None;
                        }
                    }
                    _ => {}
                }
            }
            '`' => {
                in_word = true;
                cur.dynamic = true;
                loop {
                    match chars.next()? {
                        '`' => break,
                        n => cur.text.push(n),
                    }
                }
            }
            '<' | '>' if chars.peek() == Some(&'(') => {
                // Process substitution: its commands are separate tree nodes.
                chars.next();
                in_word = true;
                cur.dynamic = true;
                cur.text.push(c);
                cur.text.push('(');
                if !consume_balanced(&mut chars, '(', ')', &mut cur.text) {
                    return None;
                }
            }
            '<' | '>' => {
                // A redirection: a pending all-digit word is its fd (`2>`).
                if in_word && !cur.text.is_empty() && cur.text.chars().all(|d| d.is_ascii_digit()) {
                    cur = Word {
                        text: String::new(),
                        dynamic: false,
                    };
                    in_word = false;
                } else {
                    finish(&mut cur, &mut in_word, &mut skip_next_word, &mut words);
                }
                while matches!(chars.peek(), Some('<' | '>' | '&' | '|')) {
                    chars.next();
                }
                // `>&2` / `2>&1`: the target is glued; otherwise the next word is.
                while matches!(chars.peek(), Some(' ' | '\t')) {
                    chars.next();
                }
                skip_next_word = true;
            }
            _ => {
                cur.text.push(c);
                in_word = true;
            }
        }
    }
    finish(&mut cur, &mut in_word, &mut skip_next_word, &mut words);
    Some(words)
}

/// Why `/read` or `/plan` refuses `cmd` as not shown read-only, naming the
/// program; `None` when every simple command in it (and in any literal
/// `sh -c` script) is on the list with an argv that passes.
pub(crate) fn read_only_refusal(cmd: &str) -> Option<String> {
    refusal_at(cmd, 0)
}

fn refusal_at(cmd: &str, depth: usize) -> Option<String> {
    if depth > MAX_DEPTH {
        return Some(format!("`sh -c` nested more than {MAX_DEPTH} deep"));
    }
    let Ok(commands) = crate::bash_parse::extract_simple_commands(cmd) else {
        return Some("the command could not be parsed".to_string());
    };
    commands.iter().find_map(|c| command_refusal(c, depth))
}

fn command_refusal(src: &str, depth: usize) -> Option<String> {
    let Some(words) = split_words(src) else {
        return Some(format!("`{src}` could not be split into words"));
    };
    let texts: Vec<&str> = words.iter().map(|w| w.text.as_str()).collect();
    let index = wrapped_command_index(&texts);
    let prefix_end = index.unwrap_or(words.len());
    if let Some(why) = prefix_refusal(&words[..prefix_end]) {
        return Some(why);
    }
    let Some(i) = index else {
        // Only wrappers, assignments or a lookup (`command -v rm`): nothing runs.
        return None;
    };
    let prog = &words[i];
    if prog.dynamic {
        return Some(format!("`{}` (a program chosen at run time)", prog.text));
    }
    let name = program_name(&prog.text)?;
    let args = &words[i + 1..];
    if PLAIN_READ_PROGRAMS.contains(&name) {
        return None;
    }
    if DASH_C_SHELLS.contains(&name) {
        return match dash_c_script(args) {
            Some(script) => refusal_at(&script, depth + 1),
            None => Some(format!("`{name}` without a literal `-c` script")),
        };
    }
    if CHECKED_READ_PROGRAMS.contains(&name) {
        if let Some(w) = args.iter().find(|w| w.dynamic) {
            return Some(format!(
                "`{name}` with `{}` (an argument expanded at run time)",
                w.text
            ));
        }
        let args: Vec<&str> = args.iter().map(|w| w.text.as_str()).collect();
        return checked_refusal(name, &args);
    }
    Some(format!("`{name}`"))
}

/// The program's basename, or `None` (allowed through to a refusal by the
/// caller's lookup) never: a path outside [`TRUSTED_BIN_DIRS`] keeps its
/// whole spelling, which is on no list, so it is refused.
fn program_name(word: &str) -> Option<&str> {
    if !word.contains('/') {
        return Some(word);
    }
    if TRUSTED_BIN_DIRS.iter().any(|d| word.starts_with(d)) {
        return word.rsplit('/').next();
    }
    Some(word)
}

/// Words in front of the program: wrappers, their options, and `NAME=value`.
fn prefix_refusal(prefix: &[Word]) -> Option<String> {
    let mut wrapper: Option<&str> = None;
    for w in prefix {
        if w.dynamic {
            return Some(format!("`{}` (expanded at run time)", w.text));
        }
        let base = w.text.rsplit('/').next().unwrap_or(&w.text);
        if SHELL_WRAPPERS.contains(&base) {
            if REFUSED_WRAPPERS.contains(&base) {
                return Some(format!("`{base}`"));
            }
            wrapper = Some(base);
            continue;
        }
        if let Some((name, _)) = w.text.split_once('=') {
            let is_name = !name.is_empty()
                && !name.starts_with('-')
                && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
            if is_name && !safe_env_name(name) {
                return Some(format!("setting `{name}` in front of a command"));
            }
        }
        let opt = w.text.as_str();
        match wrapper {
            Some("time") if opt == "-o" || opt.starts_with("--output") || opt == "-a" => {
                return Some("`time` writing its report to a file".to_string())
            }
            Some("env") if opt.starts_with("-S") || opt.starts_with("--split-string") => {
                return Some("`env -S` (a command split from a string)".to_string())
            }
            _ => {}
        }
    }
    None
}

/// The literal script of `sh -c SCRIPT` (options like `-e`, `-o pipefail`
/// may come before), or `None` for any other shape (a script file, stdin).
fn dash_c_script(args: &[Word]) -> Option<String> {
    let mut i = 0;
    while let Some(w) = args.get(i) {
        let t = w.text.as_str();
        if t == "-o" || t == "+o" {
            i += 2;
            continue;
        }
        if t.starts_with('-') && !t.starts_with("--") && t.contains('c') {
            let script = args.get(i + 1)?;
            return (!script.dynamic).then(|| script.text.clone());
        }
        if t.starts_with('-') || t.starts_with('+') {
            i += 1;
            continue;
        }
        return None;
    }
    None
}

/// A short option cluster (`-ro`) that contains `letter`.
fn short_has(arg: &str, letter: char) -> bool {
    !arg.starts_with("--")
        && arg
            .strip_prefix('-')
            .is_some_and(|flags| flags.contains(letter))
}

/// `sed -n N[,M]p` — Codex's conservative shape.
fn is_print_range(script: &str) -> bool {
    let body = match script.strip_suffix('p') {
        Some(b) if !b.is_empty() => b,
        _ => return false,
    };
    let mut parts = body.split(',');
    let ok =
        |p: Option<&str>| p.is_some_and(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()));
    let first = parts.next();
    match (parts.next(), parts.next()) {
        (None, _) => ok(first),
        (Some(second), None) => ok(first) && ok(Some(second)),
        _ => false,
    }
}

fn checked_refusal(name: &str, args: &[&str]) -> Option<String> {
    let refuse = |what: &str| Some(format!("`{name} {what}`"));
    match name {
        "find" => {
            const RUNS_OR_WRITES: &[&str] = &[
                "-delete", "-exec", "-execdir", "-ok", "-okdir", "-fprint", "-fprint0", "-fprintf",
                "-fls",
            ];
            args.iter()
                .find(|a| RUNS_OR_WRITES.contains(a))
                .and_then(|a| refuse(a))
        }
        "sort" => args
            .iter()
            .take_while(|a| **a != "--")
            .find(|a| {
                short_has(a, 'o')
                    || a.starts_with("--output")
                    || a.starts_with("--compress-program")
            })
            .and_then(|a| refuse(a)),
        "uniq" => {
            let mut positional = 0;
            let mut i = 0;
            let mut opts_done = false;
            while let Some(a) = args.get(i) {
                if !opts_done && *a == "--" {
                    opts_done = true;
                } else if !opts_done
                    && matches!(
                        *a,
                        "-f" | "-s" | "-w" | "--skip-fields" | "--skip-chars" | "--check-chars"
                    )
                {
                    i += 1;
                } else if opts_done || !a.starts_with('-') || *a == "-" {
                    positional += 1;
                }
                i += 1;
            }
            (positional > 1).then(|| "`uniq` with an OUTPUT file".to_string())
        }
        "sed" => match args {
            ["-n", script, files @ ..]
                if is_print_range(script) && files.iter().all(|f| !f.starts_with('-')) =>
            {
                None
            }
            _ => Some("`sed` other than `sed -n N,Mp [file]`".to_string()),
        },
        "git" => git_refusal(args),
        "rg" => args
            .iter()
            .find(|a| a.starts_with("--pre") || a.starts_with("--hostname-bin"))
            .and_then(|a| refuse(a)),
        "ag" => args
            .iter()
            .find(|a| a.starts_with("--pager"))
            .and_then(|a| refuse(a)),
        // `-o FILE` writes the listing; `-R` writes 00Tree.html per directory.
        "tree" => args
            .iter()
            .find(|a| a.starts_with("-o") || a.starts_with("--output") || short_has(a, 'R'))
            .and_then(|a| refuse(a)),
        "file" => args
            .iter()
            .find(|a| short_has(a, 'C') || a.starts_with("--compile"))
            .and_then(|a| refuse(a)),
        "date" => args
            .iter()
            .find(|a| short_has(a, 's') || a.starts_with("--set"))
            .and_then(|a| refuse(a)),
        _ => Some(format!("`{name}`")),
    }
}

/// Git subcommands that only read (with the per-subcommand checks below).
const GIT_READ_SUBCOMMANDS: &[&str] = &[
    "log",
    "show",
    "diff",
    "status",
    "blame",
    "branch",
    "tag",
    "rev-parse",
    "ls-files",
    "grep",
    "shortlog",
    "describe",
    "remote",
];

fn git_refusal(args: &[&str]) -> Option<String> {
    // Global options: only these. `-c`, `--config-env` and `--exec-path` can
    // set helpers that run; anything unknown is refused with them.
    let mut i = 0;
    while let Some(a) = args.get(i) {
        match *a {
            "--no-pager" | "-P" | "--no-optional-locks" => i += 1,
            "-C" => i += 2,
            _ if a.starts_with('-') => return Some(format!("`git {a}` before the subcommand")),
            _ => break,
        }
    }
    let Some(sub) = args.get(i) else {
        return None; // `git` alone prints usage
    };
    if !GIT_READ_SUBCOMMANDS.contains(sub) {
        return Some(format!("`git {sub}`"));
    }
    let rest = &args[i + 1..];
    let refuse = |a: &str| Some(format!("`git {sub} {a}`"));
    // Writes a file, or runs a configured external diff / pager program.
    if let Some(a) = rest.iter().find(|a| {
        a.starts_with("--output") || **a == "--ext-diff" || a.starts_with("--open-files-in-pager")
    }) {
        return refuse(a);
    }
    match *sub {
        "grep" => rest
            .iter()
            .take_while(|a| **a != "--")
            .find(|a| a.starts_with("-O") || (short_has(a, 'O')))
            .and_then(|a| refuse(a)),
        "remote" => match rest {
            [] | ["-v"] | ["--verbose"] => None,
            _ => Some(format!("`git remote {}`", rest.join(" "))),
        },
        "branch" | "tag" => list_only_refusal(sub, rest),
        _ => None,
    }
}

/// `git branch` / `git tag` as a listing: only listing flags, and a
/// positional only as a `--list` pattern or a flag's commit value.
fn list_only_refusal(sub: &str, rest: &[&str]) -> Option<String> {
    const LIST_FLAGS: &[&str] = &[
        "-a",
        "-r",
        "-v",
        "-vv",
        "--all",
        "--remotes",
        "--verbose",
        "--show-current",
        "--column",
        "--no-column",
        "--color",
        "--no-color",
        "-i",
        "--ignore-case",
        "--omit-empty",
    ];
    const VALUE_FLAGS: &[&str] = &[
        "--contains",
        "--no-contains",
        "--merged",
        "--no-merged",
        "--points-at",
        "--sort",
        "--format",
    ];
    let list = rest.iter().any(|a| matches!(*a, "-l" | "--list"));
    let mut i = 0;
    while let Some(a) = rest.get(i) {
        let flag = a.split_once('=').map_or(*a, |(f, _)| f);
        if matches!(*a, "-l" | "--list") || LIST_FLAGS.contains(a) {
            i += 1;
        } else if VALUE_FLAGS.contains(&flag) {
            // `--sort=x` carries its value; `--contains HEAD` takes the next word
            // (`--merged` alone means HEAD, so a following flag is not its value).
            let takes_next =
                !a.contains('=') && rest.get(i + 1).is_some_and(|n| !n.starts_with('-'));
            i += if takes_next { 2 } else { 1 };
        } else if (a.starts_with("-n") && sub == "tag") || (!a.starts_with('-') && list) {
            // `git tag -n3` prints annotation lines; with `--list`, a
            // non-option word is a pattern.
            i += 1;
        } else {
            return Some(format!("`git {sub} {a}`"));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tool_wrappers::{read_guard_refusal, ReadGuardRefusal};

    /// #1202: programs the denylist did not know, so /read and /plan ran
    /// them. Pre-edit (HEAD before this module): 5 of 5 allowed.
    const MUST_REFUSE: &[&str] = &[
        "python3 -c \"open('x','w').write('y')\"",
        "node -e \"require('fs').writeFileSync('x','')\"",
        "cargo build",
        "npm install",
        "patch -p1 < d",
    ];

    /// Argv shapes of listed programs that write or run something.
    const MUST_REFUSE_ARGV: &[&str] = &[
        "cat f > out",
        "find . -delete",
        "find . -name x -exec rm {} \\;",
        "find . -execdir sh -c x \\;",
        "find . -ok rm {} \\;",
        "find . -fprint out",
        "find . -fls out",
        "sort -o out f",
        "sort -ro out f",
        "sort --output=out f",
        "sort --compress-program=evil f",
        "uniq in out",
        "sed -i s/a/b/ f",
        "sed s/a/b/ f",
        "sed -n 1,5w out f",
        "sed -n 'e rm x' f",
        "git commit -m x",
        "git push",
        "git -c core.pager=evil log",
        "git --exec-path=/tmp log",
        "git config user.name x",
        "git branch -D main",
        "git branch -m new",
        "git branch newname",
        "git tag v9",
        "git tag -d v1",
        "git remote add x y",
        "git diff --output=out",
        "git diff --ext-diff",
        "git grep -O foo",
        "git lg",
        "rg --pre ./evil foo",
        "rg --pre=evil foo",
        "tree -o out",
        "tree -R -H .",
        "file -C -m magic",
        "date -s 2020-01-01",
        "xargs rm < list",
        "ls | xargs grep foo",
        "nohup ls",
        "time -o out ls",
        "GIT_EXTERNAL_DIFF=./evil git diff",
        "LD_PRELOAD=./x.so cat f",
        "./cat f",
        "awk '{print > \"out\"}' f",
        "perl -e 1",
        "ruby -e 1",
        "make",
        "bash script.sh",
        "bash -c 'cargo build'",
        "cat f | python3 -c 'import sys'",
        "echo $(npm install)",
        "find . $FLAGS",
    ];

    /// Reads that must still pass (the task's table, plus mixed shapes).
    const MUST_PASS: &[&str] = &[
        "cat f",
        "head -n 5 f",
        "tail f",
        "ls -la",
        "rg foo src/",
        "grep -rn foo .",
        "wc -l f",
        "find . -name '*.rs'",
        "git log --oneline -5",
        "git diff",
        "git status",
        "git show HEAD",
        "cat f | sort | uniq -c",
        "sed -n 1,20p f",
        "sed -n '5p' f",
        "echo hi",
        "pwd",
        "tree",
        "file x",
        "stat x",
        "diff a b",
        "jq . f.json",
        "ls 2>/dev/null",
        "cat f 2>&1 | head",
        "git --no-pager log -p",
        "git -C sub status",
        "git branch -a",
        "git branch --show-current",
        "git branch --contains HEAD",
        "git tag",
        "git tag -l 'v1*'",
        "git remote -v",
        "git rev-parse HEAD",
        "git ls-files",
        "git grep -n foo",
        "git blame src/main.rs",
        "LC_ALL=C sort f",
        "sort -u f",
        "uniq -c f",
        "/usr/bin/cat f",
        "cd src && ls",
        "date +%s",
        "env",
        "bash -lc 'ls -la'",
        "bash -o pipefail -c 'cat f | wc -l'",
        "for f in *.rs; do wc -l \"$f\"; done",
        "grep -rn \"$(pwd)\" .",
    ];

    fn refuses(cmd: &str) -> bool {
        read_guard_refusal(cmd).is_some()
    }

    #[test]
    fn programs_the_denylist_did_not_know_are_refused() {
        let allowed: Vec<&str> = MUST_REFUSE
            .iter()
            .chain(MUST_REFUSE_ARGV)
            .copied()
            .filter(|c| !refuses(c))
            .collect();
        assert!(allowed.is_empty(), "/read would run these: {allowed:?}");
    }

    #[test]
    fn listed_reads_still_pass() {
        let refused: Vec<(&str, Option<ReadGuardRefusal>)> = MUST_PASS
            .iter()
            .copied()
            .map(|c| (c, read_guard_refusal(c)))
            .filter(|(_, r)| r.is_some())
            .collect();
        assert!(
            refused.is_empty(),
            "/read would refuse these reads: {refused:?}"
        );
    }

    /// The five rows reach the allowlist (not the denylist), and the refusal
    /// names the program.
    #[test]
    fn the_refusal_names_the_program() {
        for (cmd, prog) in [
            (MUST_REFUSE[0], "python3"),
            (MUST_REFUSE[1], "node"),
            (MUST_REFUSE[2], "cargo"),
            (MUST_REFUSE[3], "npm"),
            (MUST_REFUSE[4], "patch"),
        ] {
            match read_guard_refusal(cmd) {
                Some(ReadGuardRefusal::NotShownReadOnly(why)) => {
                    assert!(why.contains(&format!("`{prog}")), "{cmd}: {why}")
                }
                other => panic!("{cmd}: {other:?}"),
            }
        }
    }

    #[test]
    fn words_are_unquoted_and_redirections_dropped() {
        let w = split_words("grep -n \"a b\" 'c d' 2>/dev/null e\\ f < in").unwrap();
        let t: Vec<&str> = w.iter().map(|w| w.text.as_str()).collect();
        assert_eq!(t, ["grep", "-n", "a b", "c d", "e f"]);
        assert!(split_words("echo 'open").is_none());
        let w = split_words("ls $(pwd) \"$X\" '$Y'").unwrap();
        let d: Vec<bool> = w.iter().map(|w| w.dynamic).collect();
        assert_eq!(d, [false, true, true, false]);
    }

    #[test]
    fn sed_print_range_shape() {
        for ok in ["1p", "12p", "1,20p"] {
            assert!(is_print_range(ok), "{ok}");
        }
        for bad in ["p", ",p", "1,p", "1,2,3p", "1,5w", "$p", "1d"] {
            assert!(!is_print_range(bad), "{bad}");
        }
    }
}
