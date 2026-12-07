//! Named sub-agent definition files (#1250, milestone 1 of 4): discover,
//! validate and list. Nothing here becomes a prompt yet — that is milestone 2,
//! together with the project-trust gate.
//!
//! The format is Claude Code's (<https://code.claude.com/docs/en/sub-agents>):
//! a Markdown file whose first line is `---`, a YAML frontmatter block closed
//! by `---`, then the body (the future system prompt). The frontmatter is read
//! with `serde_yaml_ng` — the YAML crate yoagent already depends on — never by
//! hand (#1184 is the lesson about hand-parsed config shapes).
//!
//! Where it looks: `.yoyo/agents/` and `.claude/agents/` in the cwd and in
//! every parent up to and including the repo root (the nearest ancestor that
//! holds `.git`, file or directory), as Claude Code does. With no `.git` above
//! the cwd only the cwd is searched, so a stray `~/.claude/agents` is never
//! read as project scope. The home directory is never a project ancestor: its
//! dirs are user scope, `~/.yoyo/agents/` and `~/.claude/agents/`, searched
//! last. Each agents dir is searched recursively, as Claude Code does, up to
//! 8 levels of subfolders, never through a symlinked directory; a file's scope
//! is its agents dir's, however deep it sits. Precedence on a duplicate
//! `name`: the closest directory wins, `.yoyo` beats `.claude` within one
//! directory, any project dir beats user, and within one agents dir the first
//! file in sorted path order wins; the loser is listed as shadowed.

use std::path::{Path, PathBuf};

/// The frontmatter keys yoyo reads and acts on. `permissionMode` is acted on
/// only for `plan` (see [`permission_mode_verdict`]).
const KNOWN_KEYS: &[&str] = &[
    "name",
    "description",
    "tools",
    "disallowedTools",
    "model",
    "maxTurns",
];

/// Every key in Claude Code's frontmatter table
/// (<https://code.claude.com/docs/en/sub-agents>, read Day 273), each with one
/// verdict in [`key_verdict`] (#1256). A key outside this list is not
/// Claude Code's either and is ignored, as Claude Code ignores it.
const CLAUDE_CODE_KEYS: &[&str] = &[
    "name",
    "description",
    "tools",
    "disallowedTools",
    "model",
    "permissionMode",
    "maxTurns",
    "autoCompactWindow",
    "skills",
    "mcpServers",
    "hooks",
    "memory",
    "background",
    "omitClaudeMd",
    "effort",
    "isolation",
    "color",
    "initialPrompt",
    "experimental",
];

/// What yoyo does with one frontmatter key (#1256).
#[derive(Debug, Clone, PartialEq, Eq)]
enum KeyVerdict {
    /// Read and acted on (`KNOWN_KEYS`).
    Honoured,
    /// `permissionMode: plan`: honoured as a read-only child.
    ReadOnly,
    /// Not acted on, and the child is no looser than the file asks without
    /// it (or the key is not Claude Code's at all): listed as ignored.
    Ignored,
    /// The key restricts the child and yoyo cannot honour it: running the
    /// agent without it would be looser than the file asks, so the
    /// definition is not dispatchable. The reason names the key.
    Refused(String),
}

/// `permissionMode`'s verdict. Only `plan` restricts in a way yoyo can
/// honour. `default`/`manual` (prompt), `acceptEdits`, `auto` and
/// `bypassPermissions` are ignored: a yoyo child already runs under the
/// parent's permission rules (deny lists, directory restrictions, the
/// confirm prompt on bash), so ignoring a value that would *loosen* that
/// fails safe. `dontAsk` (auto-deny) would tighten it and is not implemented,
/// and an unknown value fails closed: yoyo will not guess how much it limits.
fn permission_mode_verdict(value: &serde_yaml_ng::Value) -> KeyVerdict {
    match value {
        serde_yaml_ng::Value::String(mode) => match mode.trim() {
            "plan" => KeyVerdict::ReadOnly,
            "default" | "manual" | "acceptEdits" | "auto" | "bypassPermissions" => {
                KeyVerdict::Ignored
            }
            "dontAsk" => KeyVerdict::Refused(
                "`permissionMode: dontAsk` auto-denies every call that would prompt, which yoyo's \
                 sub-agents do not implement"
                    .to_string(),
            ),
            other => KeyVerdict::Refused(format!(
                "`permissionMode: {other}` is not a mode yoyo knows (Claude Code's are default, \
                 manual, acceptEdits, auto, dontAsk, bypassPermissions and plan), so yoyo will not \
                 guess how much it restricts"
            )),
        },
        _ => KeyVerdict::Refused(
            "`permissionMode` is not a string, so yoyo cannot tell how much it restricts"
                .to_string(),
        ),
    }
}

/// One verdict per key (#1256): see [`KeyVerdict`].
fn key_verdict(key: &str, value: &serde_yaml_ng::Value) -> KeyVerdict {
    use serde_yaml_ng::Value;
    let empty = match value {
        Value::Null => true,
        Value::Mapping(m) => m.is_empty(),
        Value::Sequence(v) => v.is_empty(),
        _ => false,
    };
    match key {
        k if KNOWN_KEYS.contains(&k) => KeyVerdict::Honoured,
        "permissionMode" => permission_mode_verdict(value),
        // A hook the author wrote (e.g. a `PreToolUse` validator on Bash)
        // would be dropped while the tool it guards runs.
        "hooks" if !empty => KeyVerdict::Refused(
            "`hooks` is set, and yoyo does not run an agent file's hooks, so a validator it \
             defines would be dropped while the agent's tools run"
                .to_string(),
        ),
        "isolation" if !empty => KeyVerdict::Refused(format!(
            "`isolation: {}` asks for a separate git worktree, which yoyo does not implement, so \
             the agent would work in your real tree",
            serde_yaml_ng::to_string(value)
                .map(|s| s.trim().to_string())
                .unwrap_or_else(|_| "?".to_string())
        )),
        // Everything else in Claude Code's table (`color`, `effort`,
        // `background`, `skills`, `memory`, `omitClaudeMd`, `initialPrompt`,
        // `autoCompactWindow`, `experimental`, an empty `hooks`/`isolation`,
        // and `mcpServers` — a missing capability, not a missing guard).
        k if CLAUDE_CODE_KEYS.contains(&k) => KeyVerdict::Ignored,
        // Not Claude Code's key either: Claude Code ignores it too.
        _ => KeyVerdict::Ignored,
    }
}

/// The tools a plan-mode (read-only) child loses: the write tools
/// `explore_agent` drops (`tools::READ_ONLY_CHILD_REMOVED_TOOLS`, read, not
/// copied) plus `bash`. Claude Code's plan mode is read-only exploration;
/// explore_agent keeps bash ("a narrowing, not a sandbox"), but a child yoyo
/// cannot ask about a command in cannot tell a read-only command from a
/// writing one, so plan fails closed and drops bash too.
fn plan_mode_removed_tools() -> Vec<String> {
    crate::tools::read_only_child_disallowed(&["bash".to_string()])
}

/// A definition's tool fields resolved against `available` (the real child
/// set in production, `agent_tool_names::child_tool_names`), with
/// `permissionMode: plan` applied as an intersection: it can only remove.
/// The one resolution both the `yoyo agents` row and the `agent` tool read.
pub fn resolve_def_tools(
    def: &AgentDef,
    available: &[&str],
) -> crate::agent_tool_names::ToolResolution {
    let mut r = crate::agent_tool_names::resolve_agent_tools(
        def.tools.as_deref(),
        def.disallowed_tools.as_deref().unwrap_or(&[]),
        available,
    );
    if def.read_only {
        let removed = plan_mode_removed_tools();
        let explicit = def.tools.as_deref().unwrap_or(&[]);
        let before = std::mem::take(&mut r.resolved);
        for name in before {
            if !removed.contains(&name) {
                r.resolved.push(name);
                continue;
            }
            // Name the entry as written when the file listed it.
            for entry in explicit.iter().filter(|e| {
                crate::agent_tool_names::resolve_agent_tools(
                    Some(std::slice::from_ref(*e)),
                    &[],
                    available,
                )
                .resolved
                .contains(&name)
            }) {
                r.unresolved.push(crate::agent_tool_names::Unresolved {
                    field: "tools",
                    entry: entry.clone(),
                    reason: format!("{name} removed by permissionMode: plan (read-only)"),
                });
            }
        }
        if def.tools.is_some() {
            r.usable = !r.resolved.is_empty();
        }
    }
    r
}

/// Longest `name` accepted.
const MAX_NAME_CHARS: usize = 256;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentScope {
    Project,
    User,
}

impl AgentScope {
    fn label(self) -> &'static str {
        match self {
            AgentScope::Project => "project",
            AgentScope::User => "user",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct AgentDef {
    pub name: String,
    pub description: String,
    pub tools: Option<Vec<String>>,
    pub disallowed_tools: Option<Vec<String>>,
    pub model: Option<String>,
    pub max_turns: Option<u32>,
    pub body: String,
    pub path: PathBuf,
    pub scope: AgentScope,
    /// Keys yoyo does not act on and may safely ignore (shown as ignored).
    pub ignored_keys: Vec<String>,
    /// `permissionMode: plan`: the child gets no write tool and no bash
    /// ([`resolve_def_tools`]).
    pub read_only: bool,
    /// Set when a restricting key yoyo cannot honour is present: the
    /// definition is listed as not usable and never dispatched. Names the key.
    pub refusal: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Skipped {
    pub path: PathBuf,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Shadowed {
    pub def: AgentDef,
    pub by: PathBuf,
}

#[derive(Debug, Clone, Default)]
pub struct Discovery {
    pub agents: Vec<AgentDef>,
    pub skipped: Vec<Skipped>,
    pub shadowed: Vec<Shadowed>,
    /// Every directory looked in, in precedence order (missing ones included).
    pub searched: Vec<PathBuf>,
    /// True when no home directory was available, so user dirs were not searched.
    pub home_missing: bool,
    /// The nearest ancestor of the start dir holding `.git`; `None` means only
    /// the start dir was searched as project scope.
    pub repo_root: Option<PathBuf>,
}

/// Split `text` into (frontmatter, body) without byte indexing: the first
/// line must be `---`, and the block ends at the next line that is `---`.
fn split_frontmatter(text: &str) -> Result<(String, String), String> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut lines = text.split_inclusive('\n');
    match lines.next() {
        Some(first) if first.trim_end() == "---" => {}
        _ => return Err("first line is not `---` (no YAML frontmatter)".to_string()),
    }
    let mut frontmatter = String::new();
    for line in lines.by_ref() {
        if line.trim_end() == "---" {
            let body: String = lines.collect();
            return Ok((frontmatter, body));
        }
        frontmatter.push_str(line);
    }
    Err("frontmatter is not closed (no second `---` line)".to_string())
}

/// A string field, or a comma-separated string / YAML list of strings.
fn tool_list(value: &serde_yaml_ng::Value, key: &str) -> Result<Vec<String>, String> {
    use serde_yaml_ng::Value;
    match value {
        Value::String(s) => Ok(s
            .split(',')
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .map(str::to_string)
            .collect()),
        Value::Sequence(items) => items
            .iter()
            .map(|item| match item {
                Value::String(s) => Ok(s.trim().to_string()),
                _ => Err(format!("`{key}` list entries must be strings")),
            })
            .collect(),
        _ => Err(format!(
            "`{key}` must be a comma-separated string or a list"
        )),
    }
}

fn name_problem(name: &str) -> Option<String> {
    if name.trim().is_empty() {
        return Some("`name` is empty".to_string());
    }
    if name.starts_with('-') {
        return Some(format!("`name` {name:?} starts with `-`"));
    }
    if name.contains(':') {
        return Some(format!(
            "`name` {name:?} contains `:`, which Claude Code reserves for plugin agents"
        ));
    }
    let chars = name.chars().count();
    if chars > MAX_NAME_CHARS {
        return Some(format!(
            "`name` is {chars} characters (the limit is {MAX_NAME_CHARS})"
        ));
    }
    None
}

/// Parse one agent file. `Err` carries the one-line reason the listing prints.
pub fn parse_agent_file(text: &str, path: &Path, scope: AgentScope) -> Result<AgentDef, String> {
    use serde_yaml_ng::Value;
    let (frontmatter, body) = split_frontmatter(text)?;
    // A leading newline makes the parser's line numbers file line numbers
    // (the frontmatter starts on line 2, after the opening `---`).
    let parsed: Value = serde_yaml_ng::from_str(&format!("\n{frontmatter}"))
        .map_err(|e| format!("frontmatter is not valid YAML: {e}"))?;
    let map = match parsed {
        Value::Mapping(m) => m,
        Value::Null => serde_yaml_ng::Mapping::new(),
        _ => return Err("frontmatter is not a `key: value` mapping".to_string()),
    };
    let get = |key: &str| map.get(key);
    let string_field = |key: &str| -> Result<Option<String>, String> {
        match get(key) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::String(s)) => Ok(Some(s.clone())),
            Some(_) => Err(format!("`{key}` must be a string")),
        }
    };
    let name = string_field("name")?.ok_or_else(|| "no `name`".to_string())?;
    if let Some(problem) = name_problem(&name) {
        return Err(problem);
    }
    let description = match string_field("description")? {
        Some(d) if !d.trim().is_empty() => d,
        _ => return Err(format!("`name` {name:?} has no `description`")),
    };
    let tools = get("tools").map(|v| tool_list(v, "tools")).transpose()?;
    let disallowed_tools = get("disallowedTools")
        .map(|v| tool_list(v, "disallowedTools"))
        .transpose()?;
    let model = string_field("model")?;
    let max_turns = match get("maxTurns") {
        None | Some(Value::Null) => None,
        Some(Value::Number(n)) => Some(
            // 0 is rejected too: a cap of no turns is not a cap the user
            // meant, and skipping beats silently running with the default.
            n.as_u64()
                .filter(|&n| n > 0)
                .and_then(|n| u32::try_from(n).ok())
                .ok_or_else(|| format!("`maxTurns` {n} is not a positive whole number"))?,
        ),
        Some(_) => return Err("`maxTurns` must be a whole number".to_string()),
    };
    let mut ignored_keys = Vec::new();
    let mut read_only = false;
    let mut refusals = Vec::new();
    for (k, v) in &map {
        let key = match k {
            Value::String(s) => s.clone(),
            other => serde_yaml_ng::to_string(other)
                .map(|s| s.trim().to_string())
                .unwrap_or_else(|_| "?".to_string()),
        };
        match key_verdict(&key, v) {
            KeyVerdict::Honoured => {}
            KeyVerdict::ReadOnly => read_only = true,
            KeyVerdict::Ignored => ignored_keys.push(key),
            KeyVerdict::Refused(reason) => refusals.push(reason),
        }
    }
    let refusal = (!refusals.is_empty()).then(|| refusals.join("; "));
    Ok(AgentDef {
        name,
        description,
        tools,
        disallowed_tools,
        model,
        max_turns,
        body: body.trim().to_string(),
        path: path.to_path_buf(),
        scope,
        ignored_keys,
        read_only,
        refusal,
    })
}

/// The project directories, closest first: `start` and each ancestor up to and
/// including the nearest one holding `.git` (a file in a worktree or
/// submodule, a directory otherwise). No `.git` anywhere above → `start` only,
/// never a walk to `/`. A home directory met as a strict ancestor is left out:
/// its dirs are user scope and are searched as such. Returns the dirs and the
/// repo root, if one was found.
fn project_walk(start: &Path, home: Option<&Path>) -> (Vec<PathBuf>, Option<PathBuf>) {
    let Some(root) = start.ancestors().find(|a| a.join(".git").exists()) else {
        return (vec![start.to_path_buf()], None);
    };
    let canonical = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    let home = home.map(canonical);
    let mut dirs = Vec::new();
    for dir in start.ancestors() {
        let is_home = home.as_ref().is_some_and(|h| *h == canonical(dir));
        if dir == start || !is_home {
            dirs.push(dir.to_path_buf());
        }
        if dir == root {
            break;
        }
    }
    (dirs, Some(root.to_path_buf()))
}

/// Every agent directory, in precedence order: `.yoyo` then `.claude` for each
/// project dir (closest first), then the two under home.
fn agent_dirs(project_dirs: &[PathBuf], home: Option<&Path>) -> Vec<(PathBuf, AgentScope)> {
    let mut dirs = Vec::new();
    for dir in project_dirs {
        dirs.push((dir.join(".yoyo/agents"), AgentScope::Project));
        dirs.push((dir.join(".claude/agents"), AgentScope::Project));
    }
    if let Some(home) = home {
        dirs.push((home.join(".yoyo/agents"), AgentScope::User));
        dirs.push((home.join(".claude/agents"), AgentScope::User));
    }
    dirs
}

/// How many directory levels below an agents dir are searched (Claude Code
/// scans recursively; yoyo bounds it). A deeper directory is reported as
/// skipped, never silently dropped.
const MAX_AGENT_DIR_DEPTH: usize = 8;

/// Collect the `*.md` files under `dir` (at `depth` levels below the agents
/// dir) in sorted path order: entries are sorted per directory and visited
/// depth-first, which is component-wise path order, so results — and so the
/// winner of a duplicate `name` — never depend on `read_dir` order.
///
/// Directories: a real subdirectory is descended into up to
/// [`MAX_AGENT_DIR_DEPTH`]; a *symlinked* directory is never followed (it can
/// loop, and a link pointing outside the folder is not something the user put
/// there) and is reported as skipped. The agents dir itself may be a symlink
/// (e.g. `~/.claude/agents` into a dotfiles repo) and is read, as before.
/// Files: unchanged from the non-recursive scan — any entry ending in `.md`
/// for which `Path::is_file` holds, which follows symlinks, so a symlinked
/// `.md` file is still read and a dangling link is ignored.
fn walk_agent_dir(dir: &Path, depth: usize, found: &mut Vec<Result<PathBuf, Skipped>>) {
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        // A missing agents dir is the common case, not a problem to report.
        Err(e) if depth == 0 && e.kind() == std::io::ErrorKind::NotFound => return,
        Err(e) => {
            found.push(Err(Skipped {
                path: dir.to_path_buf(),
                reason: format!("could not read directory: {e}"),
            }));
            return;
        }
    };
    let mut paths: Vec<PathBuf> = entries.filter_map(|e| e.ok().map(|e| e.path())).collect();
    paths.sort();
    for path in paths {
        let is_link = std::fs::symlink_metadata(&path).is_ok_and(|m| m.file_type().is_symlink());
        if path.is_dir() {
            if is_link {
                found.push(Err(Skipped {
                    path,
                    reason: "symlinked directory: not followed (yoyo only searches folders inside the agents directory)".to_string(),
                }));
            } else if depth + 1 > MAX_AGENT_DIR_DEPTH {
                found.push(Err(Skipped {
                    path,
                    reason: format!(
                        "directory is more than {MAX_AGENT_DIR_DEPTH} levels below the agents directory: not searched"
                    ),
                }));
            } else {
                walk_agent_dir(&path, depth + 1, found);
            }
        } else if path.extension().is_some_and(|x| x == "md") && path.is_file() {
            found.push(Ok(path));
        }
    }
}

/// Discover every `*.md` file in the agent dirs and their subfolders (see
/// [`walk_agent_dir`] for the depth bound and symlinks), walking up
/// from `start` (see [`project_walk`]). Takes the start dir and home as
/// parameters so tests never read the real cwd or home.
pub fn discover_agent_defs(start: &Path, home: Option<&Path>) -> Discovery {
    let (project_dirs, repo_root) = project_walk(start, home);
    let mut out = Discovery {
        home_missing: home.is_none(),
        repo_root,
        ..Discovery::default()
    };
    let mut scanned: Vec<PathBuf> = Vec::new();
    for (dir, scope) in agent_dirs(&project_dirs, home) {
        out.searched.push(dir.clone());
        // Running from $HOME makes a project dir and a user dir the same
        // directory; scan it once (as the project scope) instead of having
        // every file shadow itself.
        let canonical = std::fs::canonicalize(&dir).unwrap_or_else(|_| dir.clone());
        if scanned.contains(&canonical) {
            continue;
        }
        scanned.push(canonical);
        let mut found = Vec::new();
        walk_agent_dir(&dir, 0, &mut found);
        for entry in found {
            let path = match entry {
                Ok(path) => path,
                Err(skip) => {
                    out.skipped.push(skip);
                    continue;
                }
            };
            let parsed = std::fs::read_to_string(&path)
                .map_err(|e| format!("could not read: {e}"))
                .and_then(|text| parse_agent_file(&text, &path, scope));
            match parsed {
                Err(reason) => out.skipped.push(Skipped { path, reason }),
                Ok(def) => match out.agents.iter().find(|a| a.name == def.name) {
                    Some(winner) => {
                        let by = winner.path.clone();
                        out.shadowed.push(Shadowed { def, by });
                    }
                    None => out.agents.push(def),
                },
            }
        }
    }
    out
}

/// What a named agent's `model:` is resolved against (#1250 milestone 3):
/// the session's provider, main model and `sub_agent_model`.
pub struct RunModels {
    pub provider: String,
    pub main_model: String,
    pub sub_agent_model: Option<String>,
}

/// The `status:` label for a def whose verdict is `refusal` (#1255). The
/// runs/doesn't-run verdict is `refusal` itself, from
/// [`crate::agent_dispatch::def_refusal`]; scope, trust and `def.refusal` are
/// read only to name the class, in the order `dispatch_refusal` checks them.
fn status_label(def: &AgentDef, refusal: Option<&str>, trust: ListingTrust) -> String {
    match refusal {
        None => "runs".to_string(),
        Some(_) if def.scope == AgentScope::Project && trust == ListingTrust::Untrusted => {
            "needs --trust-project".to_string()
        }
        // #1259: not a flat refusal. An interactive session started here
        // prompts first, and a yes there runs this agent.
        Some(_) if def.scope == AgentScope::Project && trust == ListingTrust::WillAsk => {
            "needs --trust-project (an interactive session here asks you first)".to_string()
        }
        Some(_) => match &def.refusal {
            Some(reason) => format!("not usable: {reason}"),
            None => "not usable: no tool resolves".to_string(),
        },
    }
}

/// The listing's trust input (#1259): what a session started here would
/// decide before its first turn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListingTrust {
    /// A flag or the trusted-dirs store already trusts the project.
    Trusted,
    /// Untrusted, and a session here would not ask (nothing to ask about).
    Untrusted,
    /// Untrusted by the non-interactive sources, but the session's own grant
    /// function (`config_paths::session_trust_grants`) is non-empty, so an
    /// interactive session here asks first and a yes trusts the project.
    WillAsk,
}

impl ListingTrust {
    /// The trust state the listing evaluates `def_refusal` under: only
    /// `Trusted` is trusted. `WillAsk` is still untrusted until the answer.
    fn is_trusted(self) -> bool {
        self == ListingTrust::Trusted
    }
}

/// One listing line block for a loaded agent. `trust` is what a session
/// started here would decide (see [`handle_agents_command`]).
pub fn render_agent(def: &AgentDef, models: &RunModels, trust: ListingTrust) -> String {
    let project_trusted = trust.is_trusted();
    let mut s = format!(
        "  {}  [{}] {}\n    {}\n",
        def.name,
        def.scope.label(),
        def.path.display(),
        def.description.trim()
    );
    let refusal = crate::agent_dispatch::def_refusal(def, project_trusted);
    s.push_str(&format!(
        "    status: {}\n",
        status_label(def, refusal.as_deref(), trust)
    ));
    if let Some(text) = &refusal {
        s.push_str(&format!("      {text}\n"));
    }
    let join = |v: &[String]| {
        if v.is_empty() {
            "(none listed)".to_string()
        } else {
            v.join(", ")
        }
    };
    let mut details = Vec::new();
    // The tool fields as yoyo resolves them against a sub-agent child's real
    // tool set, not the raw strings: `tools: Read` printed verbatim read as if
    // yoyo understood it.
    let mut tool_notes = Vec::new();
    if def.read_only {
        details.push("permission: plan (read-only)".to_string());
    }
    if def.tools.is_some() || def.disallowed_tools.is_some() || def.read_only {
        let available = crate::agent_tool_names::child_tool_names();
        let r = resolve_def_tools(def, &available);
        if r.usable {
            details.push(format!("tools: {}", join(&r.resolved)));
        }
        if let Some(t) = &def.disallowed_tools {
            details.push(format!("disallowedTools: {}", join(t)));
        }
        if !r.unresolved.is_empty() {
            let entries: Vec<String> = r
                .unresolved
                .iter()
                .map(|u| {
                    let field = if u.field == "tools" {
                        String::new()
                    } else {
                        format!("{} ", u.field)
                    };
                    format!("{field}{} ({})", u.entry, u.reason)
                })
                .collect();
            tool_notes.push(format!("unresolved: {}", entries.join(", ")));
        }
        for entry in &r.whole_tool_removals {
            tool_notes.push(format!(
                "note: disallowedTools {entry} removes the whole tool (yoyo has no per-command rule for sub-agents)"
            ));
        }
    }
    if let Some(m) = &def.model {
        // The same resolution the `agent` tool runs the child on (#1250
        // milestone 3), so this row cannot disagree with the dispatch.
        let c = crate::agent_dispatch::choose_agent_model(
            Some(m),
            &models.provider,
            &models.main_model,
            models.sub_agent_model.as_deref(),
        );
        details.push(match c.fallback_reason {
            Some(reason) => format!("model: {m} (falls back to {}: {reason})", c.model),
            None if c.model == m.trim() => format!("model: {m}"),
            None => format!("model: {m} → {}", c.model),
        });
    }
    if let Some(n) = def.max_turns {
        details.push(format!("maxTurns: {n}"));
    }
    if !details.is_empty() {
        s.push_str(&format!("    {}\n", details.join(" · ")));
    }
    for note in &tool_notes {
        s.push_str(&format!("    {note}\n"));
    }
    if !def.ignored_keys.is_empty() {
        s.push_str(&format!(
            "    ignored keys: {}\n",
            def.ignored_keys.join(", ")
        ));
    }
    s
}

/// One listing line for a skipped file.
pub fn render_skipped(skip: &Skipped) -> String {
    format!("  {}: {}\n", skip.path.display(), skip.reason)
}

/// The whole `yoyo agents` output.
pub fn render_agents_listing(d: &Discovery, models: &RunModels, trust: ListingTrust) -> String {
    let project_trusted = trust.is_trusted();
    let mut s = String::new();
    let looked_in = |s: &mut String| {
        s.push_str(&format!(
            "Looked in (closest first, subfolders up to {MAX_AGENT_DIR_DEPTH} levels deep):\n"
        ));
        for dir in &d.searched {
            s.push_str(&format!("  {}\n", dir.display()));
        }
        if d.repo_root.is_none() {
            s.push_str("  (no `.git` in the cwd or above it: parent directories not searched)\n");
        }
        if d.home_missing {
            s.push_str("  (no home directory: ~/.yoyo/agents and ~/.claude/agents not searched)\n");
        }
    };
    if d.agents.is_empty() && d.skipped.is_empty() && d.shadowed.is_empty() {
        s.push_str("No named sub-agent files found.\n");
        looked_in(&mut s);
        return s;
    }
    // True for every run (#1255): the old header ended "none marked not
    // usable", which was false whenever a project agent sat untrusted.
    let not_running = d
        .agents
        .iter()
        .filter(|a| crate::agent_dispatch::def_refusal(a, project_trusted).is_some())
        .count();
    s.push_str(
        "Named sub-agents (the model can delegate, with the agent tool, to those whose status is `runs`",
    );
    if not_running > 0 {
        s.push_str(&format!(
            "; {not_running} of {} will not run this session",
            d.agents.len()
        ));
    }
    s.push_str(")\n");
    if d.agents.is_empty() {
        s.push_str("\nNo valid agent files.\n");
    } else {
        s.push('\n');
        for def in &d.agents {
            s.push_str(&render_agent(def, models, trust));
        }
    }
    if !d.shadowed.is_empty() {
        s.push_str("\nShadowed:\n");
        for sh in &d.shadowed {
            s.push_str(&format!(
                "  {}  {}  shadowed by {}\n",
                sh.def.name,
                sh.def.path.display(),
                sh.by.display()
            ));
        }
    }
    if !d.skipped.is_empty() {
        s.push_str("\nSkipped:\n");
        for skip in &d.skipped {
            s.push_str(&render_skipped(skip));
        }
    }
    s.push('\n');
    looked_in(&mut s);
    s
}

/// `yoyo agents`: list what was found from the cwd up to the repo root, and
/// under the home dir, each with its status for a session started here.
///
/// Trust is computed the way `parse_args` would decide it (a
/// `--trust-project`/`--trust-project-always` flag, or the cwd recorded as
/// trusted): `yoyo agents` is dispatched before `parse_args` runs, so the
/// process-wide switch alone is not yet set. argv is read here so the
/// dispatcher needs no change.
///
/// The fourth source, the interactive prompt (#1259), is read through the
/// session's own grant function, [`listing_trust`].
pub fn handle_agents_command(models: &RunModels) {
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let home = crate::config::home_dir();
    let d = discover_agent_defs(&cwd, home.as_deref());
    let trust = cwd_listing_trust(&cwd, home.as_deref());
    print!("{}", render_agents_listing(&d, models, trust));
}

/// The trust input for a reader started in `cwd` (#1250): the one function
/// `yoyo agents` and the doctor "Agents" row both call, so they cannot
/// disagree about which project agents are gated. Sources, in order: the
/// process-wide switch, a `--trust-project`/`--trust-project-always` flag in
/// argv (both readers may run before `parse_args` sets the switch), the
/// trusted-dirs store, then the session's own grant function via
/// [`listing_trust`].
pub(crate) fn cwd_listing_trust(cwd: &Path, home: Option<&Path>) -> ListingTrust {
    let trusted = shell_trust_sources(cwd);
    // These readers run before any config is loaded, so read `./.yoyo.toml`
    // the way the session's loader would find it (the only project-local name).
    let config_path = Path::new(".yoyo.toml");
    let project_local = cwd.join(config_path).is_file()
        && crate::config::config_path_is_project_local(config_path, cwd, home);
    let config_text = if project_local {
        std::fs::read_to_string(cwd.join(config_path)).unwrap_or_default()
    } else {
        String::new()
    };
    listing_trust(&config_text, project_local, cwd, home, trusted)
}

/// The non-interactive trust sources a session started in `cwd` reads
/// (`cli::parse_args`: the `--trust-project[-always]` flags, then the trust
/// store), for shell verbs that run before `parse_args` sets
/// `cli::is_trust_project`. The trust prompt is not one of them: the session
/// that would ask it is not this process. Read by `yoyo agents`/`/doctor`
/// ([`cwd_listing_trust`]) and `yoyo watch status` (#1293).
pub(crate) fn shell_trust_sources(cwd: &Path) -> bool {
    let args: Vec<String> = std::env::args().collect();
    crate::cli::is_trust_project()
        || crate::cli_config::has_option(&args, &["--trust-project", "--trust-project-always"])
        || crate::config_paths::dir_is_trusted(cwd)
}

/// The listing's trust verdict from the same inputs a session decides with:
/// the non-interactive sources (`trusted`), then whether the trust prompt
/// would have anything to ask (`config_paths::session_trust_grants`, the
/// function `cli::parse_args` calls). The prompt's tty condition is not
/// checked, because the session the user would start is not this process;
/// the status says "an interactive session" instead.
pub(crate) fn listing_trust(
    config_text: &str,
    project_local: bool,
    root: &Path,
    home: Option<&Path>,
    trusted: bool,
) -> ListingTrust {
    if trusted {
        return ListingTrust::Trusted;
    }
    let grants = crate::config_paths::session_trust_grants(config_text, project_local, root, home);
    if crate::config_paths::should_prompt_for_trust(false, false, true, &grants, true) {
        ListingTrust::WillAsk
    } else {
        ListingTrust::Untrusted
    }
}

/// The doctor row. Inside a session (#1261) it describes what the session's
/// `agent` tool loaded ([`crate::agent_dispatch::loaded_agents`]): `/cd` moves
/// the process cwd without rebuilding that tool, so rediscovering from the cwd
/// could list agents the model cannot call. With no session (`yoyo doctor`) it
/// uses the process cwd, the root a session started here would use.
pub(crate) fn doctor_check_here(
    surface: crate::commands_dev::DoctorSurface,
) -> crate::commands_dev::DoctorCheck {
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let home = crate::config::home_dir();
    let loaded = crate::agent_dispatch::loaded_agents();
    let session_trusted = crate::cli::is_trust_project();
    doctor_row(
        loaded.as_ref(),
        &cwd,
        home.as_deref(),
        session_trusted,
        surface,
    )
}

/// The row from explicit inputs, so a test can move "the cwd" without moving
/// the process's. `loaded` is the session tool's record; when present, the
/// root, the discovery and the trust (the tool's own live predicate,
/// `cli::is_trust_project`, passed as `session_trusted`) all come from the
/// session, never from `cwd`. Without it, the surface decides: in the REPL no
/// record means this session built no `agent` tool (`--no-tools`), so the row
/// says what `/agents` says; on the shell (`yoyo doctor`, which never builds
/// one) it uses the `yoyo agents` inputs, what a session started here loads.
pub(crate) fn doctor_row(
    loaded: Option<&crate::agent_dispatch::LoadedAgents>,
    cwd: &Path,
    home: Option<&Path>,
    session_trusted: bool,
    surface: crate::commands_dev::DoctorSurface,
) -> crate::commands_dev::DoctorCheck {
    let listing_cmd = crate::commands_dev::command_form(surface, "agents");
    if let Some(l) = loaded {
        return doctor_check(
            &l.discovery,
            &l.root,
            session_trust(session_trusted),
            &listing_cmd,
        );
    }
    if surface == crate::commands_dev::DoctorSurface::Repl {
        return crate::commands_dev::DoctorCheck {
            name: "Agents".to_string(),
            status: crate::commands_dev::DoctorStatus::Pass,
            detail: format!("{NO_AGENT_TOOL}; {NO_AGENT_TOOL_POINTER}"),
        };
    }
    let d = discover_agent_defs(cwd, home);
    doctor_check(&d, cwd, cwd_listing_trust(cwd, home), &listing_cmd)
}

/// What a session with no `agent` tool says about named agents (#1261). One
/// sentence for both in-session readers (`/agents` and the `/doctor` row), so
/// they cannot drift apart.
pub(crate) const NO_AGENT_TOOL: &str =
    "This session has no `agent` tool (for example, it was started with --no-tools)";

/// Where to look instead, for the same two readers as [`NO_AGENT_TOOL`].
const NO_AGENT_TOOL_POINTER: &str =
    "`yoyo agents` (in a shell) lists what a session started there would load";

/// The trust a reader of the session's record uses (#1261): the session has
/// already decided (flag, store, or its own prompt), so the tool's predicate
/// is the whole answer and nothing is left to "ask first". One function, so
/// `/doctor`'s row and `/agents` cannot read trust two ways.
fn session_trust(session_trusted: bool) -> ListingTrust {
    if session_trusted {
        ListingTrust::Trusted
    } else {
        ListingTrust::Untrusted
    }
}

/// The REPL `/agents` (#1261): the listing of what this session's `agent`
/// tool loaded. Root, discovery and trust all come from the tool's record and
/// predicate, the same inputs as the in-session `/doctor` row; nothing is
/// rediscovered, so after `/cd` it still describes the tool's root. `None`
/// (no record) means no `agent` tool was built in this session.
pub(crate) fn session_agents_listing(
    loaded: Option<&crate::agent_dispatch::LoadedAgents>,
    session_trusted: bool,
    models: &RunModels,
) -> String {
    let Some(l) = loaded else {
        return format!(
            "{NO_AGENT_TOOL}, so no named sub-agent can run in it.\n{NO_AGENT_TOOL_POINTER}.\n"
        );
    };
    let root = crate::cli::sanitize_for_display(&l.root.display().to_string());
    format!(
        "Loaded by this session's `agent` tool, searched from {root} when the session's tools \
         were last built (a `/cd` alone does not rebuild them).\n\n{}",
        render_agents_listing(&l.discovery, models, session_trust(session_trusted))
    )
}

/// `/agents` in the REPL: print [`session_agents_listing`] for the live record.
pub(crate) fn handle_session_agents(models: &RunModels) {
    print!(
        "{}",
        session_agents_listing(
            crate::agent_dispatch::loaded_agents().as_ref(),
            crate::cli::is_trust_project(),
            models,
        )
    );
}

/// The longest skip reason the doctor row prints, in bytes.
const MAX_DOCTOR_REASON: usize = 160;

/// The searched agents directory `path` was found under (the longest
/// `searched` entry it starts with), so two files can be compared by root.
fn agents_root<'a>(d: &'a Discovery, path: &Path) -> Option<&'a Path> {
    d.searched
        .iter()
        .filter(|dir| path.starts_with(dir))
        .max_by_key(|dir| dir.as_os_str().len())
        .map(PathBuf::as_path)
}

/// `path` relative to `start` when it is below it, made safe for a terminal
/// (a repository authors its file names).
fn doctor_path(path: &Path, start: &Path) -> String {
    let shown = path.strip_prefix(start).unwrap_or(path);
    crate::cli::sanitize_for_display(&shown.display().to_string())
}

/// The `yoyo doctor` "Agents" row (#1250 milestone 4). Counts and file names
/// only: never a description, body or frontmatter. A skip reason is yoyo's
/// own one-line text (it may quote a `name` with escapes), sanitized and cut.
///
/// Arguments and where production takes them:
/// - `d`: [`discover_agent_defs`] from the process cwd, as `yoyo agents` does.
/// - `start`: that same cwd, only to shorten the paths shown.
/// - `trust`: [`cwd_listing_trust`], the function `yoyo agents` calls.
/// - `listing_cmd`: how to type `agents` on this surface.
///
/// Classes, each from [`crate::agent_dispatch::def_refusal`], the predicate
/// the `agent` tool and `yoyo agents` read:
/// - gated: refused under `trust` but would run if trusted. Named only when
///   [`crate::agent_dispatch::name_shown_before_trust`] allows; the rest are
///   counted.
/// - not usable: refused even when trusted (a restricting key, no tool).
///
/// Status: Warn when a file was skipped, two files in one agents directory
/// claim one name (Discovery keeps the sorted-first and puts the other in
/// `shadowed`), or a loaded agent can never run. A gated agent alone is Pass:
/// it is the safe default doing its job, the files are fine, and the only
/// fix is a trust decision that is the user's to make, not a defect. A file
/// overridden by a closer directory is also Pass: that is how precedence is
/// meant to work. No files at all is an informational Pass.
pub(crate) fn doctor_check(
    d: &Discovery,
    start: &Path,
    trust: ListingTrust,
    listing_cmd: &str,
) -> crate::commands_dev::DoctorCheck {
    use crate::agent_dispatch::{def_refusal, name_shown_before_trust};
    use crate::commands_dev::{DoctorCheck, DoctorStatus};
    let row = |status, detail| DoctorCheck {
        name: "Agents".to_string(),
        status,
        detail,
    };
    if d.agents.is_empty() && d.skipped.is_empty() && d.shadowed.is_empty() {
        return row(
            DoctorStatus::Pass,
            "none (no files in .yoyo/agents or .claude/agents)".to_string(),
        );
    }
    let trusted = trust.is_trusted();
    let mut gated_named = Vec::new();
    let mut gated_unnamed = 0usize;
    let mut not_usable = 0usize;
    for def in &d.agents {
        if def_refusal(def, trusted).is_none() {
            continue;
        }
        if def_refusal(def, true).is_none() {
            if name_shown_before_trust(&def.name) {
                gated_named.push(def.name.as_str());
            } else {
                gated_unnamed += 1;
            }
        } else {
            not_usable += 1;
        }
    }
    let (same_dir, overridden): (Vec<&Shadowed>, Vec<&Shadowed>) = d
        .shadowed
        .iter()
        .partition(|sh| agents_root(d, &sh.def.path) == agents_root(d, &sh.by));
    let mut parts = vec![format!("{} loaded", d.agents.len())];
    let gated = gated_named.len() + gated_unnamed;
    if gated > 0 {
        let mut who = gated_named.join(", ");
        if gated_unnamed > 0 {
            if !who.is_empty() {
                who.push_str(", ");
            }
            who.push_str(&format!("{gated_unnamed} not named"));
        }
        let ask = if trust == ListingTrust::WillAsk {
            ", an interactive session here asks first"
        } else {
            ""
        };
        parts.push(format!("{gated} need --trust-project ({who}{ask})"));
    }
    if not_usable > 0 {
        parts.push(format!("{not_usable} cannot run even if trusted"));
    }
    if !d.skipped.is_empty() {
        let files: Vec<String> = d
            .skipped
            .iter()
            .map(|sk| {
                let reason = crate::cli::sanitize_for_display(&sk.reason);
                let mut b = MAX_DOCTOR_REASON.min(reason.len());
                while b > 0 && !reason.is_char_boundary(b) {
                    b -= 1;
                }
                let cut = if b < reason.len() { "…" } else { "" };
                format!("{} ({}{cut})", doctor_path(&sk.path, start), &reason[..b])
            })
            .collect();
        parts.push(format!("{} skipped: {}", d.skipped.len(), files.join(", ")));
    }
    if !same_dir.is_empty() {
        let files: Vec<String> = same_dir
            .iter()
            .map(|sh| {
                format!(
                    "{} ignored, {} has its name",
                    doctor_path(&sh.def.path, start),
                    doctor_path(&sh.by, start)
                )
            })
            .collect();
        parts.push(format!(
            "{} duplicate name in one directory: {}",
            same_dir.len(),
            files.join(", ")
        ));
    }
    if !overridden.is_empty() {
        parts.push(format!(
            "{} overridden by a closer file of the same name",
            overridden.len()
        ));
    }
    let warn = !d.skipped.is_empty() || !same_dir.is_empty() || not_usable > 0;
    let status = if warn {
        DoctorStatus::Warn
    } else {
        DoctorStatus::Pass
    };
    if warn || gated > 0 || !overridden.is_empty() {
        parts.push(format!("see `{listing_cmd}`"));
    }
    row(status, parts.join("; "))
}

#[cfg(test)]
#[path = "agent_defs_tests.rs"]
mod agent_defs_tests;
