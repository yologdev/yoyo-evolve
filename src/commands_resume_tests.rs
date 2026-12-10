//! `/resume` (#1312 slice 2): the shelf listing, the pick, and the restore
//! through `/load`'s path, over a temp directory.

use super::*;
use crate::commands_todo::{save_session_todos, todo_add, todo_clear, todo_list};
use serial_test::serial;

const OLDER: &str = "20261209T200000-1.json";
const NEWER: &str = "20261209T220000-2.json";
/// 2026-12-10 01:00:00 UTC: OLDER is 5h old, NEWER 3h.
const NOW: u64 = 1_796_864_400;

fn tmp() -> tempfile::TempDir {
    tempfile::Builder::new()
        .prefix("yoyo_resume_")
        .tempdir()
        .unwrap()
}

fn agent_with(texts: &[&str]) -> Agent {
    let mut agent = Agent::from_provider(
        yoagent::provider::AnthropicProvider,
        yoagent::provider::ModelConfig::mock(),
    )
    .with_api_key("test-key");
    for t in texts {
        agent.append_message(AgentMessage::Llm(Message::User {
            content: vec![Content::Text {
                text: t.to_string(),
            }],
            timestamp: 0,
        }));
    }
    agent
}

/// Store a session made by the real writer (`save_messages`), not typed JSON.
fn shelve(root: &Path, name: &str, texts: &[&str]) -> PathBuf {
    let json = agent_with(texts).save_messages().unwrap();
    session_store::store_session_as(root, name, &json).unwrap()
}

fn first_texts(agent: &Agent) -> Vec<String> {
    agent
        .messages()
        .iter()
        .filter_map(|m| match m {
            AgentMessage::Llm(Message::User { content, .. }) => match &content[0] {
                Content::Text { text } => Some(text.clone()),
                _ => None,
            },
            _ => None,
        })
        .collect()
}

#[test]
fn lists_sessions_newest_first_with_age_count_and_first_line() {
    let dir = tmp();
    shelve(
        dir.path(),
        OLDER,
        &["fix the parser\nsecond line", "and more"],
    );
    shelve(dir.path(), NEWER, &["write the docs"]);
    let shelf = list_shelf(dir.path());
    let out = format_shelf(&shelf, NOW);
    assert!(
        out.contains("    1. 3h ago · 1 message · write the docs\n"),
        "{out}"
    );
    assert!(
        out.contains("    2. 5h ago · 2 messages · fix the parser\n"),
        "{out}"
    );
    assert!(out.contains("/resume <n> restores one"), "{out}");
}

#[test]
fn first_line_is_cut_on_a_char_boundary() {
    let dir = tmp();
    let long = "✓".repeat(200);
    shelve(dir.path(), NEWER, &[&long]);
    let out = format_shelf(&list_shelf(dir.path()), NOW);
    let want = format!("· {}…\n", "✓".repeat(FIRST_LINE_CHARS));
    assert!(out.contains(&want), "{out}");
}

#[test]
fn empty_shelf_says_so_and_points_at_load() {
    let dir = tmp();
    let out = format_shelf(&list_shelf(dir.path()), NOW);
    assert!(
        out.contains("No saved sessions in .yoyo/sessions/"),
        "{out}"
    );
    assert!(out.contains("/load <path>"), "{out}");
    assert!(pick(&[], "1").unwrap_err().contains("no saved sessions"));
}

#[test]
#[serial]
fn bare_resume_with_one_readable_session_restores_it_and_keeps_the_current() {
    let dir = tmp();
    let root = dir.path();
    let only = shelve(root, NEWER, &["only one"]);
    todo_clear();
    todo_add("from the only session");
    assert_eq!(save_session_todos(&only), None);
    todo_clear();
    todo_add("current todo");

    let (path, note) = sole_readable(&list_shelf(root), NOW).unwrap();
    assert_eq!(path, only);
    assert!(
        note.contains(
            "Restoring the only saved session in .yoyo/sessions/: 3h ago · 1 message · only one\n"
        ),
        "{note}"
    );
    assert!(!note.contains("also there"), "{note}");

    let mut agent = agent_with(&["current work"]);
    assert!(resume_in(&mut agent, "", root, NOW));
    assert_eq!(first_texts(&agent), vec!["only one"]);
    let todos: Vec<String> = todo_list().into_iter().map(|t| t.description).collect();
    assert_eq!(todos, vec!["from the only session"]);
    // The previous conversation went on the shelf first.
    let shelf = list_shelf(root);
    assert_eq!(shelf.len(), 2);
    let (count, first) = shelf[0].summary.clone().unwrap();
    assert_eq!((count, first.as_str()), (1, "current work"));
    assert!(!root.join(crate::cli::AUTO_SAVE_SESSION_PATH).exists());
    todo_clear();
}

#[test]
fn bare_resume_with_two_sessions_only_lists() {
    let dir = tmp();
    shelve(dir.path(), OLDER, &["a"]);
    shelve(dir.path(), NEWER, &["b"]);
    assert!(sole_readable(&list_shelf(dir.path()), NOW).is_none());
    let mut agent = agent_with(&["current"]);
    assert!(!resume_in(&mut agent, "", dir.path(), NOW));
    assert_eq!(first_texts(&agent), vec!["current"]);
    assert_eq!(list_shelf(dir.path()).len(), 2, "nothing was stored");
}

#[test]
fn bare_resume_with_no_sessions_changes_nothing() {
    let dir = tmp();
    assert!(sole_readable(&list_shelf(dir.path()), NOW).is_none());
    let mut agent = agent_with(&["current"]);
    assert!(!resume_in(&mut agent, "", dir.path(), NOW));
    assert_eq!(first_texts(&agent), vec!["current"]);
    assert!(list_shelf(dir.path()).is_empty(), "nothing was stored");
}

#[test]
#[serial]
fn bare_resume_with_one_readable_and_one_corrupt_restores_the_readable() {
    let dir = tmp();
    let root = dir.path();
    let good = shelve(root, OLDER, &["good"]);
    std::fs::write(root.join(SESSIONS_DIR).join(NEWER), "{not json").unwrap();
    let (path, note) = sole_readable(&list_shelf(root), NOW).unwrap();
    assert_eq!(path, good);
    assert!(note.contains("5h ago · 1 message · good\n"), "{note}");
    // The skipped file is still named, so the user knows it exists.
    assert!(
        note.contains(&format!(
            "also there: 3h ago · {NEWER} (unreadable — skipped)\n"
        )),
        "{note}"
    );
    let mut agent = agent_with(&[]);
    assert!(resume_in(&mut agent, "", root, NOW));
    assert_eq!(first_texts(&agent), vec!["good"]);
    todo_clear();
}

#[test]
fn corrupt_file_is_listed_as_skipped_and_cannot_be_picked() {
    let dir = tmp();
    shelve(dir.path(), OLDER, &["good"]);
    std::fs::write(dir.path().join(SESSIONS_DIR).join(NEWER), "{not json").unwrap();
    let shelf = list_shelf(dir.path());
    let out = format_shelf(&shelf, NOW);
    assert!(
        out.contains(&format!("    1. 3h ago · {NEWER} (unreadable — skipped)\n")),
        "{out}"
    );
    // The one readable row is number 2 (a bare /resume restores it, see
    // bare_resume_with_one_readable_and_one_corrupt_restores_the_readable).
    assert!(out.contains("    2. 5h ago · 1 message · good\n"), "{out}");
    let err = pick(&shelf, "1").unwrap_err();
    assert!(err.contains("unreadable and can't be restored"), "{err}");
    let mut agent = agent_with(&["current"]);
    assert!(!resume_in(&mut agent, "1", dir.path(), NOW));
    assert_eq!(first_texts(&agent), vec!["current"], "nothing changed");
    assert_eq!(list_shelf(dir.path()).len(), 2, "nothing was stored");
}

#[test]
fn bad_numbers_change_nothing() {
    let dir = tmp();
    shelve(dir.path(), NEWER, &["s"]);
    let shelf = list_shelf(dir.path());
    for arg in ["0", "2", "x", "-1"] {
        assert!(pick(&shelf, arg).is_err(), "{arg}");
    }
    assert!(pick(&shelf, "2").unwrap_err().contains("pick 1 to 1"));
    assert!(pick(&shelf, "x").unwrap_err().contains("not 'x'"));
    let mut agent = agent_with(&["current"]);
    assert!(!resume_in(&mut agent, "7", dir.path(), NOW));
    assert_eq!(first_texts(&agent), vec!["current"]);
    assert_eq!(list_shelf(dir.path()).len(), 1);
}

#[test]
#[serial]
fn resume_2_keeps_the_current_conversation_then_restores_the_older_with_its_todos() {
    let dir = tmp();
    let root = dir.path();
    let older = shelve(root, OLDER, &["older session"]);
    shelve(root, NEWER, &["newer session"]);
    todo_clear();
    todo_add("from the older session");
    assert_eq!(save_session_todos(&older), None);
    todo_clear();
    todo_add("current todo");

    let mut agent = agent_with(&["current work"]);
    assert!(resume_in(&mut agent, "2", root, NOW));
    assert_eq!(first_texts(&agent), vec!["older session"]);
    let todos: Vec<String> = todo_list().into_iter().map(|t| t.description).collect();
    assert_eq!(todos, vec!["from the older session"]);

    // The current conversation was stored first: a third file, newest, with
    // its todo list beside it.
    let shelf = list_shelf(root);
    assert_eq!(shelf.len(), 3);
    let (count, first) = shelf[0].summary.clone().unwrap();
    assert_eq!((count, first.as_str()), (1, "current work"));
    let sidecar = crate::commands_todo::todos_sidecar_path(&shelf[0].path);
    assert!(std::fs::read_to_string(sidecar)
        .unwrap()
        .contains("current todo"));
    // --continue's file is not /resume's to write.
    assert!(!root.join(crate::cli::AUTO_SAVE_SESSION_PATH).exists());
    todo_clear();
}

#[test]
#[serial]
fn empty_conversation_is_not_stored_and_a_full_shelf_keeps_the_pick() {
    let dir = tmp();
    let root = dir.path();
    for i in 0..session_store::KEEP_SESSIONS {
        shelve(root, &format!("202612{:02}T000000-1.json", i + 1), &["x"]);
    }
    shelve(root, "20261101T000000-1.json", &["the oldest"]);
    let n = list_shelf(root).len();
    let mut agent = agent_with(&[]);
    assert!(resume_in(&mut agent, &n.to_string(), root, NOW));
    assert_eq!(first_texts(&agent), vec!["the oldest"]);
    assert_eq!(list_shelf(root).len(), n, "empty conversation not stored");
    // With a conversation, the last row is still the one restored: `n` names
    // the list as shown (picked before the store), and no prune runs in
    // between to delete the pick from a full shelf.
    let mut agent = agent_with(&["busy"]);
    assert!(resume_in(&mut agent, &n.to_string(), root, NOW));
    assert_eq!(first_texts(&agent), vec!["the oldest"]);
    assert_eq!(list_shelf(root).len(), n + 1);
    todo_clear();
}

#[test]
fn a_file_name_with_or_without_json_picks_that_session() {
    let dir = tmp();
    let older = shelve(dir.path(), OLDER, &["a"]);
    shelve(dir.path(), NEWER, &["b"]);
    let shelf = list_shelf(dir.path());
    assert_eq!(pick(&shelf, OLDER).unwrap(), older);
    assert_eq!(
        pick(&shelf, OLDER.strip_suffix(".json").unwrap()).unwrap(),
        older
    );
    // Near-miss: a stem prefix is not a name.
    assert!(pick(&shelf, "20261209T200000").is_err());
}
