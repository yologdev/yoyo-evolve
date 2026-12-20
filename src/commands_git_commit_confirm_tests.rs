//! #1346: `/commit`'s `(y)es / (n)o / (e)dit` prompt. End of input is not an answer, so it must
//! never commit; Enter (an empty *line*) stays yes. Rows are near-misses on purpose: `Ok(1), "\n"`
//! and `Ok(0), ""` both trim to `""` and differ only in whether a line was read.

use super::{commit_confirm_answer, CommitAnswer};
use std::io;

#[test]
fn enter_is_yes_but_end_of_input_is_no_input() {
    let rows: &[(usize, &str, CommitAnswer)] = &[
        (1, "\n", CommitAnswer::Yes),
        (2, "y\n", CommitAnswer::Yes),
        (4, "YES\n", CommitAnswer::Yes),
        (2, "n\n", CommitAnswer::No),
        (2, "e\n", CommitAnswer::Edit),
        (5, "Edit\n", CommitAnswer::Edit),
        (6, "maybe\n", CommitAnswer::No),
        // Whitespace-only trims to "" — Enter, as it was before #1346. Pinned, not endorsed.
        (3, "  \n", CommitAnswer::Yes),
        // A last line with no newline before EOF is still a line that was read.
        (1, "y", CommitAnswer::Yes),
        (0, "", CommitAnswer::NoInput),
    ];
    for (read, line, want) in rows {
        assert_eq!(
            commit_confirm_answer(Ok(*read), line),
            *want,
            "read=Ok({read}) line={line:?}"
        );
    }
}

#[test]
fn a_read_error_is_not_consent() {
    let err = io::Error::new(
        io::ErrorKind::InvalidData,
        "stream did not contain valid UTF-8",
    );
    assert_eq!(commit_confirm_answer(Err(err), ""), CommitAnswer::NoInput);
    // Even if a partial buffer happens to say yes, a failed read is not an answer.
    let err = io::Error::other("broken pipe");
    assert_eq!(
        commit_confirm_answer(Err(err), "y\n"),
        CommitAnswer::NoInput
    );
}
