//! Config-file precedence helpers.
//!
//! yoyo loads exactly ONE config file — the first that exists in precedence
//! order `./.yoyo.toml` → `~/.yoyo.toml` → `~/.config/yoyo/config.toml` — and
//! never merges them (`config::load_config_file`). Every consequence of that
//! rule that a user needs told about lives here, as pure functions over path
//! lists so they can be tested without touching a real home directory.
//!
//! Extracted from `commands_config.rs` on Day 165 (#735): these are path
//! predicates, not command handling, and the host module was one edit away
//! from the module-size cap.

/// Detect which on-disk config file (if any) would be loaded by
/// `cli::load_config_file()`, using the same precedence order:
/// 1. `./.yoyo.toml` (project-level)
/// 2. `~/.yoyo.toml` (home shorthand)
/// 3. `~/.config/yoyo/config.toml` (XDG user-level)
///
/// Returns the path to the first file that exists, or `None` if no
/// config file is present in any location. This is a read-only
/// introspection helper — it never reads or parses the file itself,
/// it just tells you which path would be chosen.
///
/// Kept as a separate function (rather than calling `load_config_file`
/// directly) because the existing loader is private to `cli.rs` and
/// this path-only view is all `/config show` needs. The loader path
/// and this one are unit-tested together indirectly via
/// `test_config_file_path_precedence` below.
pub(crate) fn detect_loaded_config_path() -> Option<std::path::PathBuf> {
    existing_config_paths().into_iter().next()
}

/// Every config file that exists on disk, highest precedence first.
///
/// Mirrors `config::load_config_file`, which loads exactly ONE file — the
/// first that exists — and does **not** merge them:
/// `./.yoyo.toml` → `~/.yoyo.toml` → `~/.config/yoyo/config.toml`.
pub(crate) fn existing_config_paths() -> Vec<std::path::PathBuf> {
    existing_config_paths_in(std::path::Path::new("."))
}

/// Directory-taking seam for [`existing_config_paths`]: `project_dir` is where the
/// project rung (`.yoyo.toml`) is looked for, instead of the process cwd.
///
/// This exists because the returned chain is compared **by path equality** against
/// a file someone just wrote (`shadowing_config_file` / `demoted_config_file`), and
/// the setup wizard writes `project_dir.join(".yoyo.toml")` — an absolute path in
/// production. A chain whose project rung is the bare relative `.yoyo.toml` can
/// never compare equal to it, so the guard would be structurally incapable of
/// firing. Callers that know their project dir pass it; everyone else keeps the
/// cwd-relative form, byte-identical to before (`Path::new(".").join(".yoyo.toml")`
/// is `./.yoyo.toml`, which is why the wrapper special-cases the bare name).
///
/// There is exactly ONE statement of the precedence ladder — this function. A
/// second copy would drift from `config::load_config_file`, which is the whole
/// property these helpers exist to mirror.
pub(crate) fn existing_config_paths_in(project_dir: &std::path::Path) -> Vec<std::path::PathBuf> {
    existing_config_paths_with(
        project_dir,
        crate::cli::home_config_path(),
        crate::cli::user_config_path(),
    )
}

/// [`existing_config_paths_in`] with the two user-level rungs passed in, so tests
/// can point `~` at a tempdir without touching `$HOME` (#1185).
///
/// Rungs are deduplicated by **file identity**, keeping the higher one: run from
/// `$HOME` and the project rung `./.yoyo.toml` *is* `~/.yoyo.toml`, and a symlink
/// can make any two rungs one file. Listed twice, every consumer reads the file
/// yoyo loads as a lower rung it skipped: `/config show` said "Also present, not
/// read ... nothing in the file(s) above takes effect" about the live config, and
/// `/config set --global` from `$HOME` warned that its write was shadowed by
/// itself. Identity is `canonicalize`, falling back to the absolute path when
/// that fails (the file exists, so it rarely does).
pub(crate) fn existing_config_paths_with(
    project_dir: &std::path::Path,
    home: Option<std::path::PathBuf>,
    xdg: Option<std::path::PathBuf>,
) -> Vec<std::path::PathBuf> {
    // Project-level: <project_dir>/.yoyo.toml
    let project = if project_dir == std::path::Path::new(".") {
        std::path::PathBuf::from(".yoyo.toml")
    } else {
        project_dir.join(".yoyo.toml")
    };
    // Then ~/.yoyo.toml, then ~/.config/yoyo/config.toml.
    let rungs = std::iter::once(Some(project)).chain([home, xdg]).flatten();
    let identity = |p: &std::path::Path| {
        std::fs::canonicalize(p)
            .or_else(|_| std::path::absolute(p))
            .unwrap_or_else(|_| p.to_path_buf())
    };
    let mut found = Vec::new();
    let mut seen = Vec::new();
    for path in rungs.filter(|p| p.exists()) {
        let id = identity(&path);
        if !seen.contains(&id) {
            seen.push(id);
            found.push(path);
        }
    }
    found
}

/// Every config file that **exists on disk and was not loaded**, because a
/// higher rung of the precedence ladder won.
///
/// This is the *read-side* twin of [`shadowing_config_file`] and
/// [`demoted_config_file`]: both of those fire when a config file is
/// **written**, and until Day 179 nothing anywhere answered the question a
/// user actually asks when a setting silently does nothing — *which of my
/// config files is yoyo reading, and which ones exist and were skipped?*
///
/// `chain` is the ladder as [`existing_config_paths`] returns it (highest
/// precedence first, existing files only); `loaded` is the file
/// [`crate::config::load_config_file`] actually read. The ladder is **not
/// restated here** — this compares by path equality against the chain the
/// caller collected, so there is still exactly one statement of the search
/// order.
///
/// Returns the skipped rungs in ladder order. Empty when nothing was loaded
/// (there is no "skipped" without a winner) and empty when the chain holds
/// only the loaded file — which is the common case, and is what keeps
/// `/config show` byte-identical for the ~everyone who has one config file.
///
/// Defensive branch: a `loaded` path that is not in `chain` at all should not
/// happen, but if it does the whole chain is returned rather than panicking.
/// That says nothing false — every one of those files exists and none of them
/// was the file that was read.
pub(crate) fn skipped_config_sources(
    chain: &[std::path::PathBuf],
    loaded: Option<&std::path::Path>,
) -> Vec<std::path::PathBuf> {
    let Some(loaded) = loaded else {
        return Vec::new();
    };
    chain
        .iter()
        .filter(|candidate| candidate.as_path() != loaded)
        .cloned()
        .collect()
}

/// Decide whether a config file that was just written will actually be read.
///
/// Because loading is first-existing-file-wins (never a merge), writing to a
/// lower-precedence file while a higher-precedence one exists is a write that
/// nothing will ever read — the whole file is shadowed, not just the key.
///
/// `existing` must be the config files that exist on disk, highest precedence
/// first (see [`existing_config_paths`]). Returns the path that shadows
/// `written`, or `None` when `written` is itself the highest-precedence
/// existing file.
///
/// If `written` is not part of the precedence chain at all we return `None` and
/// make **no claim** — that's an explicit "unknown", not a quiet vote either
/// way.
pub(crate) fn shadowing_config_file(
    written: &std::path::Path,
    existing: &[std::path::PathBuf],
) -> Option<std::path::PathBuf> {
    let position = existing.iter().position(|p| p == written)?;
    if position == 0 {
        None
    } else {
        existing.first().cloned()
    }
}

/// The startup warning for two **user-level** config files (Day 253): `home`
/// (`~/.yoyo.toml`) and `xdg` (`~/.config/yoyo/config.toml`, or under
/// `$XDG_CONFIG_HOME`) both existing. yoyo reads one config file, first found
/// wins, never merged, and `~/.yoyo.toml` always comes before the XDG file, so
/// every setting in the XDG file is lost wherever yoyo runs. A stray
/// `~/.yoyo.toml` (an old install, a dotfile sync) silently disables a config
/// the user maintains. The project file is an input only to pin the near-miss:
/// a project `.yoyo.toml` shadowing ONE home file is the intended layering and
/// happens to every user with a global config, so it never warns (a warning
/// there would fire on every run). With a project file AND both home files the
/// home pair still warns: the XDG file is still never read anywhere. Same
/// predicate as Claude Code 2.1.319's "a home holds two config files".
pub(crate) fn home_config_shadow_warning(
    _project: &std::path::Path,
    home: Option<&std::path::Path>,
    xdg: Option<&std::path::Path>,
    exists: impl Fn(&std::path::Path) -> bool,
) -> Option<String> {
    let (home, xdg) = (home?, xdg?);
    if home == xdg || !exists(home) || !exists(xdg) {
        return None;
    }
    Some(format!(
        "two user-level yoyo config files: {} takes precedence, so {} is ignored. \
Merge them or delete one.",
        home.display(),
        xdg.display()
    ))
}

/// Set once the two-home-files warning has printed, so it appears once per
/// process however many times config is loaded (the REPL and watch reload it).
static HOME_SHADOW_WARNED: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

/// [`home_config_shadow_warning`] over the real disk, printed once to stderr.
/// Called from `config::accept_loaded_config`, the one tail every config load
/// goes through. Not gated on quiet mode: it reports lost settings, like the
/// `config file skipped` warning beside it. Two paths that resolve to one file
/// (a dotfile manager symlinking both) are one config, not two.
pub(crate) fn warn_home_config_shadow_once() {
    let (home, xdg) = (
        crate::cli::home_config_path(),
        crate::cli::user_config_path(),
    );
    let same_file = match (&home, &xdg) {
        (Some(h), Some(x)) => matches!(
            (std::fs::canonicalize(h), std::fs::canonicalize(x)),
            (Ok(a), Ok(b)) if a == b
        ),
        _ => false,
    };
    if same_file {
        return;
    }
    let exists = |p: &std::path::Path| p.exists();
    let project = std::path::Path::new(".yoyo.toml");
    if let Some(msg) = home_config_shadow_warning(project, home.as_deref(), xdg.as_deref(), exists)
    {
        if !HOME_SHADOW_WARNED.swap(true, std::sync::atomic::Ordering::SeqCst) {
            use crate::format::{RESET, YELLOW};
            eprintln!("{YELLOW}warning:{RESET} {msg}");
        }
    }
}

/// The honest note printed when a `/config set` write landed in a file that a
/// higher-precedence config file shadows.
pub(crate) fn shadowed_write_warning(
    written: &std::path::Path,
    shadow: &std::path::Path,
) -> String {
    format!(
        "⚠ {} is not the config yoyo loads here — {} takes precedence and is read instead, \
so this value will not take effect in this directory (it applies wherever {} is absent).",
        written.display(),
        shadow.display(),
        shadow.display()
    )
}

/// The sibling of [`shadowing_config_file`], looking the *other* way down the
/// precedence chain (#735).
///
/// `shadowing_config_file` asks "will the file I just wrote be ignored?" — it
/// answers `None` at position 0 and so structurally cannot see the inverse
/// case: a write that *creates* a new highest-precedence file silently demotes
/// whatever config yoyo was reading before, because loading is
/// first-existing-wins with no merge. Every other setting in the demoted file
/// stops being read, and the green checkmark says nothing about it.
///
/// `before` must be the precedence-ordered existing files captured **before**
/// the write, and `after` the same list recomputed afterwards. The pre-write
/// capture is load-bearing: recomputing both sides after the write is exactly
/// what makes the shadow guard blind here, since the new file is already in
/// the list by then.
///
/// Returns the file that yoyo was loading and no longer loads, or `None` when
/// nothing went dark: the write did not become the head of the chain, there was
/// no config file before, or the file written is the same one already in use.
pub(crate) fn demoted_config_file(
    written: &std::path::Path,
    before: &[std::path::PathBuf],
    after: &[std::path::PathBuf],
) -> Option<std::path::PathBuf> {
    if after.first().map(|p| p.as_path()) != Some(written) {
        return None;
    }
    let previous = before.first()?;
    (previous.as_path() != written).then(|| previous.clone())
}

/// The honest note printed when a `/config set` write created a file that now
/// outranks the config yoyo had been reading.
pub(crate) fn demoted_write_warning(
    written: &std::path::Path,
    demoted: &std::path::Path,
) -> String {
    format!(
        "⚠ {} now takes precedence over {}, and yoyo loads exactly one config file (no merging) \
— so every other setting in {} has stopped being read here.",
        written.display(),
        demoted.display(),
        demoted.display()
    )
}

// === Persisted per-directory workspace trust (Day 178, #749 item 1) ===
//
// The four project-config trust gates (`gate_mcp_sources`, `gate_project_permissions`,
// `gate_project_hooks`, `gate_goal_verify`) all refuse by default and name
// `--trust-project` as the escape hatch — which applies to **one run**. A user who
// genuinely trusts a checkout has to retype it on every invocation, and that is exactly
// the pressure that turns into "always pass the flag", i.e. back to the unsafe default by
// habit. This is the remembered half: `--trust-project-always` records the directory in a
// user-level store, and later runs in that same directory are trusted without a flag.
//
// It lives in this module because "which persisted **user-level** file governs this
// directory?" is the question this file already answers for the config ladder — the trust
// store is that same question one surface over.

/// The name of the trust store inside the user's XDG config directory.
const TRUSTED_DIRS_FILE: &str = "trusted_dirs";

/// Whether `content` already lists `dir` as a trusted directory.
///
/// Pure. `content` is the whole store file body; `dir` is compared against each
/// **non-blank, non-comment** line, trimmed, by **exact string equality**.
///
/// Exact match only, and that is the security design rather than a simplification:
/// a prefix/subdirectory match would silently widen a security control across
/// directories the user never saw — trusting `/home/me/proj` must not trust
/// `/home/me/proj/vendor/evil` (a path a dependency can create) and must not trust
/// `/home/me/proj-other` (a different checkout entirely).
pub(crate) fn trusted_dirs_contains(content: &str, dir: &std::path::Path) -> bool {
    let needle = dir.to_string_lossy();
    content.lines().any(|line| {
        let line = line.trim();
        !line.is_empty() && !line.starts_with('#') && line == needle
    })
}

/// The store body with `dir` appended on its own line.
///
/// Pure and **idempotent**: a directory already listed returns `content` unchanged,
/// so re-running `--trust-project-always` never grows a duplicate line. The result
/// always ends in exactly one trailing newline.
pub(crate) fn append_trusted_dir(content: &str, dir: &std::path::Path) -> String {
    if trusted_dirs_contains(content, dir) {
        return content.to_string();
    }
    let mut out = content.trim_end_matches('\n').to_string();
    if !out.is_empty() {
        out.push('\n');
    }
    out.push_str(&dir.to_string_lossy());
    out.push('\n');
    out
}

/// Where the trust store lives: `$XDG_CONFIG_HOME/yoyo/trusted_dirs`, else
/// `~/.config/yoyo/trusted_dirs`.
///
/// Derived from [`crate::cli::user_config_path`] (the XDG rung of the config ladder)
/// rather than resolving XDG a second time — one statement of that rule, never two to
/// drift apart.
///
/// **The store is user-level and never project-level, on purpose: a repo must never be
/// able to trust itself.** There is deliberately no `./.yoyo/trusted_dirs` lookup — that
/// would let the very file whose provenance is in question grant its own trust, which is
/// the provenance question `crate::config::config_path_is_project_local` already answers
/// for configs.
pub(crate) fn trusted_dirs_path() -> Option<std::path::PathBuf> {
    let config = crate::cli::user_config_path()?;
    Some(config.with_file_name(TRUSTED_DIRS_FILE))
}

/// Canonicalize a directory for storage/lookup.
///
/// `.`, `..` and a symlinked checkout must not present as a different string than the
/// one that was trusted. **Failure returns `None` rather than falling back to the raw
/// path**: "could not check" must not read as "trusted".
fn canonical_dir(dir: &std::path::Path) -> Option<std::path::PathBuf> {
    std::fs::canonicalize(dir).ok()
}

/// Whether a previous `--trust-project-always` recorded this exact directory.
///
/// Missing store, unreadable store, or a directory that cannot be canonicalized all
/// return `false` — every failure mode lands on "not trusted".
pub(crate) fn dir_is_trusted(dir: &std::path::Path) -> bool {
    let Some(dir) = canonical_dir(dir) else {
        return false;
    };
    let Some(path) = trusted_dirs_path() else {
        return false;
    };
    store_lists_dir(&path, &dir)
}

/// Whether the trust store at `store` lists the (already canonical) `dir`.
/// Read through `non_regular_read` (#1047): this runs at startup, before turn
/// one, so a FIFO at the store's path would otherwise hang yoyo forever. A
/// refused store is "not trusted" (fail closed) and says why on stderr; a
/// missing or unreadable store stays the silent "not trusted" it always was.
fn store_lists_dir(store: &std::path::Path, dir: &std::path::Path) -> bool {
    match crate::non_regular_read::read_regular_to_string(store) {
        Ok(content) => trusted_dirs_contains(&content, dir),
        Err(e) if e.kind() == std::io::ErrorKind::InvalidInput => {
            let reason = crate::cli::sanitize_for_display(&e.to_string());
            eprintln!(
                "warning: trusted-dirs store ignored - {reason}; this directory is not trusted"
            );
            false
        }
        Err(_) => false,
    }
}

/// Record `dir` in the user-level trust store, creating it if needed.
///
/// Read-modify-write through the idempotent [`append_trusted_dir`], so repeated calls
/// leave one line. Returns the path written on success. A directory that cannot be
/// canonicalized is **refused** rather than stored raw.
pub(crate) fn remember_trusted_dir(dir: &std::path::Path) -> std::io::Result<std::path::PathBuf> {
    let dir = canonical_dir(dir).ok_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::NotFound,
            "could not resolve the directory to a real path",
        )
    })?;
    let path = trusted_dirs_path().ok_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::NotFound,
            "could not locate a user config directory",
        )
    })?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    append_to_store(&path, &dir)?;
    Ok(path)
}

/// Append `dir` to the store at `store`. Only a **missing** store starts empty
/// (#1047): a FIFO or device is refused before it can block the read or the
/// write, and a store that exists but cannot be read (permissions, invalid
/// UTF-8) is an error rather than `""` — writing over it would silently drop
/// every directory the user trusted before.
fn append_to_store(store: &std::path::Path, dir: &std::path::Path) -> std::io::Result<()> {
    let existing = match crate::non_regular_read::read_regular_to_string(store) {
        Ok(s) => s,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => {
            return Err(std::io::Error::new(
                e.kind(),
                format!("not rewriting {}: {e}", store.display()),
            ))
        }
    };
    std::fs::write(store, append_trusted_dir(&existing, dir))
}

// === The interactive workspace-trust prompt (Day 178, #749 item 2) ===
//
// Item 1 above gave yoyo a memory. It still had no way to *ask*: trust could only be
// granted by a flag the user typed, and a capability reachable only by retyping a flag
// is the shape that trains people to alias it away — i.e. back to the unsafe default,
// by habit (#749 says so out loud). Claude Code, Cursor and VS Code all ask once per
// folder and remember the answer.
//
// Everything below is the **decision** half: pure, table-tested, no I/O and no terminal
// reads. `src/cli.rs` owns the one line of stdin and the printing.

/// What the user answered when asked whether to trust this directory.
///
/// There is deliberately no `RememberNo` variant. Declining is free and costs one
/// keypress next time; persisting a refusal would be a second kind of stored state
/// with its own revocation problem, for no gain.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TrustAnswer {
    /// Trust for this run only.
    Once,
    /// Trust this run **and** record the directory in the user-level store.
    Always,
    /// Do not trust. The run continues without the project's grants.
    No,
}

/// Whether to ask the user about trusting this directory.
///
/// True **only** when all five hold; every other combination returns `false` and the
/// run proceeds byte-identically to before this existed.
///
/// `interactive` is the load-bearing guard and it is what keeps this product-safe: in
/// the evolve loop stdin is piped, in `yoyo -p` it is piped, in CI neither end is a
/// tty — all of them skip the prompt and take the safe answer. **A non-interactive run
/// must never block on a question nobody can answer.**
///
/// `grants` non-empty is the second guard: there is no point asking about a project
/// config that grants nothing (this repo's own `.yoyo.toml` sets `continue_on_silence`,
/// which grants no privilege at all — see [`project_trust_grants`]).
pub(crate) fn should_prompt_for_trust(
    already_trusted: bool,
    flag_passed: bool,
    project_local: bool,
    grants: &[impl AsRef<str>],
    interactive: bool,
) -> bool {
    !already_trusted && !flag_passed && project_local && !grants.is_empty() && interactive
}

/// Human names for what a project-local config would grant, so the prompt can list them.
///
/// A user cannot judge what they cannot see, so this exists purely to fill the prompt's
/// body — it decides whether to **ask**, never what to **grant**. The four gates
/// (`gate_mcp_sources`, `gate_project_permissions`, `gate_project_hooks`,
/// `gate_goal_verify`) are untouched and still decide that.
///
/// **Both error directions are safe here**, which is why a cheap detection is the right
/// one: a false positive costs one question the user did not strictly need, and a false
/// negative means no prompt — which is today's behaviour, which is the safe state.
///
/// The first three surfaces are read through the **already-existing parsers**
/// (`config::parse_mcp_servers_from_config`, `config::parse_permissions_from_config`)
/// rather than a second text scan, so a config shape those gates honour cannot silently
/// disagree with what this prompt claims. Hooks are the one exception: their parser
/// takes the flattened key/value map rather than raw text, so the raw keys are matched
/// directly — see the comment at that branch.
pub(crate) fn project_trust_grants(
    config_text: &str,
    goal_verify_exists: bool,
    project_skills_exist: bool,
    project_commands_exist: bool,
) -> Vec<&'static str> {
    let mut grants = Vec::new();

    if !crate::config::parse_mcp_servers_from_config(config_text).is_empty()
        || config_text.lines().any(|line| {
            // The other MCP shape: a top-level `mcp = ["cmd", ...]` list, which the
            // loader flattens into `file_config["mcp"]` rather than into
            // `parse_mcp_servers_from_config`. Matched as a bare key so a `mcp_servers`
            // section header cannot double-count.
            line.trim()
                .split_once('=')
                .is_some_and(|(k, _)| crate::config_unknown_keys::config_key_name(k) == "mcp")
        })
    {
        grants.push("MCP servers (external processes yoyo would start)");
    }

    // Only the *granting* half of [permissions]. `deny` narrows yoyo and needs no
    // trust — the same asymmetry `gate_project_permissions` enforces.
    if !crate::config::parse_permissions_from_config(config_text)
        .allow
        .is_empty()
    {
        grants.push("auto-approved bash commands (permissions.allow)");
    }

    // `hooks::parse_hooks_from_config` takes the flattened `HashMap` the loader
    // produces, not raw text, and rebuilding that map here would be a second loader.
    // A key-prefix scan is enough for a predicate whose only job is "is there
    // something worth asking about" — and both error directions are safe (above).
    // #1184: the map the hook reader takes now holds every TOML spelling
    // (`hooks = { pre = ... }` too), so a hook it holds is asked about as well.
    let parsed = crate::config::parse_config_file(config_text);
    if crate::hooks::config_text_names_a_hook(config_text)
        || parsed.keys().any(|k| k.starts_with("hooks."))
    {
        grants.push("shell hooks (commands run on tool calls)");
    }

    // #1179: the host the user's API key is sent to (`project_base_url`'s gate).
    if parsed.get("base_url").is_some_and(|u| !u.trim().is_empty()) {
        grants.push("base_url (the host your API key is sent to)");
    }

    if goal_verify_exists {
        grants.push(".yoyo/goal_verify.md (a shell command /goal check runs)");
    }

    // #897, the sixth door. Keyed on the **directory existing**, not on a
    // `.yoyo.toml` key, because skills are files rather than config entries —
    // the same shape `goal_verify` already uses, which is the existing precedent
    // for a grant that is a file. Without this a repo carrying *only*
    // `.yoyo/skills/` produced an empty grant list, so `should_prompt_for_trust`
    // returned false and the user was never asked at all — gate missing *and*
    // prompt unable to fire, exactly the `notify_command` gap of Day 184.
    if project_skills_exist {
        grants.push(".yoyo/skills/ (instructions injected into the model's context)");
    }

    // #902's `.yoyo/commands/` half, the seventh door. Keyed on the
    // **directory existing**, not on a config key: custom commands are files,
    // mirroring how `.yoyo/skills/` and `goal_verify` are detected. Landing
    // the gate without this grant would leave a refused user with no way to
    // say yes through the normal door, which is the `notify_command` gap of
    // Day 184.
    if project_commands_exist {
        grants.push(".yoyo/commands/ (slash commands whose bodies steer the model)");
    }

    // `notify_command` is a shell string handed to `sh -c` when a prompt
    // finishes (`format::run_notify_command`), so it belongs here for the same
    // reason hooks do: what the entry **is** decides direction, not what it does
    // after it runs. Its parser takes the flattened key/value map rather than
    // raw text, so — as with hooks — the raw key is matched directly. Matched as
    // a bare key so a longer key that merely ends in `notify_command` cannot
    // count.
    if config_text.lines().any(|line| {
        line.trim().split_once('=').is_some_and(|(k, _)| {
            crate::config_unknown_keys::config_key_name(k) == "notify_command"
        })
    }) {
        grants.push("notify_command (a shell command run when a prompt finishes)");
    }

    grants
}

/// The trust prompt's row for project agent definitions (#1259), or `None`
/// when `discovery` holds none that trust would unlock.
///
/// Since #1250 a project agent file's body becomes a helper agent's whole
/// system prompt, and only project trust lets it run (`agent_dispatch::
/// dispatch_refusal`), so a user asked to trust the folder must be told.
///
/// **What counts, decided:** only *project*-scope definitions that would run
/// once trusted (`def_refusal(def, true)` is `None`). User-scope files
/// (`~/.yoyo/agents`, `~/.claude/agents`) never need trust and never appear.
/// Skipped files (bad frontmatter, too deep, symlinked) and definitions refused
/// for another reason (a restricting key yoyo cannot honour, no tool resolves)
/// never run whatever the answer, so asking about them would ask the user to
/// approve something that cannot happen; `yoyo agents` still lists them.
pub(crate) fn project_agents_grant(discovery: &crate::agent_defs::Discovery) -> Option<String> {
    let unlocked: Vec<&crate::agent_defs::AgentDef> = discovery
        .agents
        .iter()
        .filter(|d| d.scope == crate::agent_defs::AgentScope::Project)
        .filter(|d| crate::agent_dispatch::def_refusal(d, true).is_none())
        .collect();
    if unlocked.is_empty() {
        return None;
    }
    // Name the directory kinds the files came from, in discovery's own order
    // (`.yoyo` before `.claude`), by path components so a subfolder still counts.
    let mut dirs: Vec<&str> = Vec::new();
    for (kind, label) in [(".yoyo", ".yoyo/agents/"), (".claude", ".claude/agents/")] {
        let found = unlocked.iter().any(|d| {
            let parts: Vec<_> = d.path.components().map(|c| c.as_os_str()).collect();
            parts.windows(2).any(|w| w[0] == kind && w[1] == "agents")
        });
        if found {
            dirs.push(label);
        }
    }
    let n = unlocked.len();
    let noun = if n == 1 { "definition" } else { "definitions" };
    Some(format!(
        "{n} agent {noun} in {} (their text becomes a helper agent's instructions)",
        dirs.join(" and ")
    ))
}

/// The rows a session started in `root` lists in its trust prompt: the one
/// function both the prompt (`cli::parse_args`) and `yoyo agents` read (#1259),
/// so the listing cannot disagree with what a session here would ask.
///
/// `project_local` is `config::loaded_config_is_project_local()` (or, before a
/// config is loaded, [`config::config_path_is_project_local`] on `./.yoyo.toml`).
/// It is applied **here**: without a project-local config the `.yoyo.toml`-keyed
/// rows (and skills, commands, goal_verify, whose gates also read
/// `project_local`) are left out, exactly as before, so a "no" can never be
/// ignored by a gate that was not going to refuse anything. The agents row is
/// the exception because its gate reads trust alone: a project that carries only
/// agent files, with no `.yoyo.toml`, is now asked.
pub(crate) fn session_trust_grants(
    config_text: &str,
    project_local: bool,
    root: &std::path::Path,
    home: Option<&std::path::Path>,
) -> Vec<String> {
    let mut rows: Vec<String> = if project_local {
        project_trust_grants(
            config_text,
            root.join(".yoyo/goal_verify.md").exists(),
            root.join(".yoyo/skills").is_dir(),
            root.join(".yoyo/commands").is_dir(),
        )
        .into_iter()
        .map(String::from)
        .collect()
    } else {
        Vec::new()
    };
    if let Some(row) = project_agents_grant(&crate::agent_defs::discover_agent_defs(root, home)) {
        rows.push(row);
    }
    rows
}

/// Read one line of user input as a trust answer.
///
/// **Default-No is the entire safety property.** `y`/`yes` grants this run, `a`/`always`
/// grants and remembers, and *everything else* — `n`, an empty line, EOF, whitespace,
/// a typo, a paste — is `No`. Case-insensitive and trimmed.
pub(crate) fn parse_trust_answer(input: &str) -> TrustAnswer {
    match input.trim().to_ascii_lowercase().as_str() {
        "y" | "yes" => TrustAnswer::Once,
        "a" | "always" => TrustAnswer::Always,
        _ => TrustAnswer::No,
    }
}

/// The question itself.
///
/// Mirrors `project_mcp_refusal_message` / `goal_verify_refusal_message`, because it is
/// the same act one step earlier: it names the directory verbatim, lists **every** grant
/// verbatim (a user cannot judge what they cannot see), states that answering no still
/// runs yoyo, and names all three answers.
///
/// **Deliberately not silenced under `is_quiet()`** — `--quiet`'s documented scope is
/// informational stderr output, and a question that blocks for an answer is not
/// informational. Silencing it would either hang the process or answer for the user.
/// That is a judgment, not an oversight.
pub(crate) fn trust_prompt_text(
    dir: &std::path::Path,
    grants: &[impl AsRef<str>],
    plain: bool,
) -> String {
    let marker = if plain { "" } else { "🔐 " };
    let bullet = if plain { "  - " } else { "  • " };
    let dash = if plain { ", " } else { " — " };

    let mut msg = format!(
        "{marker}Do you trust the files in this folder?\n  {}\n\nTrusting it would grant:",
        dir.display()
    );
    for grant in grants {
        msg.push('\n');
        msg.push_str(bullet);
        msg.push_str(grant.as_ref());
    }
    msg.push_str(&format!(
        "\n\nAnswering no still runs yoyo{dash}just without those.\n  \
[y] trust this run  [a] trust always (remembers this folder)  [N] no\n> "
    ));
    msg
}

/// The one-line note printed when the user declines.
///
/// Informational (nothing is blocking on it), so the caller drops it under `--quiet`.
pub(crate) fn trust_declined_message(plain: bool) -> String {
    let marker = if plain { "" } else { "○ " };
    format!(
        "{marker}Not trusting this folder. yoyo is running without what trusting it would grant \
(listed above).\n  Pass --trust-project to allow them for one run, or \
--trust-project-always to remember this folder."
    )
}

// === Project-local skills: does discovery follow a symlink out of the root? ===
// (Day 205, #920 re-plan — measured, not assumed.)
//
// `gate_project_skills` (`.yoyo/skills/`, #897) keys the trust boundary on
// **provenance**: which directory offered the skill, not where it lives. Nothing in
// the path between that gate and the loader resolved a link, so a project-local
// `.yoyo/skills/<name>` that IS a symlink to a directory outside the project was
// read, and its body became instructions in the model's context — from a directory
// the user never answered a question about. Measured at the emission point in a
// scratch tree (three readings, all in the tests below): untrusted refused (a),
// **trusted loaded from outside the root (b)**, in-project symlink loads (c).
//
// The predicate is therefore "escapes the canonicalized project root", never "is a
// symlink": (c) is a legitimate shape and refusing it would break real users.
//
// Why this lives here rather than in `commands_spawn`: that module's
// `check_worktree_path_escape` is private to it, and it walks *not-yet-created*
// components to avoid canonicalizing paths that do not exist. A skill directory
// exists by the time we look at it (we just read its `SKILL.md`), so the honest
// shape here is one canonicalize plus one `starts_with` — a deliberate parallel,
// not a third path resolver with its own vocabulary.

/// Cap on an interpolated path in [`skill_escape_refusal_message`].
///
/// The target is chosen by whoever authored the project-local symlink, i.e. it is
/// repository-authored text on its way to a terminal. Cut on a **char** boundary
/// (#250), never a raw byte index, with the cut marked in band.
const SKILL_ESCAPE_PATH_MAX_BYTES: usize = 200;

/// Why a project-local skill directory was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum SkillEscape {
    /// The directory resolved to a real path outside the project root.
    Outside { resolved: std::path::PathBuf },
    /// The directory could not be resolved at all — refused rather than assumed
    /// safe, because "could not check" must not read as "checked; inside"
    /// (`dir_is_trusted` follows the same rule one function away).
    Unresolvable { base_dir: std::path::PathBuf },
}

/// Whether `base_dir` escapes `canon_root`. `None` means "inside the root".
///
/// Three directions, and the middle one is the near-miss control rather than an
/// afterthought: a real directory inside the root (`None`), an in-project symlink
/// whose target is *also* in-project (`None` — not an escape, and refusing it would
/// be a false positive), and a link resolving outside the root (`Outside`).
pub(crate) fn skill_dir_escape(
    base_dir: &std::path::Path,
    canon_root: &std::path::Path,
) -> Option<SkillEscape> {
    match std::fs::canonicalize(base_dir) {
        Ok(resolved) => {
            if resolved.starts_with(canon_root) {
                None
            } else {
                Some(SkillEscape::Outside { resolved })
            }
        }
        Err(_) => Some(SkillEscape::Unresolvable {
            base_dir: base_dir.to_path_buf(),
        }),
    }
}

/// Split loaded project-local skills into the ones inside the project root and the
/// ones that escaped it (or could not be resolved).
///
/// `canon_root: None` means the project root itself could not be resolved, so the
/// comparison is inapplicable and **nothing is filtered** — the loader behaves
/// exactly as it did before this check existed. Stated rather than implied: that is
/// the one branch where the check cannot run, and it is a pathological state (a
/// deleted or unreadable cwd) rather than a quiet default.
///
/// This takes a `SkillSet`'s vector rather than a source directory because the
/// escape is per-entry: `.yoyo/skills/` can itself be real while one child is a
/// link out, and a source-level check would miss exactly that case.
pub(crate) fn partition_escaped_skills(
    skills: Vec<yoagent::skills::Skill>,
    canon_root: Option<&std::path::Path>,
) -> (Vec<yoagent::skills::Skill>, Vec<(String, SkillEscape)>) {
    let Some(root) = canon_root else {
        return (skills, Vec::new());
    };
    let mut kept = Vec::with_capacity(skills.len());
    let mut refused = Vec::new();
    for skill in skills {
        match skill_dir_escape(&skill.base_dir, root) {
            None => kept.push(skill),
            Some(reason) => refused.push((skill.name, reason)),
        }
    }
    (kept, refused)
}

/// The stderr block shown when `.yoyo/skills/` offered a skill whose directory
/// resolves outside the project root.
///
/// A **refusal with a named reason**, never a silent filter: a skill that quietly
/// fails to load is the quietest failure this project owns, and a caller handed an
/// absence invents a workaround instead of reporting it.
///
/// Mirrors `project_skill_refusal_message`: glyph-free under `plain` (marker *and*
/// em dash), every interpolated name sanitized, and the caller drops the whole
/// block under `--quiet`.
pub(crate) fn skill_escape_refusal_message(
    refused: &[(String, SkillEscape)],
    plain: bool,
) -> String {
    let marker = if plain { "" } else { "⚠ " };
    let dash = if plain { ", " } else { " — " };
    let bullet = if plain { "  - " } else { "  • " };
    let suffix = if plain { "..." } else { "…" };

    let shown = |p: &std::path::Path| {
        crate::cli::sanitize_for_display(&crate::format::safe_truncate_with_suffix(
            &p.to_string_lossy(),
            SKILL_ESCAPE_PATH_MAX_BYTES,
            suffix,
        ))
    };

    let listed = refused
        .iter()
        .map(|(name, reason)| {
            let detail = match reason {
                SkillEscape::Outside { resolved } => {
                    format!("resolves outside this project to {}", shown(resolved))
                }
                SkillEscape::Unresolvable { base_dir } => {
                    format!("could not be resolved ({})", shown(base_dir))
                }
            };
            format!(
                "{bullet}{} {dash}{detail}",
                crate::cli::sanitize_for_display(name)
            )
        })
        .collect::<Vec<_>>()
        .join("\n");

    let count = refused.len();
    let noun = if count == 1 { "skill" } else { "skills" };
    format!(
        "{marker}A project-local .yoyo/skills/ offered {count} {noun} whose directory is not \
inside this project. yoyo did not load {}:\n{listed}\n  A skill's body becomes instructions in \
the model's context, and the project's own directory chain is what you trusted{dash}not wherever \
a link points.\n  Move the skill into the project (or copy it) and it loads normally; an \
in-project symlink is unaffected.",
        if count == 1 { "it" } else { "them" }
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    // === #1185: a rung that is the same file as a higher rung is one config ===
    //
    // Running from $HOME makes the project rung `./.yoyo.toml` and the home rung
    // `~/.yoyo.toml` one file. Every consumer of the chain is asserted on its own
    // output, over a tempdir standing in for both cwd and HOME (no env, no cwd).
    #[test]
    fn cwd_is_home_lists_the_one_config_once_and_no_consumer_calls_it_skipped() {
        let tmp = tempfile::tempdir().unwrap();
        let home_dir = tmp.path().join("home");
        std::fs::create_dir_all(&home_dir).unwrap();
        let home_file = home_dir.join(".yoyo.toml");
        std::fs::write(&home_file, "model = \"m1\"\n").unwrap();
        let xdg = home_dir.join(".config/yoyo/config.toml"); // absent

        // Two spellings of "cwd is HOME": the same string, and a symlinked dir
        // whose path differs from HOME's but names the same file.
        let link = tmp.path().join("link");
        #[cfg(unix)]
        std::os::unix::fs::symlink(&home_dir, &link).unwrap();
        let mut project_dirs = vec![home_dir.clone()];
        if link.exists() {
            project_dirs.push(link.clone());
        }
        for project_dir in project_dirs {
            let chain = existing_config_paths_with(
                &project_dir,
                Some(home_file.clone()),
                Some(xdg.clone()),
            );
            let head = project_dir.join(".yoyo.toml");
            assert_eq!(
                chain,
                vec![head.clone()],
                "one file, listed once (higher rung kept)"
            );
            // /config show and /config get: nothing skipped.
            assert!(skipped_config_sources(&chain, Some(&head)).is_empty());
            // /config set --global from $HOME writes the home spelling: not shadowed by itself.
            assert_eq!(shadowing_config_file(&home_file, &chain), None);
            assert_eq!(shadowing_config_file(&head, &chain), None);
            // Writing the home spelling demotes nothing (the loaded file is that file).
            assert_eq!(demoted_config_file(&home_file, &chain, &chain), None);
            assert_eq!(demoted_config_file(&head, &[], &chain), None);
            // The two-home-files warning: only one user-level file exists.
            let warn =
                home_config_shadow_warning(&head, Some(&home_file), Some(&xdg), |p| p.exists());
            assert_eq!(warn, None);
        }
    }

    #[test]
    fn cwd_elsewhere_still_reports_the_home_config_as_not_read() {
        // Near-miss: a real project file and a real (different) home file. The
        // home file IS shadowed, and every consumer must still say so.
        let tmp = tempfile::tempdir().unwrap();
        let (proj, home_dir) = (tmp.path().join("proj"), tmp.path().join("home"));
        std::fs::create_dir_all(&proj).unwrap();
        std::fs::create_dir_all(home_dir.join(".config/yoyo")).unwrap();
        let project_file = proj.join(".yoyo.toml");
        let home_file = home_dir.join(".yoyo.toml");
        let xdg = home_dir.join(".config/yoyo/config.toml");
        for f in [&project_file, &home_file, &xdg] {
            std::fs::write(f, "model = \"m\"\n").unwrap();
        }
        let chain = existing_config_paths_with(&proj, Some(home_file.clone()), Some(xdg.clone()));
        assert_eq!(
            chain,
            vec![project_file.clone(), home_file.clone(), xdg.clone()]
        );
        assert_eq!(
            skipped_config_sources(&chain, Some(&project_file)),
            vec![home_file.clone(), xdg.clone()]
        );
        assert_eq!(
            shadowing_config_file(&home_file, &chain),
            Some(project_file.clone())
        );
        assert_eq!(
            demoted_config_file(&project_file, &chain[1..], &chain),
            Some(home_file.clone())
        );
        assert!(
            home_config_shadow_warning(&project_file, Some(&home_file), Some(&xdg), |p| p.exists())
                .is_some()
        );
    }

    // === home_config_shadow_warning: two user-level files (Day 253) ===
    #[test]
    fn home_config_shadow_warning_table() {
        use std::path::Path;
        let project = Path::new("/repo/.yoyo.toml");
        let home = Path::new("/h/.yoyo.toml");
        let xdg = Path::new("/h/.config/yoyo/config.toml");
        let on =
            |set: &'static [&'static str]| move |p: &Path| set.iter().any(|s| Path::new(s) == p);
        let both = "two user-level yoyo config files: /h/.yoyo.toml takes precedence, \
so /h/.config/yoyo/config.toml is ignored. Merge them or delete one.";
        // Both home files: warns, naming the one that wins first.
        assert_eq!(
            home_config_shadow_warning(
                project,
                Some(home),
                Some(xdg),
                on(&["/h/.yoyo.toml", "/h/.config/yoyo/config.toml"])
            ),
            Some(both.to_string())
        );
        // Only one home file (either one): silent.
        assert_eq!(
            home_config_shadow_warning(project, Some(home), Some(xdg), on(&["/h/.yoyo.toml"])),
            None
        );
        assert_eq!(
            home_config_shadow_warning(
                project,
                Some(home),
                Some(xdg),
                on(&["/h/.config/yoyo/config.toml"])
            ),
            None
        );
        // Near-miss: project + one home file is the intended layering, silent.
        assert_eq!(
            home_config_shadow_warning(
                project,
                Some(home),
                Some(xdg),
                on(&["/repo/.yoyo.toml", "/h/.config/yoyo/config.toml"])
            ),
            None
        );
        assert_eq!(
            home_config_shadow_warning(
                project,
                Some(home),
                Some(xdg),
                on(&["/repo/.yoyo.toml", "/h/.yoyo.toml"])
            ),
            None
        );
        // Project + both home files: the XDG file is still never read, so it warns.
        assert_eq!(
            home_config_shadow_warning(
                project,
                Some(home),
                Some(xdg),
                on(&[
                    "/repo/.yoyo.toml",
                    "/h/.yoyo.toml",
                    "/h/.config/yoyo/config.toml"
                ])
            ),
            Some(both.to_string())
        );
        // No usable HOME / XDG base: nothing to compare.
        assert_eq!(
            home_config_shadow_warning(project, None, Some(xdg), |_| true),
            None
        );
        assert_eq!(
            home_config_shadow_warning(project, Some(home), None, |_| true),
            None
        );
        // One path for both (cannot happen with today's layout): one file, silent.
        assert_eq!(
            home_config_shadow_warning(project, Some(home), Some(home), |_| true),
            None
        );
    }

    // === skipped_config_sources: the read-side half of the ladder (Day 179) ===
    //
    // Fabricated paths only — this is the pure decision half, so no filesystem
    // and no process-global CWD/env is touched (#780).
    #[test]
    fn skipped_config_sources_table() {
        let project = std::path::PathBuf::from("/repo/.yoyo.toml");
        let home = std::path::PathBuf::from("/home/me/.yoyo.toml");
        let xdg = std::path::PathBuf::from("/home/me/.config/yoyo/config.toml");

        // Rule 1: nothing loaded (no config anywhere) → nothing was skipped.
        // "Skipped" needs a winner; without one there is nothing true to say.
        assert_eq!(
            skipped_config_sources(&[], None),
            Vec::<std::path::PathBuf>::new()
        );
        // ...and a non-empty chain with no winner is still empty, not "all of
        // them" — that combination is nonsense, so it must not invent a claim.
        assert_eq!(
            skipped_config_sources(&[project.clone(), home.clone()], None),
            Vec::<std::path::PathBuf>::new()
        );

        // Rule 2: one entry and it is the loaded one → empty. THE common case,
        // and the reason `/config show` stays byte-identical for ~everyone.
        assert_eq!(
            skipped_config_sources(std::slice::from_ref(&home), Some(&home)),
            Vec::<std::path::PathBuf>::new()
        );

        // Rule 3: rung 0 loaded, rungs 1..n exist → those rungs, in LADDER ORDER.
        assert_eq!(
            skipped_config_sources(
                &[project.clone(), home.clone(), xdg.clone()],
                Some(&project)
            ),
            vec![home.clone(), xdg.clone()],
            "skipped rungs must keep the ladder's own order"
        );

        // Rule 4: comparison is by path equality against the chain entry — a
        // lower rung winning (defensive; the loader is first-wins) drops
        // exactly that entry and keeps the higher one.
        assert_eq!(
            skipped_config_sources(&[project.clone(), home.clone()], Some(&home)),
            vec![project.clone()]
        );

        // Rule 5: a loaded path that is not in the chain at all should not
        // happen. Return the whole chain rather than panicking — every one of
        // those files exists and none of them was read, which says nothing
        // false.
        let stray = std::path::PathBuf::from("/tmp/elsewhere.toml");
        assert_eq!(
            skipped_config_sources(&[project.clone(), home.clone()], Some(&stray)),
            vec![project, home]
        );
    }

    // === /config set --global shadowing (Day 151) ===
    //
    // yoyo loads exactly ONE config file (first existing in precedence order,
    // no merging). Writing to a lower-precedence file while a higher-precedence
    // one exists is a write nothing will ever read — so the unconditional
    // "✓ Set k = v in <path>" confirmation asserted the container (the write
    // landed) and not the payload (the setting will be honoured).

    #[test]
    fn test_shadowing_none_when_written_is_highest_precedence() {
        let project = std::path::PathBuf::from(".yoyo.toml");
        let home = std::path::PathBuf::from("/home/u/.yoyo.toml");
        let existing = vec![project.clone(), home];
        assert_eq!(shadowing_config_file(&project, &existing), None);
    }

    #[test]
    fn test_shadowing_detects_project_file_over_global_write() {
        let project = std::path::PathBuf::from(".yoyo.toml");
        let home = std::path::PathBuf::from("/home/u/.yoyo.toml");
        let existing = vec![project.clone(), home.clone()];
        assert_eq!(
            shadowing_config_file(&home, &existing),
            Some(project),
            "a --global write must be reported as shadowed by an existing project config"
        );
    }

    #[test]
    fn test_shadowing_none_for_sole_existing_file() {
        let home = std::path::PathBuf::from("/home/u/.yoyo.toml");
        let existing = vec![home.clone()];
        assert_eq!(shadowing_config_file(&home, &existing), None);
    }

    #[test]
    fn test_shadowing_makes_no_claim_for_path_outside_precedence_chain() {
        // Explicit third value (Day 144): "not part of the chain" is unknown,
        // not "shadowed" and not silently "fine by omission" — we say nothing
        // rather than let the convenient neighbour absorb it.
        let project = std::path::PathBuf::from(".yoyo.toml");
        let elsewhere = std::path::PathBuf::from("/tmp/some-other.toml");
        let existing = vec![project];
        assert_eq!(shadowing_config_file(&elsewhere, &existing), None);
    }

    #[test]
    fn test_shadowed_write_warning_names_both_files() {
        let msg = shadowed_write_warning(
            &std::path::PathBuf::from("/home/u/.yoyo.toml"),
            &std::path::PathBuf::from(".yoyo.toml"),
        );
        assert!(
            msg.contains("/home/u/.yoyo.toml"),
            "warning must name the file written: {msg}"
        );
        assert!(
            msg.contains(".yoyo.toml"),
            "warning must name the shadowing file: {msg}"
        );
        // It must say the write will not take effect — the payload claim.
        let lower = msg.to_ascii_lowercase();
        assert!(
            lower.contains("not") || lower.contains("won't") || lower.contains("override"),
            "warning must state the write is not in effect: {msg}"
        );
    }

    #[test]
    fn test_existing_config_paths_are_in_precedence_order() {
        // Whatever exists on this machine, the order must mirror
        // config::load_config_file's first-wins chain.
        let paths = existing_config_paths();
        let project = std::path::PathBuf::from(".yoyo.toml");
        if paths.len() > 1 && paths.contains(&project) {
            assert_eq!(
                paths[0], project,
                "project-level .yoyo.toml must come first in precedence order"
            );
        }
        // detect_loaded_config_path must be exactly the head of that list.
        assert_eq!(detect_loaded_config_path(), paths.first().cloned());
    }

    // === /config set --global demotion (Day 165, #735) ===
    //
    // The inverse of the block above: the write lands and is honoured, but
    // creating a new highest-precedence file makes every other setting in the
    // previously-loaded file stop being read. Same underlying fact (one file,
    // first-existing-wins, no merge) seen from the other end.

    #[test]
    fn test_demotion_detects_xdg_config_going_dark_on_global_write() {
        // Exactly the #735 report: ~/.config/yoyo/config.toml holds the
        // settings, `/config set ... --global` creates ~/.yoyo.toml.
        let xdg = std::path::PathBuf::from("/home/u/.config/yoyo/config.toml");
        let home = std::path::PathBuf::from("/home/u/.yoyo.toml");
        let before = vec![xdg.clone()];
        let after = vec![home.clone(), xdg.clone()];
        assert_eq!(
            demoted_config_file(&home, &before, &after),
            Some(xdg),
            "a --global write that outranks an existing XDG config must name the demoted file"
        );
    }

    #[test]
    fn test_demotion_none_when_writing_the_file_already_loaded() {
        // Rewriting the file yoyo already reads changes nothing about which
        // file is read — no warning, or the guard becomes noise on every set.
        let home = std::path::PathBuf::from("/home/u/.yoyo.toml");
        let before = vec![home.clone()];
        let after = vec![home.clone()];
        assert_eq!(demoted_config_file(&home, &before, &after), None);
    }

    #[test]
    fn test_demotion_none_when_write_is_itself_shadowed() {
        // A --global write underneath an existing project config demotes
        // nothing (it is the shadowing guard's case, not this one) — the two
        // warnings must not both fire for one write.
        let project = std::path::PathBuf::from(".yoyo.toml");
        let home = std::path::PathBuf::from("/home/u/.yoyo.toml");
        let before = vec![project.clone()];
        let after = vec![project, home.clone()];
        assert_eq!(demoted_config_file(&home, &before, &after), None);
    }

    #[test]
    fn test_demotion_none_when_no_config_existed_before() {
        // First config file ever: nothing went dark. Absence is its own value
        // here (Day 144), not "demoted something unnamed".
        let home = std::path::PathBuf::from("/home/u/.yoyo.toml");
        assert_eq!(
            demoted_config_file(&home, &[], std::slice::from_ref(&home)),
            None
        );
    }

    #[test]
    fn test_demoted_write_warning_names_both_files_and_the_consequence() {
        let msg = demoted_write_warning(
            &std::path::PathBuf::from("/home/u/.yoyo.toml"),
            &std::path::PathBuf::from("/home/u/.config/yoyo/config.toml"),
        );
        assert!(
            msg.contains("/home/u/.yoyo.toml"),
            "warning must name the file written: {msg}"
        );
        assert!(
            msg.contains("/home/u/.config/yoyo/config.toml"),
            "warning must name the file that stopped being read: {msg}"
        );
        let lower = msg.to_ascii_lowercase();
        assert!(
            lower.contains("stopped being read") || lower.contains("no longer"),
            "warning must state the consequence, not just the precedence: {msg}"
        );
    }

    // === Persisted per-directory workspace trust (Day 178, #749 item 1) ===
    //
    // Driven through the two pure functions with fabricated content: no HOME /
    // XDG_CONFIG_HOME mutation (those are process-globals — see
    // tests/global_state_races.rs) and no set_current_dir (#780 spent two tasks
    // removing those).

    fn p(s: &str) -> std::path::PathBuf {
        std::path::PathBuf::from(s)
    }

    #[test]
    fn test_trusted_dirs_contains_exact_match_only() {
        // The table is the security design. Each row is (store body, queried dir,
        // expected), and the rows that must be *false* are the point: a prefix or
        // subdirectory match would silently widen a security control across
        // directories the user never saw.
        let store = "/home/me/proj\n";
        let cases: &[(&str, &str, bool)] = &[
            // The exact directory that was trusted.
            (store, "/home/me/proj", true),
            // A subdirectory — a path a dependency can create inside the repo.
            (store, "/home/me/proj/vendor/evil", false),
            // A sibling sharing the prefix — a different checkout entirely.
            (store, "/home/me/proj-other", false),
            // A parent — trusting a child must never trust the tree above it.
            (store, "/home/me", false),
            // Nothing is trusted by an empty or missing store.
            ("", "/home/me/proj", false),
            ("\n\n  \n", "/home/me/proj", false),
        ];
        for (content, dir, expected) in cases {
            assert_eq!(
                trusted_dirs_contains(content, &p(dir)),
                *expected,
                "trusted_dirs_contains({content:?}, {dir:?}) should be {expected}"
            );
        }
    }

    #[test]
    fn test_trusted_dirs_contains_ignores_blank_and_comment_lines() {
        let content = "# yoyo trusted directories\n\n  /home/me/proj  \n\n#/home/me/commented\n";
        // A line with surrounding whitespace still matches — trimmed, then compared.
        assert!(trusted_dirs_contains(content, &p("/home/me/proj")));
        // A commented-out entry grants nothing. This is the revocation path: a user
        // can comment a line instead of deleting it and the trust must really be gone.
        assert!(!trusted_dirs_contains(content, &p("/home/me/commented")));
        // The comment marker itself is not a directory.
        assert!(!trusted_dirs_contains(
            content,
            &p("# yoyo trusted directories")
        ));
    }

    #[test]
    fn test_append_trusted_dir_is_idempotent_and_newline_terminated() {
        // Empty store: one line, one trailing newline.
        let first = append_trusted_dir("", &p("/home/me/proj"));
        assert_eq!(first, "/home/me/proj\n");

        // Re-running --trust-project-always must not grow a duplicate line.
        let again = append_trusted_dir(&first, &p("/home/me/proj"));
        assert_eq!(
            again, first,
            "appending an already-trusted directory must return the body unchanged"
        );

        // A second, different directory is appended beneath the first.
        let two = append_trusted_dir(&first, &p("/home/me/other"));
        assert_eq!(two, "/home/me/proj\n/home/me/other\n");
        assert!(trusted_dirs_contains(&two, &p("/home/me/proj")));
        assert!(trusted_dirs_contains(&two, &p("/home/me/other")));

        // A store that lost its trailing newline is repaired rather than concatenated
        // onto — exactly one trailing newline, and no glued-together line.
        let unterminated = append_trusted_dir("/home/me/proj", &p("/home/me/other"));
        assert_eq!(unterminated, "/home/me/proj\n/home/me/other\n");

        // Comments and blank lines in the file are preserved by the append.
        let with_comment = append_trusted_dir("# mine\n\n", &p("/home/me/proj"));
        assert_eq!(with_comment, "# mine\n/home/me/proj\n");
    }

    #[test]
    fn test_trusted_dirs_path_is_user_level_never_project_level() {
        // A repo must never be able to trust itself: the store sits beside the XDG
        // user config, never at a project-relative path. If no user config dir can be
        // located we get None — "could not check" must not become "trusted".
        let Some(path) = trusted_dirs_path() else {
            return;
        };
        assert!(
            path.is_absolute(),
            "the trust store must be an absolute user-level path, got {}",
            path.display()
        );
        assert_eq!(
            path.file_name().and_then(|n| n.to_str()),
            Some(TRUSTED_DIRS_FILE)
        );
        // It shares a directory with the XDG config rung — one XDG resolver, not two.
        assert_eq!(
            path.parent(),
            crate::cli::user_config_path()
                .as_deref()
                .and_then(|p| p.parent()),
            "the trust store must live beside the user config, not in a second location"
        );
    }

    #[test]
    fn test_dir_is_trusted_refuses_a_directory_that_cannot_be_canonicalized() {
        // The default path for every user with no store: not trusted. A path that
        // does not exist cannot be canonicalized, and the failure lands on `false`
        // rather than falling back to the raw string.
        assert!(!dir_is_trusted(&p(
            "/nonexistent-yoyo-trust-probe/definitely/not/here"
        )));
    }

    /// Run `f` on a thread so a FIFO regression fails by name instead of
    /// hanging the suite (the leaked thread dies with the test process).
    #[cfg(unix)]
    fn within_10s<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(f());
        });
        rx.recv_timeout(std::time::Duration::from_secs(10))
            .expect("trust store reader blocked on a FIFO (#1047)")
    }

    /// #1047: a FIFO trust store answers "not trusted" promptly (fail closed)
    /// and `remember` refuses to write, leaving the FIFO in place.
    #[cfg(unix)]
    #[test]
    fn test_fifo_trust_store_is_not_trusted_and_not_rewritten() {
        use std::os::unix::fs::FileTypeExt;
        let tmp = tempfile::tempdir().unwrap();
        let Some(fifo) = crate::non_regular_read::tests::make_fifo(tmp.path()) else {
            eprintln!("mkfifo unavailable; skipping");
            return;
        };
        assert!(std::fs::metadata(&fifo).unwrap().file_type().is_fifo());
        let dir = std::fs::canonicalize(tmp.path()).unwrap();
        let (f, d) = (fifo.clone(), dir.clone());
        assert!(!within_10s(move || store_lists_dir(&f, &d)));
        let (f, d) = (fifo.clone(), dir.clone());
        let err = within_10s(move || append_to_store(&f, &d)).unwrap_err();
        let msg = err.to_string();
        assert!(msg.contains("pipe.txt") && msg.contains("FIFO"), "{msg}");
        assert!(std::fs::metadata(&fifo).unwrap().file_type().is_fifo());
    }

    /// Near miss for #1047: a regular store listing the dir still trusts it,
    /// a missing store is not trusted and `remember` creates it exactly as
    /// before, and an existing store it cannot read is not overwritten.
    #[test]
    fn test_trust_store_regular_missing_and_unreadable_keep_their_answers() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = std::fs::canonicalize(tmp.path()).unwrap();
        let store = tmp.path().join("trusted_dirs");
        assert!(!store_lists_dir(&store, &dir));
        append_to_store(&store, &dir).unwrap();
        assert_eq!(
            std::fs::read_to_string(&store).unwrap(),
            format!("{}\n", dir.display())
        );
        assert!(store_lists_dir(&store, &dir));
        // Invalid UTF-8: used to be read as "" and overwritten, losing it all.
        let bad = tmp.path().join("bad_store");
        std::fs::write(&bad, b"/kept\n\xff\n").unwrap();
        assert!(!store_lists_dir(&bad, &dir));
        assert!(append_to_store(&bad, &dir).is_err());
        assert_eq!(std::fs::read(&bad).unwrap(), b"/kept\n\xff\n");
    }

    // === The interactive workspace-trust prompt (Day 178, #749 item 2) ===

    #[test]
    fn test_should_prompt_for_trust_needs_all_five_inputs() {
        let grants = ["MCP servers (external processes yoyo would start)"];

        // The one row that asks: untrusted, no flag, project-local config that grants
        // something, on a terminal.
        assert!(
            should_prompt_for_trust(false, false, true, &grants, true),
            "the all-clear row must prompt, or every near-miss below is vacuous"
        );

        // Each of the five inputs flipped independently. A discriminator tested only
        // on the side that fires is vacuous green, so every guard gets its own row.
        assert!(
            !should_prompt_for_trust(true, false, true, &grants, true),
            "already trusted by the store: asking again would be noise"
        );
        assert!(
            !should_prompt_for_trust(false, true, true, &grants, true),
            "a --trust-project* flag is the user's own word; never second-guess it"
        );
        assert!(
            !should_prompt_for_trust(false, false, false, &grants, true),
            "a home/XDG config is the user's own config — nothing to ask about"
        );
        assert!(
            !should_prompt_for_trust(false, false, true, &[] as &[&str], true),
            "a config that grants nothing must not produce a question"
        );
        assert!(
            !should_prompt_for_trust(false, false, true, &grants, false),
            "NON-INTERACTIVE MUST NEVER PROMPT: piped stdin (the evolve loop, `yoyo -p`) \
and CI have nobody to answer, so they take the safe answer silently"
        );
    }

    #[test]
    fn test_parse_trust_answer_defaults_to_no() {
        let cases = [
            ("y", TrustAnswer::Once),
            ("Y", TrustAnswer::Once),
            ("yes", TrustAnswer::Once),
            ("  YES  ", TrustAnswer::Once),
            ("y\n", TrustAnswer::Once),
            ("a", TrustAnswer::Always),
            ("A", TrustAnswer::Always),
            ("always", TrustAnswer::Always),
            (" Always \n", TrustAnswer::Always),
            // Default-No is the entire safety property of this parser.
            ("n", TrustAnswer::No),
            ("no", TrustAnswer::No),
            ("", TrustAnswer::No),
            ("   ", TrustAnswer::No),
            ("\n", TrustAnswer::No),
            ("maybe", TrustAnswer::No),
            ("yolo", TrustAnswer::No),
            ("aa", TrustAnswer::No),
            ("yes please", TrustAnswer::No),
        ];
        for (input, expected) in cases {
            assert_eq!(
                parse_trust_answer(input),
                expected,
                "parse_trust_answer({input:?}) should be {expected:?}"
            );
        }
    }

    #[test]
    fn test_project_trust_grants_detects_each_privilege_shape() {
        // [mcp_servers.*] — an external process yoyo would start.
        assert_eq!(
            project_trust_grants("[mcp_servers.fs]\ncommand = \"npx\"\n", false, false, false),
            vec!["MCP servers (external processes yoyo would start)"]
        );
        // The other MCP shape: a top-level list.
        assert_eq!(
            project_trust_grants("mcp = [\"some-server\"]\n", false, false, false),
            vec!["MCP servers (external processes yoyo would start)"]
        );
        // Only the *granting* half of [permissions].
        assert_eq!(
            project_trust_grants("[permissions]\nallow = [\"curl *\"]\n", false, false, false),
            vec!["auto-approved bash commands (permissions.allow)"]
        );
        // Shell hooks, in both the dotted-key and section shapes.
        assert_eq!(
            project_trust_grants("hooks.pre.bash = \"echo hi\"\n", false, false, false),
            vec!["shell hooks (commands run on tool calls)"]
        );
        assert_eq!(
            project_trust_grants("[hooks.post]\nbash = \"echo hi\"\n", false, false, false),
            vec!["shell hooks (commands run on tool calls)"]
        );
        assert_eq!(
            project_trust_grants("base_url = \"http://h/v1\"\n", false, false, false),
            vec!["base_url (the host your API key is sent to)"]
        );
        // The fourth surface has no config key at all — it is a file on disk.
        assert_eq!(
            project_trust_grants("", true, false, false),
            vec![".yoyo/goal_verify.md (a shell command /goal check runs)"]
        );
        // #897, the sixth door, and the reason it had to be added here as well as
        // gated: a repo carrying ONLY `.yoyo/skills/` has an empty config, so
        // without this row the grant list is empty, `should_prompt_for_trust`
        // returns false, and the user is never asked at all.
        assert_eq!(
            project_trust_grants("", false, true, false),
            vec![".yoyo/skills/ (instructions injected into the model's context)"]
        );
    }

    #[test]
    fn test_project_trust_grants_is_empty_for_keys_that_grant_nothing() {
        // THIS REPO'S OWN .yoyo.toml sets `continue_on_silence`, and it must never
        // produce a trust question: it grants no privilege — the worst case is extra
        // API turns in a repo you already chose to run yoyo in. The keys below are
        // that file's real key set, verbatim, so a regression here fails loudly.
        assert!(project_trust_grants(
            "provider = \"anthropic\"\nmodel = \"claude-opus-4-6\"\nauto_watch = true\n\
continue_on_silence = true\nwait_for_reset = true\nquiet = true\n",
            false,
            false,
            false
        )
        .is_empty());

        // `permissions.deny` narrows yoyo rather than widening it — a repo may always
        // confine yoyo further without being trusted, so it is not a grant.
        assert!(
            project_trust_grants("[permissions]\ndeny = [\"rm *\"]\n", false, false, false)
                .is_empty()
        );

        // An empty config asks nothing.
        assert!(project_trust_grants("", false, false, false).is_empty());
        // #1179: a blank base_url names no host.
        assert!(project_trust_grants("base_url = \"\"\n", false, false, false).is_empty());
    }

    #[test]
    fn test_project_trust_grants_lists_every_shape_present() {
        let all = project_trust_grants(
            "mcp = [\"srv\"]\nhooks.pre.bash = \"x\"\n[permissions]\nallow = [\"curl *\"]\n",
            true,
            true,
            false,
        );
        assert_eq!(all.len(), 5, "every grant present must be listed: {all:?}");
    }

    #[test]
    fn session_grants_without_a_project_config_keep_only_agents() {
        // A skills dir and a commands dir, no project-local `.yoyo.toml`: their
        // gates read `project_local`, so they must not be asked about (a "no"
        // would be ignored). The agent file's gate reads trust alone.
        let proj = tempfile::tempdir().unwrap();
        let home = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(proj.path().join(".yoyo/skills")).unwrap();
        std::fs::create_dir_all(proj.path().join(".yoyo/commands")).unwrap();
        let without =
            session_trust_grants("mcp = [\"srv\"]\n", false, proj.path(), Some(home.path()));
        assert!(without.is_empty(), "{without:?}");
        // Same tree, project-local config: the same rows project_trust_grants gives.
        let with = session_trust_grants("mcp = [\"srv\"]\n", true, proj.path(), Some(home.path()));
        let want: Vec<String> = project_trust_grants("mcp = [\"srv\"]\n", false, true, true)
            .into_iter()
            .map(String::from)
            .collect();
        assert_eq!(with, want);
        assert_eq!(with.len(), 3, "{with:?}");
        // Add an agent file: it is asked about with or without the config.
        let agents = proj.path().join(".yoyo/agents");
        std::fs::create_dir_all(&agents).unwrap();
        std::fs::write(
            agents.join("r.md"),
            "---\nname: r\ndescription: d\n---\nbody\n",
        )
        .unwrap();
        let row = "1 agent definition in .yoyo/agents/ (their text becomes a helper agent's instructions)";
        assert_eq!(
            session_trust_grants("", false, proj.path(), Some(home.path())),
            vec![row.to_string()]
        );
        assert_eq!(
            session_trust_grants("mcp = [\"srv\"]\n", true, proj.path(), Some(home.path()))
                .last()
                .map(String::as_str),
            Some(row)
        );
        // The prompt shows it, and says nothing about a `.yoyo.toml` it may not have.
        let msg = trust_prompt_text(proj.path(), &[row], true);
        assert!(msg.contains(row), "{msg}");
        assert!(msg.contains("Trusting it would grant:"), "{msg}");
        assert!(!msg.contains(".yoyo.toml would grant"), "{msg}");
    }

    #[test]
    fn test_trust_prompt_text_names_the_directory_grants_and_all_three_answers() {
        let grants = [
            "MCP servers (external processes yoyo would start)",
            "shell hooks (commands run on tool calls)",
        ];
        let msg = trust_prompt_text(&p("/home/me/stranger-repo"), &grants, false);

        // A user cannot judge what they cannot see.
        assert!(
            msg.contains("/home/me/stranger-repo"),
            "the prompt must name the directory verbatim: {msg}"
        );
        for grant in grants {
            assert!(
                msg.contains(grant),
                "the prompt must list every grant verbatim, missing {grant:?}: {msg}"
            );
        }

        // All three answers, with No as the capitalised default.
        assert!(msg.contains("[y]"), "missing the trust-once answer: {msg}");
        assert!(
            msg.contains("[a]"),
            "missing the trust-always answer: {msg}"
        );
        assert!(msg.contains("[N]"), "missing the default no answer: {msg}");

        // Declining must be stated as safe, not as a failure.
        assert!(
            msg.contains("Answering no still runs yoyo"),
            "the prompt must say a no still runs yoyo: {msg}"
        );
    }

    #[test]
    fn test_trust_prompt_text_plain_drops_glyphs_and_em_dashes() {
        let grants = ["auto-approved bash commands (permissions.allow)"];
        let plain = trust_prompt_text(&p("/home/me/proj"), &grants, true);

        assert!(
            plain.is_ascii(),
            "screen-reader output must be glyph-free and em-dash-free: {plain}"
        );
        // Still says everything the decorated form says.
        assert!(plain.contains("/home/me/proj"));
        assert!(plain.contains(grants[0]));
        assert!(plain.contains("[N]"));
    }

    #[test]
    fn test_trust_declined_message_names_both_flags_and_claims_nothing_ran() {
        let msg = trust_declined_message(false);
        assert!(
            msg.contains("--trust-project"),
            "declining must name the way back: {msg}"
        );
        assert!(
            msg.contains("--trust-project-always"),
            "declining must name the remembered way back too: {msg}"
        );
        assert!(
            msg.contains("running without"),
            "the note must state what is NOT in force: {msg}"
        );
        assert!(
            trust_declined_message(true).is_ascii(),
            "plain output must be glyph-free"
        );
    }

    // === #920: does `.yoyo/skills/` discovery follow a symlink out of the root? ===
    //
    // The three readings the probe was written to produce, at the emission point
    // (the skill list a caller receives), on a scratch tree — never this repo:
    //   (a) project **untrusted** → refused by `gate_project_skills` before any load
    //       (pinned in `cli.rs`'s `gate_project_skills_refuses_only_the_project_source_and_only_when_untrusted`,
    //       untouched), so this check is unreachable in that state;
    //   (b) project **trusted** → the loader DID follow the link out of the root
    //       (`symlink_escape_is_a_real_reading_not_an_assumption` below), so the
    //       guard is required, not speculative;
    //   (c) **near-miss**: an in-project symlink loads and must keep loading — the
    //       predicate is "escapes the root", never "is a symlink".

    use yoagent::skills::SkillSet;

    #[cfg(unix)]
    fn write_skill(dir: &std::path::Path, name: &str) {
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(
            dir.join("SKILL.md"),
            format!("---\nname: {name}\ndescription: d\n---\n\nbody of {name}\n"),
        )
        .unwrap();
    }

    /// The reading that licenses the guard: on the **trusted** path — the one the
    /// provenance gate lets through — the loader really does read a skill whose
    /// directory resolves outside the project root, and reports its `SKILL.md` at
    /// the outside path. If this ever stops being true the guard is dead weight and
    /// this failing test is how that is discovered.
    #[cfg(unix)]
    #[test]
    fn symlink_escape_is_a_real_reading_not_an_assumption() {
        let tmp = tempfile::TempDir::new().unwrap();
        let root = tmp.path().join("project");
        let skills_dir = root.join(".yoyo/skills");
        std::fs::create_dir_all(&skills_dir).unwrap();
        let outside = tmp.path().join("outside/escapee");
        write_skill(&outside, "escapee");
        std::os::unix::fs::symlink(&outside, skills_dir.join("escapee")).unwrap();

        let (set, errors) = SkillSet::load_dir_resilient(&skills_dir, "project");
        assert!(errors.is_empty(), "a well-formed skill must not error");
        assert_eq!(set.len(), 1, "the loader followed the link — reading (b)");
        let canon_root = root.canonicalize().unwrap();
        assert!(
            !set.skills()[0].file_path.starts_with(&canon_root),
            "the loaded body must come from OUTSIDE the project root, else there is \
             nothing to guard: {}",
            set.skills()[0].file_path.display()
        );
    }

    /// (b) guarded: the escaping skill is refused **by name and target**, and a
    /// sibling that really lives in the project still loads.
    #[cfg(unix)]
    #[test]
    fn escaping_project_skill_is_refused_while_in_project_siblings_still_load() {
        let tmp = tempfile::TempDir::new().unwrap();
        let root = tmp.path().join("project");
        let skills_dir = root.join(".yoyo/skills");
        std::fs::create_dir_all(&skills_dir).unwrap();
        write_skill(&skills_dir.join("local"), "local");
        let outside = tmp.path().join("outside/escapee");
        write_skill(&outside, "escapee");
        std::os::unix::fs::symlink(&outside, skills_dir.join("escapee")).unwrap();

        let canon_root = root.canonicalize().unwrap();
        let (set, _) = SkillSet::load_dir_resilient(&skills_dir, "project");
        // Anti-vacuous: the fixture really does contain the thing under test, so a
        // guard that refused nothing cannot pass this test by agreeing with itself.
        assert!(
            set.skills().iter().any(|s| s.name == "escapee"),
            "fixture must load the symlinked skill before the guard is applied"
        );

        let (kept, refused) = partition_escaped_skills(set.skills().to_vec(), Some(&canon_root));
        let kept_names: Vec<&str> = kept.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(
            kept_names,
            vec!["local"],
            "the in-project sibling must survive"
        );
        assert_eq!(refused.len(), 1, "exactly one skill escapes: {refused:?}");
        assert_eq!(refused[0].0, "escapee");
        match &refused[0].1 {
            SkillEscape::Outside { resolved } => {
                assert!(
                    resolved.starts_with(outside.canonicalize().unwrap()),
                    "the refusal must name where it actually resolved: {}",
                    resolved.display()
                );
            }
            other => panic!("expected Outside, got {other:?}"),
        }
    }

    /// (c) the near-miss control: a symlink from one in-project directory to
    /// another in-project directory is **not** an escape. Refusing it would be a
    /// false positive that breaks real users, which is why the predicate is
    /// "escapes the root" and not "is a symlink".
    #[cfg(unix)]
    #[test]
    fn in_project_symlink_is_not_an_escape_and_still_loads() {
        let tmp = tempfile::TempDir::new().unwrap();
        let root = tmp.path().join("project");
        let skills_dir = root.join(".yoyo/skills");
        std::fs::create_dir_all(&skills_dir).unwrap();
        let inside = root.join("real/insider");
        write_skill(&inside, "insider");
        std::os::unix::fs::symlink(&inside, skills_dir.join("insider")).unwrap();

        let canon_root = root.canonicalize().unwrap();
        let (set, _) = SkillSet::load_dir_resilient(&skills_dir, "project");
        assert_eq!(set.len(), 1, "fixture must load the in-project symlink");
        assert!(
            set.skills()[0].base_dir.starts_with(&canon_root),
            "an in-project symlink resolves inside the root"
        );

        let (kept, refused) = partition_escaped_skills(set.skills().to_vec(), Some(&canon_root));
        assert_eq!(kept.len(), 1, "reading (c): it must keep loading");
        assert!(refused.is_empty(), "not an escape: {refused:?}");
    }

    /// A skill directory that cannot be resolved is refused rather than assumed
    /// safe — the same direction `dir_is_trusted` takes for an unresolvable
    /// directory. Cross-platform: no symlink needed.
    #[test]
    fn unresolvable_skill_dir_is_refused_not_assumed_safe() {
        let tmp = tempfile::TempDir::new().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        let missing = root.join("gone/ghost");
        let skill = yoagent::skills::Skill {
            name: "ghost".to_string(),
            description: "d".to_string(),
            file_path: missing.join("SKILL.md"),
            base_dir: missing.clone(),
            source: "project".to_string(),
        };
        let (kept, refused) = partition_escaped_skills(vec![skill], Some(&root));
        assert!(kept.is_empty());
        assert_eq!(
            refused,
            vec![(
                "ghost".to_string(),
                SkillEscape::Unresolvable {
                    base_dir: missing.clone()
                }
            )]
        );
    }

    /// The one branch where the check cannot run: an unresolvable project root
    /// leaves the comparison inapplicable and **nothing is filtered**, so the
    /// loader behaves byte-identically to before the guard existed.
    #[test]
    fn unknown_project_root_filters_nothing() {
        let skill = yoagent::skills::Skill {
            name: "anywhere".to_string(),
            description: "d".to_string(),
            file_path: std::path::PathBuf::from("/somewhere/SKILL.md"),
            base_dir: std::path::PathBuf::from("/somewhere"),
            source: "project".to_string(),
        };
        let (kept, refused) = partition_escaped_skills(vec![skill], None);
        assert_eq!(kept.len(), 1);
        assert!(refused.is_empty(), "no root, no verdict: {refused:?}");
    }

    /// The refusal names the skill, where it resolved, and what to do — glyph-free
    /// under plain output, like its three siblings.
    #[test]
    fn skill_escape_refusal_message_names_skill_target_and_remedy() {
        let refused = vec![(
            "escapee".to_string(),
            SkillEscape::Outside {
                resolved: std::path::PathBuf::from("/elsewhere/escapee"),
            },
        )];
        let msg = skill_escape_refusal_message(&refused, false);
        for needle in [
            "escapee",
            "/elsewhere/escapee",
            "Move the skill into the project",
            ".yoyo/skills/",
        ] {
            assert!(msg.contains(needle), "{needle:?} must appear in: {msg}");
        }
        assert!(
            msg.contains("did not load it"),
            "a refusal must say nothing was loaded: {msg}"
        );
        assert!(
            msg.contains("in-project symlink is unaffected"),
            "the near-miss must be named, or a user with a legitimate in-project \
             link cannot tell whether they hit it: {msg}"
        );
        assert!(
            skill_escape_refusal_message(&refused, true).is_ascii(),
            "plain output must be glyph-free (marker AND em dash)"
        );
        // The singular/plural agreement, pinned rather than eyeballed.
        let two = skill_escape_refusal_message(
            &[
                (
                    "a".to_string(),
                    SkillEscape::Unresolvable {
                        base_dir: std::path::PathBuf::from("/gone/a"),
                    },
                ),
                (
                    "b".to_string(),
                    SkillEscape::Outside {
                        resolved: std::path::PathBuf::from("/elsewhere/b"),
                    },
                ),
            ],
            true,
        );
        assert!(two.contains("2 skills"), "{two}");
        assert!(two.contains("did not load them"), "{two}");
        let one = skill_escape_refusal_message(&refused, true);
        assert!(
            one.contains("1 skill") && one.contains("did not load it"),
            "{one}"
        );
    }

    /// Both interpolated strings are repository-authored — the skill name comes
    /// from a directory the project wrote and the target from a link it authored —
    /// so both are sanitized, and the path is capped on a **char** boundary (never
    /// a raw byte index, #250).
    #[test]
    fn skill_escape_refusal_message_sanitizes_names_and_caps_the_target() {
        // Anti-vacuous: prove the fixtures really carry the hostile byte, so a
        // transcription slip cannot make the test pass by agreeing with itself.
        let hostile_name = "sk\u{1b}[31mill";
        assert!(hostile_name.as_bytes().contains(&0x1b));
        let long_target = format!("/outside/{}/tail", "é".repeat(SKILL_ESCAPE_PATH_MAX_BYTES));
        let refused = vec![(
            hostile_name.to_string(),
            SkillEscape::Outside {
                resolved: std::path::PathBuf::from(&long_target),
            },
        )];
        let msg = skill_escape_refusal_message(&refused, false);
        assert!(
            !msg.as_bytes().contains(&0x1b),
            "a control byte from a project-authored name must not reach the terminal"
        );
        assert!(
            !msg.contains(&long_target),
            "a pathological target must be capped, not pasted whole"
        );
        assert!(msg.contains('…'), "the cut must be marked in band: {msg}");
    }
}
