//! Tests for `git_commit_msg.rs`: pure renames are named as moves (Day 281,
//! specimen 18f574bb). A sibling file so the module stays under the size gate.

use super::*;

// ---- Pure renames: name the move, not `update code` --------------------------
//
// Specimen: commit 18f574bb, written by this very helper, read
// `feat(tty-width): update code` for a diff that only did
// `probes/{ => retired}/tty-width.sh` — 0 insertions, 0 deletions. Every fixture
// below is verbatim `git diff --cached` output after a real `git mv` in a scratch
// repo (git 2.x, rename detection on by default), not hand-typed.

/// The specimen itself: a file moved into another directory, content identical.
#[test]
fn pure_rename_is_a_move_not_update_code() {
    let diff = "\
diff --git a/probes/tty-width.sh b/probes/retired/tty-width.sh
similarity index 100%
rename from probes/tty-width.sh
rename to probes/retired/tty-width.sh
";
    assert_eq!(
        generate_commit_message(diff),
        "refactor(tty-width): move tty-width.sh to probes/retired/"
    );
}

/// Same directory, new name: that is a rename, and says so.
#[test]
fn pure_rename_in_place_says_rename() {
    let diff = "\
diff --git a/a.rs b/b.rs
similarity index 100%
rename from a.rs
rename to b.rs
";
    assert_eq!(
        generate_commit_message(diff),
        "refactor(b): rename a.rs to b.rs"
    );
}

/// New directory AND new name: the destination path carries both facts.
#[test]
fn pure_rename_across_directories_names_the_new_path() {
    let diff = "\
diff --git a/src/old.rs b/lib/new.rs
similarity index 100%
rename from src/old.rs
rename to lib/new.rs
";
    assert_eq!(
        generate_commit_message(diff),
        "refactor(new): move old.rs to lib/new.rs"
    );
}

/// Moving up to the top level has no directory to print, so it is named.
#[test]
fn pure_rename_to_the_top_level_is_named() {
    let diff = "\
diff --git a/src/a.rs b/a.rs
similarity index 100%
rename from src/a.rs
rename to a.rs
";
    assert_eq!(
        generate_commit_message(diff),
        "refactor(a): move a.rs to the repository root"
    );
}

/// Several files sharing one destination directory: `move N files to <dir>/`.
#[test]
fn pure_renames_sharing_a_destination_are_counted() {
    let diff = "\
diff --git a/src/one.rs b/lib/one.rs
similarity index 100%
rename from src/one.rs
rename to lib/one.rs
diff --git a/src/two.rs b/lib/two.rs
similarity index 100%
rename from src/two.rs
rename to lib/two.rs
";
    assert_eq!(
        generate_commit_message(diff),
        "refactor(one, two): move 2 files to lib/"
    );
}

/// Past the >3-file threshold too: the `update X (+N more)` focus line has no
/// changed lines to focus on, so the move wins there as well.
#[test]
fn many_pure_renames_still_say_move() {
    let mut diff = String::new();
    for n in 1..=5 {
        diff.push_str(&format!(
            "diff --git a/src/m{n}.rs b/lib/m{n}.rs\nsimilarity index 100%\n\
             rename from src/m{n}.rs\nrename to lib/m{n}.rs\n"
        ));
    }
    assert_eq!(
        generate_commit_message(&diff),
        "refactor(5 files): move 5 files to lib/"
    );
}

/// The type still follows the category: a moved script is a chore, a moved doc
/// is docs. Only the production-code arm changes (`feat` → `refactor`), because a
/// move adds no behaviour — it reshapes where code lives.
#[test]
fn pure_rename_keeps_the_path_category_for_the_type() {
    let script = "\
diff --git a/scripts/a.sh b/scripts/old/a.sh
similarity index 100%
rename from scripts/a.sh
rename to scripts/old/a.sh
";
    assert_eq!(
        generate_commit_message(script),
        "chore(a): move a.sh to scripts/old/"
    );
}

/// Near-miss: a rename beside an ordinary edit is not a pure move, so the old
/// shape is byte-identical (the edit is what the commit is about).
#[test]
fn rename_beside_an_edit_is_not_a_pure_move() {
    let diff = "\
diff --git a/a.rs b/b.rs
similarity index 100%
rename from a.rs
rename to b.rs
diff --git a/src/main.rs b/src/main.rs
index 94954ab..8b14c4f 100644
--- a/src/main.rs
+++ b/src/main.rs
@@ -1,2 +1,3 @@
 hello
+more
";
    assert_eq!(generate_commit_message(diff), "feat(b, main): add changes");
}

/// Near-miss: a rename that also flips the mode is not content-only, so a `move`
/// summary would hide the chmod. It keeps the old shape.
#[test]
fn rename_with_a_mode_change_is_not_a_pure_move() {
    let diff = "\
diff --git a/a.sh b/b.sh
old mode 100644
new mode 100755
similarity index 100%
rename from a.sh
rename to b.sh
";
    assert_eq!(generate_commit_message(diff), "feat(b): update code");
}

/// Near-miss: a copy is not a move — the source still exists.
#[test]
fn a_copy_is_not_a_move() {
    let diff = "\
diff --git a/a.rs b/b.rs
similarity index 100%
copy from a.rs
copy to b.rs
";
    assert_eq!(generate_commit_message(diff), "feat(b): update code");
}

/// Near-miss: an ambiguous header after a readable pure rename must not lend its
/// `rename from/to` lines to the first file; with a header unread, the move
/// summary is withheld rather than guessed.
#[test]
fn an_unreadable_header_withholds_the_move_summary() {
    let diff = "\
diff --git a/a.rs b/b.rs
similarity index 100%
rename from a.rs
rename to b.rs
diff --git a/has b/one.rs b/has b/two.rs
similarity index 100%
rename from has b/one.rs
rename to has b/two.rs
";
    assert_eq!(generate_commit_message(diff), "feat(b): update code");
}
