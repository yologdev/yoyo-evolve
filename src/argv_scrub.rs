//! #1420: hide the prompt from yoyo's own command line.
//!
//! `yoyo -p "fix server.py and restart it"` used to put the prompt in
//! yoyo's argv, where every command-line scan reads it: `pkill -f server.py`
//! (which excludes only itself, not its ancestors), `pgrep -f`, `ps`, a
//! `/proc/*/cmdline` loop. A model that restarts the server that way killed
//! yoyo with SIGKILL, exit 137 and no word (@yuanhao's specimen on #1420).
//!
//! On Linux, `/proc/PID/cmdline` is read live from the process's own argv
//! memory (`arg_start..arg_end`, fields 48 and 49 of `/proc/self/stat`), so
//! overwriting the prompt's bytes there, in place and at the same length,
//! makes every such scan stop seeing it. This runs once, in `main`, after
//! `parse_args` has copied the prompt into `Config`: glibc's
//! `std::env::args()` reads the original argv pointers on every call, so a
//! later reader sees the scrubbed text (the only later reader,
//! `agent_defs::shell_trust_sources`, looks at flags, never values).
//!
//! What is hidden: the value after `-p`/`--prompt`, bare positional prompt
//! words, words after `--`, and the values of `--system` and
//! `--append-system-prompt` (prompt text too). Flags, `argv[0]` and every
//! other value stay readable. Elsewhere (macOS, the BSDs) nothing is
//! changed; see `docs/architecture/src/argv_scrub.rs.md` for the gaps.

/// Value flags whose value is prompt text, and so is hidden. A subset of
/// `cli::FLAGS_NEEDING_VALUES` (pinned by a test).
pub(crate) const HIDDEN_VALUE_FLAGS: &[&str] =
    &["-p", "--prompt", "--system", "--append-system-prompt"];

/// What a hidden argument reads as afterwards, when it is long enough.
const HIDDEN_LABEL: &[u8] = b"[hidden]";

/// Indices in `args` whose text is prompt text: the same walk as
/// `cli::collect_positional_args` and `cli_config::option_split`, so the
/// words hidden are the words `prompt_text` joined (pinned by a test).
pub(crate) fn hidden_arg_indices(args: &[String]) -> Vec<usize> {
    let (opt_end, operand_start) = crate::cli_config::option_split(args);
    let opt_end = opt_end.min(args.len());
    let mut hide = Vec::new();
    let mut i = 1;
    while i < opt_end {
        let a = args[i].as_str();
        if crate::cli::FLAGS_NEEDING_VALUES.contains(&a) {
            if HIDDEN_VALUE_FLAGS.contains(&a) && i + 1 < opt_end {
                hide.push(i + 1);
            }
            i += 2;
            continue;
        }
        let subcommand = i == 1 && crate::cli::KNOWN_SUBCOMMANDS.contains(&a);
        if !a.starts_with('-') && !subcommand {
            hide.push(i);
        }
        i += 1;
    }
    hide.extend(operand_start.min(args.len())..args.len());
    hide
}

/// Exactly `original.len()` bytes, with no NUL (a NUL would split the
/// argument and change what `ps` counts) and never empty when the original
/// was not: `[hidden]` padded with `*`, or only `*` when shorter.
pub(crate) fn replacement(original: &[u8]) -> Vec<u8> {
    let len = original.len();
    if len >= HIDDEN_LABEL.len() {
        let mut out = HIDDEN_LABEL.to_vec();
        out.resize(len, b'*');
        out
    } else {
        vec![b'*'; len]
    }
}

/// Byte ranges `(offset, len)` in `cmdline` (the NUL-separated bytes of
/// `/proc/self/cmdline`) of the arguments at `hide`. Refuses, rather than
/// guessing, unless `cmdline` holds exactly `args`, one by one.
pub(crate) fn scrub_plan(
    cmdline: &[u8],
    args: &[String],
    hide: &[usize],
) -> Result<Vec<(usize, usize)>, String> {
    let body = cmdline.strip_suffix(b"\0").unwrap_or(cmdline);
    let pieces: Vec<&[u8]> = body.split(|b| *b == 0).collect();
    if pieces.len() != args.len() || pieces.iter().zip(args).any(|(p, a)| *p != a.as_bytes()) {
        return Err(format!(
            "the process's command line does not match its {} arguments",
            args.len()
        ));
    }
    let mut offset = 0;
    let mut ranges = Vec::new();
    for (k, piece) in pieces.iter().enumerate() {
        if hide.contains(&k) && !piece.is_empty() {
            ranges.push((offset, piece.len()));
        }
        offset += piece.len() + 1;
    }
    Ok(ranges)
}

/// `arg_start` and `arg_end` from the text of `/proc/self/stat`: fields 48
/// and 49 (1-based), counted after the last `)` because field 2 (`comm`)
/// may hold spaces and parentheses.
pub(crate) fn arg_bounds(stat: &str) -> Option<(usize, usize)> {
    let rest = &stat[stat.rfind(')')? + 1..];
    let fields: Vec<&str> = rest.split_whitespace().collect();
    // `rest` starts at field 3, so field N is index N - 3.
    let start = fields.get(48 - 3)?.parse().ok()?;
    let end = fields.get(49 - 3)?.parse().ok()?;
    (start < end).then_some((start, end))
}

/// Hide the prompt arguments of `args` (yoyo's own argv, as parsed) from the
/// process's command line. `Ok(n)` is the number of arguments overwritten;
/// on any doubt nothing is written and the reason comes back.
#[cfg(target_os = "linux")]
pub(crate) fn hide_prompt_args(args: &[String]) -> Result<usize, String> {
    let hide = hidden_arg_indices(args);
    if hide.is_empty() {
        return Ok(0);
    }
    let stat = std::fs::read_to_string("/proc/self/stat")
        .map_err(|e| format!("cannot read /proc/self/stat: {e}"))?;
    let (start, end) =
        arg_bounds(&stat).ok_or("cannot find arg_start/arg_end in /proc/self/stat")?;
    let cmdline = std::fs::read("/proc/self/cmdline")
        .map_err(|e| format!("cannot read /proc/self/cmdline: {e}"))?;
    if cmdline.len() != end - start {
        return Err(format!(
            "/proc/self/cmdline is {} bytes but arg_start..arg_end spans {}",
            cmdline.len(),
            end - start
        ));
    }
    let ranges = scrub_plan(&cmdline, args, &hide)?;
    let base = start as *mut u8;
    // SAFETY: `arg_start..arg_end` is this process's own argv block, mapped
    // and writable for its whole life (the kernel reads cmdline from it).
    // Its length was checked against what the kernel returned, and the bytes
    // are compared before any write, so a wrong address is refused.
    let live = unsafe { std::slice::from_raw_parts(base as *const u8, cmdline.len()) };
    if live != cmdline.as_slice() {
        return Err("the argv memory does not hold /proc/self/cmdline".to_string());
    }
    for &(offset, len) in &ranges {
        let new = replacement(&cmdline[offset..offset + len]);
        // SAFETY: inside the block checked above; same length, no NUL, so
        // every argument boundary stays where it was.
        unsafe { std::ptr::copy_nonoverlapping(new.as_ptr(), base.add(offset), len) };
    }
    Ok(ranges.len())
}

/// Not Linux: argv is left as it was (documented gap).
#[cfg(not(target_os = "linux"))]
pub(crate) fn hide_prompt_args(_args: &[String]) -> Result<usize, String> {
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn argv(words: &[&str]) -> Vec<String> {
        words.iter().map(|w| w.to_string()).collect()
    }

    fn hidden(words: &[&str]) -> Vec<String> {
        let args = argv(words);
        hidden_arg_indices(&args)
            .into_iter()
            .map(|i| args[i].clone())
            .collect()
    }

    #[test]
    fn hides_the_value_after_p_and_prompt_and_nothing_else() {
        assert_eq!(hidden(&["yoyo", "-p", "fix server.py"]), ["fix server.py"]);
        assert_eq!(
            hidden(&["yoyo", "--model", "server.py", "--prompt", "server.py"]),
            ["server.py"],
            "the same text as another flag's value stays visible there"
        );
        assert_eq!(
            hidden(&["yoyo", "--yes", "-p", "héllo ✓ wörld"]),
            ["héllo ✓ wörld"]
        );
        assert!(hidden(&["yoyo", "--model", "m", "--yes"]).is_empty());
        assert!(hidden(&["yoyo"]).is_empty(), "piped stdin: nothing on argv");
    }

    #[test]
    fn hides_bare_words_operands_and_system_prompt_values() {
        assert_eq!(hidden(&["yoyo", "fix", "server.py"]), ["fix", "server.py"]);
        assert_eq!(hidden(&["yoyo", "-p", "--", "a", "-b"]), ["a", "-b"]);
        assert_eq!(hidden(&["yoyo", "-p", "x", "--", "y"]), ["x", "y"]);
        assert_eq!(
            hidden(&[
                "yoyo",
                "--system",
                "be terse",
                "--append-system-prompt",
                "and kind"
            ]),
            ["be terse", "and kind"]
        );
        assert!(
            hidden(&["yoyo", "doctor"]).is_empty(),
            "a subcommand is not a prompt"
        );
    }

    /// The words hidden are exactly the words the parser joins into the
    /// prompt, so a prompt shape the parser learns later cannot stay visible
    /// without this test going red.
    #[test]
    fn hidden_words_are_the_parsers_prompt() {
        let shapes: &[&[&str]] = &[
            &["yoyo", "-p", "fix server.py"],
            &["yoyo", "--prompt", "x"],
            &["yoyo", "--model", "m", "fix", "server.py"],
            &["yoyo", "-p", "x", "--", "y", "z"],
            &["yoyo", "-p", "--", "--help", "me"],
            &["yoyo", "--", "--help"],
            &["yoyo", "--yes", "--max-turns", "3", "do", "it"],
        ];
        for shape in shapes {
            let args = argv(shape);
            let p = crate::dispatch_sub::flag_value(
                crate::cli_config::option_args(&args),
                &["--prompt", "-p"],
            );
            let want = crate::cli_config::prompt_text(&args, p).unwrap();
            let got: Vec<String> = hidden_arg_indices(&args)
                .into_iter()
                .map(|i| args[i].clone())
                .collect();
            assert_eq!(got.join(" "), want, "{shape:?}");
        }
    }

    #[test]
    fn hidden_value_flags_all_take_values() {
        for f in HIDDEN_VALUE_FLAGS {
            assert!(crate::cli::FLAGS_NEEDING_VALUES.contains(f), "{f}");
        }
    }

    #[test]
    fn replacement_keeps_length_has_no_nul_and_hides_the_text() {
        for original in ["", "a", "server.py", "fix server.py and restart it", "✓✓✓"] {
            let r = replacement(original.as_bytes());
            assert_eq!(r.len(), original.len(), "{original:?}");
            assert!(!r.contains(&0), "{original:?}");
            if original.len() > 1 {
                let r = String::from_utf8(r).unwrap();
                assert!(!r.contains(original), "{original:?} -> {r:?}");
                assert!(!r.contains("server"), "{r:?}");
            }
        }
        assert_eq!(replacement(b"fix server.py"), b"[hidden]*****");
        assert_eq!(replacement(b"abc"), b"***");
    }

    #[test]
    fn plan_finds_byte_ranges_and_refuses_a_mismatch() {
        let args = argv(&["yoyo", "-p", "fix ✓", "--yes"]);
        let cmdline = b"yoyo\0-p\0fix \xe2\x9c\x93\0--yes\0";
        let plan = scrub_plan(cmdline, &args, &[2]).unwrap();
        assert_eq!(plan, [(8, 7)]);
        assert_eq!(&cmdline[8..15], "fix ✓".as_bytes());
        // `-p ""`: nothing to overwrite.
        let args = argv(&["yoyo", "-p", ""]);
        assert!(scrub_plan(b"yoyo\0-p\0\0", &args, &[2]).unwrap().is_empty());
        // A cmdline that is not these args is refused, never guessed at.
        let args = argv(&["yoyo", "-p", "x"]);
        assert!(scrub_plan(b"yoyo\0-p\0y\0", &args, &[2]).is_err());
        assert!(scrub_plan(b"yoyo\0-p\0", &args, &[2]).is_err());
    }

    #[test]
    fn arg_bounds_counts_fields_after_the_last_paren() {
        // Field 2 holds spaces and a `)`; fields 48/49 are 1000 and 1050.
        let mut fields: Vec<String> = (3..=52).map(|n| n.to_string()).collect();
        fields[48 - 3] = "1000".into();
        fields[49 - 3] = "1050".into();
        let stat = format!("42 (a b) c) {}", fields.join(" "));
        assert_eq!(arg_bounds(&stat), Some((1000, 1050)));
        assert_eq!(arg_bounds("42 (x) R 1"), None);
        assert_eq!(arg_bounds("no paren"), None);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn own_stat_bounds_span_own_cmdline() {
        let stat = std::fs::read_to_string("/proc/self/stat").unwrap();
        let (start, end) = arg_bounds(&stat).unwrap();
        let cmdline = std::fs::read("/proc/self/cmdline").unwrap();
        assert_eq!(cmdline.len(), end - start);
    }
}
