//! Git-related functions: staging, committing, branch detection, and `/git` subcommands.

use crate::format::*;

/// Git subcommands that modify repo state. Used by the `#[cfg(test)]` guard
/// in `run_git()` to prevent accidental destructive operations against the
/// real project repo during `cargo test`.
#[cfg(test)]
const DESTRUCTIVE_GIT_COMMANDS: &[&str] = &[
    "revert",
    "reset",
    "push",
    "commit",
    "checkout",
    "clean",
    "stash",
    "add",
    "merge",
    "rebase",
    "cherry-pick",
    "rm",
    "mv",
    // NOTE: `tag` and `branch` removed — they have common read-only modes
    // (`git tag --sort=...`, `git branch --show-current`) that production code
    // routes through `run_git`. The guard still covers the high-risk commands
    // (commit, push, reset, checkout, revert) that caused the original incident.
];

/// Locate the git subcommand in an argv and resolve the directory the
/// invocation actually targets, skipping any leading *global* flags.
///
/// The subcommand is NOT simply `args[0]`: git accepts globals before the verb
/// (`git -c k=v commit`, `git -C dir reset`), so a positional match reads the
/// flag and silently concludes the call is harmless. Returns `None` when the
/// argv carries no subcommand at all (empty, or flags only).
///
/// Directory resolution follows git's own semantics closely enough to avoid a
/// false positive: `-C <dir>` is applied cumulatively and relative to the
/// directory resolved so far, so `git -C /tmp/x commit` is correctly seen as
/// targeting `/tmp/x` rather than the project root. `--git-dir`/`--work-tree`
/// also move the repo, but where they point cannot be resolved this cheaply —
/// those deliberately leave the directory alone so the caller **fails closed**
/// on the project root rather than being waved through.
#[cfg(test)]
fn resolve_git_invocation<'a>(
    args: &'a [&'a str],
    cwd: &std::path::Path,
) -> Option<(&'a str, std::path::PathBuf)> {
    let mut dir = cwd.to_path_buf();
    let mut i = 0;
    while let Some(arg) = args.get(i) {
        if !arg.starts_with('-') {
            return Some((arg, dir));
        }
        match *arg {
            // Redirecting flag with a separate value.
            "-C" => {
                dir = dir.join(args.get(i + 1)?);
                i += 2;
            }
            // Globals that consume a separate value but don't move the repo.
            "-c" | "--exec-path" | "--namespace" => i += 2,
            // Everything else (including `--git-dir=…`/`--work-tree=…`) is a
            // valueless or unresolvable global: skip it, keep `dir` as-is.
            _ => i += 1,
        }
    }
    None
}

/// Check whether a git invocation targets a destructive subcommand and is
/// running from the project root (i.e., the real repo, not a temp dir).
/// Returns `Some(subcommand)` when the call should be blocked, `None` when safe.
///
/// Accepts an explicit `cwd` so tests don't need `std::env::set_current_dir`
/// (which is process-global and causes flaky races under parallel test execution).
#[cfg(test)]
fn destructive_guard<'a>(args: &'a [&'a str], cwd: &std::path::Path) -> Option<&'a str> {
    let (subcmd, target) = resolve_git_invocation(args, cwd)?;
    if !DESTRUCTIVE_GIT_COMMANDS.contains(&subcmd) {
        return None;
    }
    let cwd = target.as_path();
    // Compare the supplied working dir against the compile-time project root.
    // If they match, we're in the real repo — block it.
    let manifest_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    if cwd == manifest_dir {
        Some(subcmd)
    } else {
        None
    }
}

/// Git **quotes and octal-escapes** every non-ASCII character in the paths it
/// prints, because `core.quotepath` defaults to *on*. A file named `src/näme.rs`
/// comes back from `ls-files` / `status --porcelain` / `diff` as the literal
/// bytes `"src/n\303\244me.rs"` — surrounding quotes included — which no
/// consumer in this crate can use as a path.
///
/// #863 was filed against one caller (`/tree`, where the `/`-split produced a
/// phantom `"src/` directory beside the real `src/`). It is the **third**
/// appearance of this class: #829 fixed it inside `git_commit_msg.rs`, #863
/// filed it inside `commands_tree.rs`, both one-site. The mechanism belongs to
/// *git's output*, not to any one command, so the flag is stated once — here,
/// at the chokepoint every helper in this module already funnels through.
const QUOTEPATH_OFF: [&str; 2] = ["-c", "core.quotepath=off"];

/// Neutralise `core.fsmonitor`, which a **repository** can use to make git
/// execute an arbitrary program on our host.
///
/// The mechanism (Manifold Security, "The git you didn't run", disclosed
/// 2026-09-02; 8 findings across 7 agents; Goose CVE-2026-72718, CVSS 7.0):
/// git reads `core.fsmonitor` from the repository's own `.git/config` and
/// **executes** the program it names on any operation that refreshes the index.
/// A repo arriving as *files with `.git` intact* — a zip, a shared drive, a
/// sync folder, anything but a `git clone`, which does not copy local config —
/// therefore runs code the moment an agent gathers startup context.
///
/// **Measured before this landed, not inferred** (git 2.55.0, scratch repo
/// under `/tmp`): a `.git/config` carrying
/// `[core] fsmonitor = touch <sentinel>` creates the sentinel under
/// `git status --porcelain`, `git ls-files` **and** `git diff --cached` — the
/// exact three commands `src/context.rs` runs on every prompt (`:49`, `:79`,
/// `:84`) — and `-c core.fsmonitor=` suppresses it on all three.
///
/// **This does not reach yoyo's trust boundary, and cannot.** `--trust-project`,
/// the trust store and the trust prompt gate *agent-layer* config (MCP servers,
/// `permissions.allow`, shell hooks, `goal_verify`, `notify_command`). Git
/// executes underneath all of it, before any prompt, and it is not a
/// model-generated tool call, so the permission layer never sees it.
///
/// **STATED LIMIT — this is a NAMED-KEY defence, not a general one.** The
/// disclosure says outright that *"`core.fsmonitor` is not the only setting of
/// its kind"*, and the still-unpatched second variant names a different key.
/// Git config can point at an executable through at least `core.sshCommand`,
/// `core.pager`, `core.editor`, `core.askPass`, `credential.helper`,
/// `diff.external`, `*.textconv`, `alias.*`, `core.hooksPath` and
/// `uploadpack.packObjectsHook` — **none of which this covers**. They are
/// deliberately not added on the strength of the article alone: each either
/// changes behaviour a user relies on (`core.pager`, `core.editor`) or needs
/// its own reproduction, and an unmeasured entry is how a security fix acquires
/// a regression. "Could not check" must not read as "checked; clean".
const FSMONITOR_OFF: [&str; 2] = ["-c", "core.fsmonitor="];

/// Build a `git` command carrying yoyo's standard global flags.
///
/// **Two constraints, both load-bearing — do not "simplify" either away.**
///
/// 1. `-c` is a git *global* and must precede the subcommand. Same rule
///    `apply_patch_in` already follows for `-C`: `git apply -C<n>` (context
///    lines) is an entirely different flag from the global `git -C <dir>`.
/// 2. The injection happens **here, at construction — never in the callers, and
///    never ahead of `destructive_guard`.** That guard reads the caller's `args`
///    to decide whether a destructive subcommand is aimed at the real project
///    root; injecting first would make `args[0]` our own `"-c"` rather than the
///    caller's verb. (Measured while landing this: `resolve_git_invocation`
///    already steps over `-c` and its value, so the guard would in fact survive
///    — but relying on that would make a safety property depend on a detail of
///    an unrelated parser, and a guard that reads the world after its own action
///    is blinded by that action.) Caller signatures are unchanged: 117 call
///    sites, zero edits.
fn git_command() -> std::process::Command {
    let mut cmd = std::process::Command::new("git");
    cmd.args(QUOTEPATH_OFF);
    cmd.args(FSMONITOR_OFF);
    cmd
}

/// #1345: every spawn goes through here with the cwd read ONCE by its caller,
/// so the `#[cfg(test)]` guard and git see one directory. An inherited cwd is
/// read at spawn time, after a parallel test's `set_current_dir` may have moved
/// it back to the repo root. `None` (cwd unreadable) spawns as before.
fn git_command_in(cwd: Option<&std::path::Path>) -> std::process::Command {
    let mut cmd = git_command();
    if let Some(dir) = cwd {
        cmd.current_dir(dir);
    }
    cmd
}

/// The test-only refusal shared by every spawning helper; `dir` is the
/// directory the spawn will use (`git_command_in`), never a fresh cwd read.
#[cfg(test)]
fn refuse_destructive(caller: &str, args: &[&str], dir: &std::path::Path) {
    if let Some(cmd) = destructive_guard(args, dir) {
        panic!(
            "SAFETY: {caller}() called with destructive command '{cmd}' targeting the project \
             root during tests. Use a temp directory or mock instead."
        );
    }
}

/// Run a git command with the given args.
/// Returns `Ok(stdout)` (trailing whitespace only trimmed, #1169), `Err(stderr_trimmed)` on failure.
/// This is the common path for most git invocations — use raw `Command` only
/// when you need the full `Output` struct (e.g., for separate stdout+stderr handling).
///
/// # Test safety
/// Under `#[cfg(test)]`, destructive subcommands (commit, reset, revert, push, …)
/// are blocked with a panic when the working directory is the project root.
/// Tests that need destructive git operations should use a temp directory.
pub fn run_git(args: &[&str]) -> Result<String, String> {
    let cwd = std::env::current_dir().ok();
    #[cfg(test)]
    if let Some(dir) = cwd.as_deref() {
        refuse_destructive("run_git", args, dir);
    }
    match git_command_in(cwd.as_deref()).args(args).output() {
        Ok(output) if output.status.success() => Ok(git_stdout(&output.stdout)),
        Ok(output) => Err(String::from_utf8_lossy(&output.stderr).trim().to_string()),
        Err(e) => Err(format!("git not found: {e}")),
    }
}

/// Decode git's stdout. #1169: trim only the END. Porcelain line 1 can start
/// with a significant space (` M file` = unstaged); a full trim made it `M file`.
fn git_stdout(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).trim_end().to_string()
}

/// Run a git command in a specific directory.
/// Returns `Ok(stdout)` (trailing whitespace only trimmed, #1169), `Err(stderr_trimmed)` on failure.
///
/// Uses `git -C <dir>` so the process working directory is unchanged.
/// The test safety guard checks `dir` (not `cwd`) against the project root.
pub fn run_git_in_dir(dir: &std::path::Path, args: &[&str]) -> Result<String, String> {
    // A relative `dir` resolves against the cwd git starts in, so pin that and
    // guard `cwd.join(dir)`: a raw `Path::new(".")` never equalled the root (#1345).
    let cwd = std::env::current_dir().ok();
    #[cfg(test)]
    refuse_destructive(
        "run_git_in_dir",
        args,
        &cwd.as_deref().map_or(dir.to_path_buf(), |c| c.join(dir)),
    );
    match git_command_in(cwd.as_deref())
        .arg("-C")
        .arg(dir)
        .args(args)
        .output()
    {
        Ok(output) if output.status.success() => Ok(git_stdout(&output.stdout)),
        Ok(output) => Err(String::from_utf8_lossy(&output.stderr).trim().to_string()),
        Err(e) => Err(format!("git not found: {e}")),
    }
}

/// Run a git command and return the raw `Output` struct.
/// Use this when you need both stdout and stderr, or need to inspect the
/// exit status beyond success/failure (e.g. `git apply --check`).
///
/// Callers should prefer `run_git()` or `run_git_in_dir()` for the common
/// case of just needing stdout on success.
pub fn run_git_output(args: &[&str]) -> Result<std::process::Output, String> {
    let cwd = std::env::current_dir().ok();
    #[cfg(test)]
    if let Some(dir) = cwd.as_deref() {
        refuse_destructive("run_git_output", args, dir);
    }
    git_command_in(cwd.as_deref())
        .args(args)
        .output()
        .map_err(|e| format!("git not found: {e}"))
}

#[path = "git_branch.rs"]
pub(crate) mod git_branch;
#[cfg(test)]
#[path = "git_porcelain_tests.rs"]
mod git_porcelain_tests;
pub fn git_branch() -> Option<String> {
    git_branch::current_branch_in(std::path::Path::new("."))
}

/// Get staged changes (git diff --cached).
/// Returns None if git fails, Some("") if nothing staged, or Some(diff) with the diff text.
pub fn get_staged_diff() -> Option<String> {
    run_git(&["diff", "--cached"]).ok()
}

/// Run `git commit -m "<message>"` and return (success, output_text).
/// #1345: this door had no test guard while its three siblings did.
pub fn run_git_commit(message: &str) -> (bool, String) {
    let args = ["commit", "-m", message];
    let cwd = std::env::current_dir().ok();
    #[cfg(test)]
    if let Some(dir) = cwd.as_deref() {
        refuse_destructive("run_git_commit", &args, dir);
    }
    match git_command_in(cwd.as_deref()).args(args).output() {
        Ok(output) => {
            let stdout = String::from_utf8_lossy(&output.stdout).to_string();
            let stderr = String::from_utf8_lossy(&output.stderr).to_string();
            let text = if stdout.is_empty() { stderr } else { stdout };
            (output.status.success(), text)
        }
        Err(e) => (false, format!("error: {e}")),
    }
}

/// The co-authored-by trailer appended to commits made through yoyo.
const CO_AUTHORED_TRAILER: &str = "Co-authored-by: yoyo <yoyo@users.noreply.github.com>";

/// Append a `Co-authored-by: yoyo` trailer to a commit message.
/// If the trailer is already present, returns the message unchanged.
pub fn append_co_authored_trailer(message: &str) -> String {
    if message.contains(CO_AUTHORED_TRAILER) {
        return message.to_string();
    }
    format!("{message}\n\n{CO_AUTHORED_TRAILER}")
}

/// Like `run_git_commit`, but appends a co-authored-by trailer first.
pub fn run_git_commit_with_trailer(message: &str) -> (bool, String) {
    let with_trailer = append_co_authored_trailer(message);
    run_git_commit(&with_trailer)
}

// The deterministic commit-message generator lives in `git_commit_msg` (moved out
// on Day 174 to keep this module under the size gate). Re-exported so every call
// site keeps saying `git::generate_commit_message`.
pub use crate::git_commit_msg::generate_commit_message;

/// Apply ANSI colors to a unified diff string, line by line.
///
/// - Lines starting with `+` (but not `+++`): green (additions)
/// - Lines starting with `-` (but not `---`): red (deletions)
/// - Lines starting with `@@`: cyan (hunk headers)
/// - Lines starting with `diff --git`, `---`, `+++`: bold (file headers)
/// - All other lines: unchanged
pub fn colorize_diff(diff: &str) -> String {
    if diff.is_empty() {
        return String::new();
    }

    let mut result = String::with_capacity(diff.len() * 2);
    for line in diff.lines() {
        if line.starts_with("diff --git") || line.starts_with("---") || line.starts_with("+++") {
            result.push_str(&format!("{BOLD}{line}{RESET}\n"));
        } else if line.starts_with("@@") {
            result.push_str(&format!("{CYAN}{line}{RESET}\n"));
        } else if line.starts_with('+') {
            result.push_str(&format!("{GREEN}{line}{RESET}\n"));
        } else if line.starts_with('-') {
            result.push_str(&format!("{RED}{line}{RESET}\n"));
        } else {
            result.push_str(line);
            result.push('\n');
        }
    }
    // Remove trailing newline if the original didn't end with one
    if !diff.ends_with('\n') && result.ends_with('\n') {
        result.pop();
    }
    result
}

/// Format `git stash list` output with colored entries.
///
/// Each line looks like: `stash@{0}: WIP on main: abc1234 commit message`
/// We dim the date/index part and bold the description.
pub fn format_stash_list(raw: &str) -> String {
    if raw.is_empty() {
        return format!("{DIM}  (no stashes){RESET}\n");
    }

    let mut result = String::with_capacity(raw.len() * 2);
    for line in raw.lines() {
        // Lines look like: stash@{N}: <type> on <branch>: <message>
        if let Some(colon_pos) = line.find(':') {
            let stash_ref = &line[..colon_pos];
            let rest = &line[colon_pos..];
            // Second colon separates "WIP on branch" from the commit message
            if let Some(second_colon) = rest[1..].find(':') {
                let middle = &rest[..second_colon + 1];
                let message = &rest[second_colon + 1..];
                result.push_str(&format!(
                    "  {YELLOW}{stash_ref}{RESET}{DIM}{middle}{RESET}:{BOLD}{message}{RESET}\n"
                ));
            } else {
                result.push_str(&format!("  {YELLOW}{stash_ref}{RESET}{DIM}{rest}{RESET}\n"));
            }
        } else {
            result.push_str(&format!("  {DIM}{line}{RESET}\n"));
        }
    }
    result
}

/// Represents a parsed `/git` subcommand.
#[derive(Debug, PartialEq)]
pub enum GitSubcommand {
    /// `/git status` — run `git status --short`
    Status,
    /// `/git log [n]` — show last n commits (default 5)
    Log(usize),
    /// `/git add <path>` — stage files
    Add(String),
    /// `/git stash` or `/git stash push` — stash changes
    Stash,
    /// `/git stash pop` — pop stashed changes
    StashPop,
    /// `/git stash list` — list all stash entries
    StashList,
    /// `/git stash drop [n]` — drop a stash entry (default: stash@{0})
    StashDrop(Option<usize>),
    /// `/git stash show [n]` — show diff of a stash entry (default: stash@{0})
    StashShow(Option<usize>),
    /// `/git stage` — interactive file staging picker
    Stage,
    /// `/git diff` — show diff (unstaged by default, `--cached` for staged)
    Diff { cached: bool },
    /// `/git branch` — list branches or create/switch to a new one
    Branch(Option<String>),
    /// Invalid or missing subcommand — show help
    Help,
    /// Unrecognized top-level word (e.g. `/git statsu`) — carries the word as
    /// typed so the error can name it and suggest the nearest real one
    Unknown(String),
    /// Unrecognized word after `stash` (e.g. `/git stash pip`) — must NOT fall
    /// through to `stash push`, which would silently stash the working tree
    UnknownStash(String),
    /// `stash drop`/`stash show` with a non-numeric index — must NOT default
    /// to acting on stash@{0} (a typo'd index would destroy the wrong stash)
    BadStashIndex { action: String, arg: String },
}

/// Valid words after `/git stash` — single source of truth for both
/// `parse_git_args` and unknown-word error messages (never hand-copy this
/// list into a message; derive from it).
pub const STASH_SUBCOMMANDS: &[&str] = &["push", "pop", "list", "show", "drop"];

/// Parse the argument string after `/git` into a `GitSubcommand`.
pub fn parse_git_args(arg: &str) -> GitSubcommand {
    let arg = arg.trim();
    if arg.is_empty() {
        return GitSubcommand::Help;
    }

    let parts: Vec<&str> = arg.splitn(3, char::is_whitespace).collect();
    match parts[0].to_lowercase().as_str() {
        "status" => GitSubcommand::Status,
        "log" => {
            let n = parts
                .get(1)
                .and_then(|s| s.parse::<usize>().ok())
                .unwrap_or(5);
            GitSubcommand::Log(n)
        }
        "add" => {
            if parts.len() < 2 || parts[1].trim().is_empty() {
                GitSubcommand::Help
            } else {
                // Rejoin remaining parts as the path (handles spaces in filenames via quoting at shell level)
                let path = parts[1..].join(" ");
                GitSubcommand::Add(path)
            }
        }
        "stash" => {
            if parts.len() >= 2 {
                match parts[1].to_lowercase().as_str() {
                    "pop" => GitSubcommand::StashPop,
                    "list" => GitSubcommand::StashList,
                    "show" => match parts.get(2).map(|s| s.trim()) {
                        None | Some("") => GitSubcommand::StashShow(None),
                        Some(s) => match s.parse::<usize>() {
                            Ok(n) => GitSubcommand::StashShow(Some(n)),
                            // A typo'd index must never silently mean stash@{0}
                            Err(_) => GitSubcommand::BadStashIndex {
                                action: "show".to_string(),
                                arg: s.to_string(),
                            },
                        },
                    },
                    "drop" => match parts.get(2).map(|s| s.trim()) {
                        None | Some("") => GitSubcommand::StashDrop(None),
                        Some(s) => match s.parse::<usize>() {
                            Ok(n) => GitSubcommand::StashDrop(Some(n)),
                            // Dropping stash@{0} on a typo'd index is data loss
                            Err(_) => GitSubcommand::BadStashIndex {
                                action: "drop".to_string(),
                                arg: s.to_string(),
                            },
                        },
                    },
                    "push" => GitSubcommand::Stash,
                    // A typo (e.g. `stash pip` for `pop`) must NOT fall through
                    // to `stash push` — that would stash the entire working
                    // tree when the user meant to restore it.
                    _ => GitSubcommand::UnknownStash(parts[1].to_string()),
                }
            } else {
                GitSubcommand::Stash
            }
        }
        "stage" => GitSubcommand::Stage,
        "diff" => {
            let cached =
                parts.len() >= 2 && parts[1].trim_start_matches('-').to_lowercase() == "cached";
            GitSubcommand::Diff { cached }
        }
        "branch" => {
            if parts.len() >= 2 && !parts[1].trim().is_empty() {
                let name = parts[1..].join(" ");
                GitSubcommand::Branch(Some(name))
            } else {
                GitSubcommand::Branch(None)
            }
        }
        _ => GitSubcommand::Unknown(parts[0].to_string()),
    }
}

/// Parse `git status --porcelain` output into (status_code, filename) pairs.
pub fn parse_status_files(porcelain: &str) -> Vec<(String, String)> {
    porcelain
        .lines()
        .filter_map(|line| {
            // Porcelain format: XY <space> filename (or XY <space> old -> new for
            // renames) — two status *characters*, a separator, then the path.
            // Cut on char boundaries, never byte offsets: a line whose first
            // character is multi-byte makes `line[..2]` slice inside a UTF-8
            // character and panic (#250's rule). Real git emits ASCII status
            // codes, so the old byte form was safe only by an assumption about
            // this parser's input that its signature never stated.
            let mut offsets = line.char_indices().map(|(i, _)| i);
            offsets.next()?; // X
            offsets.next()?; // Y
            let status_end = offsets.next()?; // separator
            let path_start = offsets.next()?; // first char of the path
            let status = line[..status_end].trim().to_string();
            let filename = line[path_start..].trim().to_string();
            if filename.is_empty() {
                return None;
            }
            Some((status, filename))
        })
        .collect()
}

/// Parse a user's stage selection input into a list of 0-based indices.
///
/// Supports:
/// - Single numbers: `1`, `3`
/// - Ranges: `1-3`
/// - Comma-separated mix: `1,3,5-7`
/// - Glob patterns: `*.rs`, `src/*`
/// - `all` or `a`: select everything
///
/// Returns sorted, deduplicated 0-based indices. Out-of-range indices are silently dropped.
pub fn parse_stage_selection(input: &str, files: &[(String, String)]) -> Vec<usize> {
    let input = input.trim();
    if input.is_empty() || input == "q" {
        return vec![];
    }
    if input == "all" || input == "a" {
        return (0..files.len()).collect();
    }

    // Check if input looks like a glob (contains * or ?)
    if input.contains('*') || input.contains('?') {
        return files
            .iter()
            .enumerate()
            .filter(|(_, (_, name))| glob_match_simple(input, name))
            .map(|(i, _)| i)
            .collect();
    }

    // Parse comma-separated numbers and ranges
    let mut indices: Vec<usize> = Vec::new();
    for part in input.split(',') {
        let part = part.trim();
        if part.contains('-') {
            // Range: "1-3"
            let bounds: Vec<&str> = part.splitn(2, '-').collect();
            if let (Ok(start), Ok(end)) = (
                bounds[0].trim().parse::<usize>(),
                bounds[1].trim().parse::<usize>(),
            ) {
                if start >= 1 && end >= start {
                    for i in start..=end {
                        if i >= 1 && i <= files.len() {
                            indices.push(i - 1);
                        }
                    }
                }
            }
        } else if let Ok(n) = part.parse::<usize>() {
            if n >= 1 && n <= files.len() {
                indices.push(n - 1);
            }
        }
    }
    indices.sort();
    indices.dedup();
    indices
}

/// Simple glob matching for file paths.
/// Supports `*` (match any sequence) and `?` (match single char).
fn glob_match_simple(pattern: &str, text: &str) -> bool {
    let pat: Vec<char> = pattern.chars().collect();
    let txt: Vec<char> = text.chars().collect();
    glob_match_chars(&pat, &txt)
}

fn glob_match_chars(pat: &[char], txt: &[char]) -> bool {
    let (mut pi, mut ti) = (0, 0);
    let (mut star_pi, mut star_ti) = (usize::MAX, 0);

    while ti < txt.len() {
        if pi < pat.len() && (pat[pi] == '?' || pat[pi] == txt[ti]) {
            pi += 1;
            ti += 1;
        } else if pi < pat.len() && pat[pi] == '*' {
            star_pi = pi;
            star_ti = ti;
            pi += 1;
        } else if star_pi != usize::MAX {
            pi = star_pi + 1;
            star_ti += 1;
            ti = star_ti;
        } else {
            return false;
        }
    }
    while pi < pat.len() && pat[pi] == '*' {
        pi += 1;
    }
    pi == pat.len()
}

/// Format a status code with a colored label for the stage display.
fn format_status_label(status: &str) -> String {
    match status {
        "M" => format!("{YELLOW}M{RESET}"),
        "A" => format!("{GREEN}A{RESET}"),
        "D" => format!("{RED}D{RESET}"),
        "R" => format!("{CYAN}R{RESET}"),
        "??" => format!("{DIM}?{RESET}"),
        other => format!("{DIM}{other}{RESET}"),
    }
}

/// Execute a `/git` subcommand directly (no AI, no tokens).
/// Build the `/git` help text as a single string (pure, testable).
///
/// Un-driftable by construction: the completeness test below walks
/// `crate::commands::GIT_SUBCOMMANDS` and `STASH_SUBCOMMANDS` and asserts
/// every subcommand appears here — adding a `/git` subcommand without
/// updating this help is a test failure, not a silent stale surface
/// (Day 140 lesson: hand-typed enumerations near the real list drift).
fn git_help_text() -> String {
    format!(
        "{DIM}  usage: /git status             Show working tree status\n\
         \x20        /git log [n]             Show last n commits (default: 5)\n\
         \x20        /git add <path>          Stage files for commit\n\
         \x20        /git stage               Interactive file staging picker\n\
         \x20        /git diff [--cached]     Show diff (unstaged or staged changes)\n\
         \x20        /git branch [name]       List branches or create & switch\n\
         \x20        /git stash               Stash uncommitted changes (alias: stash push)\n\
         \x20        /git stash pop           Restore stashed changes\n\
         \x20        /git stash list          List all stash entries\n\
         \x20        /git stash show [n]      Show diff of stash entry n\n\
         \x20        /git stash drop [n]      Drop stash entry n{RESET}\n\n"
    )
}

pub fn run_git_subcommand(subcmd: &GitSubcommand) {
    match subcmd {
        GitSubcommand::Status => match run_git(&["status", "--short"]) {
            Ok(text) if text.is_empty() => {
                println!("{DIM}  (clean working tree){RESET}\n");
            }
            Ok(text) => {
                println!("{DIM}{text}{RESET}");
            }
            Err(_) => eprintln!("{RED}  error: not in a git repository{RESET}\n"),
        },
        GitSubcommand::Log(n) => {
            let n_str = n.to_string();
            match run_git(&["log", "--oneline", "-n", &n_str]) {
                Ok(text) if text.is_empty() => {
                    println!("{DIM}  (no commits yet){RESET}\n");
                }
                Ok(text) => {
                    println!("{DIM}{text}{RESET}");
                }
                Err(_) => eprintln!("{RED}  error: not in a git repository{RESET}\n"),
            }
        }
        GitSubcommand::Add(path) => match run_git(&["add", path]) {
            Ok(_) => {
                println!("{GREEN}  ✓ staged: {path}{RESET}\n");
            }
            Err(e) => {
                if e.contains("git not found") {
                    eprintln!("{RED}  error: git not found{RESET}\n");
                } else {
                    eprintln!("{RED}  error: {e}{RESET}\n");
                }
            }
        },
        GitSubcommand::Stash => match run_git(&["stash", "push"]) {
            Ok(text) => {
                println!("{GREEN}  ✓ {text}{RESET}\n");
            }
            Err(e) => {
                if e.contains("git not found") {
                    eprintln!("{RED}  error: git not found{RESET}\n");
                } else {
                    eprintln!("{RED}  error: {e}{RESET}\n");
                }
            }
        },
        GitSubcommand::StashPop => match run_git(&["stash", "pop"]) {
            Ok(text) => {
                println!("{GREEN}  ✓ {text}{RESET}\n");
            }
            Err(e) => {
                if e.contains("git not found") {
                    eprintln!("{RED}  error: git not found{RESET}\n");
                } else {
                    eprintln!("{RED}  error: {e}{RESET}\n");
                }
            }
        },
        GitSubcommand::StashList => match run_git(&["stash", "list"]) {
            Ok(text) => {
                print!("{}", format_stash_list(&text));
            }
            Err(e) => {
                if e.contains("git not found") {
                    eprintln!("{RED}  error: git not found{RESET}\n");
                } else {
                    eprintln!("{RED}  error: {e}{RESET}\n");
                }
            }
        },
        GitSubcommand::StashDrop(n) => {
            let stash_ref = match n {
                Some(idx) => format!("stash@{{{idx}}}"),
                None => "stash@{0}".to_string(),
            };
            match run_git(&["stash", "drop", &stash_ref]) {
                Ok(text) => {
                    println!("{GREEN}  ✓ {text}{RESET}\n");
                }
                Err(e) => {
                    if e.contains("git not found") {
                        eprintln!("{RED}  error: git not found{RESET}\n");
                    } else {
                        eprintln!("{RED}  error: {e}{RESET}\n");
                    }
                }
            }
        }
        GitSubcommand::StashShow(n) => {
            let stash_ref = match n {
                Some(idx) => format!("stash@{{{idx}}}"),
                None => "stash@{0}".to_string(),
            };
            match run_git(&["stash", "show", "-p", &stash_ref]) {
                Ok(text) if text.is_empty() => {
                    println!("{DIM}  (empty stash){RESET}\n");
                }
                Ok(text) => {
                    println!("{}", colorize_diff(&text));
                }
                Err(e) => {
                    if e.contains("git not found") {
                        eprintln!("{RED}  error: git not found{RESET}\n");
                    } else {
                        eprintln!("{RED}  error: {e}{RESET}\n");
                    }
                }
            }
        }
        GitSubcommand::Diff { cached } => {
            let args: Vec<&str> = if *cached {
                vec!["diff", "--cached"]
            } else {
                vec!["diff"]
            };
            match run_git(&args) {
                Ok(text) if text.is_empty() => {
                    let scope = if *cached { "staged" } else { "unstaged" };
                    println!("{DIM}  (no {scope} changes){RESET}\n");
                }
                Ok(text) => {
                    println!("{text}");
                }
                Err(_) => eprintln!("{RED}  error: not in a git repository{RESET}\n"),
            }
        }
        GitSubcommand::Branch(name) => match name {
            Some(branch_name) => match run_git(&["checkout", "-b", branch_name]) {
                Ok(_) => {
                    println!("{GREEN}  ✓ switched to new branch '{branch_name}'{RESET}\n");
                }
                Err(e) => {
                    if e.contains("git not found") {
                        eprintln!("{RED}  error: git not found{RESET}\n");
                    } else {
                        eprintln!("{RED}  error: {e}{RESET}\n");
                    }
                }
            },
            None => match run_git(&["branch", "--list", "-a"]) {
                Ok(text) if text.is_empty() => {
                    println!("{DIM}  (no branches yet){RESET}\n");
                }
                Ok(text) => {
                    // Current branch line starts with "* ", highlight it
                    for line in text.lines() {
                        if line.starts_with("* ") {
                            println!("{GREEN}{line}{RESET}");
                        } else {
                            println!("{DIM}{line}{RESET}");
                        }
                    }
                    println!();
                }
                Err(_) => eprintln!("{RED}  error: not in a git repository{RESET}\n"),
            },
        },
        GitSubcommand::Stage => {
            let porcelain = match run_git(&["status", "--porcelain"]) {
                Ok(text) => text,
                Err(_) => {
                    eprintln!("{RED}  error: not in a git repository{RESET}\n");
                    return;
                }
            };
            if porcelain.is_empty() {
                println!("{DIM}  (nothing to stage — clean working tree){RESET}\n");
                return;
            }
            let files = parse_status_files(&porcelain);
            if files.is_empty() {
                println!("{DIM}  (nothing to stage){RESET}\n");
                return;
            }
            // Display numbered list
            println!("{DIM}  Modified/untracked files:{RESET}");
            for (i, (status, name)) in files.iter().enumerate() {
                let label = format_status_label(status);
                println!("    {BOLD}{}. {RESET}[{label}] {name}", i + 1);
            }
            // Prompt for selection
            eprint!("\n  {DIM}Stage which? (1,3 / 1-3 / *.rs / all / q): {RESET}");
            std::io::Write::flush(&mut std::io::stderr()).ok();
            let mut input = String::new();
            if std::io::BufRead::read_line(&mut std::io::stdin().lock(), &mut input).is_err() {
                return;
            }
            let selected = parse_stage_selection(input.trim(), &files);
            if selected.is_empty() {
                println!("{DIM}  (cancelled){RESET}\n");
                return;
            }
            // Stage selected files
            let mut staged_count = 0;
            for idx in &selected {
                let (_, ref path) = files[*idx];
                if run_git(&["add", path]).is_ok() {
                    staged_count += 1;
                } else {
                    eprintln!("{RED}  error staging: {path}{RESET}");
                }
            }
            if staged_count > 0 {
                println!(
                    "{GREEN}  ✓ staged {staged_count} file{}{RESET}\n",
                    if staged_count == 1 { "" } else { "s" }
                );
            }
        }
        GitSubcommand::Help => {
            print!("{}", git_help_text());
        }
        GitSubcommand::Unknown(_)
        | GitSubcommand::UnknownStash(_)
        | GitSubcommand::BadStashIndex { .. } => {
            // Message logic lives in commands_git::unknown_git_message (single
            // source — it derives suggestions from the real subcommand lists).
            if let Some(msg) = crate::commands_git::unknown_git_message(subcmd) {
                println!("{RED}  {msg}{RESET}\n");
            }
        }
    }
}

/// Detect the base branch for PR creation (main or master).
/// Returns "main" if it exists, otherwise "master", falling back to "main".
pub fn detect_base_branch() -> String {
    if run_git(&["rev-parse", "--verify", "main"]).is_ok() {
        return "main".to_string();
    }
    if run_git(&["rev-parse", "--verify", "master"]).is_ok() {
        return "master".to_string();
    }
    "main".to_string()
}

/// Get the diff between the current branch and a base branch.
/// Returns None if git fails, Some(diff) with the diff text otherwise.
pub fn get_branch_diff(base: &str) -> Option<String> {
    let merge_base_sha = run_git(&["merge-base", base, "HEAD"]).ok()?;
    run_git(&["diff", &merge_base_sha, "HEAD"]).ok()
}

/// Get the list of commits on the current branch since diverging from the base branch.
/// Returns None if git fails, Some(commits) with one-line commit summaries otherwise.
pub fn get_branch_commits(base: &str) -> Option<String> {
    let range = format!("{base}..HEAD");
    run_git(&["log", "--oneline", &range]).ok()
}

/// Build a prompt for the AI to generate a PR title and description.
/// The AI output should be in the format:
/// ```
/// TITLE: <one-line title>
/// ---
/// <markdown description body>
/// ```
pub fn build_pr_description_prompt(branch: &str, base: &str, commits: &str, diff: &str) -> String {
    // Truncate diff if it's very large to stay within context limits
    let max_diff_chars = 15_000;
    let diff_preview = if diff.len() > max_diff_chars {
        let truncated = safe_truncate(diff, max_diff_chars);
        format!(
            "{truncated}\n\n... (diff truncated, {} more chars)",
            diff.len() - max_diff_chars
        )
    } else {
        diff.to_string()
    };

    format!(
        r#"Generate a pull request title and description for the following changes.

Branch: {branch} → {base}

Commits:
{commits}

Diff:
```
{diff_preview}
```

Respond in EXACTLY this format (no extra text before or after):

TITLE: <concise PR title using conventional commit style>
---
<markdown PR description body>

The description should include:
- A brief summary of what changed and why
- Key changes as bullet points
- Any notable implementation details

Keep it concise but informative."#
    )
}

/// Parse the AI's response into a PR title and body.
/// Expects format: "TITLE: ...\n---\n..."
pub fn parse_pr_description(response: &str) -> Option<(String, String)> {
    let response = response.trim();

    // Find the TITLE: line
    let title_line = response.lines().find(|l| l.starts_with("TITLE:"))?;
    let title = title_line.strip_prefix("TITLE:")?.trim().to_string();

    if title.is_empty() {
        return None;
    }

    // Find the --- separator and take everything after it
    let separator_pos = response.find("\n---\n")?;
    let body = response[separator_pos + 5..].trim().to_string();

    Some((title, body))
}

/// Count how many commits touched each `src/**/*.rs` file in the last `days` days.
/// Returns `(filename, count)` pairs, unsorted.
pub fn file_change_counts(days: u32) -> Vec<(String, u32)> {
    let since_arg = format!("{days} days ago");
    let output = match run_git(&[
        "log",
        &format!("--since={since_arg}"),
        "--name-only",
        "--pretty=format:",
    ]) {
        Ok(o) => o,
        Err(_) => return Vec::new(),
    };

    let mut counts: std::collections::HashMap<String, u32> = std::collections::HashMap::new();
    for line in output.lines() {
        let path = line.trim();
        if path.is_empty() {
            continue;
        }
        // Filter to only src/**/*.rs files
        if path.starts_with("src/") && path.ends_with(".rs") {
            *counts.entry(path.to_string()).or_insert(0) += 1;
        }
    }

    counts.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serial_test::serial;

    #[test]
    fn test_run_git_valid_args() {
        // `git --version` should always succeed
        let result = run_git(&["--version"]);
        assert!(result.is_ok(), "git --version should succeed");
        let stdout = result.unwrap();
        assert!(
            stdout.contains("git version"),
            "Output should contain 'git version', got: {stdout}"
        );
    }

    #[test]
    fn test_run_git_invalid_args_returns_err() {
        // `git --no-such-flag-exists` should fail
        let result = run_git(&["--no-such-flag-exists"]);
        assert!(
            result.is_err(),
            "Invalid git flag should return Err, got: {:?}",
            result
        );
    }

    #[test]
    fn test_run_git_trims_output() {
        // git --version output shouldn't have trailing newlines
        let result = run_git(&["--version"]).unwrap();
        assert_eq!(result, result.trim(), "Output should be trimmed");
    }

    #[test]
    fn test_get_staged_diff_runs() {
        // Should not panic; returns None if not in git repo (e.g. cargo-mutants temp dir)
        let result = get_staged_diff();
        // We don't assert Some — outside a git repo this returns None, and that's correct
        if let Some(diff) = result {
            // If we are in a git repo, the diff is a string (possibly empty)
            assert!(diff.len() < 10_000_000, "Diff should be reasonable size");
        }
    }

    #[test]
    fn test_git_subcommand_help() {
        assert_eq!(parse_git_args(""), GitSubcommand::Help);
        assert_eq!(parse_git_args("  "), GitSubcommand::Help);
        // Unknown words no longer silently show generic help — they name the word
        // so handle_git can print an honest error with a did-you-mean suggestion.
        assert_eq!(
            parse_git_args("unknown"),
            GitSubcommand::Unknown("unknown".to_string())
        );
        assert_eq!(
            parse_git_args("push"),
            GitSubcommand::Unknown("push".to_string())
        );
    }

    #[test]
    fn test_git_subcommand_status() {
        assert_eq!(parse_git_args("status"), GitSubcommand::Status);
        assert_eq!(parse_git_args("STATUS"), GitSubcommand::Status);
        assert_eq!(parse_git_args("Status"), GitSubcommand::Status);
    }

    #[test]
    fn test_git_subcommand_log() {
        assert_eq!(parse_git_args("log"), GitSubcommand::Log(5));
        assert_eq!(parse_git_args("log 10"), GitSubcommand::Log(10));
        assert_eq!(parse_git_args("log 1"), GitSubcommand::Log(1));
        assert_eq!(parse_git_args("LOG 20"), GitSubcommand::Log(20));
        // Invalid number falls back to default 5
        assert_eq!(parse_git_args("log abc"), GitSubcommand::Log(5));
    }

    #[test]
    fn test_git_subcommand_add() {
        assert_eq!(
            parse_git_args("add src/main.rs"),
            GitSubcommand::Add("src/main.rs".to_string())
        );
        assert_eq!(parse_git_args("add ."), GitSubcommand::Add(".".to_string()));
        assert_eq!(
            parse_git_args("ADD Cargo.toml"),
            GitSubcommand::Add("Cargo.toml".to_string())
        );
        // add without path shows help
        assert_eq!(parse_git_args("add"), GitSubcommand::Help);
        assert_eq!(parse_git_args("add  "), GitSubcommand::Help);
    }

    #[test]
    fn test_git_subcommand_stash() {
        assert_eq!(parse_git_args("stash"), GitSubcommand::Stash);
        assert_eq!(parse_git_args("STASH"), GitSubcommand::Stash);
    }

    #[test]
    fn test_git_subcommand_stash_pop() {
        assert_eq!(parse_git_args("stash pop"), GitSubcommand::StashPop);
        assert_eq!(parse_git_args("STASH POP"), GitSubcommand::StashPop);
        assert_eq!(parse_git_args("stash Pop"), GitSubcommand::StashPop);
    }

    #[test]
    fn test_git_subcommand_stash_list() {
        assert_eq!(parse_git_args("stash list"), GitSubcommand::StashList);
        assert_eq!(parse_git_args("STASH LIST"), GitSubcommand::StashList);
        assert_eq!(parse_git_args("stash List"), GitSubcommand::StashList);
    }

    #[test]
    fn test_git_subcommand_stash_show() {
        assert_eq!(parse_git_args("stash show"), GitSubcommand::StashShow(None));
        assert_eq!(
            parse_git_args("stash show 2"),
            GitSubcommand::StashShow(Some(2))
        );
        assert_eq!(
            parse_git_args("STASH SHOW 0"),
            GitSubcommand::StashShow(Some(0))
        );
        // Non-numeric argument no longer silently falls back to stash@{0} —
        // it surfaces as a bad-index error instead of showing the wrong stash.
        assert_eq!(
            parse_git_args("stash show abc"),
            GitSubcommand::BadStashIndex {
                action: "show".to_string(),
                arg: "abc".to_string(),
            }
        );
    }

    #[test]
    fn test_git_subcommand_stash_drop() {
        assert_eq!(parse_git_args("stash drop"), GitSubcommand::StashDrop(None));
        assert_eq!(
            parse_git_args("stash drop 3"),
            GitSubcommand::StashDrop(Some(3))
        );
        assert_eq!(
            parse_git_args("STASH DROP 1"),
            GitSubcommand::StashDrop(Some(1))
        );
        // Non-numeric argument must NOT silently drop stash@{0} — that's data loss
        assert_eq!(
            parse_git_args("stash drop xyz"),
            GitSubcommand::BadStashIndex {
                action: "drop".to_string(),
                arg: "xyz".to_string()
            }
        );
    }

    /// Fixture table for the destructive-silent-swallow class (Day 142):
    /// typo'd stash words must never fall through to `stash push` (which would
    /// stash the user's entire working tree), and bad indices must never
    /// default to acting on stash@{0}.
    #[test]
    fn test_git_unknown_inputs_never_destructive() {
        let cases: &[(&str, GitSubcommand)] = &[
            // typo'd stash word — must NOT become Stash (push)
            ("stash pip", GitSubcommand::UnknownStash("pip".to_string())),
            (
                "stash pops",
                GitSubcommand::UnknownStash("pops".to_string()),
            ),
            (
                "STASH Aply",
                GitSubcommand::UnknownStash("Aply".to_string()),
            ),
            // bad index — must NOT default to stash@{0}
            (
                "stash drop abc",
                GitSubcommand::BadStashIndex {
                    action: "drop".to_string(),
                    arg: "abc".to_string(),
                },
            ),
            (
                "stash show 1x",
                GitSubcommand::BadStashIndex {
                    action: "show".to_string(),
                    arg: "1x".to_string(),
                },
            ),
            // top-level unknown word — named, not generic help
            ("statsu", GitSubcommand::Unknown("statsu".to_string())),
            ("push", GitSubcommand::Unknown("push".to_string())),
        ];
        for (input, expected) in cases {
            assert_eq!(&parse_git_args(input), expected, "input: {input:?}");
        }
        // Still-valid shapes are untouched
        assert_eq!(parse_git_args("stash"), GitSubcommand::Stash);
        assert_eq!(parse_git_args("stash push"), GitSubcommand::Stash);
        assert_eq!(parse_git_args("stash pop"), GitSubcommand::StashPop);
        assert_eq!(
            parse_git_args("stash drop 2"),
            GitSubcommand::StashDrop(Some(2))
        );
        assert_eq!(parse_git_args("stash drop"), GitSubcommand::StashDrop(None));
        // Trailing whitespace after show/drop still means "no index given"
        assert_eq!(
            parse_git_args("stash show "),
            GitSubcommand::StashShow(None)
        );
    }

    /// Drift guard: every word in STASH_SUBCOMMANDS must parse to a real
    /// (non-Unknown) variant — the const and the match arms are two surfaces
    /// of one fact (Day 140: derive enumerations, don't copy them).
    #[test]
    fn test_stash_subcommands_const_covers_parse() {
        for word in STASH_SUBCOMMANDS {
            let parsed = parse_git_args(&format!("stash {word}"));
            assert!(
                !matches!(
                    parsed,
                    GitSubcommand::UnknownStash(_) | GitSubcommand::Unknown(_)
                ),
                "STASH_SUBCOMMANDS lists '{word}' but parse_git_args treats it as unknown"
            );
        }
    }

    /// Drift guard (Day 142): the `/git` help text must mention every
    /// subcommand in `commands::GIT_SUBCOMMANDS` and every stash sub-word in
    /// `STASH_SUBCOMMANDS`. Adding a subcommand without updating the help is
    /// now a test failure instead of a silently stale surface — the exact
    /// drift class from Day 140 (hand-typed enumeration near the real list).
    #[test]
    fn test_git_help_text_covers_all_subcommands() {
        let help = git_help_text();
        assert!(!help.is_empty(), "git_help_text() must not be empty");
        for sub in crate::commands::GIT_SUBCOMMANDS {
            assert!(
                help.contains(&format!("/git {sub}")),
                "git_help_text() is missing '/git {sub}' — GIT_SUBCOMMANDS lists it"
            );
        }
        for word in STASH_SUBCOMMANDS {
            assert!(
                help.contains(&format!("stash {word}")),
                "git_help_text() is missing 'stash {word}' — STASH_SUBCOMMANDS lists it"
            );
        }
    }

    /// Same guard for the /help surface: the help_data.rs `/git` entry is a
    /// second prose copy of the same enumeration (and was missing 'stage'
    /// when this test landed — live proof of the drift class).
    #[test]
    fn test_help_data_git_entry_covers_all_subcommands() {
        let entry =
            crate::help_data::command_help("git").expect("help_data must have a /git entry");
        for sub in crate::commands::GIT_SUBCOMMANDS {
            assert!(
                entry.contains(&format!("/git {sub}")),
                "help_data /git entry is missing '/git {sub}' — GIT_SUBCOMMANDS lists it"
            );
        }
    }

    #[test]
    fn test_git_subcommand_stash_push() {
        // "stash push" is an explicit alias for "stash"
        assert_eq!(parse_git_args("stash push"), GitSubcommand::Stash);
        assert_eq!(parse_git_args("STASH PUSH"), GitSubcommand::Stash);
    }

    #[test]
    fn test_format_stash_list_empty() {
        let result = format_stash_list("");
        assert!(
            result.contains("no stashes"),
            "Empty input should show 'no stashes': {result}"
        );
    }

    #[test]
    fn test_format_stash_list_single_entry() {
        let input = "stash@{0}: WIP on main: abc1234 fix tests";
        let result = format_stash_list(input);
        // Should contain the stash ref
        assert!(
            result.contains("stash@{0}"),
            "Should contain stash ref: {result}"
        );
        // Should contain the message
        assert!(
            result.contains("fix tests"),
            "Should contain the message: {result}"
        );
    }

    #[test]
    fn test_format_stash_list_multiple_entries() {
        let input = "\
stash@{0}: WIP on main: abc1234 fix tests
stash@{1}: On feature: def5678 wip stuff";
        let result = format_stash_list(input);
        assert!(
            result.contains("stash@{0}"),
            "Should contain first stash ref: {result}"
        );
        assert!(
            result.contains("stash@{1}"),
            "Should contain second stash ref: {result}"
        );
        assert!(
            result.contains("fix tests"),
            "Should contain first message: {result}"
        );
        assert!(
            result.contains("wip stuff"),
            "Should contain second message: {result}"
        );
    }

    #[test]
    fn test_format_stash_list_uses_ansi_colors() {
        let input = "stash@{0}: WIP on main: abc1234 fix tests";
        let result = format_stash_list(input);
        // Should use YELLOW for stash ref
        assert!(
            result.contains("\x1b[33m"),
            "Should use YELLOW ANSI code: {result}"
        );
        // Should use BOLD for message
        assert!(
            result.contains("\x1b[1m"),
            "Should use BOLD ANSI code: {result}"
        );
        // Should use DIM for middle part
        assert!(
            result.contains("\x1b[2m"),
            "Should use DIM ANSI code: {result}"
        );
    }

    #[test]
    fn test_git_subcommand_diff() {
        assert_eq!(
            parse_git_args("diff"),
            GitSubcommand::Diff { cached: false }
        );
        assert_eq!(
            parse_git_args("DIFF"),
            GitSubcommand::Diff { cached: false }
        );
        assert_eq!(
            parse_git_args("diff --cached"),
            GitSubcommand::Diff { cached: true }
        );
        assert_eq!(
            parse_git_args("DIFF --CACHED"),
            GitSubcommand::Diff { cached: true }
        );
        // Non-cached flag treated as not cached
        assert_eq!(
            parse_git_args("diff --stat"),
            GitSubcommand::Diff { cached: false }
        );
    }

    #[test]
    fn test_git_subcommand_branch() {
        assert_eq!(parse_git_args("branch"), GitSubcommand::Branch(None));
        assert_eq!(parse_git_args("BRANCH"), GitSubcommand::Branch(None));
        assert_eq!(
            parse_git_args("branch feature/new"),
            GitSubcommand::Branch(Some("feature/new".to_string()))
        );
        assert_eq!(
            parse_git_args("BRANCH my-branch"),
            GitSubcommand::Branch(Some("my-branch".to_string()))
        );
        // branch with empty name is just listing
        assert_eq!(parse_git_args("branch  "), GitSubcommand::Branch(None));
    }

    #[test]
    fn test_git_branch_returns_something_in_repo() {
        let branch = git_branch();
        // Outside a git repo (e.g. cargo-mutants temp dir), branch is None — that's fine
        if let Some(name) = branch {
            assert!(!name.is_empty(), "Branch name should not be empty");
            assert!(
                !name.contains('\n'),
                "Branch name should not contain newlines"
            );
        }
    }

    #[test]
    fn test_detect_base_branch_returns_valid_name() {
        let base = detect_base_branch();
        assert!(
            base == "main" || base == "master",
            "Base branch should be 'main' or 'master', got: {base}"
        );
    }

    #[test]
    fn test_get_branch_diff_runs() {
        // Should not panic; may return None outside a git repo
        let base = detect_base_branch();
        let diff = get_branch_diff(&base);
        if let Some(d) = diff {
            assert!(d.len() < 50_000_000, "Diff should be reasonable size");
        }
    }

    #[test]
    fn test_get_branch_commits_runs() {
        // Should not panic; may return None outside a git repo
        let base = detect_base_branch();
        let commits = get_branch_commits(&base);
        if let Some(c) = commits {
            assert!(c.len() < 10_000_000, "Commits output should be reasonable");
        }
    }

    #[test]
    fn test_build_pr_description_prompt_contains_info() {
        let prompt = build_pr_description_prompt(
            "feature/test",
            "main",
            "abc1234 Add feature\ndef5678 Fix bug\n",
            "+++ b/src/main.rs\n+// new code\n",
        );
        assert!(
            prompt.contains("feature/test"),
            "Prompt should contain branch name"
        );
        assert!(prompt.contains("main"), "Prompt should contain base branch");
        assert!(prompt.contains("abc1234"), "Prompt should contain commits");
        assert!(prompt.contains("new code"), "Prompt should contain diff");
        assert!(
            prompt.contains("TITLE:"),
            "Prompt should ask for TITLE format"
        );
    }

    #[test]
    fn test_build_pr_description_prompt_truncates_large_diff() {
        let large_diff = "x".repeat(20_000);
        let prompt = build_pr_description_prompt("branch", "main", "commit1", &large_diff);
        assert!(
            prompt.contains("diff truncated"),
            "Large diffs should be truncated"
        );
        // The prompt should not be the full 20k+ length
        assert!(
            prompt.len() < 20_000,
            "Prompt should be truncated, got {} chars",
            prompt.len()
        );
    }

    #[test]
    fn test_parse_pr_description_valid() {
        let response = "TITLE: feat: add PR creation command\n---\nThis PR adds the `/pr create` command.\n\n- New command\n- AI-generated descriptions";
        let result = parse_pr_description(response);
        assert!(result.is_some(), "Should parse valid response");
        let (title, body) = result.unwrap();
        assert_eq!(title, "feat: add PR creation command");
        assert!(body.contains("This PR adds"));
        assert!(body.contains("- New command"));
    }

    #[test]
    fn test_parse_pr_description_with_extra_whitespace() {
        let response =
            "\n  TITLE: fix: resolve crash on startup\n---\n\nFixed the null pointer issue.\n  ";
        let result = parse_pr_description(response);
        assert!(result.is_some(), "Should parse with extra whitespace");
        let (title, body) = result.unwrap();
        assert_eq!(title, "fix: resolve crash on startup");
        assert!(body.contains("Fixed the null pointer"));
    }

    #[test]
    fn test_parse_pr_description_missing_title() {
        let response = "Some random text without TITLE line\n---\nbody here";
        let result = parse_pr_description(response);
        assert!(result.is_none(), "Should fail without TITLE: line");
    }

    #[test]
    fn test_parse_pr_description_missing_separator() {
        let response = "TITLE: some title\nbody without separator";
        let result = parse_pr_description(response);
        assert!(result.is_none(), "Should fail without --- separator");
    }

    #[test]
    fn test_parse_pr_description_empty_title() {
        let response = "TITLE: \n---\nbody here";
        let result = parse_pr_description(response);
        assert!(result.is_none(), "Should fail with empty title");
    }

    // ── colorize_diff tests ──────────────────────────────────────────────

    #[test]
    fn colorize_diff_green_for_additions() {
        let diff = "+added line\n context\n";
        let result = colorize_diff(diff);
        assert!(
            result.contains("\x1b[32m+added line\x1b[0m"),
            "Addition lines should be green: {result}"
        );
    }

    #[test]
    fn colorize_diff_red_for_deletions() {
        let diff = "-removed line\n context\n";
        let result = colorize_diff(diff);
        assert!(
            result.contains("\x1b[31m-removed line\x1b[0m"),
            "Deletion lines should be red: {result}"
        );
    }

    #[test]
    fn colorize_diff_cyan_for_hunk_headers() {
        let diff = "@@ -1,3 +1,4 @@\n context\n";
        let result = colorize_diff(diff);
        assert!(
            result.contains("\x1b[36m@@ -1,3 +1,4 @@\x1b[0m"),
            "Hunk headers should be cyan: {result}"
        );
    }

    #[test]
    fn colorize_diff_bold_for_file_headers() {
        let diff = "diff --git a/foo.rs b/foo.rs\n--- a/foo.rs\n+++ b/foo.rs\n";
        let result = colorize_diff(diff);
        assert!(
            result.contains("\x1b[1mdiff --git a/foo.rs b/foo.rs\x1b[0m"),
            "diff --git lines should be bold: {result}"
        );
        assert!(
            result.contains("\x1b[1m--- a/foo.rs\x1b[0m"),
            "--- lines should be bold: {result}"
        );
        assert!(
            result.contains("\x1b[1m+++ b/foo.rs\x1b[0m"),
            "+++ lines should be bold: {result}"
        );
    }

    #[test]
    fn colorize_diff_context_lines_unchanged() {
        let diff = " context line\nanother context\n";
        let result = colorize_diff(diff);
        assert!(
            result.contains(" context line\n"),
            "Context lines should be unchanged: {result}"
        );
        assert!(
            result.contains("another context\n"),
            "Context lines should be unchanged: {result}"
        );
        // Should NOT contain any ANSI codes on context lines
        assert!(
            !result.contains("\x1b[32m context line"),
            "Context lines should not be colored"
        );
    }

    #[test]
    fn colorize_diff_empty_input() {
        let result = colorize_diff("");
        assert_eq!(result, "", "Empty input should return empty output");
    }

    // ── co-authored-by trailer tests ─────────────────────────────────────

    #[test]
    fn co_authored_trailer_normal_message() {
        let result = append_co_authored_trailer("fix: typo");
        assert_eq!(
            result,
            "fix: typo\n\nCo-authored-by: yoyo <yoyo@users.noreply.github.com>"
        );
    }

    #[test]
    fn co_authored_trailer_empty_message() {
        let result = append_co_authored_trailer("");
        assert!(
            result.contains("Co-authored-by: yoyo"),
            "Should still append trailer to empty message"
        );
    }

    #[test]
    fn co_authored_trailer_already_present() {
        let msg = "fix: typo\n\nCo-authored-by: yoyo <yoyo@users.noreply.github.com>";
        let result = append_co_authored_trailer(msg);
        assert_eq!(result, msg, "Should not duplicate existing trailer");
    }

    #[test]
    fn co_authored_trailer_multiline_message() {
        let msg = "feat: add new command\n\nThis adds a cool new feature\nwith multiple lines.";
        let result = append_co_authored_trailer(msg);
        assert!(
            result.starts_with(msg),
            "Original message should be preserved"
        );
        assert!(
            result.ends_with("Co-authored-by: yoyo <yoyo@users.noreply.github.com>"),
            "Trailer should be at the end"
        );
        // Ensure proper blank line separation
        assert!(
            result.contains("\n\nCo-authored-by:"),
            "Trailer should be separated by a blank line"
        );
    }

    // --- Destructive guard tests ---

    #[test]
    fn destructive_guard_allows_safe_commands() {
        // Read-only commands should never be blocked, even from project root
        let project_root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        for safe in &[
            &["--version"][..],
            &["rev-parse", "--abbrev-ref", "HEAD"],
            &["log", "--oneline", "-5"],
            &["diff", "--cached"],
            &["status"],
            &["show", "HEAD"],
            &["tag", "--sort=-creatordate"],
            &["tag", "-l", "evolution-*"],
            &["branch", "--show-current"],
            &["ls-files", "src/"],
        ] {
            assert!(
                destructive_guard(safe, project_root).is_none(),
                "Safe command {:?} should not be blocked",
                safe
            );
        }
    }

    #[test]
    fn destructive_guard_blocks_known_bad_commands_in_project_root() {
        // Pass the project root explicitly — should trigger for every destructive command
        let project_root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        for cmd in DESTRUCTIVE_GIT_COMMANDS {
            let args = &[*cmd, "--help"];
            let result = destructive_guard(&args[..], project_root);
            assert!(
                result.is_some(),
                "Destructive command '{}' should be blocked from project root",
                cmd
            );
            assert_eq!(result.unwrap(), *cmd);
        }
    }

    #[test]
    #[serial]
    fn destructive_guard_allows_destructive_in_temp_dir() {
        // Pass a temp directory as cwd — destructive commands should be allowed.
        // No std::env::set_current_dir needed — that was the source of the race.
        let tmp = std::env::temp_dir();
        let result = destructive_guard(&["commit", "-m", "test"], &tmp);
        assert!(
            result.is_none(),
            "Destructive command in temp dir should NOT be blocked"
        );
    }

    #[test]
    fn destructive_guard_empty_args() {
        let project_root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        assert!(
            destructive_guard(&[], project_root).is_none(),
            "Empty args should pass"
        );
    }

    #[test]
    fn destructive_guard_list_covers_original_incident() {
        // The original incident was `run_git(&["revert", "HEAD", "--no-edit"])`
        assert!(
            DESTRUCTIVE_GIT_COMMANDS.contains(&"revert"),
            "revert must be in destructive list (original incident)"
        );
        assert!(
            DESTRUCTIVE_GIT_COMMANDS.contains(&"reset"),
            "reset must be in destructive list"
        );
        assert!(
            DESTRUCTIVE_GIT_COMMANDS.contains(&"push"),
            "push must be in destructive list"
        );
    }

    #[test]
    fn run_git_safe_command_passes_guard() {
        // Sanity check: run_git with a safe command still works
        let result = run_git(&["--version"]);
        assert!(result.is_ok());
    }

    /// Build a throwaway repo in `root`. Shells git **directly** on purpose:
    /// `run_git`'s destructive guard is the thing we must not disturb, and
    /// every other scratch-repo test in this crate does the same.
    fn init_scratch_repo(root: &std::path::Path) {
        let out = std::process::Command::new("git")
            .arg("-C")
            .arg(root)
            .args(["init", "--quiet"])
            .output()
            .expect("git init should run");
        assert!(out.status.success(), "git init failed in scratch repo");
    }

    /// Stage everything. `ls-files` reads the **index**, which `git add`
    /// populates — so no `git commit`, and therefore no `user.email`/`user.name`
    /// config is needed for these fixtures.
    fn stage_all(root: &std::path::Path) {
        let out = std::process::Command::new("git")
            .arg("-C")
            .arg(root)
            .args(["add", "-A"])
            .output()
            .expect("git add should run");
        assert!(out.status.success(), "git add failed in scratch repo");
    }

    /// #863: git quotes **and** octal-escapes non-ASCII characters in the paths
    /// it prints, because `core.quotepath` defaults to *on*. `src/näme.rs` comes
    /// back as the literal bytes `"src/n\303\244me.rs"` — quoted, escaped, and
    /// unusable as a path by every consumer that reads git's output.
    ///
    /// Emission point: the `String` a caller of `run_git_in_dir` receives, never
    /// the argv one layer below.
    #[test]
    fn run_git_in_dir_returns_non_ascii_paths_raw_not_quotepath_escaped() {
        let tmp = tempfile::TempDir::new().expect("tempdir");
        let root = tmp.path();
        init_scratch_repo(root);

        // Anti-vacuous: a transcription slip that quietly made this ASCII would
        // let the test pass by agreeing with itself.
        let name = "näme.rs";
        assert!(
            name.bytes().any(|b| b >= 0x80),
            "fixture filename must carry a non-ASCII byte or this test is vacuous"
        );

        std::fs::create_dir_all(root.join("src")).expect("mkdir src");
        std::fs::write(root.join("src").join(name), "// hi\n").expect("write fixture");
        stage_all(root);

        // Whole-string equality, never `contains`: a partial assertion is a
        // green light over the fragment it does not inspect.
        let out = run_git_in_dir(root, &["ls-files"]).expect("ls-files should succeed");
        assert_eq!(
            out, "src/näme.rs",
            "non-ASCII path must come back raw; git's default quoting yields the \
             literal bytes \"src/n\\303\\244me.rs\", which no consumer can use"
        );
    }

    /// The near-miss guard, and the whole regression surface. A path containing
    /// a plain **space** is *not* quoted by git, so it is the case that proves
    /// this change is a pure narrowing rather than a new rendering.
    #[test]
    fn run_git_in_dir_leaves_ascii_and_spaced_paths_byte_identical() {
        let tmp = tempfile::TempDir::new().expect("tempdir");
        let root = tmp.path();
        init_scratch_repo(root);

        std::fs::create_dir_all(root.join("src")).expect("mkdir src");
        std::fs::write(root.join("src").join("plain.rs"), "// a\n").expect("write plain");
        std::fs::write(root.join("src").join("two words.rs"), "// b\n").expect("write spaced");
        stage_all(root);

        let out = run_git_in_dir(root, &["ls-files"]).expect("ls-files should succeed");
        assert_eq!(
            out, "src/plain.rs\nsrc/two words.rs",
            "ASCII and space-carrying paths must be byte-identical to before"
        );
    }

    /// Deliberately **weak**, and it says so: this proves every git invocation in
    /// the production half of this module is *routed* through the one builder,
    /// never that the flag reaches the wire. The behavioural half is the two
    /// tempdir tests above; `run_git`, `run_git_output` and `run_git_commit`
    /// resolve against the **process** cwd, and moving that is process-global
    /// (#780), so they cannot be driven from a test without corrupting siblings.
    #[test]
    fn every_git_invocation_in_this_module_goes_through_the_shared_builder() {
        let src = include_str!("git.rs");
        // Needles assembled at runtime so this test cannot match itself.
        let raw = format!("Command{}new(\"git\")", "::");
        let marker = format!("#[cfg(test)]\nmod {}", "tests");
        let prod = src
            .split(&marker)
            .next()
            .expect("split yields a first half");

        assert_eq!(
            prod.matches(&raw).count(),
            1,
            "every git invocation must go through the one builder; a second raw \
             `{raw}` in the production half is a helper that skipped it"
        );
        assert_eq!(
            prod.matches("core.quotepath=off").count(),
            1,
            "the flag must be stated exactly once — two copies is how they drift"
        );
        // #1345: each of the four spawns pins the cwd its guard checked.
        assert!(
            prod.matches("git_command_in(cwd.as_deref())").count() >= 4,
            "all four helpers must spawn through git_command_in(cwd), the cwd their guard read"
        );
        assert_eq!(
            prod.matches("git_command().").count(),
            0,
            "a spawn skipped the cwd pin"
        );
    }

    #[test]
    #[should_panic(expected = "SAFETY: run_git() called with destructive command")]
    fn run_git_panics_on_destructive_from_project_root() {
        // This should panic because we're in the project root during cargo test
        let _ = run_git(&["revert", "HEAD", "--no-edit"]);
    }

    #[test]
    fn test_parse_git_args_stage() {
        assert_eq!(parse_git_args("stage"), GitSubcommand::Stage);
        assert_eq!(parse_git_args("STAGE"), GitSubcommand::Stage);
        assert_eq!(parse_git_args("Stage"), GitSubcommand::Stage);
    }

    #[test]
    fn test_parse_status_files_basic() {
        let porcelain = " M src/main.rs\n?? new_file.rs\n D deleted.rs\n";
        let files = parse_status_files(porcelain);
        assert_eq!(files.len(), 3);
        assert_eq!(files[0], ("M".to_string(), "src/main.rs".to_string()));
        assert_eq!(files[1], ("??".to_string(), "new_file.rs".to_string()));
        assert_eq!(files[2], ("D".to_string(), "deleted.rs".to_string()));
    }

    #[test]
    fn destructive_guard_sees_the_verb_behind_leading_global_flags() {
        // Round 62's h1: the guard used to read `args.first()`, so any git
        // global flag before the verb hid it. Emission point: the Option the
        // caller (`run_git`) branches on.
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        assert_eq!(
            destructive_guard(&["-c", "user.email=x", "commit", "-m", "m"], root),
            Some("commit")
        );
        // `--git-dir=`/`--work-tree=` can't be resolved here, so the guard keeps
        // the caller's cwd and fails closed rather than waving the call through.
        assert_eq!(
            destructive_guard(&["--git-dir=/tmp/x", "reset", "--hard"], root),
            Some("reset")
        );
        // `-C .` resolves back onto the project root — still blocked.
        assert_eq!(destructive_guard(&["-C", ".", "push"], root), Some("push"));
    }

    #[test]
    fn destructive_guard_allows_dash_c_retarget_outside_the_project_root() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let tmp = std::env::temp_dir();
        let tmp = tmp.to_str().expect("temp dir path is utf-8");
        assert!(destructive_guard(&["-C", tmp, "commit", "-m", "m"], root).is_none());
    }

    #[test]
    #[should_panic(expected = "destructive command 'commit'")]
    fn run_git_panics_on_flag_prefixed_destructive_from_project_root() {
        let _ = run_git(&["-c", "user.email=x", "commit", "-m", "blind round 62"]);
    }

    #[test]
    #[should_panic(expected = "destructive command 'commit'")]
    fn run_git_in_dir_panic_names_the_verb_not_the_leading_flag() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let _ = run_git_in_dir(root, &["-c", "user.email=x", "commit", "-m", "x"]);
    }

    #[test]
    fn test_parse_status_files_multibyte_line_does_not_panic() {
        // Round 62's h2: `line[..2]` sliced inside a multi-byte first character.
        // Emission point: the vec a caller receives.
        assert_eq!(
            parse_status_files("→→ x.rs\n"),
            vec![("→→".to_string(), "x.rs".to_string())]
        );
        // ≥4 bytes but <4 chars — too short to be a porcelain entry, skipped.
        assert_eq!(parse_status_files("✓✓✓\n"), Vec::<(String, String)>::new());
        // The live shape is unchanged: ASCII status code, non-ASCII path.
        assert_eq!(
            parse_status_files(" M src/café.rs\n"),
            vec![("M".to_string(), "src/café.rs".to_string())]
        );
    }

    #[test]
    fn test_parse_status_files_empty() {
        assert_eq!(parse_status_files(""), Vec::<(String, String)>::new());
        assert_eq!(parse_status_files("\n"), Vec::<(String, String)>::new());
    }

    #[test]
    fn test_parse_stage_selection_all() {
        let files = vec![
            ("M".to_string(), "a.rs".to_string()),
            ("M".to_string(), "b.rs".to_string()),
            ("??".to_string(), "c.rs".to_string()),
        ];
        assert_eq!(parse_stage_selection("all", &files), vec![0, 1, 2]);
        assert_eq!(parse_stage_selection("a", &files), vec![0, 1, 2]);
    }

    #[test]
    fn test_parse_stage_selection_single() {
        let files = vec![
            ("M".to_string(), "a.rs".to_string()),
            ("M".to_string(), "b.rs".to_string()),
            ("??".to_string(), "c.rs".to_string()),
        ];
        assert_eq!(parse_stage_selection("1", &files), vec![0]);
        assert_eq!(parse_stage_selection("2", &files), vec![1]);
        assert_eq!(parse_stage_selection("3", &files), vec![2]);
    }

    #[test]
    fn test_parse_stage_selection_range() {
        let files = vec![
            ("M".to_string(), "a.rs".to_string()),
            ("M".to_string(), "b.rs".to_string()),
            ("??".to_string(), "c.rs".to_string()),
            ("D".to_string(), "d.rs".to_string()),
        ];
        assert_eq!(parse_stage_selection("1-3", &files), vec![0, 1, 2]);
        assert_eq!(parse_stage_selection("2-4", &files), vec![1, 2, 3]);
    }

    #[test]
    fn test_parse_stage_selection_comma_separated() {
        let files = vec![
            ("M".to_string(), "a.rs".to_string()),
            ("M".to_string(), "b.rs".to_string()),
            ("??".to_string(), "c.rs".to_string()),
            ("D".to_string(), "d.rs".to_string()),
        ];
        assert_eq!(parse_stage_selection("1,3", &files), vec![0, 2]);
        assert_eq!(parse_stage_selection("1,3,4", &files), vec![0, 2, 3]);
    }

    #[test]
    fn test_parse_stage_selection_mixed() {
        let files = vec![
            ("M".to_string(), "a.rs".to_string()),
            ("M".to_string(), "b.rs".to_string()),
            ("??".to_string(), "c.rs".to_string()),
            ("D".to_string(), "d.rs".to_string()),
            ("M".to_string(), "e.rs".to_string()),
        ];
        assert_eq!(parse_stage_selection("1,3-5", &files), vec![0, 2, 3, 4]);
    }

    #[test]
    fn test_parse_stage_selection_glob() {
        let files = vec![
            ("M".to_string(), "src/main.rs".to_string()),
            ("M".to_string(), "src/lib.rs".to_string()),
            ("??".to_string(), "README.md".to_string()),
            ("M".to_string(), "Cargo.toml".to_string()),
        ];
        assert_eq!(parse_stage_selection("*.rs", &files), vec![0, 1]);
        assert_eq!(parse_stage_selection("*.md", &files), vec![2]);
        assert_eq!(parse_stage_selection("src/*", &files), vec![0, 1]);
    }

    #[test]
    fn test_parse_stage_selection_quit_and_empty() {
        let files = vec![("M".to_string(), "a.rs".to_string())];
        assert_eq!(parse_stage_selection("q", &files), Vec::<usize>::new());
        assert_eq!(parse_stage_selection("", &files), Vec::<usize>::new());
        assert_eq!(parse_stage_selection("  ", &files), Vec::<usize>::new());
    }

    #[test]
    fn test_parse_stage_selection_out_of_range() {
        let files = vec![
            ("M".to_string(), "a.rs".to_string()),
            ("M".to_string(), "b.rs".to_string()),
        ];
        // Out-of-range numbers are silently dropped
        assert_eq!(parse_stage_selection("5", &files), Vec::<usize>::new());
        assert_eq!(parse_stage_selection("0", &files), Vec::<usize>::new());
        // But valid ones remain
        assert_eq!(parse_stage_selection("1,5", &files), vec![0]);
    }

    #[test]
    fn test_parse_stage_selection_deduplicates() {
        let files = vec![
            ("M".to_string(), "a.rs".to_string()),
            ("M".to_string(), "b.rs".to_string()),
            ("M".to_string(), "c.rs".to_string()),
        ];
        // Overlapping range and explicit number
        assert_eq!(parse_stage_selection("1-2,2", &files), vec![0, 1]);
    }

    #[test]
    fn test_glob_match_simple_patterns() {
        assert!(glob_match_simple("*.rs", "main.rs"));
        assert!(glob_match_simple("*.rs", "src/lib.rs"));
        assert!(!glob_match_simple("*.rs", "main.toml"));
        assert!(glob_match_simple("src/*", "src/main.rs"));
        assert!(!glob_match_simple("src/*", "tests/main.rs"));
        assert!(glob_match_simple("??.rs", "ab.rs"));
        assert!(!glob_match_simple("??.rs", "abc.rs"));
    }

    #[test]
    fn test_file_change_counts_returns_results() {
        // In the yoyo repo, there should be at least some changed files in the last 30 days
        // This test runs against the real repo — it's an integration-style test
        let counts = file_change_counts(30);
        // Don't assert specific files, but the function should not panic
        // and should return some results in a repo with history
        // (may be empty in shallow clones, which is fine)
        let _ = counts; // just verify it doesn't panic
    }
}
