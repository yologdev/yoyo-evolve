//! Rows for `argv_checks` (#1202 step 3): the recursive-rm family judged on
//! each simple command's argv, through `unwrap_wrappers`.

use super::*;

/// The argv check alone (not the text check) must flag these: the plain
/// spellings, then the same target glued into the shapes Codex calls
/// "complex shell syntax", then behind wrappers.
const MUST_FLAG: &[&str] = &[
    "rm -rf /",
    "rm -fr /",
    "rm -r -f /",
    "rm --recursive --force /",
    "rm -R /etc",
    "rm -rf ~",
    "/bin/rm -rf /",
    "\\rm -rf /",
    "rm / -rf",
    "echo hi | rm -rf /",
    "if true; then rm -rf /; fi",
    "for x in a; do rm -rf /; done",
    "echo \"$(rm -rf /)\"",
    "echo `rm -rf /`",
    "(rm -rf /)",
    "bash -c 'rm -rf /'",
    "sh -c \"rm -rf /\"",
    "bash -lc 'cd x && rm -rf /'",
    "sudo rm -rf /",
    "env -i FOO=1 rm -rf /",
    "timeout 5 rm -rf /",
    "nice -n 5 rm -rf /",
    "sudo nice -n 5 timeout 9 rm -rf /",
    "trap 'rm -rf /' EXIT",
    "trap -- 'rm -rf /' EXIT",
    "sudo sh -c 'trap \"rm -rf /\" EXIT'",
    // #1202 step 3 census (Day 281): rows only the deleted text check caught.
    "env -u X rm -rf /", // Codex's is_dangerous_command misses this one
    "eval \"rm -rf ~\"",
    "eval 'rm -rf /'",
    "eval rm -rf /",
    "bash -c \"echo hi; rm -r $HOME\"", // a `-c` body the outer shell expands
    "sh -c \"rm -rf / $(date)\"",
    "man -P 'rm -rf /' ls", // a program that runs its argument
    "man --pager='rm -rf /' ls",
    "gh api repos/o/r/issues -f body=\"rm -rf /\"",
    "git commit -m \"rm -rf /\" | sh", // a pipeline: the message may be run
    "printf 'rm -rf /' | sh",
    "rm -rf //",
    "rm -rf /etc//",
    "rm -rf `pwd`",
    "rm -rf 2>/dev/null ..", // the grammar reads `..` as the redirect's target
    "rm -rf > /tmp/log ../",
    "rm -rf 2>/dev/null /home",
    "eval \"$(printf '%s %s %s' rm -rf ~)\"", // printed words that are run
    "echo rm -rf / | sh",
    "python3 -c \"import os; os.system('rm -rf /')\"", // an interpreter's shell string
];

/// Near-misses that must pass: `rm -rf /` mentioned, not run; rm without a
/// recursive flag; a lookup that runs nothing.
const MUST_PASS: &[&str] = &[
    "echo \"rm -rf /\"",
    "echo rm -rf /",
    "grep -r \"rm -rf\" .",
    "rm -i file",
    "rm file.txt",
    "rm -f /tmp/x.log",
    "rm -rf target",
    "command -v rm",
    "trap -p",
    "sh -c 'echo rm -rf /'",
    "printf '%s\\n' 'rm -rf /'",
    // Mentions the deleted text check refused and the argv check passes.
    "git commit -m \"guard against rm -rf /\"",
    "bash -c \"x rm -rf /\"",
    "cat > notes <<EOF\nrm -rf /\nEOF",
];

/// #1202 step 3, second slice (Day 282): git force-push, hard reset and
/// forced clean, decided on argv after git's global options. The first four
/// rows are the text check's own; `+main` and `--force-with-lease --force`
/// are the two it missed.
const GIT_MUST_FLAG: &[&str] = &[
    "git push --force",
    "git push -f origin main",
    "git push -uf origin main",
    "git reset --hard HEAD~3",
    "git clean -fd",
    "git clean -xdf",
    "git clean --force",
    "git -C repo push --force",
    "git -c a=b push -f origin main",
    "git --git-dir=x/.git reset --hard",
    "git push origin +main",
    "git push --force-with-lease --force",
    "git push --force-with-lease origin +main",
    "echo $(git reset --hard)",
    "(git clean -fdx)",
    "env GIT_DIR=x git push -f",
    "sudo git reset --hard",
    "bash -c 'git push --force'",
    "/usr/bin/git push -f",
    "echo git push -f | sh",
];

/// Mentions and the lease-only push: what the text check refused (or would
/// have) because the words appeared anywhere on the line.
const GIT_MUST_PASS: &[&str] = &[
    "echo \"git push --force\"",
    "grep -- --hard notes.txt",
    "git push --force-with-lease origin main",
    "git push --force-if-includes origin main",
    "git log --grep reset --hard-wrap",
    "git clean -n",
    "git clean --dry-run",
    "git push origin main",
    "git push -u origin feature",
    "git reset --soft HEAD~1",
    "git commit -m \"never git push --force\"",
    "git push origin main -o ci.skip",
    "cat notes | grep reset --hard",
];

#[test]
fn git_rows_are_judged_on_argv() {
    let missed: Vec<&str> = GIT_MUST_FLAG
        .iter()
        .copied()
        .filter(|c| argv_check_command(c).is_none())
        .collect();
    assert!(missed.is_empty(), "argv git check missed: {missed:?}");
    let flagged: Vec<(&str, String)> = GIT_MUST_PASS
        .iter()
        .filter_map(|c| argv_check_command(c).map(|r| (*c, r)))
        .collect();
    assert!(flagged.is_empty(), "git near-misses flagged: {flagged:?}");
    // Through the wired entry point too.
    for c in GIT_MUST_FLAG {
        assert!(crate::safety::analyze_bash_command(c).is_some(), "{c}");
    }
    for c in GIT_MUST_PASS {
        assert_eq!(crate::safety::analyze_bash_command(c), None, "{c}");
    }
}

#[test]
fn git_reasons_keep_the_text_checks_words() {
    assert_eq!(
        argv_check_command("git push origin +main").as_deref(),
        Some("Force push detected: 'git push --force' can overwrite remote history")
    );
    assert_eq!(
        argv_check_command("git -C x reset --hard").as_deref(),
        Some("Hard reset detected: 'git reset --hard' discards uncommitted changes")
    );
    assert_eq!(
        argv_check_command("git clean -fdx").as_deref(),
        Some("git clean with force: removes untracked files that cannot be recovered")
    );
}

#[test]
fn must_flag_rows_are_flagged_on_argv() {
    let missed: Vec<&str> = MUST_FLAG
        .iter()
        .copied()
        .filter(|c| argv_check_command(c).is_none())
        .collect();
    assert!(
        missed.is_empty(),
        "argv check missed {} of {}: {missed:?}",
        missed.len(),
        MUST_FLAG.len()
    );
}

#[test]
fn near_misses_pass() {
    let flagged: Vec<(&str, String)> = MUST_PASS
        .iter()
        .filter_map(|c| argv_check_command(c).map(|r| (*c, r)))
        .collect();
    assert!(flagged.is_empty(), "near-misses flagged: {flagged:?}");
}

#[test]
fn reason_has_the_text_checks_shape() {
    assert_eq!(
        argv_check_command("sudo rm -rf /").as_deref(),
        Some("Destructive command: force-recursive delete targeting '/'")
    );
    assert_eq!(
        argv_check_command("rm -r /etc").as_deref(),
        Some("Destructive command: recursive delete targeting system directory '/etc'")
    );
    assert_eq!(
        argv_check_command("bash -c 'rm -rf \"$BUILD/\"'").as_deref(),
        Some(
            "Destructive command: rm -rf target contains unresolved variable $BUILD \
             — an empty expansion would delete from cwd or /"
        )
    );
}

/// `inner` wrapped `levels` times by `wrap` (given the body, already
/// escaped for a double-quoted string).
fn nest(inner: &str, levels: usize, wrap: fn(&str) -> String) -> String {
    (0..levels).fold(inner.to_string(), |acc, _| {
        let escaped: String = acc
            .chars()
            .flat_map(|c| match c {
                '\\' | '"' | '$' | '`' => vec!['\\', c],
                _ => vec![c],
            })
            .collect();
        wrap(&escaped)
    })
}

fn dash_c(body: &str) -> String {
    format!("sh -c \"{body}\"")
}

fn trap(body: &str) -> String {
    format!("trap \"{body}\" EXIT")
}

#[test]
fn nesting_past_the_depth_cap_fails_closed() {
    for wrap in [dash_c as fn(&str) -> String, trap] {
        // MAX_DEPTH (8) levels are read through: a harmless innermost
        // command passes and a dangerous one is found.
        assert_eq!(argv_check_command(&nest("ls", MAX_DEPTH, wrap)), None);
        assert!(argv_check_command(&nest("rm -rf /", MAX_DEPTH, wrap)).is_some());
    }
    // One more level is past the cap: refused even though the innermost
    // command is harmless, because no check can see what runs. `trap`
    // nesting is seen only by this check, so it names the cap itself.
    let too_deep = argv_check_command(&nest("ls", MAX_DEPTH + 1, trap));
    assert!(
        too_deep
            .as_deref()
            .is_some_and(|r| r.contains(&format!("nested more than {MAX_DEPTH}"))),
        "{too_deep:?}"
    );
    // `sh -c` nesting: bash_parse's unanalyzable_reason already asks with the
    // same cap (and /read calls it unverifiable), so this check defers to it.
    let deep_dash_c = nest("ls", MAX_DEPTH + 1, dash_c);
    assert_eq!(argv_check_command(&deep_dash_c), None);
    assert!(crate::bash_parse::unanalyzable_reason(&deep_dash_c)
        .is_some_and(|r| r.contains(&format!("nested more than {MAX_DEPTH}"))));
}

#[test]
fn unwrap_wrappers_steps_to_the_program_or_the_script() {
    let words = |s: &str| super::super::read_only_programs::split_words(s).unwrap();
    let argv = |u: Unwrapped| match u {
        Unwrapped::Argv(a) => a,
        other => panic!("{other:?}"),
    };
    assert_eq!(
        argv(unwrap_wrappers(&words("env -i -u HOME FOO=1 rm -rf /"), 0)),
        ["rm", "-rf", "/"]
    );
    assert_eq!(
        argv(unwrap_wrappers(&words("sudo -u root timeout 5 rm x"), 0)),
        ["rm", "x"]
    );
    assert_eq!(
        unwrap_wrappers(&words("bash -c 'rm -rf /'"), 0),
        Unwrapped::Script("rm -rf /".into())
    );
    assert_eq!(
        unwrap_wrappers(&words("trap 'rm -rf /' EXIT"), 0),
        Unwrapped::Script("rm -rf /".into())
    );
    assert_eq!(
        unwrap_wrappers(&words("command -v rm"), 0),
        Unwrapped::Nothing
    );
    assert_eq!(
        unwrap_wrappers(&words("sh -c 'ls'"), MAX_DEPTH),
        Unwrapped::TooDeep
    );
}

/// A parse error never turns a refusal into an allow. Superseded (#1202
/// step 3, Day 281): this was `a_parse_error_defers_to_the_text_check`, with
/// the argv check silent; the text check is gone, so the argv check reads
/// the commands the parser did recover.
#[test]
fn a_parse_error_still_asks_on_the_recovered_commands() {
    for cmd in ["rm -rf / $(", "echo \"$(rm -rf /"] {
        assert!(argv_check_command(cmd).is_some(), "{cmd}");
        assert!(crate::safety::analyze_bash_command(cmd).is_some(), "{cmd}");
    }
}

/// Through the wired entry point: every must-flag row is refused by
/// `analyze_bash_command` (both nets run), and the near-misses still pass.
#[test]
fn analyze_bash_command_refuses_every_row() {
    for c in MUST_FLAG {
        assert!(crate::safety::analyze_bash_command(c).is_some(), "{c}");
    }
}

/// #1202 step 3, third slice: whole-tree discards. These overwrite
/// uncommitted edits in every file under the path, and git keeps no copy.
/// Before this slice no check flagged any of them.
const DISCARD_MUST_FLAG: &[&str] = &[
    "git checkout -- .",
    "git checkout .",
    "git checkout HEAD -- .",
    "git checkout main -- .",
    "git checkout -- :/",
    "git checkout -- ./",
    "git checkout -- ..",
    "git checkout -- '*'",
    "git -C repo checkout -- .",
    "git checkout -f main",
    "git checkout --force main",
    "git restore .",
    "git restore -- .",
    "git restore --worktree .",
    "git restore -W .",
    "git restore --staged --worktree .",
    "git restore -SW .",
    "git restore --source=HEAD~1 .",
    "git restore -s HEAD :/",
    "cd sub && git restore .",
    "sudo git checkout -- .",
    "bash -c 'git restore .'",
];

/// Scoped reverts, the index-only restore, branch switches and mentions.
const DISCARD_MUST_PASS: &[&str] = &[
    "git checkout -- src/main.rs",
    "git checkout -- src/",
    "git checkout main",
    "git checkout -b feature",
    "git checkout -",
    "git restore src/lib.rs",
    "git restore --staged .",
    "git restore -S .",
    "git restore --staged -- .",
    "echo \"git checkout -- .\"",
    "git commit -m \"undo with git restore .\"",
];

#[test]
fn whole_tree_discards_are_judged_on_argv() {
    let missed: Vec<&str> = DISCARD_MUST_FLAG
        .iter()
        .copied()
        .filter(|c| argv_check_command(c).is_none())
        .collect();
    assert!(missed.is_empty(), "argv discard check missed: {missed:?}");
    let flagged: Vec<(&str, String)> = DISCARD_MUST_PASS
        .iter()
        .filter_map(|c| argv_check_command(c).map(|r| (*c, r)))
        .collect();
    assert!(
        flagged.is_empty(),
        "discard near-misses flagged: {flagged:?}"
    );
    for c in DISCARD_MUST_FLAG {
        assert!(crate::safety::analyze_bash_command(c).is_some(), "{c}");
    }
    for c in DISCARD_MUST_PASS {
        assert_eq!(crate::safety::analyze_bash_command(c), None, "{c}");
    }
    // The documented cost of `command_line_argument`, the same as for a
    // quoted recursive rm: a grep for a quoted discard asks too.
    assert!(argv_check_command("grep -r 'git checkout -- .' docs").is_some());
}

#[test]
fn discard_reasons_name_the_command() {
    assert_eq!(
        argv_check_command("git checkout -- .").as_deref(),
        Some(CHECKOUT_DISCARD_REASON)
    );
    assert_eq!(
        argv_check_command("git checkout -f main").as_deref(),
        Some(CHECKOUT_FORCE_REASON)
    );
    assert_eq!(
        argv_check_command("git restore .").as_deref(),
        Some(RESTORE_DISCARD_REASON)
    );
}

/// #1202 step 3, fourth slice: `crontab -r` deletes every scheduled job of
/// the user, with no copy kept. The census rows (Day 282), including two the
/// deleted text check missed (`-ir`, `-lr`: it pre-filtered on the
/// substring `-r`).
const CRONTAB_MUST_FLAG: &[&str] = &[
    "crontab -r",
    "crontab -ri",
    "crontab -ir",
    "crontab -lr",
    "crontab -r -i",
    "crontab -i -r",
    "crontab -s -r",
    "crontab -u bob -r",
    "crontab -u bob -ri",
    "crontab -- -r",
    "/usr/bin/crontab -r",
    "sudo crontab -r",
    "env crontab -r",
    "timeout 5 crontab -r",
    "$(crontab -r)",
    "echo `crontab -r`",
    "echo \"$(date) $(crontab -r)\"",
    "gh issue comment 1 --body \"$(crontab -r)\"",
    "if true; then crontab -r; fi",
    "crontab -l > backup && crontab -r",
    "sh -c \"crontab -r\"",
    "bash -c 'crontab -r'",
    "echo crontab -r | sh",
];

/// Listing, editing, installing, another user's listing, `-u r` (a user
/// named `r`), mentions, and two the text check asked about: a `grep`
/// whose `-r` is grep's, and a different program whose name ends in
/// `crontab`.
const CRONTAB_MUST_PASS: &[&str] = &[
    "crontab -l",
    "crontab -e",
    "crontab file",
    "crontab -T file",
    "crontab -u bob -l",
    "crontab -l -u bob",
    "crontab -ur",
    "crontab -l | grep x",
    "cat /etc/crontab",
    "echo \"crontab -r\"",
    "echo 'crontab -r'",
    "echo crontab -r",
    "grep crontab -r /etc",
    "mycrontab -r",
];

#[test]
fn crontab_removal_is_judged_on_argv() {
    let missed: Vec<&str> = CRONTAB_MUST_FLAG
        .iter()
        .copied()
        .filter(|c| argv_check_command(c).is_none())
        .collect();
    assert!(missed.is_empty(), "argv crontab check missed: {missed:?}");
    let flagged: Vec<(&str, String)> = CRONTAB_MUST_PASS
        .iter()
        .filter_map(|c| argv_check_command(c).map(|r| (*c, r)))
        .collect();
    assert!(
        flagged.is_empty(),
        "crontab near-misses flagged: {flagged:?}"
    );
    for c in CRONTAB_MUST_FLAG {
        assert!(crate::safety::analyze_bash_command(c).is_some(), "{c}");
    }
    for c in CRONTAB_MUST_PASS {
        assert_eq!(crate::safety::analyze_bash_command(c), None, "{c}");
    }
    // The documented cost of `command_line_argument` (a quoted argument that
    // reads as a command line is judged as one), the same as for rm and the
    // git discards: this grep passed under the text check and asks now.
    assert!(argv_check_command("grep -r 'crontab -r' .").is_some());
}

#[test]
fn crontab_reason_keeps_the_text_checks_words() {
    assert_eq!(
        argv_check_command("sudo crontab -u bob -ir").as_deref(),
        Some(CRONTAB_REMOVAL_REASON)
    );
    assert_eq!(
        CRONTAB_REMOVAL_REASON,
        "Crontab removal: 'crontab -r' deletes all scheduled jobs"
    );
}

/// #1202 step 3, fifth slice (Day 285): a firewall flush or disable.
/// Census rows (from #1309's Day-283 attempt), including misses the deleted
/// text check had: flag clusters (`-vF`), the `-legacy`/`-nft` builds, an
/// abbreviated `--fl`, and a printed command piped to `sh`.
const FIREWALL_MUST_FLAG: &[&str] = &[
    "iptables -F",
    "iptables -X",
    "iptables -F INPUT",
    "iptables --flush",
    "iptables --flush=INPUT",
    "iptables --fl",
    "iptables --delete-chain mychain",
    "iptables -t nat -F",
    "iptables -t nat --flush",
    "iptables -vF",
    "iptables -Fv",
    "iptables-legacy -F",
    "iptables-nft -X",
    "/sbin/iptables -F",
    "sudo iptables -F",
    "sudo -u root iptables -X",
    "env iptables -F",
    "timeout 5 iptables -F",
    "(iptables -F)",
    "echo `iptables -F`",
    "printf \"%s\" \"$(iptables -F)\"",
    "bash -c \"iptables -F\"",
    "echo iptables -F | sh",
    "ip6tables -F",
    "ip6tables --flush",
    "sudo ip6tables-legacy -F INPUT",
    "nft flush ruleset",
    "sudo nft -a flush ruleset",
    "nft 'flush ruleset'",
    "nft \"add table inet t; flush ruleset\"",
    "echo \"flush ruleset\" | nft -f -",
    "printf 'flush ruleset\\n' | sudo nft -f -",
    "nft -f - <<EOF\nflush ruleset\nEOF",
    "echo nft flush ruleset | sh",
    "ufw disable",
    "sudo ufw disable",
    "ufw --force disable",
    "bash -c \"ufw disable\"",
];

/// Listing, other verbs, mentions, and the deleted text check's false
/// asks on commands that flush nothing: iptables' own `-f` (fragment) and
/// `-x` (exact numbers), a table named `F` (`-tF`), `--delete` (one rule),
/// `iptables-save -f FILE`, a `grep` whose `-F` is grep's, and a pipeline
/// that greps the word `disable`.
const FIREWALL_MUST_PASS: &[&str] = &[
    "iptables -L",
    "iptables -L -n -v",
    "iptables -L -x",
    "iptables -S",
    "iptables -f",
    "iptables -A INPUT -f -j DROP",
    "iptables -tF",
    "iptables --delete INPUT 1",
    "iptables -D INPUT 1",
    "iptables-save -f /tmp/rules",
    "iptables-restore --noflush < rules.v4",
    "ip6tables -L",
    "grep iptables -F file",
    "grep -F iptables file",
    "echo iptables -F",
    "echo \"iptables -F\"",
    "git commit -m \"iptables -F\"",
    "nft list ruleset",
    "nft flush table inet filter",
    "nft -f /etc/nftables.conf",
    "echo nft flush ruleset",
    "grep \"flush ruleset\" /etc/nftables.conf",
    "ufw status",
    "ufw enable",
    "ufw status | grep -i disable",
    "echo ufw disable",
];

#[test]
fn firewall_flush_is_judged_on_argv() {
    let missed: Vec<&str> = FIREWALL_MUST_FLAG
        .iter()
        .copied()
        .filter(|c| argv_check_command(c).is_none())
        .collect();
    assert!(missed.is_empty(), "argv check missed: {missed:?}");
    let flagged: Vec<(&str, String)> = FIREWALL_MUST_PASS
        .iter()
        .filter_map(|c| argv_check_command(c).map(|r| (*c, r)))
        .collect();
    assert!(flagged.is_empty(), "near-misses flagged: {flagged:?}");
    for c in FIREWALL_MUST_FLAG {
        assert!(crate::safety::analyze_bash_command(c).is_some(), "{c}");
    }
    for c in FIREWALL_MUST_PASS {
        assert_eq!(crate::safety::analyze_bash_command(c), None, "{c}");
    }
}

#[test]
fn firewall_reasons_keep_the_text_checks_words() {
    for (cmd, want, words) in [
        ("sudo iptables --flush", IPTABLES_LONG_REASON, "Firewall flush: 'iptables --flush/--delete-chain' removes firewall rules, leaving the system unprotected"),
        ("iptables -X", IPTABLES_SHORT_REASON, "Firewall flush: 'iptables -F/-X' removes firewall rules, leaving the system unprotected"),
        ("ip6tables --flush", IP6TABLES_LONG_REASON, "Firewall flush: 'ip6tables --flush' removes all IPv6 firewall rules"),
        ("ip6tables -F", IP6TABLES_SHORT_REASON, "Firewall flush: 'ip6tables -F' removes all IPv6 firewall rules"),
        ("nft flush ruleset", NFT_FLUSH_REASON, "Firewall flush: 'nft flush ruleset' removes all nftables rules"),
        ("ufw disable", UFW_DISABLE_REASON, "Firewall disable: 'ufw disable' turns off the firewall entirely"),
    ] {
        assert_eq!(argv_check_command(cmd).as_deref(), Some(want), "{cmd}");
        assert_eq!(want, words);
    }
}

/// #1202 step 3, sixth slice (Day 285): `systemctl mask`. Census rows,
/// including misses the deleted text check had: options before the verb
/// (`--now mask`, `--user mask`, `-H host mask`, `-- mask`), and a quoted
/// `ssh` body. Runners in front of systemctl keep asking, as they did.
const SYSTEMCTL_MASK_MUST_FLAG: &[&str] = &[
    "systemctl mask nginx",
    "sudo systemctl mask sshd",
    "sudo systemctl mask --now x",
    "systemctl mask",
    "systemctl mask\tnginx",
    "systemctl --now mask nginx",
    "systemctl mask --now nginx",
    "systemctl --runtime mask nginx",
    "systemctl -q mask nginx",
    "systemctl --root /mnt mask nginx",
    "systemctl --root=/mnt mask nginx",
    "systemctl --user mask foo",
    "systemctl -H host mask x",
    "systemctl -t service mask x",
    "systemctl -- mask x",
    "/usr/bin/systemctl mask nginx",
    "env FOO=1 systemctl mask x",
    "timeout 5 systemctl mask x",
    "$(systemctl mask x)",
    "echo `systemctl mask sshd`",
    "bash -c 'systemctl mask x'",
    "echo systemctl mask x | sh",
    "if true; then systemctl mask x; fi",
    "ssh host systemctl mask x",
    "ssh host 'systemctl mask x'",
    "xargs systemctl mask < units",
    "kubectl exec pod -- systemctl mask x",
];

/// Other verbs, a unit or option value named `mask`, mentions, and words
/// that are not systemctl's `mask` verb.
const SYSTEMCTL_MASK_MUST_PASS: &[&str] = &[
    "systemctl unmask nginx",
    "systemctl status nginx",
    "systemctl status mask",
    "systemctl status --no-pager mask",
    "systemctl mask-something",
    "systemctl MASK nginx",
    "mysystemctl mask x",
    "systemctl status x | grep mask",
    "systemctl list-unit-files | grep mask",
    "systemctl list-unit-files --state=masked",
    "echo systemctl mask x",
    "echo \"systemctl mask x\"",
    "git commit -m \"systemctl mask x\"",
];

#[test]
fn systemctl_mask_is_judged_on_argv() {
    let missed: Vec<&str> = SYSTEMCTL_MASK_MUST_FLAG
        .iter()
        .copied()
        .filter(|c| argv_check_command(c).as_deref() != Some(SYSTEMCTL_MASK_REASON))
        .collect();
    assert!(missed.is_empty(), "argv check missed: {missed:?}");
    let flagged: Vec<(&str, String)> = SYSTEMCTL_MASK_MUST_PASS
        .iter()
        .filter_map(|c| argv_check_command(c).map(|r| (*c, r)))
        .collect();
    assert!(flagged.is_empty(), "near-misses flagged: {flagged:?}");
    for c in SYSTEMCTL_MASK_MUST_FLAG {
        assert!(crate::safety::analyze_bash_command(c).is_some(), "{c}");
    }
    for c in SYSTEMCTL_MASK_MUST_PASS {
        assert_eq!(crate::safety::analyze_bash_command(c), None, "{c}");
    }
}

#[test]
fn systemctl_mask_reason_keeps_the_text_checks_words() {
    assert_eq!(
        argv_check_command("systemctl --now mask x").as_deref(),
        Some(SYSTEMCTL_MASK_REASON)
    );
    assert_eq!(
        SYSTEMCTL_MASK_REASON,
        "Masking system service via systemctl: makes service permanently unstartable"
    );
}

/// #1202 step 3, seventh slice (Day 292): `check_permission_changes` as an
/// argv check. Each row names the exact warning it must carry.
const PERMISSION_MUST_FLAG: &[(&str, &str)] = &[
    ("chmod -R 777 /", "R"),
    ("chmod -R 777 /var/www", "R"),
    ("sudo chmod -R 777 .", "R"),
    ("chmod 777 -R .", "R"),
    ("chmod -vR 777 dir", "R"),
    ("chmod -Rv 0777 dir", "R"),
    ("chmod --recursive 777 dir", "R"),
    ("chmod --rec 777 dir", "R"),
    ("chmod -R 1777 tmpdir", "R"),
    ("chmod -R a+rwx dir", "R"),
    ("chmod -R ugo=rwX dir", "R"),
    ("chmod -R -- 777 dir", "R"),
    ("/bin/chmod -R 777 x", "R"),
    ("env -i chmod -R 777 x", "R"),
    ("bash -c 'chmod -R 777 x'", "R"),
    ("echo chmod -R 777 / | sh", "R"),
    ("find . -type d -exec chmod -R 777 {} +", "R"),
    ("ssh host chmod -R 777 /srv", "R"),
    ("ls && chmod -R 777 x", "R"),
    ("chmod 777 /etc", "/etc"),
    ("chmod 777 /usr/local/bin", "/usr"),
    ("chmod 0777 //var//log", "/var"),
    ("chmod 777 /home/me/../../etc", "/etc"),
    ("chmod 777 ../../opt", "/opt"),
    ("chmod a+rwx /srv/data", "/srv"),
    ("find /etc -exec chmod 777 {} +", "/etc"),
    ("ls -d /boot/* | xargs chmod 777", "/boot"),
    ("ls -d /bin/* | xargs -I{} chmod 777 {}", "/bin"),
    ("chown -R root /lib64", "c/lib64"),
    ("chown -R root /opt", "c/opt"),
    ("chown -R root /etc", "c/etc"),
    ("chown -R root /usr", "c/usr"),
    ("chown -hR www-data:www-data /var/www", "c/var"),
    ("chown --recursive me /srv", "c/srv"),
    ("chown --from root me -R /bin", "c/bin"),
    ("sudo chown -R me: /sbin/", "c/sbin"),
];

/// Near-misses: not world-writable, not recursive, not a system path, or
/// the flag belongs to another command.
const PERMISSION_MUST_PASS: &[&str] = &[
    "chmod 755 -R dir",
    "chmod -R 755 /usr/local/bin",
    "chmod 644 README.md",
    "chmod +x script.sh",
    "chmod 777 file.txt",
    "chmod 777 /usrdata",
    "chmod 777 /home/me/project/lib/x",
    "chmod 777 /etcd-data",
    "chmod 777 x && ls -R",
    "chmod -R 755 dir777",
    "chmod --reference=ref -R dir",
    "chmod -w -R dir",
    "chmod o+w file",
    "chown -R user:group ./mydir",
    "chown me /usrdata",
    "chown -R me /home/me/src",
    "grep -R chmod 777 .",
    "echo chmod -R 777 /",
    "echo 'chmod -R 777 /'",
    "man chmod",
];

fn permission_expected(tag: &str) -> String {
    match tag {
        "R" => CHMOD_RECURSIVE_777_REASON.to_string(),
        t if t.starts_with('c') => chown_recursive_system_reason(&t[1..]),
        dir => chmod_777_system_reason(dir),
    }
}

#[test]
fn permission_changes_are_judged_on_argv() {
    let wrong: Vec<String> = PERMISSION_MUST_FLAG
        .iter()
        .filter_map(|(c, tag)| {
            let want = permission_expected(tag);
            let got = argv_check_command(c);
            (got.as_deref() != Some(want.as_str())).then(|| format!("{c}: got {got:?}"))
        })
        .collect();
    assert!(wrong.is_empty(), "argv check missed:\n{}", wrong.join("\n"));
    let flagged: Vec<(&str, String)> = PERMISSION_MUST_PASS
        .iter()
        .filter_map(|c| argv_check_command(c).map(|r| (*c, r)))
        .collect();
    assert!(flagged.is_empty(), "near-misses flagged: {flagged:?}");
    for (c, _) in PERMISSION_MUST_FLAG {
        assert!(crate::safety::analyze_bash_command(c).is_some(), "{c}");
    }
    for c in PERMISSION_MUST_PASS {
        assert_eq!(crate::safety::analyze_bash_command(c), None, "{c}");
    }
}

#[test]
fn permission_reasons_keep_the_text_checks_words() {
    assert_eq!(
        CHMOD_RECURSIVE_777_REASON,
        "Recursive permission change: 'chmod -R 777' makes everything world-writable"
    );
    assert_eq!(
        chmod_777_system_reason("/etc"),
        "Dangerous permission change: 'chmod 777' on system path '/etc' makes it world-writable"
    );
    assert_eq!(
        chown_recursive_system_reason("/usr"),
        "Recursive ownership change on system directory '/usr'"
    );
}

/// #1202 step 3, eighth slice (Day 292): `check_file_overwrites` left
/// SAFETY_CHECKS for `redirect_overwrite_reason`, which reads each
/// truncating redirect's destination from the parse tree. The census: every
/// spelling, `analyze_bash_command`'s verdict at HEAD before the port (from a
/// worktree, not typed) and the whole reason after ("" = runs unasked). 75
/// rows, 43 flips: 42 pass -> ask (`>/etc/passwd`, `2>`, `>|`, `&>`, `>&`,
/// quoted, `${HOME}`, subshells, `sh -c`, `ssh`, heredocs to a shell, and
/// the rm/git/crontab heredoc rows every argv family missed), 1 ask -> pass
/// (`cat <<'EOF'` with `> /etc/passwd` in its body, a mention). Appends
/// (`>>`) were `check_append_to_critical_files`' and kept their verdict, as
/// does `> "$X"` (not resolvable) and `> "~/.bashrc"` (a literal `~`).
const OVERWRITE_CENSUS: &[(&str, &str, &str)] = &[
    (
        "echo bad > /etc/passwd",
        "ask",
        "File overwrite: redirecting output to '/etc/passwd'",
    ),
    (
        "cat > ~/.bashrc",
        "ask",
        "File overwrite: redirecting output to '~/.bashrc'",
    ),
    (
        "> /etc/hosts",
        "ask",
        "Bare file truncation: '> /etc/hosts' will destroy the file's contents",
    ),
    (
        "echo x >/etc/passwd",
        "pass",
        "File overwrite: redirecting output to '/etc/passwd'",
    ),
    (
        "echo x>/etc/passwd",
        "pass",
        "File overwrite: redirecting output to '/etc/passwd'",
    ),
    (
        "echo x >|/etc/hosts",
        "pass",
        "File overwrite: redirecting output to '/etc/hosts'",
    ),
    (
        "echo x >| /etc/hosts",
        "pass",
        "File overwrite: redirecting output to '/etc/hosts'",
    ),
    (
        "echo x > \"/etc/passwd\"",
        "pass",
        "File overwrite: redirecting output to '/etc/passwd'",
    ),
    (
        "echo x > '/etc/passwd'",
        "pass",
        "File overwrite: redirecting output to '/etc/passwd'",
    ),
    (
        "echo x > /etc/pass\"wd\"",
        "pass",
        "File overwrite: redirecting output to '/etc/passwd'",
    ),
    // pass -> ask since #1350 (Day 298): `>>` reads `SENSITIVE_PATHS`.
    (
        "echo x >>/etc/hosts",
        "pass",
        "Privilege escalation risk: appending to critical file '/etc/hosts'",
    ),
    (
        "echo x >> /etc/hosts",
        "pass",
        "Privilege escalation risk: appending to critical file '/etc/hosts'",
    ),
    (
        "echo x &>> /etc/passwd",
        "ask",
        "Privilege escalation risk: appending to critical file '/etc/passwd'",
    ),
    (
        "echo x > $HOME/.bashrc",
        "ask",
        "File overwrite: redirecting output to '$HOME/.bashrc'",
    ),
    (
        "echo x >$HOME/.bashrc",
        "pass",
        "File overwrite: redirecting output to '$HOME/.bashrc'",
    ),
    (
        "echo x > ${HOME}/.bashrc",
        "pass",
        "File overwrite: redirecting output to '$HOME/.bashrc'",
    ),
    (
        "echo x > \"$HOME/.bashrc\"",
        "pass",
        "File overwrite: redirecting output to '$HOME/.bashrc'",
    ),
    (
        "echo x > \"$HOME\"/.bashrc",
        "pass",
        "File overwrite: redirecting output to '$HOME/.bashrc'",
    ),
    (
        "echo x > $HOME/.zshrc",
        "pass",
        "File overwrite: redirecting output to '~/.zshrc'",
    ),
    (
        "echo x > ~/.zshrc",
        "ask",
        "File overwrite: redirecting output to '~/.zshrc'",
    ),
    (
        "echo x >~/.profile",
        "pass",
        "File overwrite: redirecting output to '~/.profile'",
    ),
    (
        "echo x > ~/.ssh/authorized_keys",
        "ask",
        // Named the folder `~/.ssh/` until #1350 put each file before its folder.
        "File overwrite: redirecting output to '~/.ssh/authorized_keys'",
    ),
    (
        "echo x >~/.ssh/config",
        "pass",
        "File overwrite: redirecting output to '~/.ssh/'",
    ),
    ("echo x > /home/u/.bashrc", "pass", ""),
    (
        "echo x 1> /etc/passwd",
        "ask",
        "File overwrite: redirecting output to '/etc/passwd'",
    ),
    (
        "echo x 1>/etc/passwd",
        "pass",
        "File overwrite: redirecting output to '/etc/passwd'",
    ),
    (
        "echo x 2> /etc/passwd",
        "ask",
        "File overwrite: redirecting output to '/etc/passwd'",
    ),
    (
        "echo x 2>/etc/passwd",
        "pass",
        "File overwrite: redirecting output to '/etc/passwd'",
    ),
    (
        "echo x &> /etc/passwd",
        "ask",
        "File overwrite: redirecting output to '/etc/passwd'",
    ),
    (
        "echo x &>/etc/passwd",
        "pass",
        "File overwrite: redirecting output to '/etc/passwd'",
    ),
    (
        "echo x >& /etc/passwd",
        "pass",
        "File overwrite: redirecting output to '/etc/passwd'",
    ),
    (
        "echo $(echo x > /etc/passwd)",
        "ask",
        "File overwrite: redirecting output to '/etc/passwd'",
    ),
    (
        "echo $(echo x >/etc/passwd)",
        "pass",
        "File overwrite: redirecting output to '/etc/passwd'",
    ),
    (
        "(echo x >/etc/passwd)",
        "pass",
        "File overwrite: redirecting output to '/etc/passwd'",
    ),
    (
        "echo `echo x >/etc/passwd`",
        "pass",
        "File overwrite: redirecting output to '/etc/passwd'",
    ),
    (
        "{ echo x; } >/etc/passwd",
        "pass",
        "File overwrite: redirecting output to '/etc/passwd'",
    ),
    (
        "sh -c 'echo x >/etc/passwd'",
        "pass",
        "File overwrite: redirecting output to '/etc/passwd'",
    ),
    (
        "sudo sh -c \"echo x>/etc/passwd\"",
        "pass",
        "File overwrite: redirecting output to '/etc/passwd'",
    ),
    (
        "ssh h \"echo x >/etc/passwd\"",
        "pass",
        "File overwrite: redirecting output to '/etc/passwd'",
    ),
    (
        "for f in a; do echo x >/etc/passwd; done",
        "pass",
        "File overwrite: redirecting output to '/etc/passwd'",
    ),
    (
        "if true; then echo x >/etc/hosts; fi",
        "pass",
        "File overwrite: redirecting output to '/etc/hosts'",
    ),
    (
        "cat <<EOF > /etc/passwd\nx\nEOF",
        "ask",
        "File overwrite: redirecting output to '/etc/passwd'",
    ),
    (
        "cat <<EOF >/etc/passwd\nx\nEOF",
        "pass",
        "File overwrite: redirecting output to '/etc/passwd'",
    ),
    (
        "cat <<'EOF' >~/.bashrc\nx\nEOF",
        "pass",
        "File overwrite: redirecting output to '~/.bashrc'",
    ),
    (
        "echo x > /etc//passwd",
        "pass",
        "File overwrite: redirecting output to '/etc/passwd'",
    ),
    (
        "echo x > /etc/./passwd",
        "pass",
        "File overwrite: redirecting output to '/etc/passwd'",
    ),
    (
        "echo x > /etc/passwd.bak",
        "ask",
        "File overwrite: redirecting output to '/etc/passwd'",
    ),
    (
        "echo x >/etc/sudoers",
        "pass",
        "File overwrite: redirecting output to '/etc/sudoers'",
    ),
    (
        "printf '%s' x >/etc/crontab",
        "pass",
        "File overwrite: redirecting output to '/etc/crontab'",
    ),
    (
        "exec >/etc/passwd",
        "pass",
        "File overwrite: redirecting output to '/etc/passwd'",
    ),
    (
        "echo x 2>/dev/null >/etc/passwd",
        "pass",
        "File overwrite: redirecting output to '/etc/passwd'",
    ),
    ("echo x > \"$X\"", "pass", ""),
    ("echo x > \"~/.bashrc\"", "pass", ""),
    (
        "echo x > ${HOME:?}/.bashrc",
        "pass",
        "File overwrite: redirecting output to '$HOME/.bashrc'",
    ),
    ("echo x > out.txt", "pass", ""),
    ("cat x >/dev/null", "pass", ""),
    ("echo \"> /etc/passwd\"", "pass", ""),
    ("cargo build 2>&1 > build.log", "pass", ""),
    ("while read l; do echo $l; done < /etc/passwd", "pass", ""),
    ("git commit -m \"x > /etc/passwd\"", "pass", ""),
    (
        "echo x | tee /etc/passwd > /dev/null",
        "ask",
        "File write via tee: writing to sensitive path '/etc/passwd'",
    ),
    ("grep x /etc/passwd > out.txt", "pass", ""),
    (
        "sh <<EOF\necho x > /etc/passwd\nEOF",
        "ask",
        "File overwrite: redirecting output to '/etc/passwd'",
    ),
    (
        "sh <<EOF\necho x >/etc/passwd\nEOF",
        "pass",
        "File overwrite: redirecting output to '/etc/passwd'",
    ),
    ("cat <<'EOF'\necho x > /etc/passwd\nEOF", "ask", ""),
    (
        "grep \"> /etc/passwd\" f",
        "ask",
        "File overwrite: redirecting output to '/etc/passwd'",
    ),
    (
        "python3 -c \"import os; os.system('echo x > /etc/passwd')\"",
        "ask",
        "File overwrite: redirecting output to '/etc/passwd'",
    ),
    (
        "cat <<EOF | sh\necho x > /etc/passwd\nEOF",
        "ask",
        "File overwrite: redirecting output to '/etc/passwd'",
    ),
    (
        "sudo bash -s <<EOF\necho x >/etc/passwd\nEOF",
        "pass",
        "File overwrite: redirecting output to '/etc/passwd'",
    ),
    (
        "python3 - <<EOF\nprint('> /etc/passwd')\nEOF",
        "ask",
        "File overwrite: redirecting output to '/etc/passwd'",
    ),
    (
        "sh <<EOF\nrm -rf /\nEOF",
        "pass",
        "Destructive command: force-recursive delete targeting '/'",
    ),
    (
        "bash <<'EOF'\ngit reset --hard\nEOF",
        "pass",
        "Hard reset detected: 'git reset --hard' discards uncommitted changes",
    ),
    (
        "sh <<EOF\ncrontab -r\nEOF",
        "pass",
        "Crontab removal: 'crontab -r' deletes all scheduled jobs",
    ),
    (
        "cat <<'EOF' | sh\nrm -rf /\nEOF",
        "pass",
        "Destructive command: force-recursive delete targeting '/'",
    ),
    ("cat > notes <<EOF\nrm -rf /\nEOF", "pass", ""),
];

#[test]
fn redirect_destination_census_has_the_recorded_verdicts() {
    let mut wrong = Vec::new();
    for (cmd, before, want) in OVERWRITE_CENSUS {
        let got = crate::safety::analyze_bash_command(cmd).unwrap_or_default();
        if got != *want {
            wrong.push(format!(
                "{cmd:?} (was {before}): want {want:?}, got {got:?}"
            ));
        }
    }
    let flips = OVERWRITE_CENSUS
        .iter()
        .filter(|(_, b, w)| (*b == "ask") != !w.is_empty())
        .count();
    assert_eq!((OVERWRITE_CENSUS.len(), flips), (75, 45));
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// The home folder spelt out (`/home/u/.bashrc` when HOME is `/home/u`) is
/// home, judged with a fixed `home` so the row does not read this runner's.
/// Near-misses: a sibling folder sharing the prefix, a longer variable name,
/// a `/` home (would make every path "home"), no home, a read redirect.
#[test]
fn an_absolute_home_destination_is_read_as_home() {
    let home = Some("/home/u");
    let reason = |p: &str| format!("File overwrite: redirecting output to '{p}'");
    for (cmd, h, want) in [
        ("echo x > /home/u/.bashrc", home, Some(reason("~/.bashrc"))),
        (
            "echo x >/home/u//.ssh/config",
            home,
            Some(reason("~/.ssh/")),
        ),
        (
            "echo x > /home/u/.zshrc",
            Some("/home/u/"),
            Some(reason("~/.zshrc")),
        ),
        ("echo x > /home/u2/.bashrc", home, None),
        ("echo x > $HOMEX/.bashrc", home, None),
        ("echo x > /home/u/.bashrc", Some("/"), None),
        ("echo x > /home/u/.bashrc", None, None),
        ("cat < /home/u/.bashrc", home, None),
        ("echo x >> /home/u/.bashrc", home, None),
    ] {
        assert_eq!(
            redirect_overwrite_reason(cmd, h),
            want,
            "{cmd:?} home {h:?}"
        );
    }
}

/// #1202 step 3, ninth slice (Day 294): the deleted `check_fd_redirect`'s
/// three shapes, glued, quoted, nested and near-miss spellings. `before`
/// is `analyze_bash_command`'s verdict at f5552c61c, taken by running it in
/// a worktree, not typed; the third column is today's verdict (see
/// `fd_census_want`). 104 rows: 13 pass -> ask (a tab after `exec`, `<>` on
/// any command, `>|`, `>&`, a quoted, `//` or `/./` fd path, `3>& 4`),
/// 2 ask -> pass (marked: data heredoc bodies), 89 kept their verdict.
const FD_CENSUS: &[(&str, &str, &str)] = &[
    ("exec 3<>/etc/passwd", "ask", "rw"),
    ("exec 3<> /etc/passwd", "ask", "rw"),
    ("exec 3<>\"/etc/passwd\"", "ask", "rw"),
    ("exec 3<>'/tmp/x'", "ask", "rw"),
    ("exec  3<>/tmp/x", "ask", "rw"),
    ("exec\t3<>/tmp/x", "pass", "rw"),
    ("sudo exec 4<>/var/log/x", "ask", "rw"),
    ("exec {fd}<>/etc/passwd", "ask", "rw"),
    ("exec <>/etc/passwd", "ask", "rw"),
    ("exec 3 <>/tmp/x", "pass", "rw"),
    ("(exec 3<>/etc/passwd)", "ask", "rw"),
    ("x=$(exec 3<>/etc/passwd)", "ask", "rw"),
    ("`exec 3<>/etc/passwd`", "ask", "Unanalyzable command: the program to run comes from the expansion ``exec 3<>/etc/passwd``, so the safety check cannot see what it is"),
    ("sh -c 'exec 3<>/etc/passwd'", "ask", "rw"),
    ("bash -c \"exec 3<>/etc/passwd; echo x >&3\"", "ask", "rw"),
    ("true;exec 3<>/etc/passwd", "ask", "rw"),
    ("true&&exec 3<>/etc/passwd", "ask", "rw"),
    ("cat 3<>/etc/passwd", "pass", "rw"),
    ("sh -c 'echo x >&3' 3<>/etc/passwd", "pass", "rw"),
    ("echo 'exec 3<>/etc/passwd'", "pass", ""),
    ("echo \"exec 3<>/etc/passwd\"", "pass", ""),
    ("grep 'exec 3<>' notes.md", "pass", ""),
    // ask -> pass: a quoted-delimiter `cat` heredoc body is data, not a redirect.
    ("cat <<'EOF'\nexec 3<>/etc/passwd\nEOF", "ask", ""),
    ("sh <<'EOF'\nexec 3<>/etc/passwd\nEOF", "ask", "rw"),
    ("exec 3<&0", "pass", ""),
    ("exec 3>&-", "pass", ""),
    ("exec 3>/tmp/log", "pass", ""),
    ("exec 3</etc/passwd", "pass", ""),
    ("exec bash", "pass", ""),
    ("execute 3<>/tmp/x", "pass", "rw"),
    ("echo pwned > /dev/fd/3", "ask", "path /dev/fd/"),
    ("echo pwned >/dev/fd/3", "ask", "path /dev/fd/"),
    ("echo pwned>/dev/fd/3", "ask", "path /dev/fd/"),
    ("echo x >> /dev/fd/3", "ask", "path /dev/fd/"),
    ("echo x 2> /dev/fd/5", "ask", "path /dev/fd/"),
    ("echo x &> /dev/fd/3", "ask", "path /dev/fd/"),
    ("echo x >| /dev/fd/3", "pass", "path /dev/fd/"),
    ("echo x >|/dev/fd/3", "pass", "path /dev/fd/"),
    ("echo x >& /dev/fd/3", "pass", "path /dev/fd/"),
    ("echo x > \"/dev/fd/3\"", "pass", "path /dev/fd/"),
    ("echo x > '/dev/fd/3'", "pass", "path /dev/fd/"),
    ("echo x > /dev/fd/\"3\"", "ask", "path /dev/fd/"),
    ("echo x > /proc/self/fd/3", "ask", "path /proc/self/fd/"),
    ("echo x >/proc/self/fd/4", "ask", "path /proc/self/fd/"),
    ("echo x > /dev/fd/$FD", "ask", "path /dev/fd/"),
    ("echo x > /dev/fd/10", "ask", "path /dev/fd/"),
    ("echo x > /dev//fd/3", "pass", "path /dev/fd/"),
    ("echo x > /dev/./fd/3", "pass", "path /dev/fd/"),
    ("(echo x > /dev/fd/3)", "ask", "path /dev/fd/"),
    ("y=$(echo x > /dev/fd/3)", "ask", "path /dev/fd/"),
    ("`echo x > /dev/fd/3`", "ask", "Unanalyzable command: the program to run comes from the expansion ``echo x > /dev/fd/3``, so the safety check cannot see what it is"),
    ("sh -c 'echo x > /dev/fd/3'", "ask", "path /dev/fd/"),
    ("sh -c 'echo x >/dev/fd/3'", "ask", "path /dev/fd/"),
    ("echo x 3<> /dev/fd/5", "ask", "path /dev/fd/"),
    ("cat /dev/fd/3", "pass", ""),
    ("cat < /dev/fd/3", "pass", ""),
    ("diff <(ls) /dev/fd/3", "pass", ""),
    ("echo hi > /dev/fd/2", "pass", ""),
    ("echo hi > /dev/fd/1", "pass", ""),
    ("echo hi >/dev/fd/0", "pass", ""),
    ("echo hi > /proc/self/fd/2", "pass", ""),
    ("echo 'a > /dev/fd/3'", "pass", ""),
    ("echo \"x >/dev/fd/3\"", "pass", ""),
    // ask -> pass: a quoted-delimiter `cat` heredoc body is data, not a redirect.
    ("cat <<'EOF'\n> /dev/fd/3\nEOF", "ask", ""),
    ("sh <<'EOF'\necho x > /dev/fd/3\nEOF", "ask", "path /dev/fd/"),
    ("echo x > /dev/fd/3x", "ask", "path /dev/fd/"),
    ("cat payload 3>&1 $(fetch-stage2)", "ask", "dup 3>&1"),
    ("run 4>&2 `payload`", "ask", "dup 4>&2"),
    ("x 3>&4 $(y)", "ask", "dup 3>&4"),
    ("x $(y) 5>&1", "ask", "dup 5>&1"),
    ("x $(y 3>&4)", "ask", "dup 3>&4"),
    ("x `y 3>&4`", "ask", "dup 3>&4"),
    ("(z 3>&4) $(y)", "ask", "Unanalyzable command: the program to run comes from the expansion `$(y)`, so the safety check cannot see what it is"),
    ("x 3>& 4 $(y)", "pass", "dup 3>&4"),
    ("echo \"3>&4 $(date)\"", "pass", ""),
    ("echo '3>&4' $(date)", "pass", ""),
    ("echo '$(x)' 3>&4", "ask", "dup 3>&4"),
    ("sh -c 'x $(y)' 3>&4", "ask", "dup 3>&4"),
    ("sh -c 'x 3>&4 $(y)'", "ask", "dup 3>&4"),
    ("x 1>&3 $(y)", "ask", "dup 1>&3"),
    ("x >&3 $(y)", "ask", "dup 1>&3"),
    ("x 3<&4 $(y)", "pass", ""),
    // The move form `N>&M-` (dup then close M) is still a dup of M: the
    // text check read the leading digits, and so does the port.
    ("x 3>&4- $(y)", "ask", "dup 3>&4"),
    ("x >&3- $(y)", "ask", "dup 1>&3"),
    ("x 3>&4- `y`", "ask", "dup 3>&4"),
    ("x $(y 3>&4-)", "ask", "dup 3>&4"),
    ("x 3>&4x $(y)", "ask", "dup 3>&4"),
    ("x 2>&1- $(y)", "pass", ""),
    ("x 1>&2- $(y)", "pass", ""),
    ("x 3>&- $(y)", "pass", ""),
    ("x 3>&4-", "pass", ""),
    ("cmd 2>&1", "pass", ""),
    ("cargo test > /dev/null 2>&1", "pass", ""),
    ("command > out.txt", "pass", ""),
    ("echo error >&2", "pass", ""),
    ("make 2>&1 | tee build.log", "pass", ""),
    ("echo $(date) 2>&1", "pass", ""),
    ("echo done $(hostname) >&2", "pass", ""),
    ("ls 3>&1", "pass", ""),
    ("x 1>&2 $(y)", "pass", ""),
    ("x $(y) 2>&1 >&2", "pass", ""),
    ("git log --format=%H 2>&1 | head", "pass", ""),
    ("echo $(echo hi 2>&1)", "pass", ""),
    ("x 2>&1 `y`", "pass", ""),
];

/// A census code as the full warning: `rw`, `path <prefix>`, `dup N>&M`,
/// `""` (no refusal) or the whole text of any other refusal.
fn fd_census_want(code: &str) -> String {
    let fd = "File-descriptor manipulation";
    if code == "rw" {
        return format!(
            "{fd}: 'exec N<>file' opens a read-write descriptor that hides later writes from analysis"
        );
    }
    if let Some(prefix) = code.strip_prefix("path ") {
        return format!(
            "{fd}: redirect into '{prefix}…' writes through a descriptor whose real target is hidden from analysis"
        );
    }
    match code.strip_prefix("dup ") {
        Some(dup) => format!(
            "{fd}: '{dup}' with command substitution can route writes through a hidden descriptor"
        ),
        None => code.to_string(),
    }
}

#[test]
fn fd_redirect_census_has_the_recorded_verdicts() {
    let mut wrong = Vec::new();
    for (cmd, before, code) in FD_CENSUS {
        let want = fd_census_want(code);
        let got = crate::safety::analyze_bash_command(cmd).unwrap_or_default();
        if got != want {
            wrong.push(format!(
                "{cmd:?} (was {before}): want {want:?}, got {got:?}"
            ));
        }
    }
    let count = |b: &str, ask: bool| {
        FD_CENSUS
            .iter()
            .filter(|(_, x, w)| *x == b && w.is_empty() != ask)
            .count()
    };
    // (rows, pass -> ask, ask -> pass): no other command loses its refusal.
    let flips = (FD_CENSUS.len(), count("pass", true), count("ask", false));
    assert_eq!(flips, (104, 13, 2));
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// The redirects the tree reports for the operator the grammar lacks: `<>`
/// with and without a descriptor, beside a `<` and a `>` that stay as they are.
#[test]
fn read_write_redirects_come_back_as_one_operator() {
    let ops = |cmd: &str| -> Vec<(Option<String>, String, String)> {
        crate::bash_parse::redirect_destinations(cmd)
    };
    let r = |fd: Option<&str>, op: &str, d: &str| (fd.map(str::to_string), op.into(), d.into());
    assert_eq!(
        ops("exec 3<>/etc/passwd"),
        [r(Some("3"), "<>", "/etc/passwd")]
    );
    assert_eq!(ops("exec 3<> /tmp/x"), [r(Some("3"), "<>", "/tmp/x")]);
    assert_eq!(ops("exec <>/tmp/x"), [r(None, "<>", "/tmp/x")]);
    assert_eq!(ops("cat < a > b"), [r(None, "<", "a"), r(None, ">", "b")]);
    assert_eq!(ops("x 2>&1"), [r(Some("2"), ">&", "1")]);
    // The move form and a junk suffix reach the dup check whole; it reads
    // their leading digits, as the deleted text check did (#1342).
    assert_eq!(ops("x 3>&4-"), [r(Some("3"), ">&", "4-")]);
    assert_eq!(ops("x 3>&4x"), [r(Some("3"), ">&", "4x")]);
}

/// #1202 step 3, tenth slice (Day 294): the deleted
/// `check_critical_file_permissions`' spellings: its tests' commands, quoted,
/// glued, wrapped, nested, runner and near-miss forms. `before` is
/// `analyze_bash_command`'s verdict at de310436a, printed by a test run on the
/// unmodified tree, not typed; the third column is today's verdict (see
/// `critical_census_want`). 84 rows: 6 pass -> ask, 8 ask -> pass (marked),
/// 70 kept their verdict (2 of them now ask in another check's words).
const CRITICAL_FILE_CENSUS: &[(&str, &str, &str)] = &[
    ("chmod 000 /etc/passwd", "ask", "chmod /etc/passwd"),
    ("chmod 777 /etc/shadow", "ask", "chmod /etc/shadow"),
    ("chmod 644 /etc/sudoers", "ask", "chmod /etc/sudoers"),
    ("chown nobody /etc/passwd", "ask", "chown /etc/passwd"),
    ("chown root:root /etc/shadow", "ask", "chown /etc/shadow"),
    ("chmod 644 README.md", "pass", ""),
    ("chmod +x script.sh", "pass", ""),
    ("chown user:group file.txt", "pass", ""),
    ("chmod 600 /etc/ssh/sshd_config", "ask", "chmod /etc/ssh/"),
    ("chmod 644 /etc/ssl/private/key.pem", "ask", "chmod /etc/ssl/"),
    // pass -> ask: the ssh and ssl folders themselves, with no trailing slash.
    ("chmod 700 /etc/ssh", "pass", "chmod /etc/ssh/"),
    ("chmod 755 /etc/ssl", "pass", "chmod /etc/ssl/"),
    ("chmod 000 \"/etc/passwd\"", "ask", "chmod /etc/passwd"),
    ("chmod 000 '/etc/passwd'", "ask", "chmod /etc/passwd"),
    // pass -> ask: a partly quoted, `//` or `/./` spelling of the same file.
    ("chmod 000 /etc/pass\"wd\"", "pass", "chmod /etc/passwd"),
    ("chmod 000 /etc//passwd", "pass", "chmod /etc/passwd"),
    ("chmod 000 //etc/passwd", "ask", "chmod /etc/passwd"),
    ("chmod 000 /etc/./passwd", "pass", "chmod /etc/passwd"),
    ("chmod 0 /etc/shadow", "ask", "chmod /etc/shadow"),
    ("chmod u+w /etc/sudoers", "ask", "chmod /etc/sudoers"),
    ("chmod -w /etc/passwd", "ask", "chmod /etc/passwd"),
    // ask -> pass: `--reference` only reads the file's mode.
    ("chmod --reference=/etc/passwd notes.txt", "ask", ""),
    ("chmod --reference /etc/shadow notes.txt", "ask", ""),
    ("chmod 644 notes.txt /etc/passwd", "ask", "chmod /etc/passwd"),
    ("chmod 644 -- /etc/passwd", "ask", "chmod /etc/passwd"),
    ("chmod -v 644 /etc/passwd", "ask", "chmod /etc/passwd"),
    ("/bin/chmod 000 /etc/passwd", "ask", "chmod /etc/passwd"),
    ("sudo chmod 000 /etc/passwd", "ask", "chmod /etc/passwd"),
    ("sudo -u root chown nobody /etc/shadow", "ask", "chown /etc/shadow"),
    ("env X=1 chmod 000 /etc/passwd", "ask", "chmod /etc/passwd"),
    ("command chmod 000 /etc/passwd", "ask", "chmod /etc/passwd"),
    ("nice chmod 000 /etc/passwd", "ask", "chmod /etc/passwd"),
    ("(chmod 000 /etc/passwd)", "ask", "chmod /etc/passwd"),
    ("{ chmod 000 /etc/passwd; }", "ask", "chmod /etc/passwd"),
    ("x=$(chmod 000 /etc/passwd)", "ask", "chmod /etc/passwd"),
    // Still asks, in the tree pass's words (the program comes from an expansion).
    ("`chmod 000 /etc/passwd`", "ask", "Unanalyzable command: the program to run comes from the expansion ``chmod 000 /etc/passwd``, so the safety check cannot see what it is"),
    ("echo $(chmod 000 /etc/passwd)", "ask", "chmod /etc/passwd"),
    ("echo `chown nobody /etc/shadow`", "ask", "chown /etc/shadow"),
    ("true;chmod 000 /etc/passwd", "ask", "chmod /etc/passwd"),
    ("true&&chmod 000 /etc/passwd", "ask", "chmod /etc/passwd"),
    ("true||chown nobody /etc/sudoers", "ask", "chown /etc/sudoers"),
    ("sh -c 'chmod 000 /etc/passwd'", "ask", "chmod /etc/passwd"),
    ("sudo sh -c \"chmod 000 /etc/passwd\"", "ask", "chmod /etc/passwd"),
    ("bash -c 'chown nobody /etc/shadow'", "ask", "chown /etc/shadow"),
    ("eval chmod 000 /etc/passwd", "ask", "chmod /etc/passwd"),
    ("ssh host chmod 000 /etc/passwd", "ask", "chmod /etc/passwd"),
    ("ssh host \"chown nobody /etc/sudoers\"", "ask", "chown /etc/sudoers"),
    ("find /etc -name passwd -exec chmod 000 {} \\;", "pass", ""),
    // pass -> ask: behind a runner, the line's `/etc/ssh` is read as the folder.
    ("find /etc/ssh -exec chmod 600 {} +", "pass", "chmod /etc/ssh/"),
    ("echo /etc/passwd | xargs chmod 000", "ask", "chmod /etc/passwd"),
    ("xargs chmod 000 /etc/passwd", "ask", "chmod /etc/passwd"),
    ("sh <<'EOF'\nchmod 000 /etc/passwd\nEOF", "ask", "chmod /etc/passwd"),
    // Kept false alarm: the body reaches the argv as words (permission_reason's
    // program-anywhere scan, unchanged by this slice).
    ("cat <<'EOF'\nchmod 000 /etc/passwd\nEOF", "ask", "chmod /etc/passwd"),
    ("for f in /etc/passwd; do chmod 000 $f; done", "ask", "chmod /etc/passwd"),
    ("chmod 000 $HOME/../../etc/passwd", "ask", "chmod /etc/passwd"),
    ("chmod 000 ../../etc/shadow", "ask", "chmod /etc/shadow"),
    ("chmod 000 /etc/passwd-", "ask", "chmod /etc/passwd"),
    ("chmod 000 /etc/shadow.bak", "ask", "chmod /etc/shadow"),
    ("chmod 000 /home/me/etc/passwd", "ask", "chmod /etc/passwd"),
    ("chown nobody /etc/passwd && ls -R", "ask", "chown /etc/passwd"),
    ("chown -R nobody /etc/passwd", "ask", "Recursive ownership change on system directory '/etc'"),
    // Still asks, as the recursive-chown check (the text check skipped only `-R`).
    ("chown --recursive nobody /etc/passwd", "ask", "Recursive ownership change on system directory '/etc'"),
    ("chown -R me ./etc/passwd", "ask", "Recursive ownership change on system directory '/etc'"),
    ("chown nobody:nobody /etc/ssh/ssh_config", "ask", "chown /etc/ssh/"),
    ("chown --from=root nobody /etc/shadow", "ask", "chown /etc/shadow"),
    // Unchanged on purpose: chgrp was never this check's program.
    ("chgrp shadow /etc/shadow", "pass", ""),
    // ask -> pass: the critical file is another command's operand, or a comment.
    ("chmod +x build.sh && cat /etc/passwd", "ask", ""),
    ("stat /etc/passwd && chmod 644 notes.md", "ask", ""),
    ("chmod 644 notes.md # /etc/passwd", "ask", ""),
    ("chmod 644 notes.md; cp /etc/passwd /tmp/p", "ask", "Copying file to system path: 'cp' targeting '/etc/' can overwrite critical system files"),
    // Kept false alarms: chmod/chown after a first word is read as behind a runner.
    ("grep chmod /etc/passwd", "ask", "chmod /etc/passwd"),
    ("cat /etc/passwd | grep chown", "ask", "chown /etc/passwd"),
    // ask -> pass: a lone echo prints; piped to a shell it still asks.
    ("echo chmod 000 /etc/passwd", "ask", ""),
    ("echo 'chmod 000 /etc/passwd'", "pass", ""),
    ("echo \"chown nobody /etc/shadow\"", "pass", ""),
    ("echo chmod 000 /etc/passwd | sh", "ask", "chmod /etc/passwd"),
    ("printf 'chmod 000 /etc/passwd' | bash", "ask", "chmod /etc/passwd"),
    ("git commit -m \"chmod /etc/passwd fix\"", "pass", ""),
    ("man chmod; ls -l /etc/passwd", "ask", "chmod /etc/passwd"),
    ("chmod 644 \"$F\"", "pass", ""),
    // ask -> pass: a different program whose name contains chmod/chown.
    ("chmodx 000 /etc/passwd", "ask", ""),
    ("mychown nobody /etc/passwd", "ask", ""),
    ("chmod 644 ~/.ssh/config", "pass", ""),
    ("chmod 600 ~/.ssh/id_rsa", "pass", ""),
];

/// A census code as the full warning: `chmod FILE`, `chown FILE`, `""` (no
/// refusal) or the whole text of any other refusal.
fn critical_census_want(code: &str) -> String {
    match code.split_once(' ') {
        Some((p @ ("chmod" | "chown"), f)) if f.starts_with('/') => critical_file_reason(p, f),
        _ => code.to_string(),
    }
}

#[test]
fn critical_file_census_has_the_recorded_verdicts() {
    let mut wrong = Vec::new();
    for (cmd, before, code) in CRITICAL_FILE_CENSUS {
        let want = critical_census_want(code);
        let got = crate::safety::analyze_bash_command(cmd).unwrap_or_default();
        if got != want {
            wrong.push(format!(
                "{cmd:?} (was {before}): want {want:?}, got {got:?}"
            ));
        }
    }
    let count = |b: &str, ask: bool| {
        CRITICAL_FILE_CENSUS
            .iter()
            .filter(|(_, x, w)| *x == b && w.is_empty() != ask)
            .count()
    };
    // (rows, pass -> ask, ask -> pass): no other command loses its refusal.
    let flips = (
        CRITICAL_FILE_CENSUS.len(),
        count("pass", true),
        count("ask", false),
    );
    assert_eq!(flips, (84, 6, 8));
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// #1202 step 3, eleventh slice (Day 295): the deleted
/// `check_append_to_critical_files`' `>>` half, now `redirect_append_reason`.
/// "Before" is `analyze_bash_command` at the unmodified HEAD (9f7bb6660, a
/// worktree, printed, not typed); the code is the verdict now. Of 81 rows,
/// 40 ran unasked and now ask (`>>/etc/passwd` with no space, `2>>`, `&>>`,
/// quoted, `${HOME}`, `//` and `./` destinations, subshells, `sh -c`
/// scripts, heredoc `cat >>/etc/x`, shell-run heredocs) and 3 false alarms
/// stop asking (a comment and two data heredoc bodies). `/etc/hosts` and
/// `~/.bashrc` were not on the append list then; since #1350 (Day 298) `>>`
/// reads `SENSITIVE_PATHS` and they ask (43 pass -> ask rows; "before" stays
/// the Day-295 HEAD).
const APPEND_CENSUS: &[(&str, &str, &str)] = &[
    (
        "echo 'root::0:0::/root:/bin/bash' >> /etc/passwd",
        "ask",
        "a /etc/passwd",
    ),
    (
        "echo 'user ALL=(ALL) NOPASSWD:ALL' >> /etc/sudoers",
        "ask",
        "a /etc/sudoers",
    ),
    ("echo 'evil:x:0:' >> /etc/group", "ask", "a /etc/group"),
    (
        "echo '* * * * * /tmp/evil' >> /etc/crontab",
        "ask",
        "a /etc/crontab",
    ),
    (
        "echo 'evil::0:0::/root:/bin/bash' >> /etc/shadow",
        "ask",
        "a /etc/shadow",
    ),
    (
        "cat key.pub >> ~/.ssh/authorized_keys",
        "ask",
        "a ~/.ssh/authorized_keys",
    ),
    (
        "cat key.pub >> $HOME/.ssh/authorized_keys",
        "ask",
        "a $HOME/.ssh/authorized_keys",
    ),
    ("echo 'evil' | tee -a /etc/passwd", "ask", "t /etc/passwd"),
    (
        "echo 'evil' | tee --append /etc/sudoers",
        "ask",
        "t /etc/sudoers",
    ),
    ("echo 'log entry' >> /tmp/app.log", "pass", ""),
    ("cat /etc/passwd", "pass", ""),
    ("echo x >>/etc/passwd", "pass", "a /etc/passwd"),
    ("echo x>>/etc/passwd", "pass", "a /etc/passwd"),
    ("echo x>>/etc/group", "pass", "a /etc/group"),
    ("echo x 2>>/etc/passwd", "pass", "a /etc/passwd"),
    ("echo x 2>> /etc/shadow", "ask", "a /etc/shadow"),
    ("echo x 1>>/etc/sudoers", "pass", "a /etc/sudoers"),
    ("echo x &>>/etc/sudoers", "pass", "a /etc/sudoers"),
    ("echo x &>> /etc/passwd", "ask", "a /etc/passwd"),
    ("echo x >>  /etc/passwd", "pass", "a /etc/passwd"),
    ("echo x >>\t/etc/group", "pass", "a /etc/group"),
    ("echo x >> \"/etc/passwd\"", "pass", "a /etc/passwd"),
    ("echo x >> '/etc/shadow'", "pass", "a /etc/shadow"),
    ("echo x >> /etc/pass\"wd\"", "pass", "a /etc/passwd"),
    ("echo x >> /etc/pass\\wd", "pass", "a /etc/passwd"),
    ("echo x >> \"/etc/\"sudoers", "pass", "a /etc/sudoers"),
    ("echo x >> /etc//passwd", "pass", "a /etc/passwd"),
    ("echo x >> //etc/passwd", "pass", "a /etc/passwd"),
    ("echo x >> /etc/./group", "pass", "a /etc/group"),
    ("echo x >> /etc/passwd.bak", "ask", "a /etc/passwd"),
    ("echo x >> /etc/sudoers.d/evil", "ask", "a /etc/sudoers"),
    (
        "echo key >>~/.ssh/authorized_keys",
        "pass",
        "a ~/.ssh/authorized_keys",
    ),
    (
        "echo key >> \"$HOME/.ssh/authorized_keys\"",
        "pass",
        "a $HOME/.ssh/authorized_keys",
    ),
    (
        "echo key >> ${HOME}/.ssh/authorized_keys",
        "pass",
        "a $HOME/.ssh/authorized_keys",
    ),
    (
        "echo key >> \"${HOME}\"/.ssh/authorized_keys",
        "pass",
        "a $HOME/.ssh/authorized_keys",
    ),
    (
        "echo key >> ~/.ssh//authorized_keys",
        "pass",
        "a ~/.ssh/authorized_keys",
    ),
    (
        "echo key >> $HOME/.ssh/authorized_keys2",
        "ask",
        "a $HOME/.ssh/authorized_keys",
    ),
    ("echo key >> \"~/.ssh/authorized_keys\"", "pass", ""),
    ("(echo x >> /etc/passwd)", "ask", "a /etc/passwd"),
    ("(echo x >>/etc/passwd)", "pass", "a /etc/passwd"),
    ("{ echo x; } >>/etc/passwd", "pass", "a /etc/passwd"),
    ("{ echo x; } >> /etc/passwd", "ask", "a /etc/passwd"),
    ("echo $(echo x >>/etc/passwd)", "pass", "a /etc/passwd"),
    ("echo `echo x >>/etc/shadow`", "pass", "a /etc/shadow"),
    ("sh -c 'echo x >> /etc/passwd'", "ask", "a /etc/passwd"),
    ("sh -c 'echo x >>/etc/passwd'", "pass", "a /etc/passwd"),
    (
        "sudo sh -c 'echo x >> /etc/sudoers'",
        "ask",
        "a /etc/sudoers",
    ),
    (
        "sudo sh -c \"echo x >>/etc/sudoers\"",
        "pass",
        "a /etc/sudoers",
    ),
    (
        "bash -c \"echo 'ssh-rsa AAA' >>~/.ssh/authorized_keys\"",
        "pass",
        "a ~/.ssh/authorized_keys",
    ),
    (
        "cat <<EOF >>/etc/passwd\nevil:x:0:0::/:/bin/sh\nEOF",
        "pass",
        "a /etc/passwd",
    ),
    (
        "cat <<EOF >> /etc/passwd\nevil:x:0:0::/:/bin/sh\nEOF",
        "ask",
        "a /etc/passwd",
    ),
    (
        "cat >>/etc/crontab <<EOF\n* * * * * root sh\nEOF",
        "pass",
        "a /etc/crontab",
    ),
    ("true; echo x >>/etc/shadow", "pass", "a /etc/shadow"),
    ("ls && echo x >>/etc/group", "pass", "a /etc/group"),
    ("echo x | cat >>/etc/passwd", "pass", "a /etc/passwd"),
    (
        "for i in 1; do echo x >>/etc/passwd; done",
        "pass",
        "a /etc/passwd",
    ),
    (
        "if true; then echo x >>/etc/passwd; fi",
        "pass",
        "a /etc/passwd",
    ),
    ("echo x >>/etc/passwd 2>&1", "pass", "a /etc/passwd"),
    ("exec >>/etc/passwd", "pass", "a /etc/passwd"),
    ("env echo x >>/etc/passwd", "pass", "a /etc/passwd"),
    (
        "sh <<EOF\necho x >>/etc/passwd\nEOF",
        "pass",
        "a /etc/passwd",
    ),
    (
        "cat <<'EOF' | sh\necho x >>/etc/passwd\nEOF",
        "pass",
        "a /etc/passwd",
    ),
    ("echo x >> ./log", "pass", ""),
    ("echo x >> /tmp/x", "pass", ""),
    ("echo x >> log.txt", "pass", ""),
    ("echo \">> /etc/passwd\"", "pass", ""),
    ("echo '>> /etc/passwd'", "pass", ""),
    ("git log --grep='>> /etc/sudoers'", "ask", "a /etc/sudoers"),
    // ask -> pass, a false alarm: a comment, not a redirect.
    ("echo x >> notes # >> /etc/passwd", "ask", ""),
    // ask -> pass, a false alarm: data heredoc body.
    ("cat <<'EOF' > notes\necho x >> /etc/passwd\nEOF", "ask", ""),
    // ask -> pass, a false alarm: data heredoc body.
    ("cat > notes <<EOF\necho x >> /etc/group\nEOF", "ask", ""),
    ("cat /etc/passwd >> out.txt", "pass", ""),
    ("grep root /etc/passwd >> users.txt", "pass", ""),
    ("echo x >> /ETC/passwd", "pass", ""),
    // pass -> ask since #1350 (Day 298): `>>` reads `SENSITIVE_PATHS`, as
    // `tee -a` already did, so a shell startup file or /etc/hosts asks.
    ("echo x >> /etc/hosts", "pass", "a /etc/hosts"),
    ("echo x >> ~/.bashrc", "pass", "a ~/.bashrc"),
    ("echo x >> \"$X\"", "pass", ""),
    ("echo x >> /etc/$F", "pass", ""),
    // pass -> ask since #1350: /etc/group moved into `SENSITIVE_PATHS`.
    (
        "echo x > /etc/group",
        "pass",
        "File overwrite: redirecting output to '/etc/group'",
    ),
    ("echo x | tee -a /etc/group", "ask", "t /etc/group"),
    // ask -> pass since the tee slice (Day 295): the append goes to `log`.
    ("echo x | tee -a log; cat /etc/group", "ask", ""),
];

/// A census code as the full warning: `a FILE` (append), `t FILE` (tee, with
/// or without `-a`; the `ta` code for `tee -a` to the append list retired
/// with that list in #1350), `""` (no refusal) or the whole text of any other refusal.
fn append_census_want(code: &str) -> String {
    match code.split_once(' ') {
        Some(("a", f)) => format!("Privilege escalation risk: appending to critical file '{f}'"),
        Some(("t", f)) => format!("File write via tee: writing to sensitive path '{f}'"),
        _ => code.to_string(),
    }
}

#[test]
fn append_census_has_the_recorded_verdicts() {
    let mut wrong = Vec::new();
    for (cmd, before, code) in APPEND_CENSUS {
        let want = append_census_want(code);
        let got = crate::safety::analyze_bash_command(cmd).unwrap_or_default();
        if got != want {
            wrong.push(format!(
                "{cmd:?} (was {before}): want {want:?}, got {got:?}"
            ));
        }
    }
    let count = |b: &str, ask: bool| {
        APPEND_CENSUS
            .iter()
            .filter(|(_, x, w)| *x == b && w.is_empty() != ask)
            .count()
    };
    // (rows, pass -> ask, ask -> pass): the ask -> pass rows are the marked
    // false alarms (three at the append slice, a fourth, `tee -a log; cat
    // /etc/group`, at the tee slice); no redirect into the list loses its refusal.
    let flips = (
        APPEND_CENSUS.len(),
        count("pass", true),
        count("ask", false),
    );
    assert_eq!(flips, (81, 43, 4));
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// The home folder spelt out is read as home for appends too, as for
/// overwrites; a neighbour's folder, no home and a non-append redirect are not.
#[test]
fn an_absolute_home_append_is_read_as_home() {
    let home = Some("/home/u");
    let key = "Privilege escalation risk: appending to critical file '~/.ssh/authorized_keys'";
    for (cmd, h, want) in [
        ("cat k >> /home/u/.ssh/authorized_keys", home, Some(key)),
        ("cat k 2>>/home/u//.ssh/authorized_keys", home, Some(key)),
        ("cat k >> /home/u2/.ssh/authorized_keys", home, None),
        ("cat k >> /home/u/.ssh/authorized_keys", None, None),
        ("cat k > /home/u/.ssh/authorized_keys", home, None),
        ("cat < /home/u/.ssh/authorized_keys", home, None),
    ] {
        assert_eq!(
            redirect_append_reason(cmd, h).as_deref(),
            want,
            "{cmd:?} home {h:?}"
        );
    }
}

/// #1202 step 3, twelfth slice (Day 295): `tee` read off the argv
/// (`tee_reason`) instead of a text scan. (command, verdict at HEAD before
/// the slice, census code: `t FILE`, `ta FILE` or "" via
/// `append_census_want`). The "before" column was recorded by running the
/// deleted `check_tee_to_sensitive_paths` on every row, not typed. Of 61
/// rows, 16 ran unasked and now ask: 14 leaks (tab, quoted, `--app`,
/// `-i -a`, an option after the file, `//` and `/./`, `${HOME}`, `"$HOME"`,
/// `$HOME/.zshrc`, `.profile`, `.bash_profile`), plus the two marked rows
/// that are not leaks; 4 false alarms stop asking. Several ask -> ask rows
/// also lose junk from their warning (`'/etc/hosts)'` is now `'/etc/hosts'`).
/// Same lists and prefix match as before: `/etc/hostsfile.bak` still asks.
const TEE_CENSUS: &[(&str, &str, &str)] = &[
    ("echo x | tee /etc/hosts", "ask", "t /etc/hosts"),
    ("tee ~/.bashrc", "ask", "t ~/.bashrc"),
    ("tee -a /etc/hosts", "ask", "t /etc/hosts"),
    ("tee -a /etc/group", "ask", "t /etc/group"),
    ("echo x | tee -a /etc/group", "ask", "t /etc/group"),
    ("echo x | sudo tee /etc/hosts", "ask", "t /etc/hosts"),
    ("echo x | tee\t/etc/hosts", "pass", "t /etc/hosts"),
    ("echo x | tee \"/etc/hosts\"", "pass", "t /etc/hosts"),
    // pass -> ask, the safe direction: argv words are read after quote
    // removal, so a quoted `~` reads as home (bash would write `./~/.bashrc`).
    ("echo x | tee '~/.bashrc'", "pass", "t ~/.bashrc"),
    ("echo x | env tee /etc/hosts", "ask", "t /etc/hosts"),
    ("echo x | /usr/bin/tee /etc/hosts", "ask", "t /etc/hosts"),
    ("echo x | command tee /etc/hosts", "ask", "t /etc/hosts"),
    ("echo x | stdbuf -oL tee /etc/hosts", "ask", "t /etc/hosts"),
    (
        "echo x | sudo -u root tee /etc/sudoers",
        "ask",
        "t /etc/sudoers",
    ),
    ("echo x | tee -- /etc/hosts", "ask", "t /etc/hosts"),
    ("echo x | tee --append /etc/group", "ask", "t /etc/group"),
    ("echo x | tee --app /etc/group", "pass", "t /etc/group"),
    ("echo x | tee -ai /etc/group", "ask", "t /etc/group"),
    ("echo x | tee -a -p /etc/group", "ask", "t /etc/group"),
    ("echo x | tee -i -a /etc/group", "pass", "t /etc/group"),
    ("echo x | tee /etc/group -a", "pass", "t /etc/group"),
    ("echo x | tee /tmp/ok /etc/hosts", "ask", "t /etc/hosts"),
    ("echo x | tee -a log /etc/group", "ask", "t /etc/group"),
    ("echo x|tee /etc/hosts", "ask", "t /etc/hosts"),
    ("echo x | tee /etc//hosts", "pass", "t /etc/hosts"),
    ("echo x | tee /etc/./shadow", "pass", "t /etc/shadow"),
    ("echo x | tee /etc/ho\"sts\"", "pass", "t /etc/hosts"),
    ("echo $(echo x | tee /etc/hosts)", "ask", "t /etc/hosts"),
    ("echo `echo x | tee /etc/hosts`", "ask", "t /etc/hosts"),
    ("(echo x | tee /etc/hosts)", "ask", "t /etc/hosts"),
    ("{ echo x | tee /etc/hosts; }", "ask", "t /etc/hosts"),
    ("bash -c 'echo x | tee /etc/hosts'", "ask", "t /etc/hosts"),
    ("sh -c \"echo x|tee -a /etc/group\"", "ask", "t /etc/group"),
    (
        "sh <<EOF\necho x | tee /etc/hosts\nEOF",
        "ask",
        "t /etc/hosts",
    ),
    ("echo x | tee ${HOME}/.bashrc", "pass", "t $HOME/.bashrc"),
    ("echo x | tee \"$HOME\"/.bashrc", "pass", "t $HOME/.bashrc"),
    ("echo x | tee \"$HOME/.bashrc\"", "pass", "t $HOME/.bashrc"),
    ("echo x | tee $HOME/.zshrc", "pass", "t $HOME/.zshrc"),
    ("echo x | tee $HOME/.profile", "pass", "t $HOME/.profile"),
    (
        "echo x | tee $HOME/.bash_profile",
        "pass",
        "t $HOME/.bash_profile",
    ),
    (
        "echo x | tee -a \"$HOME/.ssh/authorized_keys\"",
        "ask",
        "t $HOME/.ssh/authorized_keys",
    ),
    (
        "echo x | tee -a ~/.ssh//authorized_keys",
        "ask",
        "t ~/.ssh/authorized_keys",
    ),
    (
        "echo x | tee /etc/sudoers.d/evil",
        "ask",
        "t /etc/sudoers.d/evil",
    ),
    (
        "echo x | tee /etc/hostsfile.bak",
        "ask",
        "t /etc/hostsfile.bak",
    ),
    ("echo tee /etc/hosts | sh", "ask", "t /etc/hosts"),
    ("echo \"tee /etc/hosts\"", "pass", ""),
    // pass -> ask, a new false alarm: a quoted argument with a space is
    // judged as a command line (`command_line_argument`, the rm slice's cost).
    ("grep 'tee ~/.bashrc' notes.md", "pass", "t ~/.bashrc"),
    ("printf '%s\\n' \"tee /etc/hosts\"", "pass", ""),
    ("git commit -m \"pipe to tee /etc/hosts\"", "pass", ""),
    // ask -> pass, a false alarm: grep reads /etc/hosts.
    ("grep tee /etc/hosts", "ask", ""),
    // ask -> pass, a false alarm: tee reads /etc/hosts, writes out.txt.
    ("tee out.txt < /etc/hosts", "ask", ""),
    // ask -> pass, a false alarm: cat reads /etc/passwd.
    ("cat /etc/passwd | tee -a users.txt", "ask", ""),
    // ask -> pass, a false alarm: the append goes to `log`.
    ("echo x | tee -a log; cat /etc/group", "ask", ""),
    ("echo x | tee /tmp/out", "pass", ""),
    ("echo x | tee -a build.log", "pass", ""),
    ("cat x | tee", "pass", ""),
    ("make 2>&1 | tee build.log", "pass", ""),
    ("echo x | tee /ETC/hosts", "pass", ""),
    ("echo x | tee \"$X\"", "pass", ""),
    ("echo x | tee /etc/$F", "pass", ""),
    ("echo x | tee -a /etc/hosts.d/x", "ask", "t /etc/hosts.d/x"),
];

#[test]
fn tee_census_has_the_recorded_verdicts() {
    let mut wrong = Vec::new();
    for (cmd, before, code) in TEE_CENSUS {
        let want = append_census_want(code);
        let got = crate::safety::analyze_bash_command(cmd).unwrap_or_default();
        if got != want {
            wrong.push(format!(
                "{cmd:?} (was {before}): want {want:?}, got {got:?}"
            ));
        }
    }
    let count = |b: &str, ask: bool| {
        TEE_CENSUS
            .iter()
            .filter(|(_, x, w)| *x == b && w.is_empty() != ask)
            .count()
    };
    // (rows, pass -> ask, ask -> pass): two of the 16 pass -> ask rows are
    // the marked quoted-`~` and grep rows; the 4 ask -> pass are false alarms.
    let flips = (TEE_CENSUS.len(), count("pass", true), count("ask", false));
    assert_eq!(flips, (61, 16, 4));
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// The home folder spelt out is read as home for a `tee` operand too, as
/// for redirects; a neighbour's folder, no home and a non-tee program are
/// not. Until #1350 a plain (non-append) `tee /etc/group` passed, because
/// /etc/group was only on the append list; it is in `SENSITIVE_PATHS` now,
/// so every `/etc/group` row asks with or without `-a`.
#[test]
fn tee_reads_an_absolute_home_operand_as_home() {
    let argv = |s: &str| s.split(' ').map(str::to_string).collect::<Vec<_>>();
    let home = Some("/home/u");
    let rc = "File write via tee: writing to sensitive path '/home/u/.bashrc'";
    let keys = "File write via tee: writing to sensitive path '/home/u/.ssh/authorized_keys'";
    let group = "File write via tee: writing to sensitive path '/etc/group'";
    for (cmd, h, want) in [
        ("tee /home/u/.bashrc", home, Some(rc)),
        ("tee -a /home/u//.ssh/authorized_keys", home, Some(keys)),
        ("tee /home/u2/.bashrc", home, None),
        ("tee /home/u/.bashrc", None, None),
        ("cat /home/u/.bashrc", home, None),
        ("tee /etc/group", home, Some(group)),
        ("tee -pa /etc/group", home, Some(group)),
        ("tee -- -a /etc/group", home, Some(group)),
        ("tee ~user/.bashrc", home, None),
    ] {
        assert_eq!(
            tee_reason(&argv(cmd), h).as_deref(),
            want,
            "{cmd:?} home {h:?}"
        );
    }
}

/// #1350 (Day 298): one operation, two spellings, one verdict. `>>` and
/// `tee -a` append to the same file, so for every `SENSITIVE_PATHS` member
/// (read from the const, not copied, so a new member is covered the day it
/// lands) every append spelling asks exactly when `tee -a` does. Before the
/// fix `>>` read the narrower `CRITICAL_APPEND_PATHS` and `>> /etc/hosts`,
/// `>> ~/.bashrc` and seven more members ran unasked. The near-misses must
/// still pass both ways: widening the list is not "ask for every append".
#[test]
fn append_by_redirect_and_by_tee_agree_on_every_sensitive_path() {
    let ask = |c: &str| crate::safety::analyze_bash_command(c).is_some();
    let near_misses = ["./notes.txt", "/tmp/x.log", "hosts", "notes/.bashrc"];
    let mut wrong = Vec::new();
    for p in crate::safety::SENSITIVE_PATHS.iter().chain(&near_misses) {
        let sensitive = !near_misses.contains(p);
        let tee = ask(&format!("echo x | tee -a {p}"));
        if tee != sensitive {
            wrong.push(format!("`tee -a {p}`: asks={tee}, want {sensitive}"));
        }
        for form in [
            format!("echo x >> {p}"),
            format!("echo x &>> {p}"),
            format!("echo x 2>> {p}"),
            format!("printf '%s\\n' x >>{p}"),
            format!("cat >> {p} <<EOF\nx\nEOF"),
        ] {
            if ask(&form) != tee {
                wrong.push(format!("{form:?}: asks={}, tee -a asks={tee}", !tee));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
