//! `/resume` (#1312, slice 2): pick a saved session of this directory from
//! the shelf `session_store` keeps in `.yoyo/sessions/`.
//!
//! `/resume` lists the shelf newest first, or, when exactly one session on it
//! is readable, restores that one as `/resume <n>` would. `/resume <n>` first keeps the
//! current conversation (if any) as a new shelf file, then restores session
//! `n` through `commands_session::load_session_from`, the same code `/load`
//! runs, so there is one restore path. `.yoyo/last-session.json` (what
//! `--continue` reads) is never written here; it stays a copy of the newest
//! *exit* save.

use crate::format::{truncate_with_ellipsis, DIM, RED, RESET};
use crate::session_store::{self, SESSIONS_DIR};
use std::path::{Path, PathBuf};
use yoagent::agent::Agent;
use yoagent::types::{AgentMessage, Content, Message};

/// How many characters of a session's first user line a row shows.
const FIRST_LINE_CHARS: usize = 60;

/// One shelf file, newest first. `summary` is `None` when the file can't be
/// read or isn't a session; such a row is shown but can't be picked.
#[derive(Debug)]
pub struct ShelfEntry {
    pub path: PathBuf,
    pub summary: Option<(usize, String)>,
}

/// `(message count, first user line)` of a session file's contents, or
/// `None` if it doesn't parse as the message list `/save` writes.
fn summarize(json: &str) -> Option<(usize, String)> {
    let messages: Vec<AgentMessage> = serde_json::from_str(json).ok()?;
    let first = messages
        .iter()
        .find_map(|m| match m {
            AgentMessage::Llm(Message::User { content, .. }) => {
                content.iter().find_map(|c| match c {
                    Content::Text { text } => text.lines().map(str::trim).find(|l| !l.is_empty()),
                    _ => None,
                })
            }
            _ => None,
        })
        .unwrap_or("(no user message)");
    Some((
        messages.len(),
        truncate_with_ellipsis(first, FIRST_LINE_CHARS),
    ))
}

/// The shelf under `root`, newest first (ordered by the file-name stamp).
pub fn list_shelf(root: &Path) -> Vec<ShelfEntry> {
    session_store::session_files_newest_first(root)
        .into_iter()
        .map(|path| {
            let summary = std::fs::read_to_string(&path)
                .ok()
                .and_then(|j| summarize(&j));
            ShelfEntry { path, summary }
        })
        .collect()
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// "3h ago" from the file's stamp, measured at `now` (unix seconds).
fn age_label(path: &Path, now: u64) -> String {
    match session_store::stamp_secs(&file_name(path)) {
        Some(t) => crate::banner::format_session_age(now.saturating_sub(t)),
        None => "unknown time".to_string(),
    }
}

/// One list row: "3h ago · 12 messages · <first user line>", or the file
/// name marked unreadable.
fn row(e: &ShelfEntry, now: u64) -> String {
    let age = age_label(&e.path, now);
    match &e.summary {
        Some((1, first)) => format!("{age} · 1 message · {first}"),
        Some((n, first)) => format!("{age} · {n} messages · {first}"),
        None => format!("{age} · {} (unreadable — skipped)", file_name(&e.path)),
    }
}

/// #1312: when the shelf holds exactly one readable session, a bare
/// `/resume` restores it. Returns that session's path and the note to print
/// (which session, plus any unreadable files skipped so the user knows they
/// exist); `None` for zero or two-plus readable sessions, which list instead.
pub fn sole_readable(shelf: &[ShelfEntry], now: u64) -> Option<(PathBuf, String)> {
    let mut readable = shelf.iter().filter(|e| e.summary.is_some());
    let only = readable.next()?;
    if readable.next().is_some() {
        return None;
    }
    let mut note = format!(
        "{DIM}  Restoring the only saved session in {SESSIONS_DIR}/: {}\n",
        row(only, now)
    );
    for e in shelf.iter().filter(|e| e.summary.is_none()) {
        note.push_str(&format!("  also there: {}\n", row(e, now)));
    }
    note.push_str(&RESET.to_string());
    Some((only.path.clone(), note))
}

/// What `/resume` with no argument prints.
pub fn format_shelf(shelf: &[ShelfEntry], now: u64) -> String {
    if shelf.is_empty() {
        return format!(
            "{DIM}  No saved sessions in {SESSIONS_DIR}/ yet. Each REPL exit keeps one here;\n  \
             to restore a session file from elsewhere, use /load <path>.{RESET}\n\n"
        );
    }
    let mut out = format!("{DIM}  Saved sessions in {SESSIONS_DIR}/, newest first:\n");
    for (i, e) in shelf.iter().enumerate() {
        out.push_str(&format!("  {:>3}. {}\n", i + 1, row(e, now)));
    }
    let readable = shelf.iter().filter(|e| e.summary.is_some()).count();
    // Exactly one readable session is restored by a bare `/resume` (#1312),
    // so this listing is only printed for zero or two-plus.
    match readable {
        0 => out.push_str("  None of these can be restored.\n"),
        _ => out.push_str("  /resume <n> restores one"),
    }
    if readable > 0 {
        out.push_str(" (the current conversation is kept here first).\n");
    }
    out.push_str(&format!("{RESET}\n"));
    out
}

/// The shelf file `/resume <arg>` names (a list number, or a file name with
/// or without `.json`), or why it can't be restored.
pub fn pick(shelf: &[ShelfEntry], arg: &str) -> Result<PathBuf, String> {
    if shelf.is_empty() {
        return Err(format!(
            "no saved sessions in {SESSIONS_DIR}/ to resume. Use /load <path> for a file elsewhere."
        ));
    }
    let named = shelf.iter().position(|e| {
        let f = file_name(&e.path);
        f == arg || f.strip_suffix(".json") == Some(arg)
    });
    let i = match (named, arg.parse::<usize>()) {
        (Some(i), _) => i,
        (None, Ok(n)) if (1..=shelf.len()).contains(&n) => n - 1,
        (None, Ok(n)) => {
            return Err(format!(
                "no session {n}: pick 1 to {}. Nothing changed.",
                shelf.len()
            ))
        }
        (None, Err(_)) => {
            return Err(format!(
                "/resume takes a number or a file name from the list, not '{arg}'. \
                 Run /resume to see the list."
            ))
        }
    };
    let entry = &shelf[i];
    if entry.summary.is_none() {
        return Err(format!(
            "session {} ({}) is unreadable and can't be restored. Nothing changed.",
            i + 1,
            file_name(&entry.path)
        ));
    }
    Ok(entry.path.clone())
}

/// `/resume [n|id]` in the current directory.
/// Returns true when a session was restored.
pub fn handle_resume(agent: &mut Agent, input: &str) -> bool {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let arg = input.strip_prefix("/resume").unwrap_or("").trim();
    resume_in(agent, arg, Path::new("."), now)
}

fn resume_in(agent: &mut Agent, arg: &str, root: &Path, now: u64) -> bool {
    let shelf = list_shelf(root);
    let target = if arg.is_empty() {
        match sole_readable(&shelf, now) {
            Some((path, note)) => {
                print!("{note}");
                path
            }
            None => {
                print!("{}", format_shelf(&shelf, now));
                return false;
            }
        }
    } else {
        match pick(&shelf, arg) {
            Ok(p) => p,
            Err(msg) => {
                eprintln!("{RED}  {msg}{RESET}\n");
                return false;
            }
        }
    };
    // A restore replaces the conversation, so keep the current one first,
    // with its todo sidecar the way an exit save does. No prune here: the
    // next exit save prunes, and pruning now could delete the file the user
    // just picked.
    if !agent.messages().is_empty() {
        let kept = agent
            .save_messages()
            .map_err(|e| e.to_string())
            .and_then(|json| session_store::store_session(root, &json));
        match kept {
            Ok(path) => {
                println!(
                    "{DIM}  current conversation ({} messages) kept as {SESSIONS_DIR}/{}{RESET}",
                    agent.messages().len(),
                    file_name(&path)
                );
                if let Some(w) = crate::commands_todo::save_session_todos(&path) {
                    eprintln!("{w}");
                }
            }
            Err(e) => {
                eprintln!(
                    "{RED}  could not keep the current conversation ({e}); nothing was restored. \
                     Save it with /save <path> first.{RESET}\n"
                );
                return false;
            }
        }
    }
    crate::commands_session::load_session_from(agent, &target.to_string_lossy())
}

#[cfg(test)]
#[path = "commands_resume_tests.rs"]
mod commands_resume_tests;
