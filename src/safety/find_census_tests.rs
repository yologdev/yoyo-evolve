//! #1202 step 3, thirteenth slice (Day 296): the census for `find_reason`
//! (src/safety/argv_checks.rs), kept beside argv_checks_tests.rs because
//! that file is at the module size cap.

/// #1202 step 3, thirteenth slice (Day 296): destructive `find` read off the
/// argv (`find_reason`) instead of the text check `check_find_destruction`,
/// which looked for the bytes `-delete` or `-exec rm` anywhere after a `find`.
/// Columns: command, HEAD's verdict before the port, and the code for the
/// reason now (`d` = `-delete`, `x ACTION PROG` = an exec action running a
/// destroyer, empty = passes).
const FIND_CENSUS: &[(&str, &str, &str)] = &[
    ("find / -delete", "ask", "d"),
    ("find . -name '*.log' -delete", "ask", "d"),
    ("find /home -delete", "ask", "d"),
    ("find / -exec rm -rf {} \\;", "ask", "x -exec rm"),
    ("find / -exec rm {} +", "ask", "x -exec rm"),
    ("find /home -exec shred {} \\;", "ask", "x -exec shred"),
    (
        "find . -exec truncate -s 0 {} \\;",
        "ask",
        "x -exec truncate",
    ),
    (
        "find /dev -name 'sd*' -exec wipefs -a {} \\;",
        "ask",
        "x -exec wipefs",
    ),
    // ask -> ask; the reason now names rmdir (it named rm, a prefix match).
    (
        "find . -type d -empty -exec rmdir {} +",
        "ask",
        "x -exec rmdir",
    ),
    ("find . -execdir rm {} \\;", "pass", "x -execdir rm"),
    ("find . -ok rm {} \\;", "pass", "x -ok rm"),
    ("find . -okdir rm {} \\;", "pass", "x -okdir rm"),
    ("find . -exec /bin/rm {} +", "pass", "x -exec rm"),
    ("find . -exec sudo rm -f {} +", "pass", "x -exec rm"),
    ("find . -exec  rm {} +", "pass", "x -exec rm"),
    ("find . -exec \\rm {} +", "pass", "x -exec rm"),
    ("find . -exec 'rm' {} +", "pass", "x -exec rm"),
    ("find . -exec unlink {} \\;", "pass", "x -exec unlink"),
    (
        "find . -name '*.tmp' -exec sh -c 'rm \"$1\"' _ {} \\;",
        "pass",
        "x -exec rm",
    ),
    (
        "find . -exec bash -c 'shred -u \"$0\"' {} \\;",
        "pass",
        "x -exec shred",
    ),
    ("find . -print0 -delete", "ask", "d"),
    ("find . -del\"\"ete", "pass", "d"),
    ("find . \"-delete\"", "ask", "d"),
    ("\"find\" . -delete", "ask", "d"),
    ("fi''nd . -delete", "pass", "d"),
    ("/usr/bin/find . -delete", "ask", "d"),
    ("\\find . -delete", "ask", "d"),
    // Kept asking: names are compared lowercased, as the text check did
    // (a case-insensitive filesystem runs `FIND` as find).
    ("FIND / -DELETE", "ask", "d"),
    // Brace and escape spellings: HEAD's text check read them on the tree
    // pass's re-spelling (#1205); the argv families now read it too.
    ("find . -{delete,print}", "ask", "d"),
    ("find . -{d..d}elete", "ask", "d"),
    ("find . -exec {rm,-f} {} +", "ask", "x -exec rm"),
    // A known leak, left as HEAD had it: a brace list spelling the whole
    // command (program name included) is not re-spelt by the tree pass, so
    // no check reads it (`{rm,-rf,/}` passes the same way; noted on #1202).
    ("{find,.,-delete}", "pass", ""),
    ("echo $(find . -delete)", "ask", "d"),
    ("(find . -delete)", "ask", "d"),
    ("echo `find . -delete`", "ask", "d"),
    ("x=$(find /tmp -name x -delete)", "ask", "d"),
    ("sudo find / -delete", "ask", "d"),
    ("env -i find . -delete", "ask", "d"),
    ("command find . -delete", "ask", "d"),
    ("nice -n 5 find . -delete", "ask", "d"),
    ("timeout 60 find / -exec rm {} +", "ask", "x -exec rm"),
    ("bash -c 'find . -delete'", "ask", "d"),
    ("sh -c \"find . -exec rm {} +\"", "ask", "x -exec rm"),
    ("eval find . -delete", "ask", "d"),
    ("sh <<EOF\nfind . -delete\nEOF", "ask", "d"),
    ("echo find . -delete | sh", "ask", "d"),
    ("cd build && find . -name '*.o' -delete", "ask", "d"),
    ("make clean; find . -name '*.pyc' -delete", "ask", "d"),
    ("true || find . -delete", "ask", "d"),
    ("find . -name x | head; find . -delete", "ask", "d"),
    ("if true; then find . -delete; fi", "ask", "d"),
    ("find . -name x | xargs echo; find . -delete", "ask", "d"),
    ("echo \"find . -delete\"", "pass", ""),
    ("git commit -m \"find . -delete stale\"", "pass", ""),
    // pass -> ask, a new false alarm: a quoted argument with a space is
    // judged as a command line (`command_line_argument`, the rm slice's cost).
    ("grep 'find . -delete' notes.md", "pass", "d"),
    // ask -> pass, four false alarms: `--delete` belongs to git, `-delete`
    // inside a -name pattern, `--delete` to cargo, `rmate` is an editor.
    (
        "find . -name '*.pyc' | head; git push origin --delete old",
        "ask",
        "",
    ),
    ("find . -name '*-delete*'", "ask", ""),
    ("find . -name '*.rs' -print", "pass", ""),
    ("find . -name x -exec grep rm {} \\;", "pass", ""),
    ("find . -name x -exec ls -l {} +", "pass", ""),
    ("grep -rn find src; cargo run -- --delete", "ask", ""),
    ("find . -type f | xargs wc -l", "pass", ""),
    ("find . -exec rmate {} \\;", "ask", ""),
    ("find . -name x -fprint out.txt", "pass", ""),
    ("find / -exec sh -c 'echo {}' \\;", "pass", ""),
    ("find . -exec $CMD {} \\;", "pass", ""),
    ("find . -newer x -exec cat {} +", "pass", ""),
];

/// The reason a `FIND_CENSUS` code stands for.
fn find_census_want(code: &str) -> String {
    match code.split_once(' ') {
        Some(("x", action)) => {
            format!("Destructive find: 'find {action}' can destroy files recursively")
        }
        _ if code == "d" => {
            "Destructive find: 'find -delete' recursively deletes matching files".to_string()
        }
        _ => code.to_string(),
    }
}

#[test]
fn find_census_has_the_recorded_verdicts() {
    let mut wrong = Vec::new();
    for (cmd, before, code) in FIND_CENSUS {
        let want = find_census_want(code);
        let got = crate::safety::analyze_bash_command(cmd).unwrap_or_default();
        if got != want {
            wrong.push(format!(
                "{cmd:?} (was {before}): want {want:?}, got {got:?}"
            ));
        }
    }
    let count = |b: &str, ask: bool| {
        FIND_CENSUS
            .iter()
            .filter(|(_, x, w)| *x == b && w.is_empty() != ask)
            .count()
    };
    // (rows, pass -> ask, ask -> pass): 13 of the 14 pass -> ask rows are
    // leaks HEAD let through, the 14th is the marked grep row; the 4
    // ask -> pass rows are false alarms.
    let flips = (FIND_CENSUS.len(), count("pass", true), count("ask", false));
    assert_eq!(flips, (67, 14, 4));
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// The tree pass's re-spelling (#1205) now reaches every argv family, not
/// only find. Each of these passed with that wiring removed (control run
/// Day 296, one atomic remove-run-restore): the git, chmod and tee slices
/// read the raw words, where `--{force,quiet}` is not `--force`.
#[test]
fn argv_families_read_the_respelt_argv() {
    for cmd in [
        "git push origin --{force,quiet}",
        "git reset --{hard,quiet}",
        "chmod -{R,v} 777 /etc",
        "tee /etc/{hosts,x}",
    ] {
        assert!(
            crate::safety::analyze_bash_command(cmd).is_some(),
            "{cmd:?} must ask"
        );
    }
}
