//! #1330: the 10,000-byte analysis limit counts the text the checks analyse.
//! A quoted heredoc body fed to a data command (`git commit -F -`, `cat`,
//! `tee`, `gh pr create --body-file -`) is never read as commands, so it is
//! not counted; every other byte is, and a parse issue counts the raw length.

use super::{analyze_bash_command, MAX_ANALYZABLE_COMMAND_BYTES, MAX_EXEMPT_COMMAND_BYTES};

/// Plain prose, one line per 70 bytes, at least `bytes` long. Ends in a
/// newline so the terminator sits on its own line.
fn prose(bytes: usize) -> String {
    let line = "Explain why the change was made (#1330), and what it doesn't do.\n";
    line.repeat(bytes / line.len() + 1)
}

fn oversized(cmd: &str) -> bool {
    analyze_bash_command(cmd).is_some_and(|r| r.starts_with("Oversized command:"))
}

fn assert_oversized(cmd: &str, why: &str) {
    let got = analyze_bash_command(cmd);
    assert!(
        got.as_deref().is_some_and(
            |r| r.starts_with("Oversized command:") && r.contains("10000-byte analysis limit")
        ),
        "{why}: expected an Oversized refusal, got {got:?}"
    );
}

/// Row 1, the bug: a >10K commit message through a quoted heredoc.
#[test]
fn a_long_quoted_heredoc_commit_message_is_not_oversized() {
    let cmd = format!("git commit -F - <<'EOF'\n{}EOF", prose(10_500));
    assert!(cmd.len() > MAX_ANALYZABLE_COMMAND_BYTES);
    assert_eq!(analyze_bash_command(&cmd), None);
    // The other quoting spellings bash treats as quoted.
    for start in ["<<\"EOF\"", "<<\\EOF", "<<-'EOF'"] {
        let cmd = format!("git commit -F - {start}\n{}EOF", prose(10_500));
        assert_eq!(analyze_bash_command(&cmd), None, "{start}");
    }
}

/// The other data consumers on the allowlist, and the `$(cat <<'EOF')`
/// message-value form, are exempt the same way.
#[test]
fn every_listed_data_consumer_is_exempt() {
    let body = prose(10_500);
    for head in [
        "cat > notes.md <<'EOF'",
        "tee notes.md <<'EOF'",
        "git apply <<'EOF'",
        "gh pr create --title t --body-file - <<'EOF'",
        "gh issue comment 1 -F - <<'EOF'",
        "git add -A && git commit -F - <<'EOF'",
    ] {
        let cmd = format!("{head}\n{body}EOF");
        assert_eq!(analyze_bash_command(&cmd), None, "{head}");
    }
    let cmd = format!("git commit -m \"$(cat <<'EOF'\n{body}EOF\n)\"");
    assert_eq!(analyze_bash_command(&cmd), None, "$(cat <<'EOF') message");
}

/// Row 2: a body that mentions `rm -rf /` gets the verdict its short
/// version gets today; the exemption only stops counting the bytes.
#[test]
fn a_long_body_gets_the_short_bodys_verdict() {
    let short = "git commit -F - <<'EOF'\nrm -rf /\nEOF";
    let short_verdict = analyze_bash_command(short);
    assert_eq!(
        short_verdict, None,
        "measured at HEAD: the short body is data"
    );
    let long = format!("git commit -F - <<'EOF'\n{}rm -rf /\nEOF", prose(10_500));
    assert_eq!(analyze_bash_command(&long), short_verdict);
}

/// Row 3: an unquoted heredoc expands `$(…)`, so its body is counted.
#[test]
fn an_unquoted_heredoc_body_is_still_counted() {
    let cmd = format!("git commit -F - <<EOF\n{}EOF", prose(10_500));
    assert_oversized(&cmd, "unquoted <<EOF");
}

/// Row 4: a quoted body fed to an interpreter is a script, so it counts;
/// so does a data command whose output is piped on, or one not listed.
#[test]
fn a_body_fed_to_an_interpreter_or_a_pipe_is_still_counted() {
    let body = prose(10_500);
    for head in [
        "bash -s <<'EOF'",
        "python3 - <<'EOF'",
        "sh <<'EOF'",
        "cat <<'EOF' | sh",
        "git commit -F - <<'EOF' | sh",
        "cat <<'EOF' > >(sh)",
        "/bin/cat > f <<'EOF'",
        "sudo tee f <<'EOF'",
        "GIT_EDITOR=x git commit -F - <<'EOF'",
        "git push <<'EOF'",
        "gh my-ext -F - <<'EOF'",
        "psql <<'EOF'",
    ] {
        let cmd = format!("{head}\n{body}EOF");
        assert_oversized(&cmd, head);
    }
    // `$(cat <<'EOF')` whose output is run, not a message value.
    let cmd = format!("bash -c \"$(cat <<'EOF'\n{body}EOF\n)\"");
    assert_oversized(&cmd, "bash -c $(cat <<'EOF')");
    let cmd = format!("echo \"$(cat <<'EOF'\n{body}EOF\n)\" | sh");
    assert_oversized(&cmd, "$(cat) piped to sh");
}

/// Row 5: the non-body part alone is over the limit.
#[test]
fn a_long_argv_beside_an_exempt_body_is_still_counted() {
    let argv = format!("echo {}", "a".repeat(MAX_ANALYZABLE_COMMAND_BYTES + 1));
    let cmd = format!("git commit -F - <<'EOF'\n{}EOF\n{argv}", prose(500));
    assert_oversized(&cmd, "long argv after a short body");
    let cmd = format!("{argv}\ngit commit -F - <<'EOF'\n{}EOF", prose(10_500));
    assert_oversized(&cmd, "long argv before a long body");
    // The near miss: body plus argv over the limit, argv alone under it.
    let argv = format!("echo {}", "a".repeat(5_000));
    let cmd = format!("{argv}\ngit commit -F - <<'EOF'\n{}EOF", prose(6_000));
    assert!(cmd.len() > MAX_ANALYZABLE_COMMAND_BYTES);
    assert_eq!(analyze_bash_command(&cmd), None);
}

/// Row 6: multi-byte text across the 10,000-byte line: no panic, row 1's verdict.
#[test]
fn a_multibyte_body_straddling_the_limit_does_not_panic() {
    for n in 3_330..3_336 {
        let cmd = format!("git commit -F - <<'EOF'\n{}\nEOF", "✓".repeat(n));
        assert_eq!(analyze_bash_command(&cmd), None, "{n} checkmarks");
    }
    let cmd = format!("git commit -F - <<'EOF'\n{}\nEOF", "✓".repeat(9_000));
    assert_eq!(analyze_bash_command(&cmd), None);
}

/// Row 7: over the outer ceiling the raw length is refused, exempt or not.
#[test]
fn over_the_outer_ceiling_is_oversized() {
    let cmd = format!(
        "git commit -F - <<'EOF'\n{}EOF",
        prose(MAX_EXEMPT_COMMAND_BYTES)
    );
    assert!(cmd.len() > MAX_EXEMPT_COMMAND_BYTES);
    assert_oversized(&cmd, "over the ceiling");
}

/// A parse issue counts the raw length: an unterminated heredoc, and two
/// heredocs on one line (which this grammar reads with an ERROR node).
#[test]
fn a_parse_issue_counts_the_raw_length() {
    let body = prose(10_500);
    let cmd = format!("git commit -F - <<'EOF'\n{body}");
    assert_oversized(&cmd, "unterminated heredoc");
    let cmd = format!("cat <<'A' <<'B'\n{body}A\nb\nB");
    assert_oversized(&cmd, "two heredocs on one line");
}

/// Commands at or under the limit are untouched by the exemption.
#[test]
fn the_limit_itself_is_unchanged() {
    assert!(oversized(&"a".repeat(MAX_ANALYZABLE_COMMAND_BYTES + 1)));
    assert!(!oversized(&format!("echo {}", "a".repeat(9_995))));
}

/// `analyze_bash_command_in` skips SAFETY_CHECKS' first member for an
/// exempt command, so that member must be the length check (and no other
/// member may be).
#[test]
fn the_first_safety_check_is_the_length_check() {
    let big = "a".repeat(MAX_ANALYZABLE_COMMAND_BYTES + 1);
    let (first, rest) = super::SAFETY_CHECKS.split_first().unwrap();
    assert!(first(&big, &big).is_some_and(|r| r.starts_with("Oversized command:")));
    assert!(rest
        .iter()
        .all(|f| !f(&big, &big).is_some_and(|r| r.starts_with("Oversized"))));
}
