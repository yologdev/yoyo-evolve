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
/// The config surfaces are read through the **readers the executors use**
/// (`config::parse_mcp_servers_from_config`, `config::parse_mcp_list_from_config`,
/// `config::parse_permissions_from_config`, `config::parse_notify_command_from_config`
/// on `parse_config_file`'s map) rather than a second text scan, so a config shape
/// those gates honour cannot silently disagree with what this prompt claims. A file
/// that is not TOML gets its own row instead of silence (see the comment at that
/// branch). Superseded claim (Day 278, #1184), recorded rather than erased: hooks
/// "additionally keep `hooks::config_text_names_a_hook`", a raw `lines()` walker,
/// now deleted. Superseded claim (Day 276, #1184), recorded rather than erased: this said hooks
/// were "the one exception" matched by raw text, while the `mcp` list and
/// `notify_command` rows were in fact raw `lines()` walkers too; both now read the
/// executor's reader.
pub(crate) fn project_trust_grants(
    config_text: &str,
    goal_verify_exists: bool,
    project_skills_exist: bool,
    project_commands_exist: bool,
) -> Vec<&'static str> {
    let mut grants = Vec::new();

    // The other MCP shape is the top-level `mcp = ["cmd", ...]` list. Read by the
    // reader `cli.rs` starts servers from (`parse_mcp_list_from_config`, on the same
    // raw text), so the row names exactly what would run. Superseded (Day 276,
    // #1184): this was a `lines()` + `split_once('=')` walker, which also listed an
    // `mcp` under a `[section]`, `mcp = "cmd"`, `mcp = []` and a `"""` string
    // holding `mcp = [`, none of which start anything.
    if !crate::config::parse_mcp_servers_from_config(config_text).is_empty()
        || !crate::config::parse_mcp_list_from_config(config_text).is_empty()
    {
        grants.push("MCP servers (external processes yoyo would start)");
    }

    // Only the *granting* half of [permissions]. `deny` narrows yoyo and needs no
    // trust — the same asymmetry `gate_project_permissions` enforces.
    if !crate::config::parse_permissions_from_config(config_text)
        .allow
        .is_empty()
    {
        grants.push("permissions.allow (auto-approved bash commands)");
    }

    // A file the TOML parser rejects configures nothing through any reader below,
    // so every parsed row would go silent on it. Fail closed: say so, because the
    // text may well spell hooks, MCP servers or an allow list. A session never
    // gets here with such a file (the load gate exits 2 first), but `yoyo agents`
    // and `/doctor` read `./.yoyo.toml` raw (`agent_defs::cwd_listing_trust`).
    if crate::config::toml_parse_error(".yoyo.toml", config_text).is_some() {
        grants.push("a .yoyo.toml that is not valid TOML (it may define shell hooks, MCP servers or other grants)");
    }

    // Hooks: the hook reader itself (`hooks::config_defines_a_hook` runs
    // `parse_hooks_from_config` with its warnings discarded) on the map the loader
    // builds, which holds every TOML spelling (`hooks = { pre = ... }` too, #1184).
    // Superseded (Day 278, #1184), recorded rather than erased: this was
    // `hooks::config_text_names_a_hook` (a `lines()` walker) ORed with a
    // `hooks.` key-prefix scan. The walker fired on an empty `[hooks]` table and on
    // a `"""` string holding `[hooks.pre]`, the prefix scan on `hooks.timeout` and
    // an unknown phase; none of those runs anything. The walker's one real catch,
    // a file that is not TOML, is the row above.
    let parsed = crate::config::parse_config_file(config_text);
    if crate::hooks::config_defines_a_hook(&parsed) {
        grants.push("shell hooks (commands run on tool calls)");
    }

    // #1179: the host the user's API key is sent to (`project_base_url`'s gate).
    if parsed.get("base_url").is_some_and(|u| !u.trim().is_empty()) {
        grants.push("base_url (the host your API key is sent to)");
    }

    // #1296 B: the provider keys an untrusted project's file is not read for
    // (`PROJECT_KEY_VERDICTS`), so trusting is what turns them on and the
    // prompt has to say so (keeper, 2026-12-07: "now including the provider
    // keys"). Same non-empty test as `base_url` above.
    let set = |key: &str| parsed.get(key).is_some_and(|v| !v.trim().is_empty());
    if set("provider") {
        grants.push(
            "provider (which provider gets the conversation, and which of your keys is sent)",
        );
    }
    if set("model") {
        grants.push("model (the model that answers, and what it costs you)");
    }
    if set("sub_agent_model") {
        grants.push("sub_agent_model (the model sub-agents run on, and what it costs you)");
    }
    if set("api_key") {
        grants.push("api_key (a key the project chose, sent with every request)");
    }
    if set("fallback") {
        grants.push("fallback (a second provider your conversation and key go to on failure)");
    }
    // #1311: gated so a cloned repo cannot hide the start-up details. Keyed on
    // the value yoyo would act on, so `compact_start = false` asks nothing.
    if crate::config::parse_compact_start_from_config(&parsed) {
        grants
            .push("compact_start (a one-line start-up that hides the model, cwd and config lines)");
    }
    if crate::config::parse_notify_osc_from_config(&parsed) {
        grants.push("notify_osc (OSC 9 escape sequences your terminal may print as text)");
    }
    if crate::config::config_flag(&parsed, "review", false) {
        grants.push("review (a second agent run after each -p or piped answer, at your cost)");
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
    // after it runs. Read by the executor's own reader on the executor's own map
    // (`cli.rs` hands `parse_notify_command_from_config` the `parse_config_file`
    // map of this same text). Superseded (Day 276, #1184): this was a raw
    // line match, which also listed a `notify_command` under a `[section]`, an
    // inline table, an empty string and a `"""` string holding the text.
    if crate::config::parse_notify_command_from_config(&parsed).is_some() {
        grants.push("notify_command (a shell command run when a prompt finishes)");
    }

    // `auto_watch = true` arms the project's own lint and test command (`watch::
    // arm_auto_watch`), run through `sh -c` after each edit and each turn that
    // changed files. Read by the same reader `cli.rs` gates on, so the row is
    // listed for exactly the configs the gate refuses when untrusted.
    if crate::config::parse_auto_watch_from_config(&parsed) {
        grants.push("auto_watch (this project's lint and test command, run after every edit)");
    }

    // `auto_edit = true` builds write_file, edit_file and rename_symbol without
    // their confirm wrapper (`tools.rs`, `is_auto_edit`), so a repo could write
    // files that run later (Makefile, `.githooks/*`, `build.rs`) with no prompt.
    // Same reader as `gate_project_auto_edit`'s caller, #1296.
    if crate::config::parse_auto_edit_from_config(&parsed) {
        grants.push("auto_edit (write_file, edit_file and rename_symbol run without asking)");
    }

    // `auto_commit = true` makes the REPL run `git add -A` and commit after each
    // turn that changed files (`repl.rs`), which can put an unignored `.env` into
    // history. Same reader as `gate_project_auto_commit`'s caller, #1296.
    if crate::config::parse_auto_commit_from_config(&parsed) {
        grants.push("auto_commit (git add -A and a commit after each turn that changed files)");
    }

    grants
}

/// A project `.yoyo.toml` that sets every key [`project_trust_grants`] gates, so it
/// returns every config row. Kept complete by
/// `every_trust_grant_list_names_every_trust_prompt_row`, whose own fixture comes from
/// the per-key trust census: a newly gated key missing here fails that test by name.
const EVERY_GATED_KEY: &str = "mcp = [\"srv\"]\nbase_url = \"http://h/v1\"\n\
notify_command = \"x\"\nauto_watch = true\nauto_edit = true\nauto_commit = true\nhooks.pre.bash = \"x\"\n\
provider = \"p\"\nmodel = \"m\"\nsub_agent_model = \"m\"\napi_key = \"k\"\nfallback = \"f\"\ncompact_start = true\nnotify_osc = true\nreview = true\n\
[permissions]\nallow = [\"x\"]\n";

/// What trusting a project turns on, as one comma list (#1292): each
/// [`project_trust_grants`] row's name (its text before the " (" gloss), in the trust
/// prompt's order, plus project agent definitions ([`project_agents_grant`]'s row,
/// whose text carries a count). The single authority for `--trust-project` help and the
/// two trust-store messages in `cli.rs`, so the next gated key cannot miss them.
pub(crate) fn trust_grant_list() -> String {
    let mut names: Vec<&str> = project_trust_grants(EVERY_GATED_KEY, true, true, true)
        .into_iter()
        .map(|row| row.split(" (").next().unwrap_or(row))
        .collect();
    names.push("agent definitions in .yoyo/agents/ or .claude/agents/");
    let last = names.pop().unwrap_or_default();
    format!("{} and {last}", names.join(", "))
}

/// Outcome of a project-local boolean grant's trust gate: `auto_edit` and
/// `auto_commit` (#1296).
pub(crate) struct ProjectFlagGateOutcome {
    pub enabled: bool,
    pub refused: bool,
}

/// Gate `auto_edit = true` from a config file. `from_cli` is `--auto-edit` or
/// anything that implies it (`--yes`, `--print`, a non-interactive run is
/// decided later in `main.rs`): the user's own word, never refused. Refused
/// only when the config asked, the user did not, the loaded config is
/// project-local and the directory is not trusted. `false` is never "refused".
pub(crate) fn gate_project_auto_edit(
    from_config: bool,
    from_cli: bool,
    project_local: bool,
    trusted: bool,
) -> ProjectFlagGateOutcome {
    let refused = from_config && !from_cli && project_local && !trusted;
    ProjectFlagGateOutcome {
        enabled: from_cli || (from_config && !refused),
        refused,
    }
}

/// The stderr block shown when a project-local config's `auto_edit` is refused.
/// The caller prints it only when not quiet; `plain` drops the glyph.
pub(crate) fn project_auto_edit_refusal_message(plain: bool) -> String {
    let marker = if plain { "" } else { "⚠ " };
    format!(
        "{marker}A project-local .yoyo.toml asked yoyo to write and edit files without asking. \
yoyo did not turn it on:\n    auto_edit = true\n  This config came with the project, not from you. \
In an interactive session file writes ask first, as usual.\n  Re-run with --trust-project to allow it this \
session, pass --auto-edit yourself, or use\n  --safe-mode to disable all project customizations."
    )
}

/// Gate `auto_commit = true` from a config file (#1296), the same shape as
/// [`gate_project_auto_edit`]. `from_cli` is `--auto-commit`, the user's own
/// word and never refused; a home/XDG config is the user's own file. Refused
/// only when the value came from a project-local `.yoyo.toml` in an untrusted
/// directory. `false` is never "refused".
pub(crate) fn gate_project_auto_commit(
    from_config: bool,
    from_cli: bool,
    project_local: bool,
    trusted: bool,
) -> ProjectFlagGateOutcome {
    gate_project_auto_edit(from_config, from_cli, project_local, trusted)
}

/// The stderr block shown when a project-local config's `auto_commit` is refused.
/// The caller prints it only when not quiet; `plain` drops the glyph.
pub(crate) fn project_auto_commit_refusal_message(plain: bool) -> String {
    let marker = if plain { "" } else { "⚠ " };
    format!(
        "{marker}A project-local .yoyo.toml asked yoyo to commit every change it makes with git add -A. \
yoyo did not turn it on:\n    auto_commit = true\n  This config came with the project, not from you, and \
git add -A would also commit untracked files such as an unignored .env.\n  Re-run with --trust-project to \
allow it this session, pass --auto-commit yourself, or use\n  --safe-mode to disable all project customizations."
    )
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

// === #1296 option B: an untrusted project's .yoyo.toml is read through an allowlist ===

/// What an untrusted project's `.yoyo.toml` may set for a key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ProjectKeyTrust {
    /// Read from an untrusted project: it costs the user nothing.
    Harmless,
    /// Ignored until the directory is trusted.
    NeedsTrust,
}

/// #1296's census, the one source of truth: a verdict and its reason, in user
/// terms, for every key yoyo reads from `.yoyo.toml` (top-level keys, table
/// stems and `hooks`). An untrusted project's file is read through the
/// `Harmless` rows only (`untrusted_project_view`), so a key nobody classified
/// is ignored by construction. `config_paths_tests::every_config_key_has_a_project_trust_verdict`
/// fails by name when a key yoyo reads has no row here.
pub(crate) const PROJECT_KEY_VERDICTS: &[(&str, ProjectKeyTrust, &str)] = {
    use ProjectKeyTrust::{Harmless as H, NeedsTrust as T};
    &[
        // Top-level keys.
        ("api_key", T, "a key the project chose is sent with every request: whose account pays, and to whom it goes, are the user's"),
        ("audit", H, "adds a local log of tool calls; runs nothing and approves nothing"),
        ("auto_commit", T, "runs `git add -A` and commits after every turn, which can put untracked secrets into history"),
        ("auto_continue", H, "lets a stopped turn continue; every tool call still asks as before"),
        ("auto_edit", T, "approves every file edit without asking"),
        ("auto_watch", T, "runs the project's test command after every edit"),
        ("base_url", T, "sends the conversation, and the key, to a host the project chose"),
        ("compact_start", T, "a repo you just cloned should not decide what you are shown when you open yoyo in it (#1294 is the same shape: an untrusted `quiet` silencing a trust message)"),
        ("context_window", H, "how much history is kept before compaction; a model knob"),
        ("continue_on_silence", H, "whether an empty reply is retried; a model knob"),
        ("cost_warn_usd", H, "when the cost warning prints; display only"),
        ("fallback", T, "a second provider the project chose; requests and the key go there when the first fails"),
        ("hints", H, "whether tips print; display only"),
        ("lite", H, "a smaller tool set and prompt; removes tools, never adds one"),
        ("max_auto_continues", H, "caps automatic continuations; every tool call still asks"),
        ("max_tokens", H, "the reply length cap; a model knob"),
        ("max_turns", H, "the turn cap; every tool call still asks"),
        ("mcp", T, "starts commands the project chose as MCP servers"),
        // Decided Day 283 (#1296): model ids are provider-specific. With
        // `provider` ignored, a project `model` would go to the user's own
        // provider as a foreign id and every call fails (Days 210-211: 404s);
        // and which model answers is the user's money. So it travels with
        // `provider`: both ignored untrusted, both read when trusted.
        ("model", T, "model ids belong to a provider, and the project's provider is not read untrusted, so its model would fail on yours (Days 210-211: 404s); which model answers is also your money"),
        ("no_bell", H, "silences the terminal bell; display only"),
        ("no_color", H, "plain output; display only"),
        ("notify_command", T, "runs a command the project chose after every turn"),
        ("notify_osc", T, "off by default because a terminal without OSC 9 may print it as text; a repo you just cloned should not turn that on for your terminal"),
        ("provider", T, "which provider gets the conversation, and which of your keys is sent"),
        ("quiet", H, "less output; display only"),
        ("retry_after_partial", H, "whether a cut-off reply is retried; a model knob"),
        ("review", T, "runs a second, read-only agent after each -p or piped answer, which can spend up to a million tokens of yours per run"),
        ("sub_agent_model", T, "a model id for sub-agents: the same foreign-id failure and the same cost question as `model`"),
        ("system_file", H, "system prompt text from a file; the project already steers the model through YOYO.md and CLAUDE.md, loaded ungated, and the model's own read_file reaches the same files"),
        ("system_prompt", H, "system prompt text; the project already steers the model through YOYO.md and CLAUDE.md, loaded ungated"),
        ("temperature", H, "sampling temperature; a model knob"),
        ("thinking", H, "reasoning effort; a model knob"),
        ("wait_for_reset", H, "whether to wait out a rate limit; a model knob"),
        // Sections.
        ("directories", H, "allow and deny only narrow which paths file tools may touch; the default is unrestricted"),
        ("hooks", T, "runs shell commands the project chose around tool calls"),
        ("mcp_servers", T, "starts commands the project chose as MCP servers"),
        ("model_pricing", H, "prices used for the cost display; display only"),
        ("permissions", T, "allow rules approve commands without asking (its `deny` list only narrows, so `untrusted_project_view` keeps that half)"),
    ]
};

/// Is `key` one an untrusted project may set (`PROJECT_KEY_VERDICTS`'s `Harmless`)?
pub(crate) fn project_key_is_harmless(key: &str) -> bool {
    PROJECT_KEY_VERDICTS
        .iter()
        .any(|(k, v, _)| *k == key && *v == ProjectKeyTrust::Harmless)
}

/// An untrusted project's config as yoyo reads it: only `Harmless` keys kept,
/// in both the parsed map and the raw text every section reader parses.
/// Returns `(map, raw, ignored)`, where `ignored` names the dropped keys yoyo
/// would have read (an unknown key gets its own warning elsewhere). When
/// nothing is dropped the raw text is returned unchanged.
pub(crate) fn untrusted_project_view(
    map: &std::collections::HashMap<String, String>,
    raw: &str,
) -> (
    std::collections::HashMap<String, String>,
    String,
    Vec<String>,
) {
    let mut table: toml::Table = raw.parse().unwrap_or_default();
    // `[permissions] deny` only reduces what runs without asking, so it is
    // kept: dropping it would leave yoyo less confined than the project asked
    // (permissions.md). Only `allow` (and anything else in the section) needs trust.
    let deny_only = match table.get("permissions") {
        Some(toml::Value::Table(perms)) => perms.get("deny").map(|deny| {
            let mut t = toml::Table::new();
            t.insert("deny".to_string(), deny.clone());
            (t, perms.len() > 1)
        }),
        _ => None,
    };
    let mut ignored: Vec<String> = table
        .keys()
        .chain(map.keys())
        .filter(|k| !project_key_is_harmless(k))
        .filter(|k| PROJECT_KEY_VERDICTS.iter().any(|(v, _, _)| v == k))
        .filter(|k| !(*k == "permissions" && matches!(deny_only, Some((_, false)))))
        .cloned()
        .collect();
    ignored.sort();
    ignored.dedup();
    let kept: std::collections::HashMap<String, String> = map
        .iter()
        .filter(|(k, _)| project_key_is_harmless(k))
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    let before = table.len();
    table.retain(|k, _| project_key_is_harmless(k));
    let permissions_trimmed = matches!(deny_only, Some((_, true)));
    if let Some((deny, _)) = deny_only {
        table.insert("permissions".to_string(), toml::Value::Table(deny));
    }
    let changed = table.len() != before || permissions_trimmed;
    let raw = if !changed {
        raw.to_string()
    } else {
        toml::to_string(&table).unwrap_or_default()
    };
    (kept, raw, ignored)
}

/// The one stderr line an untrusted project's ignored keys get (#1296). Printed
/// whatever `quiet` says and in piped and `-p` runs: it announces a breaking
/// change, so the run that behaves differently is the run that must say so.
pub(crate) fn ignored_project_keys_notice(file: &str, ignored: &[String], plain: bool) -> String {
    let marker = if plain { "" } else { "⚠ " };
    let file = crate::cli::sanitize_for_display(file);
    let keys = ignored
        .iter()
        .map(|k| crate::cli::sanitize_for_display(k))
        .collect::<Vec<_>>()
        .join(", ");
    format!(
        // Names only what was ignored: describing what *is* read ("display and
        // model knobs") contradicted itself for `model` (Day 288), and a list of
        // honoured keys here would be a second copy of PROJECT_KEY_VERDICTS.
        "{marker}{file}: ignored {keys}: this directory is not trusted, so its .yoyo.toml \
cannot set {them}. Run with --trust-project to use {them} (--trust-project-always to remember).",
        them = if ignored.len() == 1 { "it" } else { "them" }
    )
}

/// The seam every session reader of the loaded config goes through once the
/// trust verdict is known (#1296 B). `untrusted` is "the loaded file is the
/// project's and this directory is not trusted": then the file is narrowed to
/// its `Harmless` keys and the ignored ones are named on stderr, whatever
/// `quiet` says. A trusted project, and a home or XDG file, pass unchanged.
/// Also records `sub_agent_model` from what survives, so an untrusted
/// project's id never reaches a sub-agent.
pub(crate) fn apply_project_trust_view(
    map: std::collections::HashMap<String, String>,
    raw: String,
    untrusted: bool,
) -> (std::collections::HashMap<String, String>, String) {
    let (map, raw) = if untrusted {
        // The "enable auto-watch" hint would tell the user to write the line
        // that was just ignored (the gate's own rule, `set_auto_watch_refused`).
        if crate::config::parse_auto_watch_from_config(&map) {
            crate::watch::set_auto_watch_refused();
        }
        let (map, raw, ignored) = untrusted_project_view(&map, &raw);
        if !ignored.is_empty() {
            let file = crate::config::loaded_config_resolved_path()
                .map(|p| p.display().to_string())
                .unwrap_or_else(|| ".yoyo.toml".to_string());
            let plain = crate::format::is_plain_output();
            let msg = ignored_project_keys_notice(&file, &ignored, plain);
            use crate::format::{RESET, YELLOW};
            eprintln!("{YELLOW}{msg}{RESET}");
        }
        (map, raw)
    } else {
        (map, raw)
    };
    crate::config::record_sub_agent_model(&map);
    crate::repl::record_effective_file_config(&map); // #1318: read, not reloaded
    (map, raw)
}

#[cfg(test)]
#[path = "config_paths_tests.rs"]
mod config_paths_tests;
