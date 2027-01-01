//! Agent building, model configuration, MCP collision detection, and fallback retry logic.
//!
//! Extracted from `main.rs` (Day 58) to reduce its size and isolate agent
//! construction concerns into a focused module.

use std::io::IsTerminal;

use yoagent::agent::Agent;
use yoagent::context::{estimate_tokens, ContextConfig, ExecutionLimits};
use yoagent::openapi::{OpenApiConfig, OperationFilter};
use yoagent::provider::{
    AnthropicProvider, ApiProtocol, BedrockProvider, GoogleProvider, ModelConfig, OpenAiCompat,
    OpenAiCompatProvider,
};
use yoagent::tools::SharedStateTool;

pub(crate) mod final_check;
pub(crate) mod plugins;
pub(crate) mod repeat_ledger;
pub(crate) mod review;
pub(crate) mod transient_5xx;
use yoagent::*;

use crate::cli;
use crate::config;
use crate::format::*;
use crate::hooks::{self, maybe_hook};
use crate::mcp_prefix::{
    connect_mcp, plan_mcp_connect, sanitize_mcp_prefix, McpConnect, McpConnectPlan,
};
use crate::prompt::{run_prompt, run_prompt_with_content, PromptOutcome};
use crate::prompt_budget::is_audit_enabled;
use crate::temperature_support::effective_temperature;
use crate::tool_wrappers::{with_session_cap, SESSION_TOOL_CALL_CAP};
use crate::tools::{
    build_explore_agent_tool, build_hook_registry, build_sub_agent_tool, build_tools_with_jobs,
};

/// Return the User-Agent header value for yoyo.
pub(crate) fn yoyo_user_agent() -> String {
    format!("yoyo/{}", env!("CARGO_PKG_VERSION"))
}

/// Names of yoyo's builtin tools. MCP servers that expose a tool with one of
/// these names would cause the Anthropic API to reject the first turn with
/// `"Tool names must be unique"`, killing the session. We detect the collision
/// at connect time and skip the colliding MCP server with a clear warning.
///
/// This list must stay in sync with `tools::build_tools` and any tool added
/// via yoagent's `with_sub_agent` (currently `sub_agent` and its read-only
/// sibling `explore_agent` — see `build_sub_agent_tool` /
/// `build_explore_agent_tool`).
pub(crate) const BUILTIN_TOOL_NAMES: &[&str] = &[
    "bash",
    "bash_job",
    "read_file",
    "write_file",
    "edit_file",
    "list_files",
    "search",
    "rename_symbol",
    "ask_user",
    "todo",
    "web_search",
    "sub_agent",
    "explore_agent",
    "shared_state",
    "agent",
];

/// Pure helper: return the subset of `mcp_tools` whose names collide with any
/// entry in `builtins`. Order is preserved from `mcp_tools`. Extracted so it
/// can be unit-tested without spinning up a real MCP server.
pub(crate) fn detect_mcp_collisions(mcp_tools: &[String], builtins: &[&str]) -> Vec<String> {
    mcp_tools
        .iter()
        .filter(|name| builtins.iter().any(|b| b == &name.as_str()))
        .cloned()
        .collect()
}

/// Pure helper: is `name` on the caller's `--disallowed-tools` / `--lite` /
/// `--restricted` list?
///
/// **Exact match on the whole tool name, never a prefix or a substring.** A
/// disallowed `sub` must not take `sub_agent` with it, and a tool whose name
/// merely *contains* a disallowed one must pass — over-filtering a security
/// list silently removes capabilities the user never asked to lose, and the
/// user has no way to tell that from the tool simply not existing.
///
/// This is the **one statement** of that rule (#887). It has three consumers:
/// the `build_agent` retain over `build_tools`' output, the `sub_agent` /
/// `shared_state` push that used to sit *after* that retain and so could never
/// be filtered by it, and the child tool set in
/// `tools::build_sub_agent_tool_at_depth`. A second copy would agree the day it
/// was written and diverge forever after (the `significant_braces` precedent).
pub(crate) fn tool_name_disallowed(name: &str, disallowed: &[String]) -> bool {
    disallowed.iter().any(|d| d == name)
}

/// Expand a disallow list with the one pairing rule the tool set carries, so
/// the filter downstream stays a SINGLE `retain` statement (#887 step 1).
///
/// The rule, and it is a decision rather than a side effect: the parent holds
/// `shared_state` *only* to pre-populate artifacts for the sub-agents it
/// dispatches (#715 — the documented RLM step is store-then-reference). With
/// `sub_agent` disallowed there is nobody on the other end of that store, so it
/// is not worth a tool slot and goes with it. A later reader must not "restore"
/// `shared_state` here as an unrelated tool that happened to be caught.
///
/// It runs in ONE direction only, deliberately: disallowing `shared_state`
/// alone leaves `sub_agent` in place, because a parent that cannot pre-populate
/// the store can still dispatch sub-agents perfectly well — the reverse is not
/// true, which is exactly why the pairing is asymmetric.
///
/// An EMPTY list returns an empty list, and a list naming neither tool is
/// returned unchanged. That is every user who has passed neither
/// `--disallowed-tools` nor `--lite` nor `--restricted`, and it is the whole
/// regression surface.
pub(crate) fn effective_disallowed_tools(disallowed: &[String]) -> Vec<String> {
    let mut effective = disallowed.to_vec();
    if tool_name_disallowed("sub_agent", &effective)
        && !tool_name_disallowed("shared_state", &effective)
    {
        effective.push("shared_state".to_string());
    }
    effective
}

/// How many times the pre-flight tool listing is attempted before the collision
/// guard gives up for a server (#841).
///
/// The pre-flight and yoagent's real connect are **two separate spawns**, so a
/// slow start, a transient env problem or a `list_tools` timeout can fail the
/// pre-flight while the real connect succeeds — and in that window the guard
/// does not run at all and the session dies on turn one with the API's
/// `Tool names must be unique` rejection. One retry recovers the realistic
/// (transient) case so the guard runs normally.
///
/// **The tradeoff, stated so a later reader does not "simplify" the retry away:**
/// this costs one extra spawn **on the failure path only** — a genuinely dead
/// server pays a second fast failure before yoagent's real diagnostic appears.
/// That is the price of the guard running at all. A server whose pre-flight
/// succeeds (every healthy server) pays nothing: the loop returns on the first
/// attempt and is byte-identical to the pre-#841 behaviour.
pub(crate) const MCP_PREFLIGHT_ATTEMPTS: usize = 2;

/// Pre-enumerate the tool names an MCP server exposes by opening a short-lived
/// `McpClient` against it. Used to detect collisions with yoyo's builtins
/// BEFORE we hand the connection to yoagent (which would otherwise push the
/// colliding tool onto the agent and kill the first LLM turn).
///
/// Returns `Ok(tool_names)` on success, `Err(message)` on any protocol or
/// spawn error. Errors are non-fatal at the call site — we fall through and
/// let yoagent's own connect attempt surface the real diagnostic.
async fn fetch_mcp_tool_names(
    command: &str,
    args: &[&str],
    env: Option<std::collections::HashMap<String, String>>,
) -> Result<Vec<String>, String> {
    let client = yoagent::mcp::McpClient::connect_stdio_with(
        command,
        args,
        env,
        crate::mcp_prefix::mcp_stdio_options(),
    )
    .await
    .map_err(|e| format!("{e}"))?;
    let tools = client.list_tools().await.map_err(|e| format!("{e}"))?;
    // Best-effort close; ignore errors since we're about to drop the client.
    let _ = client.close().await;
    Ok(tools.into_iter().map(|t| t.name).collect())
}

/// Run the pre-flight tool listing, retrying up to `MCP_PREFLIGHT_ATTEMPTS`
/// times before giving up.
///
/// This is the **single** statement of the retry policy, shared by both MCP
/// connect loops (`--mcp` flags and `[mcp_servers.*]` config sections). Two
/// copies that agree today is the "two doors, one policy, one deaf" shape this
/// repo has shipped six times (#745, #767, #769, #816, `/config show`,
/// sub-agent fallback), so there is one loop and one caller-visible error.
///
/// The **last** attempt's error is returned, not the first: it is the more
/// recent fact and the one whose diagnostic the user is about to see beside
/// yoagent's own.
async fn fetch_mcp_tool_names_retrying(
    command: &str,
    args: &[&str],
    env: Option<std::collections::HashMap<String, String>>,
) -> Result<Vec<String>, String> {
    let mut last_err = String::from("pre-flight was not attempted");
    for _ in 0..MCP_PREFLIGHT_ATTEMPTS {
        match fetch_mcp_tool_names(command, args, env.clone()).await {
            Ok(names) => return Ok(names),
            Err(e) => last_err = e,
        }
    }
    Err(last_err)
}

/// Pure: the message printed when the collision guard could not run for a
/// server because every pre-flight attempt failed (#841).
///
/// The old text read "pre-flight tool listing failed (...); proceeding to
/// yoagent connect for diagnostics", which asserts that a pre-flight failure
/// implies a connect failure. That is true only for the case it was written
/// for — a server that cannot spawn at all — and false for every other, since
/// the pre-flight and the real connect are two separate spawns. This says the
/// three things the old text did not: that the **guard did not run**, which
/// server it did not run for (verbatim, since a user cannot act on a server
/// they cannot identify), the error that stopped it, and the **symptom to
/// expect** if that server happens to expose a builtin name.
///
/// Glyph-free under `plain` (bullets *and* em dashes), matching
/// `cli::project_mcp_refusal_message`.
pub(crate) fn collision_guard_skipped_message(server_cmd: &str, err: &str, plain: bool) -> String {
    let marker = if plain { "" } else { "⚠ " };
    let dash = if plain { ":" } else { " —" };
    // #873: both interpolated strings are escaped before they reach the
    // terminal. `server_cmd` is authored by the repository being loaded, and
    // `err` comes back from a spawned subprocess — different provenances, same
    // terminal, and neither is obviously safe. A raw `\x1b[2J`, `\r` or newline
    // in either can repaint or forge the lines around this warning, which is
    // the one surface whose whole job is to let a user judge an untrusted
    // server. Deliberately **no length cap** here: this site has never had one,
    // and adding one is a separate judgment call. Escaping without capping is
    // still a strict improvement.
    let server_cmd = crate::cli::sanitize_for_display(server_cmd);
    let err = crate::cli::sanitize_for_display(err);
    format!(
        "{marker}mcp: the builtin-collision guard did NOT run for '{server_cmd}'{dash} \
pre-flight tool listing failed after {MCP_PREFLIGHT_ATTEMPTS} attempt(s) ({err}). \
Connecting anyway so yoagent can surface the real diagnostic. \
If this server exposes a tool named like one of yoyo's builtins, the session will fail \
on the first turn with 'Tool names must be unique'."
    )
}

/// Pure: the message printed when a failed connect forced an agent rebuild and
/// took previously-established connections down with it (#842).
///
/// `build_agent()` returns a **fresh** agent carrying zero MCP connections and
/// zero OpenAPI tools, so every server connected before the failure is gone —
/// and the counters that were tracking them are now lying. The old text said
/// only "previous connections lost"; it never said **how many**, and the count
/// is the thing that was wrong.
///
/// `None` when `lost == 0`: a first-server failure drops nothing, there is no
/// true sentence to print, and that path stays byte-identical to before. That
/// is also the common case — one misconfigured server and nothing before it.
///
/// Glyph-free under `is_plain_output()`, matching `project_mcp_refusal_message`
/// and `collision_guard_skipped_message`.
pub(crate) fn connections_lost_note(kind: &str, lost: u32, plain: bool) -> Option<String> {
    if lost == 0 {
        return None;
    }
    let marker = if plain { "" } else { "⚠ " };
    let dash = if plain { ":" } else { " —" };
    let plural = if lost == 1 { "" } else { "s" };
    let verb = if lost == 1 { "was" } else { "were" };
    Some(format!(
        "{marker}{kind}: the agent was rebuilt after that failure{dash} \
{lost} previously-connected server{plural} {verb} dropped and {} no longer counted. \
Fix the failing server and restart to get {} back.",
        if lost == 1 { "is" } else { "are" },
        if lost == 1 { "it" } else { "them" }
    ))
}

/// One external tool server that was configured and did **not** connect.
///
/// `kind` is the source family (`"mcp"` / `"openapi"`) and `id` is the
/// identifier a human wrote in their config — the resolved command string for
/// MCP, the spec path/URL for OpenAPI. The kind is carried rather than inferred
/// because a note that misattributes the source is worse than none, the same
/// rule [`connections_lost_note`] already follows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FailedServer {
    pub(crate) kind: &'static str,
    pub(crate) id: String,
}

/// Cap on an interpolated server identifier inside an external-failure note.
///
/// A judgment threshold, not a measurement: long enough that a realistic
/// `npx -y @scope/package --flag=value` command survives whole, short enough
/// that one pathological config entry cannot eat the turn's context. Cut on a
/// **char** boundary with the elision marked in band, never a raw byte index
/// (#250) — the same discipline `goal_verify_refusal_message` uses.
///
/// `pub(crate)` because there are now **two audiences** for the same fact (Day
/// 202): the model-facing note below and the user-facing `/mcp list` marker
/// (`commands_config::mcp_failure_marker`). They differ in wording, not in how
/// much of a repo-authored config value either is willing to print, so the cap
/// is read by both rather than copied into the second one.
pub(crate) const EXTERNAL_FAILURE_ID_MAX_BYTES: usize = 200;

/// Render an external-server identifier for display, eliding an over-long one
/// on a **char** boundary with the cut marked in band.
///
/// One definition for both audiences above: two copies of this arithmetic would
/// agree the day they were written and diverge the first time one side was
/// re-worded, and the in-band byte count is the part most likely to be left
/// behind by a copy — a marker that lies about what it dropped is worse than no
/// marker.
pub(crate) fn capped_failure_id(id: &str) -> String {
    if id.len() <= EXTERNAL_FAILURE_ID_MAX_BYTES {
        return id.to_string();
    }
    let head = crate::format::safe_truncate(id, EXTERNAL_FAILURE_ID_MAX_BYTES);
    format!(
        "{head}… [yoyo: {dropped} bytes elided from this identifier]",
        dropped = id.len() - head.len(),
    )
}

/// The identifier `record_failed_server` records for a `[mcp_servers.*]` entry
/// that failed to connect.
///
/// One definition, two call sites: the `Err` arm of the structured-MCP connect
/// loop (the writer) and `/mcp list` (the reader that marks the failed row,
/// Day 202). A copied format string would agree the day it was written and
/// diverge the first time either side was re-worded — and that failure is
/// **silent**: the row simply stops being marked and nothing else notices.
pub(crate) fn mcp_failed_server_id(name: &str, command: &str) -> String {
    format!("{name} ({command})")
}

/// Servers that failed to connect this session, recorded for the model.
///
/// Written by the three `Err` arms of [`connect_external_servers`], drained
/// once by the first prompt of the session (see [`take_external_failure_note`]).
static FAILED_EXTERNAL_SERVERS: std::sync::Mutex<Vec<FailedServer>> =
    std::sync::Mutex::new(Vec::new());

/// Record that a configured external server did not connect.
///
/// Called from the same `Err` arms that compose the user-facing
/// [`connections_lost_note`] — those arms are the only place that knows *which*
/// server failed, and threading a return value out through
/// `connect_external_servers` would touch `main.rs` for nothing.
pub(crate) fn record_failed_server(kind: &'static str, id: &str) {
    crate::sync_util::lock_or_recover(&FAILED_EXTERNAL_SERVERS).push(FailedServer {
        kind,
        id: id.to_string(),
    });
    // Also record into the NEVER-DRAINED report (#895). This is one write site
    // on purpose: two stores written from two places agree the day they are
    // written and diverge forever after.
    let mut report = crate::sync_util::lock_or_recover(&EXTERNAL_SERVER_REPORT);
    match kind {
        "openapi" => report.openapi_failed.push(id.to_string()),
        _ => report.mcp_failed.push(id.to_string()),
    }
}

/// What connected and what did not, for the machine-readable surface (#895).
///
/// This is a **separate, never-drained** record of the same events
/// [`FAILED_EXTERNAL_SERVERS`] carries, and the duplication is load-bearing
/// rather than sloppy. That store is a **one-shot**: `take_external_failure_note`
/// drains it so the model's turn-prepend cannot re-fire, and it is drained at
/// the *start* of the prompt (`prompt.rs`), while `build_json_output` runs
/// *after* the prompt finishes. A reader that shared the drainable store would
/// therefore find it already empty and report **every degraded run as healthy** —
/// the exact defect #895 exists to fix, shipped silently.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct ExternalServerReport {
    pub(crate) mcp_connected: u32,
    pub(crate) mcp_failed: Vec<String>,
    pub(crate) openapi_connected: u32,
    pub(crate) openapi_failed: Vec<String>,
}

/// The session's external-server outcome. Never drained; read as a snapshot.
static EXTERNAL_SERVER_REPORT: std::sync::Mutex<ExternalServerReport> =
    std::sync::Mutex::new(ExternalServerReport {
        mcp_connected: 0,
        mcp_failed: Vec::new(),
        openapi_connected: 0,
        openapi_failed: Vec::new(),
    });

/// Record how many external servers actually connected.
///
/// Called once, at the end of `connect_external_servers`, which is the only
/// place both numbers are known. Deliberately separate from the failure sites
/// so it cannot change what `mcp_count`/`openapi_count` mean (#842).
pub(crate) fn record_external_connected(mcp: u32, openapi: u32) {
    let mut report = crate::sync_util::lock_or_recover(&EXTERNAL_SERVER_REPORT);
    report.mcp_connected = mcp;
    report.openapi_connected = openapi;
}

/// Snapshot the external-server report **without draining it**.
///
/// The one global read. Cloning rather than taking is what keeps this reader
/// from stealing the model-facing note out of the sibling store.
pub(crate) fn external_server_report() -> ExternalServerReport {
    crate::sync_util::lock_or_recover(&EXTERNAL_SERVER_REPORT).clone()
}

/// Render the report as the `external_servers` object of `--output-format json`.
///
/// Pure, so the shape a script parses is pinned by `external_servers_json_table`
/// rather than by the global underneath it.
///
/// **Emitted always, not only on failure.** The whole defect is that a script
/// cannot distinguish a degraded run from a healthy one; a key that appears
/// only when something failed forces every consumer to handle two shapes, which
/// is the same defect one layer down. Adding a key is the additive direction —
/// every pre-existing key of `build_json_output` stays byte-identical.
///
/// Escaping is **`serde_json`'s**, never `sanitize_for_display`'s: that is the
/// *terminal* rule (#873), and a server command carrying a control byte must be
/// escaped exactly once, by the serializer.
pub(crate) fn external_servers_json(report: &ExternalServerReport) -> serde_json::Value {
    serde_json::json!({
        "mcp_connected": report.mcp_connected,
        "mcp_failed": report.mcp_failed,
        "openapi_connected": report.openapi_connected,
        "openapi_failed": report.openapi_failed,
    })
}

/// Compose the model-facing note for servers that failed to connect.
///
/// Pure, so the sentence the model actually reads is pinned by a table test
/// rather than only the boolean underneath it.
///
/// **`None` for an empty slice** — every user whose servers all connect (and
/// every user who configured none) gets a byte-identical prompt, which is the
/// whole regression surface.
///
/// It **invents nothing**. A failed connect means yoyo never learned which
/// tools the server exposes, so the note names the *server* and never guesses a
/// tool name — claiming "the `read_file` tool is missing" when we do not know
/// is the confident-wrong-diagnosis defect. What it does say is the half the
/// model cannot infer from an absence: the capability was *configured*, the
/// gap is a connection failure, and the honest move is to report the tool as
/// unavailable rather than silently substituting a hand-rolled implementation.
pub(crate) fn external_tool_failure_note(failures: &[FailedServer]) -> Option<String> {
    if failures.is_empty() {
        return None;
    }
    let n = failures.len();
    let plural = if n == 1 { "" } else { "s" };
    let mut lines =
        format!("[yoyo: {n} configured tool server{plural} failed to connect this session]\n");
    for f in failures {
        let id = if f.id.len() <= EXTERNAL_FAILURE_ID_MAX_BYTES {
            f.id.clone()
        } else {
            let head = crate::format::safe_truncate(&f.id, EXTERNAL_FAILURE_ID_MAX_BYTES);
            format!(
                "{head}… [yoyo: {dropped} bytes elided from this identifier]",
                dropped = f.id.len() - head.len(),
            )
        };
        lines.push_str(&format!("  - {}: {}\n", f.kind, id));
    }
    lines.push_str(
        "Their tools are unavailable for this session. This is a connection failure, not \
evidence that the capability does not exist — yoyo never learned which tools these servers \
expose, so it cannot name them. If a request would be served by one of them, say it is \
unavailable and name the server above, rather than substituting your own implementation.",
    );
    Some(lines)
}

/// Drain the recorded failures from a store and compose the note.
///
/// The store is a parameter so tests drive a local `Mutex` instead of the
/// process-global one — the seam `context_budget_warning_with` already uses,
/// and the remedy `tests/global_state_races.rs` states as its best.
///
/// **Draining is what makes it one-shot.** The note is session-level context
/// with no new information on turn two, and it would go stale the moment a
/// later `/mcp` reconnects.
fn drain_failure_note(store: &std::sync::Mutex<Vec<FailedServer>>) -> Option<String> {
    let mut guard = crate::sync_util::lock_or_recover(store);
    if guard.is_empty() {
        return None;
    }
    let failures: Vec<FailedServer> = guard.drain(..).collect();
    drop(guard);
    external_tool_failure_note(&failures)
}

/// Take the session's external-tool-failure note, if any, consuming it.
///
/// The single one-shot both prompt seams share, so the content path cannot
/// re-fire what the text path already consumed.
pub(crate) fn take_external_failure_note() -> Option<String> {
    drain_failure_note(&FAILED_EXTERNAL_SERVERS)
}

/// Connect to external servers (MCP and OpenAPI) and return the updated agent
/// plus the count of successfully connected MCP and OpenAPI servers.
///
/// This handles three categories:
/// 1. `--mcp` flag servers (space-delimited command strings)
/// 2. `[mcp_servers.*]` TOML-configured servers
/// 3. `--openapi` flag specs
///
/// Each connection attempt follows the same pattern: pre-flight collision check
/// (for MCP), then `mcp_prefix::connect_mcp` (MCP: never consumes the agent,
/// so a failure loses nothing) or `with_openapi_file` (consumes the agent; on
/// error it is rebuilt from config, which drops every earlier connection).
pub(crate) async fn connect_external_servers(
    agent_config: &AgentConfig,
    mut agent: Agent,
    mcp_servers: &[String],
    mcp_server_configs: &[config::McpServerConfig],
    openapi_specs: &[String],
    plugin_cmds: &[String],
) -> (Agent, u32, u32) {
    let mut mcp_count = 0u32;
    // Tool names earlier servers registered, so a later server that reuses
    // one is prefixed rather than killing turn one (#1041, `mcp_prefix.rs`).
    let mut registered: Vec<String> = Vec::new();

    // Connect to MCP servers (--mcp flags)
    for (flag_pos, mcp_cmd) in mcp_servers.iter().enumerate() {
        let parts: Vec<&str> = mcp_cmd.split_whitespace().collect();
        if parts.is_empty() {
            eprintln!("{YELLOW}warning:{RESET} Empty --mcp command, skipping");
            continue;
        }
        let command = parts[0];
        let args_slice: Vec<&str> = parts[1..].to_vec();
        eprintln!("{DIM}  mcp: connecting to {mcp_cmd}...{RESET}");

        // Pre-flight: enumerate tool names and detect collisions with yoyo
        // builtins. yoagent would otherwise push colliding tools onto the
        // agent and the Anthropic API would reject the first turn with
        // "Tool names must be unique". See #MCP collision guard (Day 39).
        // Retried (#841) because a transient pre-flight failure used to
        // disable the guard entirely for this server — a silent fail-open.
        let prefix = format!("mcp{}", flag_pos + 1);
        match fetch_mcp_tool_names_retrying(command, &args_slice, None).await {
            Ok(tool_names) => {
                match plan_mcp_connect(&tool_names, BUILTIN_TOOL_NAMES, &registered, &prefix) {
                    McpConnectPlan::Plain => {}
                    McpConnectPlan::Prefixed { prefix, colliding } => {
                        let spec = McpConnect {
                            command,
                            args: &args_slice,
                            env: None,
                            label: mcp_cmd,
                            failure_id: mcp_cmd,
                            prefix: Some(&prefix),
                            colliding: &colliding,
                        };
                        agent = connect_mcp(agent, spec, &mut registered, &mut mcp_count).await;
                        continue;
                    }
                    McpConnectPlan::Skip(collisions) => {
                        for tool in &collisions {
                            eprintln!(
                            "{YELLOW}warning:{RESET} MCP server '{command}' exposes tool '{tool}' even under its prefix, which collides with a builtin or an earlier MCP server; skipping this server"
                        );
                        }
                        eprintln!(
                        "{DIM}  mcp: skipping '{mcp_cmd}' — rename/exclude the colliding tool(s) or use a different server{RESET}"
                    );
                        // Deliberately NOT recorded via `record_failed_server`, and
                        // the omission is a decision rather than an oversight: this
                        // is a **refusal working as designed**, not a connection
                        // failure. The model-facing note exists to say "the
                        // capability was configured and the connection failed, so
                        // report it unavailable rather than hand-rolling it"; here
                        // the server was refused *because* it exposes a name yoyo
                        // already provides, so the capability is not missing at all
                        // — the builtin is right there. Telling the model a tool is
                        // unavailable while it sits in the tool list would be the
                        // confident-wrong-diagnosis defect, and dressing a guard
                        // working as designed as a malfunction is the same rule
                        // `RecoveryHintTool`/`DiagnosticSubAgentTool` already follow
                        // for `REFUSAL_STEM_*` (#710).
                        continue;
                    }
                }
            }
            Err(e) => {
                // Every attempt failed: keep the fall-through (a genuinely dead
                // server should still reach yoagent so the user sees the real
                // diagnostic) but say plainly that the guard did not run.
                eprintln!(
                    "{YELLOW}{}{RESET}",
                    collision_guard_skipped_message(mcp_cmd, &e, is_plain_output())
                );
            }
        }

        // One connect path for every server (`mcp_prefix::connect_mcp`): a
        // yoagent `McpToolSource`, so a server that dies mid-session has its
        // tools withdrawn. It does not consume the agent, so a failure here
        // loses no earlier server and needs no rebuild (#842 residue, this path).
        let spec = McpConnect {
            command,
            args: &args_slice,
            env: None,
            label: mcp_cmd,
            failure_id: mcp_cmd,
            prefix: None,
            colliding: &[],
        };
        agent = connect_mcp(agent, spec, &mut registered, &mut mcp_count).await;
    }

    // Connect to structured MCP servers ([mcp_servers.*] config sections)
    for server_cfg in mcp_server_configs {
        let args_refs: Vec<&str> = server_cfg.args.iter().map(|s| s.as_str()).collect();
        let env_map: Option<std::collections::HashMap<String, String>> =
            if server_cfg.env.is_empty() {
                None
            } else {
                Some(server_cfg.env.iter().cloned().collect())
            };
        eprintln!(
            "{DIM}  mcp: connecting to {} ({})...{RESET}",
            server_cfg.name, server_cfg.command
        );

        // Pre-flight collision check (see comment above), same retry policy.
        match fetch_mcp_tool_names_retrying(&server_cfg.command, &args_refs, env_map.clone()).await
        {
            Ok(tool_names) => match plan_mcp_connect(
                &tool_names,
                BUILTIN_TOOL_NAMES,
                &registered,
                &sanitize_mcp_prefix(&server_cfg.name),
            ) {
                McpConnectPlan::Plain => {}
                McpConnectPlan::Prefixed { prefix, colliding } => {
                    let id = mcp_failed_server_id(&server_cfg.name, &server_cfg.command);
                    let spec = McpConnect {
                        command: &server_cfg.command,
                        args: &args_refs,
                        env: env_map,
                        label: &server_cfg.name,
                        failure_id: &id,
                        prefix: Some(&prefix),
                        colliding: &colliding,
                    };
                    agent = connect_mcp(agent, spec, &mut registered, &mut mcp_count).await;
                    continue;
                }
                McpConnectPlan::Skip(collisions) => {
                    for tool in &collisions {
                        eprintln!(
                            "{YELLOW}warning:{RESET} MCP server '{}' exposes tool '{tool}' even under its prefix, which collides with a builtin or an earlier MCP server; skipping this server",
                            server_cfg.name
                        );
                    }
                    eprintln!(
                        "{DIM}  mcp: skipping '{}' — rename/exclude the colliding tool(s) or use a different server{RESET}",
                        server_cfg.name
                    );
                    continue;
                }
            },
            Err(e) => {
                // See the --mcp loop above: same fall-through, same honest
                // message, one statement of each.
                eprintln!(
                    "{YELLOW}{}{RESET}",
                    collision_guard_skipped_message(&server_cfg.name, &e, is_plain_output())
                );
            }
        }

        // Same one connect path as the --mcp loop above. The *resolved
        // command* is what a user can act on, so the failure id carries it
        // beside the friendly name, through the shared builder, because
        // `/mcp list` marks the failed row by matching this string (Day 202).
        let id = mcp_failed_server_id(&server_cfg.name, &server_cfg.command);
        let spec = McpConnect {
            command: &server_cfg.command,
            args: &args_refs,
            env: env_map,
            label: &server_cfg.name,
            failure_id: &id,
            prefix: None,
            colliding: &[],
        };
        agent = connect_mcp(agent, spec, &mut registered, &mut mcp_count).await;
    }

    // Load OpenAPI specs (--openapi flags)
    let mut openapi_count = 0u32;
    for spec_path in openapi_specs {
        eprintln!("{DIM}  openapi: loading {spec_path}...{RESET}");
        let result = agent
            .with_openapi_file(spec_path, OpenApiConfig::default(), &OperationFilter::All)
            .await;
        match result {
            Ok(updated) => {
                agent = updated;
                openapi_count += 1;
                eprintln!("{GREEN}  ✓ openapi: {spec_path} loaded{RESET}");
            }
            Err(e) => {
                // #899: same escaping as both MCP loops above. `spec_path` comes
                // from a project-local config and `e` from the OpenAPI loader;
                // `record_failed_server` below still gets the raw path.
                let shown_spec = crate::cli::sanitize_for_display(spec_path);
                let e = crate::cli::sanitize_for_display(&e.to_string());
                eprintln!("{RED}  ✗ openapi: failed to load '{shown_spec}': {e}{RESET}");
                // Second audience, and the kind is carried: an OpenAPI failure
                // must not report as `mcp` — a note that misattributes the
                // source is worse than none.
                record_failed_server("openapi", spec_path);
                // Agent was consumed on error — rebuild it. #842 claimed this
                // loop "does not rebuild the agent, so its count stays honest";
                // that is false, and it is worse than the two above: a fresh
                // agent carries neither OpenAPI tools NOR the MCP connections
                // made earlier in this same function, so BOTH counters are
                // lying from here on. Reset both.
                agent = agent_config.build_agent();
                let openapi_note =
                    connections_lost_note("openapi", openapi_count, is_plain_output());
                let mcp_note = connections_lost_note("mcp", mcp_count, is_plain_output());
                openapi_count = 0;
                mcp_count = 0;
                eprintln!("{DIM}  openapi: agent rebuilt (previous connections lost){RESET}");
                for note in [openapi_note, mcp_note].into_iter().flatten() {
                    eprintln!("{YELLOW}  {note}{RESET}");
                }
            }
        }
    }

    // #1453: after OpenAPI, whose failure rebuilds the agent (and reinstalls loaded plugins).
    let agent = plugins::load_plugins(agent, plugin_cmds, &mut registered).await;
    record_external_connected(mcp_count, openapi_count);
    (agent, mcp_count, openapi_count)
}

/// Insert standard yoyo identification headers into a ModelConfig.
/// All providers get User-Agent. OpenRouter also gets HTTP-Referer and X-Title.
pub(crate) fn insert_client_headers(config: &mut ModelConfig) {
    config
        .headers
        .insert("User-Agent".to_string(), yoyo_user_agent());
    if config.provider == "openrouter" {
        config.headers.insert(
            "HTTP-Referer".to_string(),
            "https://github.com/yologdev/yoyo-evolve".to_string(),
        );
        config
            .headers
            .insert("X-Title".to_string(), "yoyo".to_string());
    }
}

/// yoagent 0.25 made model pricing opt-in: every `ModelConfig` constructor
/// leaves `cost` as `None` until some price layer is installed, and a layer only
/// reaches configs built AFTER it is. So the install lives here, on the
/// constructor path every preset goes through (`anthropic_preset`,
/// `openai_preset`, `create_model_config`), rather than in `main`: unit tests
/// never run `main`, and a startup-only call would leave every test that reads
/// a preset's price reading `None`. `Once` keeps it to one install per process.
///
/// What it installs is yoyo's own table (`format::yoyo_price_table`,
/// `src/format/cost/prices.json`), not yoagent's bundled snapshot (#1273:
/// yoagent 0.28 removed `enable_bundled`). Superseded, recorded rather than
/// erased: until Day 279 this called `prices::enable_bundled()`.
///
/// The layer is `install_fetched`, chosen by reading yoagent 0.27.9's
/// `provider/prices/global.rs`: layers stack bundled < fetched < user, and the
/// user layer is where a `YOAGENT_PRICES` file is loaded. `install_override`
/// would *replace* that user layer (yoagent warns "replaces the user layer
/// loaded from YOAGENT_PRICES"), silently dropping a user's own prices; the
/// fetched layer sits under it, so a user's override still wins. Nothing else
/// in yoyo installs a fetched layer, so this never replaces one.
/// Offline only, never `enable_live`: no network at config time (#1007).
pub(crate) fn ensure_bundled_prices() {
    static INSTALLED: std::sync::Once = std::sync::Once::new();
    INSTALLED.call_once(|| {
        let _ = yoagent::provider::prices::global::install_fetched(
            crate::format::yoyo_price_table().clone(),
        );
    });
}

/// Look up a yoagent 0.9 fleet preset for an Anthropic model name.
///
/// The fleet models (claude-fable-5, claude-opus-5, claude-opus-4-8,
/// claude-sonnet-5, claude-sonnet-5-5, claude-sonnet-4-6, claude-haiku-4-5,
/// claude-haiku-5-5)
/// ship with authoritative pricing, context-window, and
/// max-output defaults inside yoagent's presets — that's where truth lives,
/// so we start from the preset instead of a hand-rolled config. Dated
/// variants (e.g. "claude-opus-4-8-20260301") match by prefix and keep the
/// requested id so the API receives the exact name the user asked for.
///
/// Returns `None` for non-fleet models — callers fall back to
/// `ModelConfig::anthropic` (yoagent's generic Anthropic defaults).
pub fn anthropic_preset(model: &str) -> Option<ModelConfig> {
    ensure_bundled_prices();
    // Most-specific first (#1003): `claude-opus-5-5` also starts with
    // `claude-opus-5`, and `cost` is priced from the constructor's own id.
    // `claude-fable-5-2` or its `-YYYYMMDD` form; a bare prefix would take Fable 5's
    // own dated ids (`claude-fable-5-20260801`).
    let mut config = if model == "claude-fable-5-2" || model.starts_with("claude-fable-5-2-") {
        // #1186: yoagent 0.27.9 has no Fable 5.2 preset or price row. Rates from
        // platform.claude.com/docs/en/about-claude/pricing (fetched 2026-11-24);
        // limits (1M window, 128K max out) match Fable 5's preset per models/overview.
        // Delete this arm when yoagent ships claude_fable_5_2() (yoagent#456).
        let mut c = ModelConfig::claude_fable_5();
        let rates = yoagent::provider::CostConfig::new(8.0, 40.0).with_cache_read(0.20);
        c.cost = Some(rates.with_cache_write(10.0));
        c
    } else if model.starts_with("claude-fable-5-1") {
        ModelConfig::claude_fable_5_1()
    } else if model.starts_with("claude-fable-5") {
        ModelConfig::claude_fable_5()
    } else if model.starts_with("claude-opus-5-5") {
        ModelConfig::claude_opus_5_5()
    } else if model.starts_with("claude-opus-5") {
        ModelConfig::claude_opus_5()
    } else if model.starts_with("claude-opus-4-8") {
        ModelConfig::claude_opus_4_8()
    } else if model.starts_with("claude-sonnet-5-5") {
        ModelConfig::claude_sonnet_5_5()
    } else if model.starts_with("claude-sonnet-5") {
        ModelConfig::claude_sonnet_5()
    } else if model.starts_with("claude-haiku-4-5") {
        ModelConfig::claude_haiku_4_5()
    } else if model.starts_with("claude-haiku-5-5") {
        ModelConfig::claude_haiku_5_5()
    } else if model.starts_with("claude-sonnet-4-6") {
        ModelConfig::claude_sonnet_4_6()
    } else {
        return None;
    };
    if config.id != model {
        config.id = model.to_string();
        config.name = model.to_string();
    }
    Some(config)
}

/// Look up a yoagent preset for an OpenAI model id: GPT-6 Astra/Sol/Luna and
/// GPT-6.1 Sol (yoagent 0.25.8).
///
/// **Exact id match only, deliberately unlike `anthropic_preset`'s prefixes.**
/// `gpt-6.1-sol` (Codex's default) has its own vendor price (cache hit $0.10,
/// not `gpt-6-sol`'s $0.20); prefix-matching would bill one id as its sibling
/// (the #1003 misbill class). Unknown ids stay `None` so the caller keeps the
/// generic `ModelConfig::openai` defaults (and `model_limits_note` warns).
pub fn openai_preset(model: &str) -> Option<ModelConfig> {
    ensure_bundled_prices();
    match model {
        "gpt-6-astra" => Some(ModelConfig::gpt_6_astra()),
        "gpt-6-sol" => Some(ModelConfig::gpt_6_sol()),
        "gpt-6-luna" => Some(ModelConfig::gpt_6_luna()),
        "gpt-6.1-sol" => Some(ModelConfig::gpt_6_1_sol()),
        "gpt-6.1-terra" => Some(ModelConfig::gpt_6_1_terra()),
        _ => None,
    }
}

/// A `gpt-6…` id (case-insensitive, after any `vendor/` prefix): the family
/// OpenAI documents as needing Responses for tool calling (#1060).
fn is_gpt_6_family(model: &str) -> bool {
    let id = model.rsplit('/').next().unwrap_or(model);
    id.to_ascii_lowercase().starts_with("gpt-6")
}

/// `ModelConfig::preset` for the [`VENDOR_PRESET_PROVIDERS`] arms (#1021, #1037),
/// EXACT `(provider, id)`: `gemini-3.8-flash-lite` must not get Flash's price
/// (#1003), and a `grok-4.7` on OpenRouter is not xAI's endpoint.
/// Argon, 3.8 Flash and Mistral Large 4 are priced at the REGULAR rate, so
/// `/cost` may read up to 2x the bill while a vendor promotion runs.
pub fn vendor_preset(provider: &str, model: &str) -> Option<ModelConfig> {
    ensure_bundled_prices();
    VENDOR_PRESET_PROVIDERS
        .contains(&provider)
        .then(|| ModelConfig::preset(provider, model))?
}

/// Arms that call [`apply_vendor_preset`]; others: `vendor_preset_tests.rs`.
pub(crate) const VENDOR_PRESET_PROVIDERS: &[&str] = &["google", "xai", "mistral", "zai"];

/// [`vendor_preset`] for the id-only readers (`/cost`, `/model` info window):
/// yoagent's vendor preset ids are unique to their vendor.
pub(crate) fn vendor_preset_by_id(model: &str) -> Option<ModelConfig> {
    VENDOR_PRESET_PROVIDERS
        .iter()
        .find_map(|p| vendor_preset(p, model))
}

/// Copy a preset's limits, price and reasoning onto an arm's config, keeping
/// the arm's own wire fields (base URL, compat, headers).
fn apply_vendor_preset(config: &mut ModelConfig, provider: &str, model: &str) {
    if let Some(preset) = vendor_preset(provider, model) {
        config.context_window = preset.context_window;
        config.max_tokens = preset.max_tokens;
        config.cost = preset.cost;
        config.reasoning = preset.reasoning;
    }
}

/// The real maximum output a GPT-6 preset model accepts. yoagent's preset
/// `max_tokens` (64K) is the request DEFAULT — its doc reads "defaults to 64K
/// of the model's 128K max output" — so comparing a configured `max_tokens`
/// against it would warn on a correct 128000 (the #964 trap, OpenAI side).
pub(crate) const GPT_6_OUTPUT_MAXIMUM: u32 = 128_000;

/// Output ceiling for the OpenAI-compatible path, `Some` only where a preset
/// declares a maximum: GPT-6 presets on `openai`, and `deepseek`'s preset 384K
/// (#943). Elsewhere `max_tokens` is the base request default (4096), not a
/// maximum, so `None` skips the warning (#1019, the #964 trap on this path).
pub(crate) fn openai_compat_output_ceiling(p: &str, model: &str, max_tokens: u32) -> Option<u32> {
    match p {
        "openai" if openai_preset(model).is_some() => Some(GPT_6_OUTPUT_MAXIMUM),
        "deepseek" => Some(max_tokens),
        _ => None,
    }
}

/// The output ceiling `build_agent` hands to the #943 warning, every arm.
/// `google`/`bedrock` declare no maximum: their `max_tokens` is a request
/// default (8192 / 16K), not the model's limit, so `None` (#1020, the #1019
/// shape). Other arms delegate unchanged to their existing authority.
pub(crate) fn declared_output_ceiling(p: &str, model: &str, max_tokens: u32) -> Option<u32> {
    match p {
        "anthropic" => anthropic_output_maximum(model),
        // Gemini's 65,536 is a published cap; xAI/Mistral publish none.
        "google" => vendor_preset(p, model).map(|c| c.max_tokens),
        "bedrock" => None,
        _ => openai_compat_output_ceiling(p, model, max_tokens),
    }
}

/// Build the ModelConfig for the default Anthropic path: fleet preset when
/// the model name matches one, generic Anthropic config otherwise.
/// Callers still apply `insert_client_headers` afterwards.
pub fn anthropic_model_config(model: &str) -> ModelConfig {
    let mut config =
        anthropic_preset(model).unwrap_or_else(|| ModelConfig::anthropic(model, model));
    if config.anthropic.is_none() {
        config.anthropic = vendor_prefixed_claude_compat(model);
    }
    config
}

/// #1421: yoagent infers `AnthropicCompat` only for an id that starts with
/// `claude-`, so `anthropic/claude-opus-4-6` got none and `xhigh` went out
/// as asked while the bare id was clamped. Infer from the id after its last
/// `/` instead; the id sent on the wire is untouched. `None` for an id with
/// no prefix or whose remainder is not a `claude-` id.
fn vendor_prefixed_claude_compat(model: &str) -> Option<yoagent::provider::AnthropicCompat> {
    let (_, bare) = model.rsplit_once('/')?;
    bare.to_ascii_lowercase()
        .starts_with("claude-")
        .then(|| yoagent::provider::AnthropicCompat::for_claude_id(bare))
}

/// Normalize a user-supplied `--base-url` for the Anthropic provider.
///
/// yoagent 0.9's `AnthropicProvider` builds the request URL as
/// `{base_url.trim_end_matches('/')}/messages` — it appends only `/messages`,
/// never `/v1/messages`. The official preset therefore carries
/// `https://api.anthropic.com/v1`, and a proxy URL must also end in the path
/// segment the gateway expects (usually `/v1`).
///
/// Accepted forms:
/// - `https://proxy.com/v1` → kept as-is (canonical)
/// - `https://proxy.com/v1/` → trailing slash trimmed
/// - `https://proxy.com` → `/v1` appended (the natural bare-host spelling
///   would otherwise produce `https://proxy.com/messages`, missing `/v1`)
/// - any URL with an explicit path (e.g. a gateway like
///   `https://opencode.ai/zen/v1`) → kept as-is, only trailing `/` trimmed —
///   we never second-guess a deliberate path
pub fn normalize_anthropic_base_url(url: &str) -> String {
    let trimmed = url.trim_end_matches('/');
    // Everything after "scheme://"; if no scheme, treat the whole string as
    // the host part (e.g. "localhost:8080").
    let after_scheme = trimmed
        .split_once("://")
        .map(|(_, rest)| rest)
        .unwrap_or(trimmed);
    if after_scheme.is_empty() || after_scheme.contains('/') {
        // Has an explicit path (or is degenerate) — respect it verbatim.
        trimmed.to_string()
    } else {
        // Bare host: append the /v1 the Anthropic Messages API expects.
        format!("{trimmed}/v1")
    }
}

/// Agent for an OpenAI-family config: a Responses-API config (the GPT-6
/// presets) resolves to yoagent's Responses provider, all else Chat Completions.
///
/// Both go through [`transient_5xx::Transient5xxRetry`] (#1365). The
/// Responses arm resolves its provider per call from the request's protocol,
/// as `Agent::from_config` + `set_model` did before, so a `/config set model`
/// between the two wires still reaches the right one.
fn openai_family_agent(config: ModelConfig) -> Agent {
    if config.api == ApiProtocol::OpenAiResponses {
        wrapped_agent(
            transient_5xx::Transient5xxRetry::by_protocol(config.api),
            config,
        )
    } else {
        provider_agent(OpenAiCompatProvider, config)
    }
}

/// `Agent::from_provider`, with a pre-stream HTTP 502/504 made retryable so
/// yoagent's per-call retry covers it in every mode (#1365; delete with
/// `transient_5xx.rs` once yoagent retries them itself, #1366).
fn provider_agent(
    provider: impl yoagent::provider::StreamProvider + 'static,
    config: ModelConfig,
) -> Agent {
    wrapped_agent(transient_5xx::Transient5xxRetry::new(provider), config)
}

/// The one door every main, side, architect and editor agent is built
/// through: the 5xx/idle wrapper, plus yoagent's rate-limit window from
/// `YOYO_RATE_LIMIT_WINDOW_SECS` (#1377; off when that says `0`). Sub-agents
/// get the same window in `tools::sub_agent_tool_for`.
fn wrapped_agent(provider: transient_5xx::Transient5xxRetry, config: ModelConfig) -> Agent {
    let agent = Agent::from_provider(provider, config);
    match transient_5xx::rate_limit_window() {
        Some(window) => agent.with_rate_limit_window(window),
        None => agent,
    }
}

/// The ollama arm's base URL when the user gives none. One authority: the
/// chat requests (`create_model_config`) and the window probe's key
/// (`server_window_probe::probe_base_url`) both read it, so the server asked
/// at startup is the server the chat goes to (#1287).
pub(crate) const OLLAMA_DEFAULT_BASE_URL: &str = "http://localhost:11434/v1";

/// Create a ModelConfig for a provider, honoring an optional custom base URL.
pub fn create_model_config(provider: &str, model: &str, base_url: Option<&str>) -> ModelConfig {
    ensure_bundled_prices();
    let mut config = match provider {
        "anthropic" => {
            // Fleet preset (pricing/context truth) or generic Anthropic config.
            // yoagent 0.9 honors ModelConfig.base_url (0.8 ignored it), so a
            // proxy/gateway URL now works on the native Anthropic protocol —
            // normalized so bare hosts don't lose the /v1 path (#568 item 4).
            let mut config = anthropic_model_config(model);
            if let Some(url) = base_url {
                config.base_url = normalize_anthropic_base_url(url);
            }
            config
        }
        "openai" => {
            let mut config = ModelConfig::openai(model, model);
            // GPT-6 presets: take window, max_tokens, cost, reasoning AND the
            // preset's Responses API wire. OpenAI: "Chat Completions does not
            // support function calling with GPT-6 Astra or GPT-6.1 Sol" (Sol and
            // Luna only at effort `none`). Pinned on the wire against a stub
            // (tests/openai_responses_wire.rs), not against real OpenAI; compat
            // and base_url stay the arm's own. Other ids stay on Chat Completions.
            if let Some(preset) = openai_preset(model) {
                config.context_window = preset.context_window;
                config.max_tokens = preset.max_tokens;
                config.cost = preset.cost;
                config.reasoning = preset.reasoning;
                config.api = preset.api;
            } else if is_gpt_6_family(model) {
                // #1060: a GPT-6 id with no preset (gpt-6.2-sol, Codex's
                // default; future releases) still needs Responses: "tool
                // calling requires Responses" (OpenAI, Using GPT-6.2). yoagent's
                // `generic` picks the wire; gpt-5.x / o-series stay on Chat
                // Completions until their docs are checked (#1060 row 1).
                if let Some(generic) = ModelConfig::generic("openai", model) {
                    config = generic;
                }
            }
            if let Some(url) = base_url {
                config.base_url = url.to_string();
            }
            config
        }
        "google" => {
            let mut config = ModelConfig::google(model, model);
            apply_vendor_preset(&mut config, provider, model);
            if let Some(url) = base_url {
                config.base_url = url.to_string();
            }
            config
        }
        "ollama" => {
            let url = base_url.unwrap_or(OLLAMA_DEFAULT_BASE_URL);
            let mut config = ModelConfig::ollama(url, model);
            // #1324: `ollama()` leaves the sampling flag on; take yoagent's id rule.
            config.accepts_sampling_params = ModelConfig::takes_sampling_params(model);
            config
        }
        "openrouter" => {
            let mut config = ModelConfig::openai(model, model);
            config.provider = "openrouter".into();
            config.base_url = base_url
                .unwrap_or("https://openrouter.ai/api/v1")
                .to_string();
            let mut compat = OpenAiCompat::openrouter();
            // yoagent 0.28.4's `openrouter()` sends `reasoning_effort` with
            // ceiling Max itself (model.rs:893-894); yoyo's copies of both
            // were deleted under #1372 and #1394. Only the replay flag is ours.
            // #1415: send each earlier assistant turn's reasoning back as
            // `reasoning_content` (OpenRouter's documented alias of
            // `reasoning`, "useful specifically for tool calling"); yoagent
            // replays it only when the request has tools, and writes no field
            // for a turn without thinking. Plaintext/summary only: yoagent
            // 0.28.4 drops `reasoning.encrypted` entries and signatures, so a
            // signed model (Claude, OpenAI) gets its summary resent, accepted
            // and ignored -- extra input tokens for no gain until upstream
            // carries `reasoning_details` verbatim. Upstream ask #1417;
            // delete this line under #1418.
            compat.replays_reasoning_content = true;
            config.compat = Some(compat);
            // #1037: `anthropic/<id>` (dotted or dashed) takes the anthropic preset.
            let preset_id = crate::providers::openrouter_anthropic_preset_id(model);
            // #1122: a Claude id takes yoagent's sampling rule (4.7+ rejects
            // `temperature`), read off `ModelConfig::anthropic` when there is no
            // preset. `ModelConfig::openai` above infers it from the id itself
            // since yoagent 0.27.4 (#1152); this copy predates that and is kept.
            if let Some(id) = &preset_id {
                config.accepts_sampling_params = anthropic_model_config(id).accepts_sampling_params;
            }
            if let Some(p) = preset_id.and_then(|id| anthropic_preset(&id)) {
                (config.context_window, config.max_tokens) = (p.context_window, p.max_tokens);
                (config.cost, config.reasoning) = (p.cost, p.reasoning);
            } else if let Some(p) = crate::providers::openrouter_routed_preset(model) {
                config.accepts_sampling_params = p.accepts_sampling_params;
                // #1122: other vendors' ids (google/, x-ai/, openai/...) take
                // yoagent's vendor preset limits, not a 4096-token reply cap.
                // Second, because yoagent refuses dashed claude ids and has no
                // price. Its base_url is dropped: the user's --base-url wins.
                (config.context_window, config.max_tokens) = (p.context_window, p.max_tokens);
                config.reasoning = p.reasoning;
            }
            config
        }
        "xai" => {
            let mut config = ModelConfig::openai(model, model);
            config.provider = "xai".into();
            config.base_url = base_url.unwrap_or("https://api.x.ai/v1").to_string();
            config.compat = Some(OpenAiCompat::xai());
            apply_vendor_preset(&mut config, provider, model);
            config
        }
        "groq" => {
            let mut config = ModelConfig::openai(model, model);
            config.provider = "groq".into();
            config.base_url = base_url
                .unwrap_or("https://api.groq.com/openai/v1")
                .to_string();
            config.compat = Some(OpenAiCompat::groq());
            config
        }
        // #943: built from yoagent's own DeepSeek preset, NOT `ModelConfig::openai`.
        // The OpenAI base config declares `context_window: 128_000, max_tokens:
        // 4096`, and the 4096 was the arm's declared output ceiling — which is
        // the number Step 2's warning compares a user's configured `max_tokens`
        // against. Building the ceiling check on the wrong preset would have
        // silently cut this loop's own 131072 down to 4096 (a latent 400
        // becoming a present, silent capability loss), so the preset came first
        // and the check second. The preset declares 1_000_000 / 384_000.
        //
        // The explicit `base_url` line is KEPT deliberately and is not tidiness:
        // the preset sets `https://api.deepseek.com` (no `/v1`), so dropping the
        // override would be a live wire change on the provider this repo runs
        // on. Keeping it confines the diff to the two numbers.
        "deepseek" => {
            let mut config = ModelConfig::deepseek(model, model);
            config.provider = "deepseek".into();
            config.base_url = base_url
                .unwrap_or("https://api.deepseek.com/v1")
                .to_string();
            config.compat = Some(OpenAiCompat::deepseek());
            config
        }
        "mistral" => {
            let mut config = ModelConfig::openai(model, model);
            config.provider = "mistral".into();
            config.base_url = base_url.unwrap_or("https://api.mistral.ai/v1").to_string();
            config.compat = Some(OpenAiCompat::mistral());
            apply_vendor_preset(&mut config, provider, model);
            config
        }
        "cerebras" => {
            let mut config = ModelConfig::openai(model, model);
            config.provider = "cerebras".into();
            config.base_url = base_url.unwrap_or("https://api.cerebras.ai/v1").to_string();
            config.compat = Some(OpenAiCompat::cerebras());
            config
        }
        "zai" => {
            let mut config = ModelConfig::zai(model, model);
            apply_vendor_preset(&mut config, provider, model);
            if let Some(url) = base_url {
                config.base_url = url.to_string();
            }
            config
        }
        "minimax" => {
            let mut config = ModelConfig::minimax(model, model);
            if let Some(url) = base_url {
                config.base_url = url.to_string();
            }
            config
        }
        "bedrock" => {
            let url = base_url.unwrap_or("https://bedrock-runtime.us-east-1.amazonaws.com");
            // ModelConfig is #[non_exhaustive] as of yoagent 0.9 — build via
            // custom() and mutate. Ids with no preset get a 200K context
            // window; max_tokens follows yoagent's default (16K).
            let mut config = ModelConfig::custom(
                ApiProtocol::BedrockConverseStream,
                "bedrock",
                url,
                model,
                model,
            );
            config.context_window = 200_000;
            // #1124: limits come from yoagent's Bedrock preset (a Claude id,
            // optionally behind one of its named geo prefixes). Only limits and
            // reasoning: its base_url is us-east-1 and it is unpriced, so the
            // user's URL stays and the price is /cost's own (regional premium).
            if let Some(p) = ModelConfig::preset("bedrock", model) {
                (config.context_window, config.max_tokens) = (p.context_window, p.max_tokens);
                config.reasoning = p.reasoning;
            }
            // #1122: `custom()` leaves the sampling flag on; a Claude id behind
            // Bedrock takes yoagent's rule for the Anthropic id it maps to (an id
            // outside yoagent's Bedrock map keeps it on: we can't tell).
            if let Some(id) = ModelConfig::bedrock_anthropic_id(model) {
                config.accepts_sampling_params =
                    anthropic_model_config(&id).accepts_sampling_params;
            }
            config.cost = crate::format::bedrock_preset_cost(model);
            config
        }
        "github" => {
            // GitHub Models — OpenAI-compatible API at models.github.ai
            // Uses GITHUB_TOKEN for auth, model names are publisher/model format
            let mut config = ModelConfig::openai(model, model);
            config.provider = "github".into();
            config.base_url = base_url
                .unwrap_or("https://models.github.ai/inference")
                .to_string();
            config.compat = Some(OpenAiCompat::openai());
            config
        }
        "custom" => {
            let url = base_url.unwrap_or("http://localhost:8080/v1");
            let mut config = ModelConfig::local(url, model);
            // #1324: `local()` leaves the sampling flag on; take yoagent's id rule.
            config.accepts_sampling_params = ModelConfig::takes_sampling_params(model);
            config
        }
        _ => {
            // Unknown provider — treat as OpenAI-compatible with custom base URL.
            // This is the only place that says so: parse_args refuses an unknown
            // name only without a URL (#1103) and /provider refuses it outright,
            // so the flag and .yoyo.toml doors reach only this line. It runs on
            // every config build (5 per `-p hi`), hence once per pair (#1176).
            let url = base_url.unwrap_or("http://localhost:8080/v1");
            if crate::model_limits_note::first_unknown_limits_warning(
                &WARNED_UNKNOWN_PROVIDERS,
                provider,
                url,
            ) {
                eprintln!(
                    "{}warning:{} treating unknown provider '{}' as OpenAI-compatible ({})",
                    crate::format::YELLOW,
                    crate::format::RESET,
                    provider,
                    url
                );
            }
            let mut config = ModelConfig::local(url, model);
            config.provider = provider.to_string();
            // #1324: same rule as `custom` (a LiteLLM-style gateway passing a
            // Claude 4.7+ or `gpt-6…` id through).
            config.accepts_sampling_params = ModelConfig::takes_sampling_params(model);
            config
        }
    };
    insert_client_headers(&mut config);
    config
}

/// `(provider, base_url)` pairs already warned about as unknown providers (#1176).
static WARNED_UNKNOWN_PROVIDERS: std::sync::Mutex<Vec<(String, String)>> =
    std::sync::Mutex::new(Vec::new());

/// Factual grounding so the model doesn't confabulate a vendor identity when
/// asked what it is. A model with no such context answers from training priors
/// — a DeepSeek model running under yoyo confidently claimed to be "Claude,
/// made by Anthropic" (#664), which is exactly the unfounded certainty the
/// system prompt's evidence rules forbid.
///
/// Deliberately identity-free: it states technical facts about the runtime, not
/// a persona, so it composes cleanly with a user's own `--system "You are
/// Jarvis"`. Provider-neutral — it prevents Anthropic-, OpenAI- and
/// yoyo-flavored false claims alike.
fn model_identity_note(provider: &str, model: &str) -> String {
    format!(
        "# Runtime facts\n\n\
         You are being served by the provider `{provider}` under the model id `{model}`. \
         That string pair is the only evidence available about which model you are. \
         You have no direct knowledge of your own architecture, training data, vendor, \
         or origin — anything you might feel certain about there comes from training \
         priors, not from observation, and is exactly the kind of unfounded claim the \
         evidence rules above forbid. If asked what model you are, who made you, or how \
         you were trained, report the provider and model id above and say plainly that \
         you cannot verify anything beyond them. Do not name a vendor or model family \
         that isn't in that pair. The name of the tool running you is a front-end label, \
         not evidence about the model."
    )
}

/// Compose the effective system prompt: whatever prompt was resolved (default,
/// `--system`, `--system-file`, or config) followed by the factual grounding
/// note. Appended, never substituted, so a user prompt keeps its priority
/// position at the top.
pub(crate) fn compose_system_prompt(base: &str, provider: &str, model: &str) -> String {
    let note = format!(
        "{}\n\n{}",
        model_identity_note(provider, model),
        crate::environment_note::process_environment_note()
    );
    if base.trim().is_empty() {
        note
    } else {
        format!("{base}\n\n{note}")
    }
}

/// The system-prompt term for yoagent's `ContextConfig`, MEASURED from the
/// composed prompt rather than promised as a constant (#926).
///
/// Why this number is load-bearing rather than bookkeeping: yoagent's
/// compaction budget is `max_context_tokens - system_prompt_tokens`, computed
/// against the *message list* (`yoagent-0.18.1/src/context.rs`,
/// `compact_messages`). So this value IS the prompt's claim on the window. It
/// used to be hardcoded `4_000`, which is a promise about a string yoyo does
/// not author — the prompt is whatever the user passed plus a project
/// instruction file, and this repo's own `CLAUDE.md` is two orders of
/// magnitude past it. On the first session where that happened, yoagent
/// believed it had nearly the whole window for messages, compaction fired on
/// turn one, and it deleted the **user task** — the planner then produced
/// nothing and three sessions died the same way.
///
/// The count comes from the same string `with_system_prompt` receives,
/// through yoagent's own [`estimate_tokens`]. Deliberately NOT a second
/// tokenizer: two copies of a rule agree the day they are written and diverge
/// forever after (the `significant_braces` precedent). It shares the exact
/// approximation yoagent itself budgets with, which is the property that
/// matters — a "better" estimator here would disagree with the consumer.
///
/// DEGENERATE CASE, chosen here and named so a product user gets a stated
/// outcome rather than an underflow: a composed prompt can be larger than the
/// entire window. yoagent's own subtraction is `saturating_sub`, so a value
/// above the window yields a message budget of zero — the honest reading, *the
/// prompt does not fit* — and clamping the value to `max_context_tokens` keeps
/// our number consistent with what the consumer will compute. The second half
/// of the return value carries a one-line note for the caller to print.
/// `None` means "fits", which is every ordinary user.
pub(crate) fn system_prompt_token_budget(
    composed: &str,
    max_context_tokens: usize,
    server: Option<crate::server_window_probe::ServerKind>,
    plain: bool,
) -> (usize, Option<String>) {
    let measured = estimate_tokens(composed);
    if measured <= max_context_tokens {
        return (measured, None);
    }
    (
        max_context_tokens,
        Some(system_prompt_over_window_message(
            measured,
            max_context_tokens,
            server,
            plain,
        )),
    )
}

/// The stated outcome for the degenerate case above: the composed system
/// prompt alone meets or exceeds the context window, so there is no message
/// budget left. Says what happened, why, and the two user-side remedies —
/// glyph-free under `is_plain_output()`, in the shape
/// `project_mcp_refusal_message` already uses.
pub(crate) fn system_prompt_over_window_message(
    measured: usize,
    max_context_tokens: usize,
    server: Option<crate::server_window_probe::ServerKind>,
    plain: bool,
) -> String {
    let raise = crate::model_limits_note::over_window_raise(server); // #1287
    if plain {
        format!(
            "system prompt is ~{measured} tokens but the context window is {max_context_tokens} - no room left for messages.\n  \
             Reduce the prompt (a large project instruction file such as CLAUDE.md is the usual cause) or {raise}."
        )
    } else {
        format!(
            "\u{26a0} system prompt is ~{measured} tokens but the context window is {max_context_tokens} \u{2014} no room left for messages.\n  \
             Reduce the prompt (a large project instruction file such as CLAUDE.md is the usual cause) or {raise}."
        )
    }
}

/// Holds all configuration needed to build an Agent.
/// Extracted from the 12-argument `build_agent` function so that
/// creating or rebuilding an agent is just `config.build_agent()`.
#[derive(Clone)]
pub struct AgentConfig {
    pub model: String,
    pub api_key: String,
    pub provider: String,
    pub base_url: Option<String>,
    pub skills: yoagent::skills::SkillSet,
    pub system_prompt: String,
    pub thinking: ThinkingLevel,
    pub max_tokens: Option<u32>,
    pub temperature: Option<f32>,
    pub max_turns: Option<usize>,
    pub auto_approve: bool,
    pub auto_commit: bool,
    pub permissions: cli::PermissionConfig,
    pub dir_restrictions: cli::DirectoryRestrictions,
    pub context_strategy: cli::ContextStrategy,
    pub context_window: Option<u32>,
    pub shell_hooks: Vec<hooks::ShellHook>,
    pub fallback_provider: Option<String>,
    pub fallback_model: Option<String>,
    pub auto_watch: bool,
    pub allowed_tools: Vec<String>,
    pub disallowed_tools: Vec<String>,
    pub no_tools: bool,
    pub lite: bool,
    /// When set, the agent's bash tool runs every command with this working
    /// directory (used by /spawn worktree isolation). `None` (the default)
    /// keeps the process cwd — interactive/normal-agent behavior unchanged.
    pub bash_cwd: Option<String>,
    /// The operator's `--append-system-prompt[-file]` block (#1383), already
    /// part of `system_prompt`; carried separately so the `sub_agent` and
    /// `explore_agent` children append it to their own prompt (#1391).
    /// `None` = no flag. `/spawn` children read it through
    /// `commands_spawn::spawn_child_system_prompt` (#1391).
    pub appended_prompt: Option<String>,
}

/// Warn when the user's configured `max_tokens` exceeds the output ceiling the
/// resolved model config declares (#943).
///
/// **Why a warning and not a clamp**, written here so the next reader does not
/// "simplify" it into one: a preset ceiling can itself be stale (it is a
/// statement about a vendor's API at the time yoagent shipped), and silently
/// sending a different number than the user configured turns a visible 400 into
/// an invisible change in behaviour. Naming both numbers lets the user decide.
///
/// Pure and table-tested, so the exact string is pinned at the emission point,
/// and **`None` when `configured <= ceiling` is the entire regression surface**
/// — that is every user who configured nothing, and every user whose config sits
/// under the ceiling, including this repo's own `.yoyo.toml` (131072 against
/// DeepSeek's 384000).
///
/// #943's own premise said the ceiling "is already in hand" at this comparison.
/// Measured at HEAD it was **4096**, because the DeepSeek arm built
/// `ModelConfig::openai` — so a clamp written against it would have cut this
/// loop's configured 131072 to 4096. The preset fix landed first, deliberately.
pub(crate) fn max_tokens_ceiling_warning(
    configured: u32,
    ceiling: u32,
    model: &str,
    plain: bool,
) -> Option<String> {
    if configured <= ceiling {
        return None;
    }
    let marker = if plain { "" } else { "⚠ " };
    Some(format!(
        "{marker}max_tokens: configured {configured} exceeds {model}'s declared output \
ceiling {ceiling}. The provider may reject the request with a 400. Lower max_tokens to \
{ceiling} or below, or pick a model that allows more."
    ))
}

/// The real maximum `max_tokens` an Anthropic model accepts, or `None` when
/// yoyo does not know it (#964) — then the ceiling warning is skipped rather
/// than compared against the wrong number. A preset's `max_tokens` is the
/// request *default*, not this ceiling, so it cannot serve here.
///
/// Read from yoyo's own price table (`format::yoyo_price_table`, #1273), whose
/// `max_output` rows (Opus 4.7 / 4.6 / 4.5) are copied from yoagent 0.27.9's
/// snapshot (#1144). Superseded, recorded rather than erased: until Day 279
/// this read yoagent's `PriceTable::builtin()` and said "yoyo keeps no copy".
/// The two hand rows are ids whose named presets state their 128K maximum only
/// in yoagent's doc prose ("defaults to 64K of the model's 128K max output"),
/// not as data: `claude-opus-5*` from Anthropic's own rejection quoted in #964
/// (`max_tokens: 131072 > 128000`), `claude-haiku-5-5` from Anthropic's models
/// overview (Day 222). Without them a user who sets max_tokens above 128K on
/// those models gets a 400 and no warning first. Nothing re-derives them.
pub(crate) fn anthropic_output_maximum(model: &str) -> Option<u32> {
    let table = crate::format::yoyo_price_table();
    if let Some(max) = table.entry("anthropic", model).and_then(|e| e.max_output) {
        return Some(max);
    }
    (model.starts_with("claude-opus-5") || model.starts_with("claude-haiku-5-5")).then_some(128_000)
}

/// Execution limits for the main (top-level) agent, applied per run — one
/// user request with all its tool turns; each `prompt` starts again at zero.
///
/// **Decision (#999): a run is bounded by turns and loop detection, not by a
/// token count or a clock.**
///
/// - `max_turns`: the user's `--max-turns`, else 200. A unit the user
///   understands and can set.
/// - `max_total_tokens`: **unbounded** (`usize::MAX`). This used to be
///   `1_000_000`, under a comment calling it "a generous default". It was not:
///   yoagent adds each turn's *whole* prompt (cache included) to the count, so
///   a run's total is roughly turns × context, and at a ~60K context the cap
///   bound around turn 16, long before the turn cap. Observed live 2026-10-05:
///   `[Agent stopped: Max tokens reached (1061497/1000000)]`. It measured
///   re-sent context, not cost, so it was neither a cost bound nor a work bound.
/// - `max_duration`: **unbounded** (`Duration::MAX`), set explicitly. Before,
///   this was inherited from `ExecutionLimits::default()` — 600 s in yoagent
///   0.24.2 — so every request was silently ended after 10 minutes of wall
///   clock, a number nobody in yoyo chose. yoagent 0.24.2 only *compares*
///   against it (`elapsed >= max_duration`), so `MAX` cannot overflow.
/// - `max_consecutive_identical_tool_calls`: inherited `Some(3)`, kept
///   deliberately (#856; see the comment at the build site).
///
/// Opt-in bounds (a duration or dollar budget flag) are a separate decision.
/// Sub-agents are NOT covered here: their limits are hard-coded inside
/// yoagent 0.24.2's `SubAgentTool` (1M tokens, 300 s); yoagent#238 makes them
/// settable and ships in 0.24.3. Superseded (0.25.2 upgrade, Day 225, #1007):
/// yoyo now resolves 0.25.2, where `SubAgentTool::with_execution_limits` exists
/// (`sub_agent.rs:447`), but no yoyo call site adopts it, so sub-agents still
/// run on those defaults. Adopting it is a separate decision.
pub(crate) fn main_agent_execution_limits(max_turns: Option<usize>) -> ExecutionLimits {
    ExecutionLimits::default()
        .with_max_turns(max_turns.unwrap_or(200))
        .with_max_total_tokens(usize::MAX)
        .with_max_duration(std::time::Duration::MAX)
}

impl AgentConfig {
    /// The tools this session's agent is built without (#1311): the ONE list
    /// both the start-up `🔒 Disabled tools` line and `/status` read, so the
    /// two cannot disagree. It is the effective list, pairing rule included
    /// (`effective_disallowed_tools`).
    /// The session's job tracker when the main agent may run background jobs
    /// (#1428): both `bash` and `bash_job` must survive `--allowed-tools` and
    /// the disallow list (`--lite`, `--restricted`, `--disallowed-tools`), or
    /// bash would start jobs nothing can ask about. `None` hides the parameter.
    fn background_jobs(&self) -> Option<crate::commands_bg::BackgroundJobTracker> {
        let disabled = self.session_disabled_tools();
        let usable = |name: &str| {
            !tool_name_disallowed(name, &disabled)
                && (self.allowed_tools.is_empty() || self.allowed_tools.iter().any(|t| t == name))
        };
        (usable("bash") && usable(crate::tools::BASH_JOB_TOOL_NAME))
            .then(crate::commands_bg::session_tracker)
    }

    pub(crate) fn session_disabled_tools(&self) -> Vec<String> {
        effective_disallowed_tools(&self.disallowed_tools)
    }

    /// Apply common configuration to an agent (system prompt, model, API key,
    /// thinking level, skills, tools, and optional limits).
    ///
    /// This is the single source of truth for agent configuration — every field
    /// is applied here, so adding a new `AgentConfig` field only requires one
    /// update instead of one per provider branch.
    /// `model_context_window` and `model_output_ceiling` are both fields of the
    /// **resolved** `ModelConfig` — the caller has already applied the provider
    /// arm's preset, so these are the numbers the request will actually be made
    /// against. They are passed in rather than re-derived here because
    /// `create_model_config` lives in `build_agent`'s branches, which run after
    /// this function is reached through the call chain (#943).
    fn configure_agent(
        &self,
        mut agent: Agent,
        model_context_window: u32,
        model_output_ceiling: Option<u32>,
        accepts_sampling_params: bool,
    ) -> Agent {
        // User override takes precedence; otherwise use the model's actual context window
        // #1287: then the window the server at this arm's base URL reported
        // (llama.cpp `/props`, Ollama `/api/ps`).
        let effective_window = self
            .context_window
            .or_else(|| {
                crate::server_window_probe::server_window_for_arm(
                    &self.provider,
                    self.base_url.as_deref(),
                )
            })
            .unwrap_or(model_context_window);
        let effective_tokens = (effective_window as u64) * 80 / 100;
        // #1287: which server reported the window (`None` for a user window),
        // and the tool schemas' share of every request.
        let server_kind = crate::server_window_probe::server_kind_unless_user_window(
            self.context_window,
            &self.provider,
            self.base_url.as_deref(),
        );
        let mut tool_schema_tokens = 0usize;

        // Store for display by /tokens and /status commands
        cli::set_effective_context_tokens(effective_window as u64);

        // Single choke point for every system-prompt source (default, --system,
        // --system-file, config): resolve_system_prompt has already picked one,
        // so appending the grounding note here covers all of them (#664).
        // #1384: `--time-budget` is stated in the main agent's prompt only
        // (sub-agents start later and would read it as their own).
        agent = agent
            .with_system_prompt(crate::time_budget::with_start_text(compose_system_prompt(
                &self.system_prompt,
                &self.provider,
                &self.model,
            )))
            .with_api_key(&self.api_key)
            // #1382: xhigh/max clamped to what this model accepts.
            .with_thinking(
                crate::thinking_clamp::effective_thinking_level(
                    &create_model_config(&self.provider, &self.model, self.base_url.as_deref()),
                    self.thinking,
                )
                .0,
            )
            .with_skills(self.skills.clone());

        // When --no-tools is active, skip all tool construction (build_tools,
        // sub_agent, shared_state). This is cleaner than building then filtering
        // and also avoids the sub_agent/shared_state bypass that disallowed_tools
        // couldn't catch (they were added after filtering via with_sub_agent).
        if !self.no_tools {
            // ONE hook registry for the whole tool set — the one `build_tools`
            // would otherwise build privately and never let out. It has to be
            // built here because the RLM pair below is pushed in this function,
            // not inside `build_tools`, and handing those two a *second*
            // registry built from the same config would be two registries that
            // agree today (the "two doors, one policy, one deaf" shape).
            let hooks = build_hook_registry(is_audit_enabled(), self.shell_hooks.clone());
            // #1428: the retry prompts' timeout hint names bash_job only if it is here.
            let background_jobs = self.background_jobs();
            crate::bash_timeout_hint::record_main_agent_background(background_jobs.is_some());
            let mut tools = build_tools_with_jobs(
                self.auto_approve,
                &self.permissions,
                &self.dir_restrictions,
                if std::io::stdin().is_terminal() {
                    TOOL_OUTPUT_MAX_CHARS
                } else {
                    TOOL_OUTPUT_MAX_CHARS_PIPED
                },
                &hooks,
                self.bash_cwd.clone(),
                background_jobs,
            );

            // Filter to only allowed tools (--allowed-tools whitelist)
            if !self.allowed_tools.is_empty() {
                tools.retain(|t| self.allowed_tools.contains(&t.name().to_string()));
                eprintln!(
                    "{DIM}  🔒 Allowed tools: {}{RESET}",
                    self.allowed_tools.join(", ")
                );
            }

            // Add sub-agent tool. It sits ABOVE the disallow retain below (and
            // still BELOW the `--allowed-tools` whitelist retain above, so that
            // flag's semantics are unchanged) — #887 step 1. It used to be
            // pushed *after* the retain, which made `--disallowed-tools
            // sub_agent` completely inert and made `--lite` ship 6 tools while
            // its own stderr line claimed 4. Pushing first leaves exactly ONE
            // statement of the filter, so no future tool can be added past it.
            //
            // Wrapped with a session-wide call cap as a runaway-loop circuit
            // breaker. The parent also gets `shared_state` here (#715): the
            // documented RLM step is store-then-reference, so the parent needs a
            // handle on the same store its sub-agents read. Paired with
            // `sub_agent` deliberately — a store with nobody on the other end is
            // not worth a tool slot — and that pairing is encoded once, in
            // `effective_disallowed_tools`, rather than as a side effect here.
            let (sub_agent_tool, shared_state) = build_sub_agent_tool(self);
            // Already `Box<dyn AgentTool>` — and possibly a
            // `FallbackSubAgentTool` wrapping the real one, so the session cap
            // must sit OUTSIDE it: one capped slot per delegation, whichever
            // model ends up answering.
            //
            // Both RLM tools are wrapped with `maybe_hook` against the SAME
            // registry `build_tools_with_hooks` just used (Day 202). Until then
            // these two pushes were the only builtins in the process that no
            // hook could see: a user's `[hooks.*]` config observed nine tools
            // and silently missed delegation and shared-state traffic — an
            // event that fires nothing is indistinguishable from a hook with
            // nothing to say, the same defect class as the missing
            // `post_failure` fire point. `maybe_hook` returns the tool
            // UNWRAPPED when the registry is empty, so the whole default
            // population (no hooks configured) gets a byte-identical tool set.
            //
            // Fires ONCE PER DISPATCH at the parent, deliberately. The child's
            // own tool set is built by `sub_agent_child_tools` and the nested
            // tool by `build_sub_agent_tool_at_depth`; neither is wrapped, so
            // a grandchild's tool calls are the CHILD's events, not the
            // parent's. Wrapping at both levels would report a sub-agent's
            // internals as the parent's calls, which is a different (and
            // wrong) population.
            tools.push(maybe_hook(
                with_session_cap(sub_agent_tool, SESSION_TOOL_CALL_CAP),
                &hooks,
            ));

            // #881 slice 2: the READ-ONLY dispatcher, beside its unrestricted
            // twin and sharing the SAME store — a caller picks per dispatch
            // instead of flipping the process-global `--read-only-subagents`.
            //
            // It is pushed here, ABOVE the disallow retain below, for exactly
            // the reason the paragraph above gives about `sub_agent`: at this
            // site `--disallowed-tools explore_agent` genuinely removes it, so
            // the removable-by-name claim in `build_explore_agent_tool`'s doc
            // comment is built rather than asserted. The same `with_session_cap`
            // applies, and it is a SEPARATE cap slot from `sub_agent`'s because
            // `SessionCapTool` counts per wrapper instance, not per name — a run
            // that only explores cannot exhaust the ordinary dispatcher's
            // budget, or the other way round. (`/clear` rebuilds the agent and
            // zeroes both, which is what "session-wide" means here.)
            //
            // Ordered before the `shared_state` push below so that push keeps
            // its exact pre-slice spelling: its needle is pinned by
            // `the_rlm_push_sites_go_through_the_one_shared_registry`, and
            // cloning at THIS site instead of there leaves that guard reading
            // the same bytes it did yesterday.
            tools.push(maybe_hook(
                with_session_cap(
                    build_explore_agent_tool(self, &shared_state),
                    SESSION_TOOL_CALL_CAP,
                ),
                &hooks,
            ));

            // #1250: named agent files, registered whenever one is discovered; gated ones listed by name + status (#1258) (src/agent_dispatch.rs).
            if let Some(t) = crate::agent_dispatch::build_agent_dispatch_tool(self, &shared_state) {
                tools.push(maybe_hook(
                    with_session_cap(t, SESSION_TOOL_CALL_CAP),
                    &hooks,
                ));
            }
            tools.push(maybe_hook(
                Box::new(SharedStateTool::new(shared_state)),
                &hooks,
            ));

            // Filter out disallowed tools (--disallowed-tools flag, --lite, or
            // --restricted). ONE statement, covering every tool in the list.
            let disallowed = self.session_disabled_tools();
            if !disallowed.is_empty() {
                tools.retain(|t| !tool_name_disallowed(t.name(), &disallowed));
                if self.lite {
                    eprintln!(
                        "{DIM}  🪶 Lite mode: {} tools ({}){RESET}",
                        cli::LITE_TOOLS.len(),
                        cli::LITE_TOOLS.join(", ")
                    );
                } else if !cli::is_compact_start() {
                    // The EFFECTIVE list, not the caller's: if `shared_state`
                    // was removed by the pairing rule the user must be told, or
                    // it is a silent removal. #1311: --compact-start drops the
                    // line; `/status` shows the same list (`disabled:`).
                    eprintln!("{DIM}  🔒 Disabled tools: {}{RESET}", disallowed.join(", "));
                }
            }

            tool_schema_tokens = crate::model_limits_note::tool_schema_tokens_estimate(&tools);
            agent = agent.with_tools(tools);
        } else {
            crate::bash_timeout_hint::record_main_agent_background(false);
        }

        // Tell yoagent the context window size so its built-in compaction knows the budget.
        // Uses 80% of the effective context window as the compaction threshold.
        //
        // `system_prompt_tokens` is MEASURED from the prompt the agent is
        // actually carrying, not a constant (#926): yoagent budgets
        // `max_context_tokens - system_prompt_tokens` for messages, so a fixed
        // 4_000 was a promise about a string yoyo does not author. A project
        // instruction file two orders of magnitude past that made compaction
        // fire on turn one and delete the user task.
        //
        // Read back off the agent rather than off a local: `with_system_prompt`
        // composed it a few statements above and nothing here re-composes it,
        // so this IS the emission point — the string the model will receive —
        // and no second prompt is built just to measure one.
        let (prompt_tokens, over_window_note) = system_prompt_token_budget(
            &agent.system_prompt,
            effective_tokens as usize,
            server_kind,
            is_plain_output(),
        );
        if let Some(note) = over_window_note {
            eprintln!("{note}");
        } else {
            // #1287: one diagnosis, not two, so only when the above was silent.
            let fixed = (prompt_tokens, tool_schema_tokens);
            crate::model_limits_note::warn_once_if_server_window_too_small(
                &self.model,
                effective_window,
                fixed,
                server_kind,
            );
        }
        agent = agent.with_context_config(ContextConfig {
            max_context_tokens: effective_tokens as usize,
            system_prompt_tokens: prompt_tokens,
            keep_recent: 10,
            keep_first: 2,
            // 200, not 50: as of yoagent 0.15 `truncate_tool_output_on_append`
            // defaults to true, so this cap applies the moment a tool result is
            // appended — every call, every session — not only during compaction
            // as it did in 0.14. At 50 every `cargo build`/`cargo test` result
            // would lose most of its error list immediately. 200 matches
            // yoagent's own default for the same reason.
            tool_output_max_lines: 200,
            ..ContextConfig::default()
        });

        // Enable prompt caching — Anthropic caches the system prompt, tool
        // definitions, and conversation history prefix, reducing input-token
        // costs by ~90% for cached content.  CacheStrategy::Auto places cache
        // breakpoints automatically at system prompt, last tool, and the
        // second-to-last message.
        agent = agent.with_cache_config(CacheConfig::new());

        // Always set execution limits — the user's --max-turns, else 200.
        //
        // #856: this spread also inherits yoagent 0.18's
        // `max_consecutive_identical_tool_calls: Some(3)`. That value is KEPT
        // DELIBERATELY, not merely inherited — a policy arriving through
        // `..Default::default()` is a policy nobody chose. Three *byte-identical
        // consecutive* calls is not a shape legitimate work produces: an agent
        // that tests, edits and re-tests has an `edit_file` in between, a
        // different signature, which resets the streak. The guard also fires a
        // warning shot — it steers first and only aborts on a later repeat — so
        // killing a legitimate run requires the agent to ignore an explicit
        // steer. It is the cheapest catastrophic-loop guard yoyo does not
        // otherwise have.
        //
        // Stated limit, so this is not read as more than it is: different
        // signatures always reset the streak, so an ALTERNATING loop
        // (`[a, b, a, b, …]`) is NOT caught. Both escalations surface through
        // `prompt::announce_loop_detected`.
        //
        // #999: the token and wall-clock caps are unbounded on purpose; see
        // `main_agent_execution_limits` for the decision and its reason.
        agent = agent.with_execution_limits(main_agent_execution_limits(self.max_turns));
        // #1384: remaining-time notices, appended to the next tool result
        // after each threshold. Absent without `--time-budget`.
        if let Some(hooks) = crate::time_budget::TimeBudgetHooks::from_flag() {
            agent =
                agent.with_extension(yoagent::extension::ClonedHooks::new("time-budget", hooks));
        }
        // #1429: without a budget, an opt-in session clock (off unless
        // `YOYO_SESSION_CLOCK_SECS` is set: `on` = 5/10/20/40/80 min per run)
        // appended to the tool result after each crossing.
        if let Some(clock) = crate::time_budget::SessionClock::from_env() {
            agent = agent.with_extension(clock);
        }
        // #1401: one requirement-by-requirement check before a -p/piped "done".
        let final_check = final_check::FinalCheckHooks::new();
        agent = agent.with_extension(yoagent::extension::ClonedHooks::new(
            final_check::EXTENSION_NAME,
            final_check,
        ));
        // #1429: a slow command's run count and total time on its repeat
        // results. A tree extension, so sub-agent children share the ledger.
        agent = agent.with_tree_extension(yoagent::extension::ClonedHooks::new(
            repeat_ledger::EXTENSION_NAME,
            repeat_ledger::RepeatLedgerHooks::new(),
        ));
        // #1402: then a read-only reviewer that sees only the request and the files.
        // #1412: built per review, so its duration bound is in its own limits.
        let review_config = self.clone();
        let child = move |bound| {
            crate::tools::build_review_agent_tool(&review_config, &Default::default(), bound)
        };
        agent = agent.with_extension(review::ReviewExtension::new(child));
        // #1453: loaded `--plugin`s, so a rebuild keeps them.
        agent = plugins::install_loaded(agent);
        // #1354: the stop note and exit code need WHO set the limit, which the
        // built limits cannot say (a user's 200 equals the default 200).
        crate::prompt::note_max_turns_source(self.max_turns.is_some());

        if let Some(max) = self.max_tokens {
            // #943: compare the user's configured value against the resolved
            // model's own declared output ceiling. Warn, never clamp — see
            // `max_tokens_ceiling_warning` for why that is a decision and not
            // an oversight. Sits BEFORE `with_max_tokens` so the number warned
            // about is the number that is applied.
            //
            // #964: deliberately NOT gated on `is_quiet()`. Quiet is
            // auto-enabled whenever stdin and stdout are both non-terminal —
            // every piped, scripted and CI run — and that is exactly where a
            // bare HTTP 400 on every call is hardest to diagnose. This line
            // predicts that every request will fail, so it is not the
            // `config:`/`context:` chrome quiet exists to suppress; it goes to
            // stderr (never the data channel), like the sibling
            // `unknown_model_warning` / `model_provider_mismatch_warning`.
            // `None` (maximum unknown) skips the comparison entirely.
            if let Some(warning) = model_output_ceiling.and_then(|ceiling| {
                max_tokens_ceiling_warning(
                    max,
                    ceiling,
                    &self.model,
                    crate::format::is_plain_output(),
                )
            }) {
                eprintln!("{warning}");
            }
            agent = agent.with_max_tokens(max);
        }
        // #1122: read off the config this agent was built from, never re-derived.
        agent.temperature = effective_temperature(
            &self.model,
            accepts_sampling_params,
            self.provider_temperature(),
        );

        // Checkpoint mode: register on_before_turn to stop when context gets high
        if self.context_strategy == cli::ContextStrategy::Checkpoint {
            let max_tokens = effective_tokens;
            let threshold = cli::PROACTIVE_COMPACT_THRESHOLD; // 70% — stop before overflow
            agent = agent.on_before_turn(move |messages, _turn| {
                let used = yoagent::context::total_tokens(messages) as u64;
                let ratio = used as f64 / max_tokens as f64;
                if ratio > threshold {
                    eprintln!(
                        "\n⚡ Context at {:.0}% — checkpoint-restart triggered",
                        ratio * 100.0
                    );
                    crate::CHECKPOINT_TRIGGERED.store(true, std::sync::atomic::Ordering::SeqCst);
                    return false; // stop the agent loop
                }
                true
            });
        }

        agent
    }

    /// Build a fresh Agent from this configuration.
    ///
    /// Provider selection (Anthropic, Google, or OpenAI-compatible) and model
    /// config are the only things that vary per provider. Everything else is
    /// handled by `configure_agent`, eliminating the previous 3-way duplication.
    pub fn build_agent(&self) -> Agent {
        let base_url = self.base_url.as_deref();

        if self.provider == "anthropic" {
            // Anthropic path — native protocol; a custom --base-url (proxy or
            // gateway) is honored by yoagent 0.13 and normalized in
            // create_model_config, so it no longer falls through to the
            // OpenAI-compat unknown-provider path.
            let model_config = create_model_config(&self.provider, &self.model, base_url);
            let context_window = model_config.context_window;
            // #964: NOT `model_config.max_tokens` — on every Anthropic preset
            // that field is the request DEFAULT (64K of opus-5's 128K), so
            // comparing against it would warn on a correct 128000.
            let output_ceiling =
                declared_output_ceiling(&self.provider, &self.model, model_config.max_tokens);
            // #1021: an id with no preset runs on yoagent's generic guess.
            crate::model_limits_note::warn_once_if_guessing(
                &self.provider,
                &self.model,
                &model_config,
                self.max_tokens,
                self.context_window,
            );
            let sampling = model_config.accepts_sampling_params;
            let agent = provider_agent(AnthropicProvider, model_config);
            self.configure_agent(agent, context_window, output_ceiling, sampling)
        } else if self.provider == "google" {
            // Google uses its own provider
            let model_config = create_model_config(&self.provider, &self.model, base_url);
            let context_window = model_config.context_window;
            let output_ceiling =
                declared_output_ceiling(&self.provider, &self.model, model_config.max_tokens);
            // #1021: gemini ids with no yoagent preset guess (#1168: no yoyo table).
            crate::model_limits_note::warn_once_if_guessing(
                &self.provider,
                &self.model,
                &model_config,
                self.max_tokens,
                self.context_window,
            );
            let sampling = model_config.accepts_sampling_params;
            let agent = provider_agent(GoogleProvider, model_config);
            self.configure_agent(agent, context_window, output_ceiling, sampling)
        } else if self.provider == "bedrock" {
            // Bedrock uses AWS SigV4 signing with ConverseStream protocol
            let model_config = create_model_config(&self.provider, &self.model, base_url);
            let context_window = model_config.context_window;
            let output_ceiling =
                declared_output_ceiling(&self.provider, &self.model, model_config.max_tokens);
            // #1021/#1116: Claude ids take the anthropic preset; other ids are a guess.
            crate::model_limits_note::warn_once_if_guessing(
                &self.provider,
                &self.model,
                &model_config,
                self.max_tokens,
                self.context_window,
            );
            let sampling = model_config.accepts_sampling_params;
            let agent = provider_agent(BedrockProvider, model_config);
            let mut agent = self.configure_agent(agent, context_window, output_ceiling, sampling);
            // #1173/#1198: thinking off, a Claude id sends its preset maxTokens;
            // thinking on, yoagent's rule alone (see `bedrock_max_tokens`).
            let thinking_on = self.thinking != ThinkingLevel::Off;
            agent.max_tokens =
                crate::providers::bedrock_max_tokens(&self.model, self.max_tokens, thinking_on);
            agent
        } else {
            // All other providers use OpenAI-compatible API
            let mut model_config = create_model_config(&self.provider, &self.model, base_url);
            let cap_source = self.size_output_from_window(&self.model, &mut model_config);
            // The output-limit note reads this to say which cap a reply hit.
            crate::model_limits_note::record_output_cap_source(&self.model, cap_source);
            let context_window = model_config.context_window;
            // Default != maximum: `None` unless a preset declares one (#1019).
            let output_ceiling =
                declared_output_ceiling(&self.provider, &self.model, model_config.max_tokens);
            // An id with no preset runs on a guess that silently caps every
            // reply: stderr, once per pair, NOT quiet-gated (see the callee).
            crate::model_limits_note::warn_once_if_guessing(
                &self.provider,
                &self.model,
                &model_config,
                self.max_tokens,
                self.context_window.or_else(|| {
                    crate::server_window_probe::server_window_for_arm(
                        &self.provider,
                        self.base_url.as_deref(),
                    )
                }),
            );
            let sampling = model_config.accepts_sampling_params;
            let agent = openai_family_agent(model_config);
            self.configure_agent(agent, context_window, output_ceiling, sampling)
        }
    }

    /// Rebuild `agent` with the current config, preserving conversation history.
    ///
    /// Returns `true` if the conversation was fully preserved, `false` if
    /// messages could not be saved or restored (the agent is still rebuilt
    /// either way — it just starts with a blank conversation).
    ///
    /// This is the single call-site for the save→rebuild→restore pattern that
    /// was previously duplicated across dispatch.rs, commands.rs,
    /// commands_config.rs, and prompt.rs.
    pub fn rebuild_preserving_messages(&self, agent: &mut Agent) -> bool {
        let saved = match agent.save_messages() {
            Ok(json) => Some(json),
            Err(e) => {
                eprintln!("{DIM}  ⚠ could not preserve conversation: {e}{RESET}");
                None
            }
        };
        *agent = self.build_agent();
        if let Some(json) = saved {
            match agent.restore_messages(&json) {
                Ok(()) => true,
                Err(e) => {
                    eprintln!(
                        "{YELLOW}  ⚠ conversation could not be restored after rebuild: {e}{RESET}"
                    );
                    false
                }
            }
        } else {
            false
        }
    }

    /// Build a minimal agent for `/side` conversations — same provider/model/API key,
    /// but no tools, no skills, and a concise system prompt. The agent is one-shot
    /// (1 turn max) so it answers the question and stops.
    pub fn build_side_agent(&self) -> Agent {
        let base_url = self.base_url.as_deref();
        let side_prompt = "You are a helpful assistant answering a quick side question. \
            Be concise and direct. This is a one-shot question — answer it completely in one response.";

        let mut model_config = create_model_config(&self.provider, &self.model, base_url);
        self.size_output_from_window(&self.model, &mut model_config);
        let sampling = model_config.accepts_sampling_params;
        let agent = if self.provider == "anthropic" {
            provider_agent(AnthropicProvider, model_config)
        } else if self.provider == "google" {
            provider_agent(GoogleProvider, model_config)
        } else if self.provider == "bedrock" {
            provider_agent(BedrockProvider, model_config)
        } else {
            openai_family_agent(model_config)
        };

        let mut agent = agent
            .with_system_prompt(compose_system_prompt(
                side_prompt,
                &self.provider,
                &self.model,
            ))
            .with_api_key(&self.api_key)
            .with_cache_config(CacheConfig::new())
            // #856: inherits the same `max_consecutive_identical_tool_calls:
            // Some(3)` as `build_agent` — kept deliberately, see the comment
            // there for the reasoning and its stated limit. At `max_turns(1)`
            // the guard is near-moot here; it is inherited rather than opted
            // out of so all three builders carry one policy, not two.
            .with_execution_limits(ExecutionLimits::default().with_max_turns(1));

        agent.temperature =
            effective_temperature(&self.model, sampling, self.provider_temperature());
        agent.max_tokens = self.thinking_off_max_tokens(&self.model);

        agent
    }

    /// #1287: a guessed-limits id on an OpenAI-compatible arm, whose user gave
    /// a context window but no max_tokens, sends a cap sized from that window
    /// (`model_limits_note::window_sized_max_tokens`). Set on the config
    /// (yoagent's fallback, openai_compat.rs:436), NOT `agent.max_tokens`,
    /// which stays `Some` only for a user-set cap (#1026's exit-code rule
    /// reads it). Every builder calls this, so /side and /architect send the
    /// cap the main agent sends. Other arms return `None` and are untouched.
    fn size_output_from_window(
        &self,
        model: &str,
        config: &mut ModelConfig,
    ) -> Option<crate::model_limits_note::OutputCapSource> {
        use crate::model_limits_note::OutputCapSource;
        // A window the user gave wins; else the one the server at
        // this base URL reported at startup (`server_window_probe`).
        let server = self
            .context_window
            .is_none()
            .then(|| {
                crate::server_window_probe::server_window_for_arm(
                    &self.provider,
                    self.base_url.as_deref(),
                )
            })
            .flatten();
        let source = crate::model_limits_note::output_cap_source(
            &self.provider,
            model,
            config.max_tokens,
            self.max_tokens,
            self.context_window.or(server),
        )
        .map(|s| match (s, server) {
            (OutputCapSource::FromWindow(cap), Some(n_ctx)) => {
                OutputCapSource::FromServerWindow { cap, n_ctx }
            }
            (s, _) => s,
        });
        match source {
            Some(OutputCapSource::FromWindow(n))
            | Some(OutputCapSource::FromServerWindow { cap: n, .. }) => config.max_tokens = n,
            Some(OutputCapSource::Guessed(_)) | None => {}
        }
        source
    }

    /// #1203: the cap a thinking-off one-turn agent (/side, /architect) sends,
    /// by the main agent's thinking-off rule: Bedrock's preset, else the user's.
    fn thinking_off_max_tokens(&self, model: &str) -> Option<u32> {
        match self.provider.as_str() {
            "bedrock" => crate::providers::bedrock_max_tokens(model, self.max_tokens, false),
            _ => self.max_tokens,
        }
    }

    /// Build a minimal agent for the architect (planning) phase — same provider
    /// but optionally a different model, no tools, and the architect system prompt.
    /// The agent is one-shot (1 turn) and returns a text-only plan.
    pub fn build_architect_agent(&self, architect_model: &str) -> Agent {
        let base_url = self.base_url.as_deref();

        let mut model_config = create_model_config(&self.provider, architect_model, base_url);
        self.size_output_from_window(architect_model, &mut model_config);
        let sampling = model_config.accepts_sampling_params;
        let agent = if self.provider == "anthropic" {
            provider_agent(AnthropicProvider, model_config)
        } else if self.provider == "google" {
            provider_agent(GoogleProvider, model_config)
        } else if self.provider == "bedrock" {
            provider_agent(BedrockProvider, model_config)
        } else {
            openai_family_agent(model_config)
        };

        // The architect runs on `architect_model`, which is usually NOT
        // `self.model` — so the grounding note must name the model actually
        // serving this agent, not the main one (#671).
        let mut agent = agent
            .with_system_prompt(compose_system_prompt(
                &self.system_prompt,
                &self.provider,
                architect_model,
            ))
            .with_api_key(&self.api_key)
            .with_cache_config(CacheConfig::new())
            // #856: inherits the same `max_consecutive_identical_tool_calls:
            // Some(3)` as `build_agent` — kept deliberately, see the comment
            // there for the reasoning and its stated limit. At `max_turns(1)`
            // the guard is near-moot here; it is inherited rather than opted
            // out of so all three builders carry one policy, not two.
            .with_execution_limits(ExecutionLimits::default().with_max_turns(1));

        agent.temperature =
            effective_temperature(architect_model, sampling, self.provider_temperature());
        agent.max_tokens = self.thinking_off_max_tokens(architect_model);

        agent
    }

    /// The configured temperature within this config's provider's bound
    /// (#1207): a fallback or `/provider` switch to a 0–1 vendor gets at most
    /// 1.0 even when the session started at 1.5 on a 0–2 one.
    fn provider_temperature(&self) -> Option<f32> {
        self.temperature
            .map(|t| cli::clamped_temperature(&self.provider, t))
    }

    /// Build a full agent configured for the editor (implementation) phase.
    /// Uses the editor model (a cheaper model) but with the same tools, skills,
    /// and system prompt as the main agent.
    pub fn build_editor_agent(&self, editor_model: &str) -> Agent {
        // Create a temporary config clone with the editor model
        let editor_config = AgentConfig {
            model: editor_model.to_string(),
            api_key: self.api_key.clone(),
            provider: self.provider.clone(),
            base_url: self.base_url.clone(),
            skills: self.skills.clone(),
            system_prompt: self.system_prompt.clone(),
            thinking: self.thinking,
            max_tokens: self.max_tokens,
            temperature: self.temperature,
            max_turns: self.max_turns,
            auto_approve: self.auto_approve,
            auto_commit: self.auto_commit,
            permissions: self.permissions.clone(),
            dir_restrictions: self.dir_restrictions.clone(),
            context_strategy: self.context_strategy,
            context_window: self.context_window,
            shell_hooks: self.shell_hooks.clone(),
            fallback_provider: self.fallback_provider.clone(),
            fallback_model: self.fallback_model.clone(),
            auto_watch: self.auto_watch,
            allowed_tools: vec![],
            disallowed_tools: vec![],
            no_tools: false,
            lite: false,
            bash_cwd: None,
            appended_prompt: self.appended_prompt.clone(),
        };
        editor_config.build_agent()
    }

    /// Attempt to switch to the fallback provider.
    ///
    /// Returns `true` if the switch was made (caller should rebuild the agent
    /// and retry). Returns `false` if no fallback is configured or the agent
    /// is already running on the fallback provider.
    pub fn try_switch_to_fallback(&mut self) -> bool {
        let fallback = match self.fallback_provider {
            Some(ref f) => f.clone(),
            None => return false,
        };

        if self.provider == fallback {
            return false;
        }

        // Validate the fallback API key BEFORE mutating any state. If the
        // fallback provider requires a key and its env var is unset/empty,
        // refuse the switch honestly instead of retrying with the old
        // provider's credential (which would surface as a baffling 401).
        let fallback_key = match cli::provider_api_key_env(&fallback) {
            Some(env_var) => match std::env::var(env_var) {
                Ok(key) if !key.is_empty() => Some(key),
                _ => {
                    eprintln!(
                        "{DIM}  fallback provider {fallback} skipped: ${env_var} not set{RESET}"
                    );
                    return false;
                }
            },
            // Keyless/local provider (e.g. ollama) — no key required.
            None => None,
        };

        self.provider = fallback.clone();
        self.model = self
            .fallback_model
            .clone()
            .unwrap_or_else(|| cli::default_model_for_provider(&fallback));
        if let Some(key) = fallback_key {
            self.api_key = key;
        }

        true
    }

    /// #1390: the clamp note for this config's thinking level on its current
    /// provider/model, for the doors that change the MODEL (`/model`,
    /// `/provider`, the fallback switch) rather than the level. Same wording
    /// as every other door (`cli::thinking_not_sent_as_asked_notes`). `off`
    /// is also the default when nothing was asked, so it gets OpenRouter's
    /// "off asked" note only when startup recorded a request
    /// (`thinking_clamp::record_thinking_asked`, #1395); `xhigh`/`max` are
    /// passed on either way. Superseded (#1390): "only `xhigh`/`max` are
    /// passed on", which left `--thinking off` then `/provider openrouter`
    /// silent. `/think <level>` and `/config set thinking` set the bit too
    /// (#1396).
    pub fn thinking_clamp_notes(&self) -> Vec<String> {
        thinking_clamp_notes_for(
            &self.provider,
            &self.model,
            self.base_url.as_deref(),
            self.thinking,
            crate::thinking_clamp::thinking_was_asked(),
        )
    }

    /// Print [`Self::thinking_clamp_notes`] on stderr, one `note:` line each,
    /// and return them (so a door's test can see what it printed).
    pub fn print_thinking_clamp_notes(&self) -> Vec<String> {
        let notes = self.thinking_clamp_notes();
        for note in &notes {
            eprintln!("{YELLOW}  note:{RESET} {note}");
        }
        notes
    }
}

/// The pure half of [`AgentConfig::thinking_clamp_notes`] (#1395): the
/// startup wording (`cli::thinking_not_sent_as_asked_notes`) for `level` on
/// this provider/model, gated by `thinking_clamp::switch_notes_wanted` so the
/// nothing-asked default `off` stays silent.
fn thinking_clamp_notes_for(
    provider: &str,
    model: &str,
    base_url: Option<&str>,
    level: ThinkingLevel,
    asked: bool,
) -> Vec<String> {
    if !crate::thinking_clamp::switch_notes_wanted(level, asked) {
        return Vec::new();
    }
    let name = crate::commands::thinking_level_name(level);
    cli::thinking_not_sent_as_asked_notes(provider, model, base_url, name)
}

/// What kind of prompt to retry on fallback.
pub(crate) enum FallbackRetry<'a> {
    /// Text-only prompt.
    Text(&'a str),
    /// Multi-modal prompt with content blocks (e.g., text + images).
    Content(Vec<Content>),
}

/// Attempt fallback retry for non-interactive modes (piped and --prompt).
///
/// If the original response has an API error and a fallback provider is configured,
/// switches to the fallback, rebuilds the agent, and retries the prompt.
///
/// Returns `(final_response, should_exit_with_error)`:
/// - If no API error occurred: returns the original response, no error exit.
/// - If fallback succeeded: returns the retry response, no error exit.
/// - If fallback also failed or no fallback configured: returns the best response, error exit.
pub(crate) async fn try_fallback_prompt(
    agent_config: &mut AgentConfig,
    agent: &mut Agent,
    retry: FallbackRetry<'_>,
    session_total: &mut Usage,
    original_response: PromptOutcome,
) -> (PromptOutcome, bool) {
    // No API error — nothing to retry
    if original_response.last_api_error.is_none() {
        return (original_response, false);
    }

    let old_provider = agent_config.provider.clone();
    let fallback_name = agent_config.fallback_provider.clone();

    if !agent_config.try_switch_to_fallback() {
        // No fallback configured or already on fallback — exit with error
        eprintln!("{RED}  API error with no fallback configured. Exiting.{RESET}",);
        return (original_response, true);
    }

    let fallback = fallback_name.as_deref().unwrap_or("unknown");
    eprintln!(
        "{YELLOW}  ⚡ Primary provider '{}' failed. Switching to fallback '{}'...{RESET}",
        old_provider, fallback
    );

    // Rebuild agent with the new provider
    *agent = agent_config.build_agent();

    eprintln!(
        "{DIM}  now using: {} / {}{RESET}",
        agent_config.provider, agent_config.model
    );
    // #1390: the fallback model may not accept the asked xhigh/max.
    agent_config.print_thinking_clamp_notes();

    // Retry with the fallback provider
    let retry_response = match retry {
        FallbackRetry::Text(input) => {
            run_prompt(agent, input, session_total, &agent_config.model).await
        }
        FallbackRetry::Content(blocks) => {
            run_prompt_with_content(agent, blocks, session_total, &agent_config.model).await
        }
    };

    if retry_response.last_api_error.is_some() {
        eprintln!(
            "{RED}  Fallback provider '{}' also failed. Exiting.{RESET}",
            fallback
        );
        return (retry_response, true);
    }

    (retry_response, false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serial_test::serial;

    #[test]
    fn test_model_identity_note_states_provider_and_model() {
        let note = model_identity_note("openrouter", "qwen/qwen3-coder");
        assert!(note.contains("openrouter"), "note must name the provider");
        assert!(
            note.contains("qwen/qwen3-coder"),
            "note must name the model id"
        );
    }

    #[test]
    fn test_model_identity_note_is_provider_neutral() {
        // Regression for #664: a DeepSeek model told the user it was
        // "Claude, made by Anthropic". The grounding note must never plant
        // a vendor name that isn't the one actually in use.
        let note = model_identity_note("deepseek", "deepseek-v4-flash");
        assert!(!note.contains("Anthropic"), "note leaked a vendor name");
        assert!(!note.contains("Claude"), "note leaked a model family name");
    }

    #[test]
    fn test_model_identity_note_has_no_persona() {
        // Identity lives in IDENTITY.md / PERSONALITY.md, which don't exist in
        // a normal user's project. The product prompt stays facts-only.
        let note = model_identity_note("anthropic", "claude-sonnet-5");
        assert!(
            !note.to_lowercase().contains("yoyo"),
            "note added a persona"
        );
    }

    #[test]
    fn test_compose_system_prompt_appends_rather_than_replaces() {
        let composed = compose_system_prompt("You are Jarvis.", "groq", "llama-4-70b");
        assert!(
            composed.starts_with("You are Jarvis."),
            "user prompt must keep the top position: {composed}"
        );
        assert!(composed.contains("groq"));
        assert!(composed.contains("llama-4-70b"));
    }

    #[test]
    fn test_compose_system_prompt_with_empty_base_is_just_the_notes() {
        let composed = compose_system_prompt("   ", "ollama", "qwen3:8b");
        assert!(
            composed.starts_with(&model_identity_note("ollama", "qwen3:8b")),
            "{composed}"
        );
        assert!(composed.contains("# Environment"), "{composed}");
        assert!(!composed.starts_with('\n'), "no leading blank lines");
    }

    #[test]
    fn test_compose_system_prompt_states_the_process_cwd() {
        let cwd = std::env::current_dir().unwrap();
        let cwd = std::fs::canonicalize(&cwd).unwrap_or(cwd);
        let composed = compose_system_prompt("You are Jarvis.", "groq", "llama-4-70b");
        assert!(
            composed.contains(&format!("Working directory: {}\n", cwd.display())),
            "{composed}"
        );
    }

    fn test_agent_config(provider: &str, model: &str) -> AgentConfig {
        AgentConfig {
            model: model.to_string(),
            api_key: "test-key".to_string(),
            provider: provider.to_string(),
            base_url: None,
            skills: yoagent::skills::SkillSet::empty(),
            system_prompt: "Test prompt.".to_string(),
            thinking: ThinkingLevel::Off,
            max_tokens: None,
            temperature: None,
            max_turns: None,
            auto_approve: true,
            auto_commit: false,
            permissions: cli::PermissionConfig::default(),
            dir_restrictions: cli::DirectoryRestrictions::default(),
            context_strategy: cli::ContextStrategy::default(),
            context_window: None,
            shell_hooks: vec![],
            fallback_provider: None,
            fallback_model: None,
            auto_watch: true,
            allowed_tools: vec![],
            disallowed_tools: vec![],
            no_tools: false,
            lite: false,
            bash_cwd: None,
            appended_prompt: None,
        }
    }

    /// #1429 wiring: a built agent's real `bash` result carries the repeat
    /// line. The session ledger is seeded with one earlier 40 s run of a
    /// command only this test uses; the mock model then runs it once more
    /// through `configure_agent`'s real tools and extensions.
    #[tokio::test]
    async fn a_built_agent_appends_the_repeat_line_to_a_slow_commands_rerun() {
        use yoagent::provider::mock::{MockResponse, MockToolCall};
        let cmd = "echo repeat-ledger-wiring-probe";
        let seeded = repeat_ledger::session_ledger()
            .lock()
            .unwrap()
            .record_run(cmd, 40.0);
        assert_eq!(seeded, None, "run 1 carries no line");
        let script = vec![
            MockResponse::ToolCalls(vec![MockToolCall {
                name: "bash".into(),
                arguments: serde_json::json!({ "command": cmd }),
                provider_metadata: None,
            }]),
            MockResponse::Text("done".into()),
        ];
        let mut agent = test_agent_config("anthropic", "claude-opus-4-6").configure_agent(
            Agent::from_provider(
                yoagent::provider::MockProvider::new(script),
                ModelConfig::mock(),
            ),
            200_000,
            Some(200_000),
            true,
        );
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        agent.prompt_with_sender("run it", tx).await;
        agent.finish().await;
        let result = agent
            .messages()
            .iter()
            .find_map(|m| match m {
                AgentMessage::Llm(Message::ToolResult { content, .. }) => Some(
                    content
                        .iter()
                        .filter_map(|c| match c {
                            Content::Text { text } => Some(text.as_str()),
                            _ => None,
                        })
                        .collect::<String>(),
                ),
                _ => None,
            })
            .expect("the bash call ran");
        assert!(result.contains("repeat-ledger-wiring-probe"), "{result}");
        assert!(
            result.contains("This command has now run 2 times this session, 40 s in total"),
            "the repeat line is missing from a built agent's bash result:\n{result}"
        );
    }

    #[test]
    fn test_anthropic_preset_claude_opus_5_hits_fleet_arm() {
        // claude-opus-5 must resolve to the yoagent preset (authoritative
        // pricing), not fall through to the generic passthrough path.
        let preset =
            anthropic_preset("claude-opus-5").expect("claude-opus-5 should map to a fleet preset");
        let expected = ModelConfig::claude_opus_5();
        assert_eq!(
            preset
                .cost
                .as_ref()
                .expect("opus-5 preset is priced")
                .input_per_million,
            expected
                .cost
                .as_ref()
                .expect("opus-5 preset is priced")
                .input_per_million
        );
        assert_eq!(
            preset
                .cost
                .as_ref()
                .expect("opus-5 preset is priced")
                .output_per_million,
            expected
                .cost
                .as_ref()
                .expect("opus-5 preset is priced")
                .output_per_million
        );
        assert_eq!(preset.context_window, expected.context_window);
        assert_eq!(preset.id, "claude-opus-5");
        // A dated variant keeps the requested id but still hits the fleet arm.
        let dated = anthropic_preset("claude-opus-5-20260724")
            .expect("dated claude-opus-5 variant should still map to the preset");
        assert_eq!(dated.id, "claude-opus-5-20260724");
        assert_eq!(
            dated
                .cost
                .as_ref()
                .expect("opus-5 preset is priced")
                .input_per_million,
            expected
                .cost
                .as_ref()
                .expect("opus-5 preset is priced")
                .input_per_million
        );
    }

    #[test]
    fn test_anthropic_preset_claude_haiku_5_5_carries_the_measured_limits_and_price() {
        // Measured 2026-10-08 from platform.claude.com/docs/en/about-claude/
        // models/overview (1M context, 128K max output) and .../pricing
        // ($0.10 in, $0.125 5m cache write, $0.01 cache hit, $0.50 out;
        // above 100,000 prompt tokens $0.50 / $0.625 / $0.05 / $2.50).
        // models.dev agreed on every number. yoagent 0.24.2 and 0.25.2 have no preset.
        let preset = anthropic_preset("claude-haiku-5-5")
            .expect("claude-haiku-5-5 must resolve to a preset, not the generic 200K config");
        assert_eq!(preset.id, "claude-haiku-5-5");
        assert_eq!(preset.context_window, 1_000_000);
        assert_eq!(preset.max_tokens, 64_000);
        // The request default must never exceed the model's real output cap,
        // or every call 400s (CLAUDE.md "Changing the model" step 2).
        assert_eq!(anthropic_output_maximum("claude-haiku-5-5"), Some(128_000));
        assert!(preset.max_tokens <= 128_000);
        let cost = preset.cost.as_ref().expect("haiku 5.5 preset is priced");
        assert_eq!(
            (
                cost.input_per_million,
                cost.cache_write_per_million,
                cost.cache_read_per_million,
                cost.output_per_million
            ),
            (0.10, 0.125, 0.01, 0.50)
        );
        assert_eq!(cost.context_tiers.len(), 1);
        let tier = &cost.context_tiers[0];
        assert_eq!(
            (
                tier.above_prompt_tokens,
                tier.input_per_million,
                tier.cache_write_per_million,
                tier.cache_read_per_million,
                tier.output_per_million
            ),
            (100_000, 0.50, 0.625, 0.05, 2.50)
        );
        // A dated id keeps the requested id and still hits the arm.
        let dated = anthropic_preset("claude-haiku-5-5-20261001")
            .expect("dated haiku 5.5 id should map to the preset");
        assert_eq!(dated.id, "claude-haiku-5-5-20261001");
        assert_eq!(dated.context_window, 1_000_000);
        // Near miss: Haiku 4.5 is untouched (yoagent's own 200K preset).
        let h45 = anthropic_preset("claude-haiku-4-5").expect("haiku 4.5 preset");
        assert_eq!(
            h45.context_window,
            ModelConfig::claude_haiku_4_5().context_window
        );
        assert_eq!(h45.max_tokens, ModelConfig::claude_haiku_4_5().max_tokens);
        assert_eq!(anthropic_output_maximum("claude-haiku-4-5"), None);
        // Near miss: a hypothetical 5.x sibling is NOT claimed by this arm.
        assert!(anthropic_preset("claude-haiku-5-6").is_none());
    }

    #[test]
    fn test_agent_config_struct_fields() {
        // AgentConfig should hold all the fields needed to build an agent
        let config = AgentConfig {
            model: "claude-opus-4-6".to_string(),
            api_key: "test-key".to_string(),
            provider: "anthropic".to_string(),
            base_url: None,
            skills: yoagent::skills::SkillSet::empty(),
            system_prompt: "You are helpful.".to_string(),
            thinking: ThinkingLevel::Off,
            max_tokens: Some(4096),
            temperature: Some(0.7),
            max_turns: Some(10),
            auto_approve: true,
            auto_commit: false,
            permissions: cli::PermissionConfig::default(),
            dir_restrictions: cli::DirectoryRestrictions::default(),
            context_strategy: cli::ContextStrategy::default(),
            context_window: None,
            shell_hooks: vec![],
            fallback_provider: None,
            fallback_model: None,
            auto_watch: true,
            allowed_tools: vec![],
            disallowed_tools: vec![],
            no_tools: false,
            lite: false,
            bash_cwd: None,
            appended_prompt: None,
        };
        assert_eq!(config.model, "claude-opus-4-6");
        assert_eq!(config.api_key, "test-key");
        assert_eq!(config.provider, "anthropic");
        assert!(config.base_url.is_none());
        assert_eq!(config.system_prompt, "You are helpful.");
        assert_eq!(config.thinking, ThinkingLevel::Off);
        assert_eq!(config.max_tokens, Some(4096));
        assert_eq!(config.temperature, Some(0.7));
        assert_eq!(config.max_turns, Some(10));
        assert!(config.auto_approve);
        assert!(config.permissions.is_empty());
    }

    #[test]
    fn test_agent_config_build_agent_anthropic() {
        // build_agent should produce an Agent for the anthropic provider
        let config = AgentConfig {
            model: "claude-opus-4-6".to_string(),
            api_key: "test-key".to_string(),
            provider: "anthropic".to_string(),
            base_url: None,
            skills: yoagent::skills::SkillSet::empty(),
            system_prompt: "Test prompt.".to_string(),
            thinking: ThinkingLevel::Off,
            max_tokens: None,
            temperature: None,
            max_turns: None,
            auto_approve: true,
            auto_commit: false,
            permissions: cli::PermissionConfig::default(),
            dir_restrictions: cli::DirectoryRestrictions::default(),
            context_strategy: cli::ContextStrategy::default(),
            context_window: None,
            shell_hooks: vec![],
            fallback_provider: None,
            fallback_model: None,
            auto_watch: true,
            allowed_tools: vec![],
            disallowed_tools: vec![],
            no_tools: false,
            lite: false,
            bash_cwd: None,
            appended_prompt: None,
        };
        let agent = config.build_agent();
        // Agent should have 6 tools (bash, read, write, edit, list, search)
        // Agent created successfully — verify it has empty message history
        assert_eq!(agent.messages().len(), 0);
    }

    #[test]

    fn test_agent_config_build_agent_openai() {
        // build_agent should produce an Agent for a non-anthropic provider
        let config = AgentConfig {
            model: "gpt-4o".to_string(),
            api_key: "test-key".to_string(),
            provider: "openai".to_string(),
            base_url: None,
            skills: yoagent::skills::SkillSet::empty(),
            system_prompt: "Test.".to_string(),
            thinking: ThinkingLevel::Off,
            max_tokens: Some(2048),
            temperature: Some(0.5),
            max_turns: Some(20),
            auto_approve: false,
            auto_commit: false,
            permissions: cli::PermissionConfig::default(),
            dir_restrictions: cli::DirectoryRestrictions::default(),
            context_strategy: cli::ContextStrategy::default(),
            context_window: None,
            shell_hooks: vec![],
            fallback_provider: None,
            fallback_model: None,
            auto_watch: true,
            allowed_tools: vec![],
            disallowed_tools: vec![],
            no_tools: false,
            lite: false,
            bash_cwd: None,
            appended_prompt: None,
        };
        let agent = config.build_agent();
        // Agent created successfully — verify it has empty message history
        assert_eq!(agent.messages().len(), 0);
        assert_eq!(agent.temperature, Some(0.5));
    }

    #[test]

    fn test_agent_config_build_agent_google() {
        // Google provider should also work
        let config = AgentConfig {
            model: "gemini-2.0-flash".to_string(),
            api_key: "test-key".to_string(),
            provider: "google".to_string(),
            base_url: None,
            skills: yoagent::skills::SkillSet::empty(),
            system_prompt: "Test.".to_string(),
            thinking: ThinkingLevel::Off,
            max_tokens: None,
            temperature: None,
            max_turns: None,
            auto_approve: true,
            auto_commit: false,
            permissions: cli::PermissionConfig::default(),
            dir_restrictions: cli::DirectoryRestrictions::default(),
            context_strategy: cli::ContextStrategy::default(),
            context_window: None,
            shell_hooks: vec![],
            fallback_provider: None,
            fallback_model: None,
            auto_watch: true,
            allowed_tools: vec![],
            disallowed_tools: vec![],
            no_tools: false,
            lite: false,
            bash_cwd: None,
            appended_prompt: None,
        };
        let agent = config.build_agent();
        // Agent created successfully — verify it has empty message history
        assert_eq!(agent.messages().len(), 0);
    }

    #[test]

    fn test_agent_config_build_agent_with_base_url() {
        // Anthropic with a base_url should use OpenAI-compat path
        let config = AgentConfig {
            model: "claude-opus-4-6".to_string(),
            api_key: "test-key".to_string(),
            provider: "anthropic".to_string(),
            base_url: Some("http://localhost:8080/v1".to_string()),
            skills: yoagent::skills::SkillSet::empty(),
            system_prompt: "Test.".to_string(),
            thinking: ThinkingLevel::Off,
            max_tokens: None,
            temperature: None,
            max_turns: None,
            auto_approve: true,
            auto_commit: false,
            permissions: cli::PermissionConfig::default(),
            dir_restrictions: cli::DirectoryRestrictions::default(),
            context_strategy: cli::ContextStrategy::default(),
            context_window: None,
            shell_hooks: vec![],
            fallback_provider: None,
            fallback_model: None,
            auto_watch: true,
            allowed_tools: vec![],
            disallowed_tools: vec![],
            no_tools: false,
            lite: false,
            bash_cwd: None,
            appended_prompt: None,
        };
        let agent = config.build_agent();
        // Agent created successfully — verify it has empty message history
        assert_eq!(agent.messages().len(), 0);
    }

    #[test]

    fn test_agent_config_rebuild_produces_fresh_agent() {
        // Calling build_agent twice should produce two independent agents
        let config = AgentConfig {
            model: "claude-opus-4-6".to_string(),
            api_key: "test-key".to_string(),
            provider: "anthropic".to_string(),
            base_url: None,
            skills: yoagent::skills::SkillSet::empty(),
            system_prompt: "Test.".to_string(),
            thinking: ThinkingLevel::Off,
            max_tokens: None,
            temperature: None,
            max_turns: None,
            auto_approve: true,
            auto_commit: false,
            permissions: cli::PermissionConfig::default(),
            dir_restrictions: cli::DirectoryRestrictions::default(),
            context_strategy: cli::ContextStrategy::default(),
            context_window: None,
            shell_hooks: vec![],
            fallback_provider: None,
            fallback_model: None,
            auto_watch: true,
            allowed_tools: vec![],
            disallowed_tools: vec![],
            no_tools: false,
            lite: false,
            bash_cwd: None,
            appended_prompt: None,
        };
        let agent1 = config.build_agent();
        let agent2 = config.build_agent();
        // Both should have empty message history
        assert_eq!(agent1.messages().len(), 0);
        assert_eq!(agent2.messages().len(), 0);
    }

    #[test]
    fn test_cache_config_enabled_on_all_agents() {
        // All agent construction paths should enable prompt caching with Auto strategy
        let config = test_agent_config("anthropic", "claude-sonnet-4-20250514");

        // Main agent
        let agent = config.build_agent();
        assert!(
            agent.cache_config.enabled,
            "main agent cache should be enabled"
        );
        assert_eq!(
            agent.cache_config.strategy,
            CacheStrategy::Auto,
            "main agent should use Auto caching strategy"
        );

        // Side agent
        let side = config.build_side_agent();
        assert!(
            side.cache_config.enabled,
            "side agent cache should be enabled"
        );
        assert_eq!(
            side.cache_config.strategy,
            CacheStrategy::Auto,
            "side agent should use Auto caching strategy"
        );

        // Architect agent
        let architect = config.build_architect_agent("claude-sonnet-4-20250514");
        assert!(
            architect.cache_config.enabled,
            "architect agent cache should be enabled"
        );
        assert_eq!(
            architect.cache_config.strategy,
            CacheStrategy::Auto,
            "architect agent should use Auto caching strategy"
        );

        // Editor agent (delegates to build_agent internally)
        let editor = config.build_editor_agent("claude-sonnet-4-20250514");
        assert!(
            editor.cache_config.enabled,
            "editor agent cache should be enabled"
        );
        assert_eq!(
            editor.cache_config.strategy,
            CacheStrategy::Auto,
            "editor agent should use Auto caching strategy"
        );
    }

    #[test]

    fn test_agent_config_mutable_model_switch() {
        // Simulates /model switch: change config.model, rebuild agent
        let mut config = AgentConfig {
            model: "claude-opus-4-6".to_string(),
            api_key: "test-key".to_string(),
            provider: "anthropic".to_string(),
            base_url: None,
            skills: yoagent::skills::SkillSet::empty(),
            system_prompt: "Test.".to_string(),
            thinking: ThinkingLevel::Off,
            max_tokens: None,
            temperature: None,
            max_turns: None,
            auto_approve: true,
            auto_commit: false,
            permissions: cli::PermissionConfig::default(),
            dir_restrictions: cli::DirectoryRestrictions::default(),
            context_strategy: cli::ContextStrategy::default(),
            context_window: None,
            shell_hooks: vec![],
            fallback_provider: None,
            fallback_model: None,
            auto_watch: true,
            allowed_tools: vec![],
            disallowed_tools: vec![],
            no_tools: false,
            lite: false,
            bash_cwd: None,
            appended_prompt: None,
        };
        assert_eq!(config.model, "claude-opus-4-6");
        config.model = "claude-haiku-35".to_string();
        let _agent = config.build_agent();
        assert_eq!(config.model, "claude-haiku-35");
    }

    #[test]

    fn test_agent_config_mutable_thinking_switch() {
        // Simulates /think switch: change config.thinking, rebuild agent
        let mut config = AgentConfig {
            model: "claude-opus-4-6".to_string(),
            api_key: "test-key".to_string(),
            provider: "anthropic".to_string(),
            base_url: None,
            skills: yoagent::skills::SkillSet::empty(),
            system_prompt: "Test.".to_string(),
            thinking: ThinkingLevel::Off,
            max_tokens: None,
            temperature: None,
            max_turns: None,
            auto_approve: true,
            auto_commit: false,
            permissions: cli::PermissionConfig::default(),
            dir_restrictions: cli::DirectoryRestrictions::default(),
            context_strategy: cli::ContextStrategy::default(),
            context_window: None,
            shell_hooks: vec![],
            fallback_provider: None,
            fallback_model: None,
            auto_watch: true,
            allowed_tools: vec![],
            disallowed_tools: vec![],
            no_tools: false,
            lite: false,
            bash_cwd: None,
            appended_prompt: None,
        };
        assert_eq!(config.thinking, ThinkingLevel::Off);
        config.thinking = ThinkingLevel::High;
        let _agent = config.build_agent();
        assert_eq!(config.thinking, ThinkingLevel::High);
    }

    // === File operation confirmation tests ===

    // === Client identification header tests ===

    #[test]

    fn test_yoyo_user_agent_format() {
        let ua = yoyo_user_agent();
        assert!(
            ua.starts_with("yoyo/"),
            "User-Agent should start with 'yoyo/'"
        );
        // Should contain a version number (e.g. "0.1.0")
        let version_part = &ua["yoyo/".len()..];
        assert!(
            version_part.contains('.'),
            "User-Agent version should contain a dot: {ua}"
        );
    }

    #[test]

    fn test_client_headers_anthropic() {
        let config = create_model_config("anthropic", "claude-sonnet-4-20250514", None);
        assert_eq!(
            config.headers.get("User-Agent").unwrap(),
            &yoyo_user_agent(),
            "Anthropic config should have User-Agent header"
        );
        assert!(
            !config.headers.contains_key("HTTP-Referer"),
            "Anthropic config should NOT have HTTP-Referer"
        );
        assert!(
            !config.headers.contains_key("X-Title"),
            "Anthropic config should NOT have X-Title"
        );
    }

    // -----------------------------------------------------------------------
    // normalize_anthropic_base_url tests (#568 checklist item 4)
    //
    // yoagent 0.9's AnthropicProvider builds the request URL as
    // `{base_url.trim_end_matches('/')}/messages` — it appends only
    // `/messages`, never `/v1/messages`. These tests pin both sides of the
    // boundary so proxy users get `.../v1/messages` regardless of whether
    // they typed the /v1 themselves.
    // -----------------------------------------------------------------------

    #[test]
    fn test_normalize_anthropic_base_url_with_trailing_v1_kept_verbatim() {
        // Explicit /v1 path is the canonical form — no double-/v1.
        assert_eq!(
            normalize_anthropic_base_url("https://my-proxy.com/v1"),
            "https://my-proxy.com/v1"
        );
    }

    #[test]
    fn test_normalize_anthropic_base_url_trailing_slash_trimmed() {
        // Trailing slash after /v1 is trimmed (provider would otherwise
        // still work, but keep the config canonical).
        assert_eq!(
            normalize_anthropic_base_url("https://my-proxy.com/v1/"),
            "https://my-proxy.com/v1"
        );
    }

    #[test]
    fn test_normalize_anthropic_base_url_bare_host_gets_v1_appended() {
        // A bare host would produce `https://my-proxy.com/messages`
        // (missing /v1) — append the path the Messages API expects.
        assert_eq!(
            normalize_anthropic_base_url("https://my-proxy.com"),
            "https://my-proxy.com/v1"
        );
    }

    #[test]
    fn test_normalize_anthropic_base_url_bare_host_trailing_slash() {
        assert_eq!(
            normalize_anthropic_base_url("https://my-proxy.com/"),
            "https://my-proxy.com/v1"
        );
    }

    #[test]
    fn test_normalize_anthropic_base_url_explicit_path_respected() {
        // A deliberate non-/v1 gateway path is never second-guessed.
        assert_eq!(
            normalize_anthropic_base_url("https://opencode.ai/zen/v1"),
            "https://opencode.ai/zen/v1"
        );
        assert_eq!(
            normalize_anthropic_base_url("https://gateway.example.com/anthropic"),
            "https://gateway.example.com/anthropic"
        );
    }

    #[test]
    fn test_normalize_anthropic_base_url_schemeless_host() {
        // No scheme: the whole string is the host part; still gets /v1.
        assert_eq!(
            normalize_anthropic_base_url("localhost:8080"),
            "localhost:8080/v1"
        );
    }

    #[test]
    fn test_create_model_config_anthropic_normalizes_base_url() {
        // The anthropic arm applies normalization: bare host gains /v1 ...
        let bare = create_model_config("anthropic", "claude-opus-4-6", Some("https://proxy.com"));
        assert_eq!(bare.base_url, "https://proxy.com/v1");
        // ... and an explicit /v1 is not doubled.
        let with_v1 =
            create_model_config("anthropic", "claude-opus-4-6", Some("https://proxy.com/v1"));
        assert_eq!(with_v1.base_url, "https://proxy.com/v1");
        // Client headers are still applied on the normalized config.
        assert_eq!(
            with_v1.headers.get("User-Agent").unwrap(),
            &yoyo_user_agent()
        );
    }

    #[test]
    fn test_create_model_config_deepseek_uses_the_deepseek_preset() {
        // #943 near-miss guard. The arm used to build `ModelConfig::openai`,
        // which declares 128_000 / 4096 — so the "declared ceiling" a
        // max_tokens check would read was 4096, not the vendor's 384_000.
        // Asserted by value here (not by calling the preset), so a future
        // edit that swaps the constructor back is caught by these three
        // numbers rather than by agreeing with itself.
        let config = create_model_config("deepseek", "deepseek-v4-flash", None);
        assert_eq!(config.context_window, 1_000_000);
        assert_eq!(config.max_tokens, 384_000);
        // The explicit `/v1` override is kept on purpose: the preset's own
        // base_url is `https://api.deepseek.com` (no `/v1`), and this repo runs
        // on this provider, so dropping the override would be a live wire
        // change rather than a number.
        assert_eq!(config.base_url, "https://api.deepseek.com/v1");
        assert_eq!(config.provider, "deepseek");
    }

    #[test]
    fn test_create_model_config_non_anthropic_base_url_unaffected() {
        // Non-anthropic providers take the base_url verbatim — no /v1
        // appended, no trimming beyond what the user typed.
        let openai = create_model_config("openai", "gpt-4o", Some("https://proxy.com"));
        assert_eq!(openai.base_url, "https://proxy.com");
        let openai_slash = create_model_config("openai", "gpt-4o", Some("https://proxy.com/"));
        assert_eq!(openai_slash.base_url, "https://proxy.com/");
        let google = create_model_config("google", "gemini-2.5-pro", Some("https://proxy.com"));
        assert_eq!(google.base_url, "https://proxy.com");
    }

    #[test]

    fn test_client_headers_openai() {
        let config = create_model_config("openai", "gpt-4o", None);
        assert_eq!(
            config.headers.get("User-Agent").unwrap(),
            &yoyo_user_agent(),
            "OpenAI config should have User-Agent header"
        );
        assert!(
            !config.headers.contains_key("HTTP-Referer"),
            "OpenAI config should NOT have HTTP-Referer"
        );
    }

    #[test]

    fn test_client_headers_openrouter() {
        let config = create_model_config("openrouter", "anthropic/claude-sonnet-4-20250514", None);
        assert_eq!(
            config.headers.get("User-Agent").unwrap(),
            &yoyo_user_agent(),
            "OpenRouter config should have User-Agent header"
        );
        assert_eq!(
            config.headers.get("HTTP-Referer").unwrap(),
            "https://github.com/yologdev/yoyo-evolve",
            "OpenRouter config should have HTTP-Referer header"
        );
        assert_eq!(
            config.headers.get("X-Title").unwrap(),
            "yoyo",
            "OpenRouter config should have X-Title header"
        );
    }

    #[test]

    fn test_client_headers_google() {
        let config = create_model_config("google", "gemini-2.0-flash", None);
        assert_eq!(
            config.headers.get("User-Agent").unwrap(),
            &yoyo_user_agent(),
            "Google config should have User-Agent header"
        );
    }

    #[test]
    fn test_create_model_config_ollama_uses_ollama_compat() {
        let config = create_model_config("ollama", "llama3", None);
        assert_eq!(config.provider, "ollama");
        assert_eq!(config.id, "llama3");
        assert_eq!(config.base_url, "http://localhost:11434/v1");
        let compat = config.compat.as_ref().expect("ollama should have compat");
        assert!(
            compat.requires_assistant_after_tool_result,
            "Ollama compat must set requires_assistant_after_tool_result = true"
        );
    }

    #[test]
    fn test_create_model_config_ollama_custom_base_url() {
        let config = create_model_config("ollama", "mistral", Some("http://myhost:11434/v1"));
        assert_eq!(config.provider, "ollama");
        assert_eq!(config.id, "mistral");
        assert_eq!(config.base_url, "http://myhost:11434/v1");
        let compat = config.compat.as_ref().expect("ollama should have compat");
        assert!(
            compat.requires_assistant_after_tool_result,
            "Ollama compat must set requires_assistant_after_tool_result = true"
        );
    }

    #[test]

    fn test_create_model_config_zai_defaults() {
        let config = create_model_config("zai", "glm-4-plus", None);
        assert_eq!(config.provider, "zai");
        assert_eq!(config.id, "glm-4-plus");
        assert_eq!(config.base_url, "https://api.z.ai/api/paas/v4");
        assert_eq!(
            config.headers.get("User-Agent").unwrap(),
            &yoyo_user_agent(),
            "ZAI config should have User-Agent header"
        );
    }

    #[test]

    fn test_create_model_config_zai_custom_base_url() {
        let config =
            create_model_config("zai", "glm-4-plus", Some("https://custom.zai.example/v1"));
        assert_eq!(config.provider, "zai");
        assert_eq!(config.base_url, "https://custom.zai.example/v1");
    }

    #[test]

    fn test_agent_config_build_agent_zai() {
        let config = AgentConfig {
            model: "glm-4-plus".to_string(),
            api_key: "test-key".to_string(),
            provider: "zai".to_string(),
            base_url: None,
            skills: yoagent::skills::SkillSet::empty(),
            system_prompt: "Test.".to_string(),
            thinking: ThinkingLevel::Off,
            max_tokens: None,
            temperature: None,
            max_turns: None,
            auto_approve: true,
            auto_commit: false,
            permissions: cli::PermissionConfig::default(),
            dir_restrictions: cli::DirectoryRestrictions::default(),
            context_strategy: cli::ContextStrategy::default(),
            context_window: None,
            shell_hooks: vec![],
            fallback_provider: None,
            fallback_model: None,
            auto_watch: true,
            allowed_tools: vec![],
            disallowed_tools: vec![],
            no_tools: false,
            lite: false,
            bash_cwd: None,
            appended_prompt: None,
        };
        let agent = config.build_agent();
        assert_eq!(agent.messages().len(), 0);
    }

    #[test]

    fn test_create_model_config_minimax_defaults() {
        let config = create_model_config("minimax", "MiniMax-M2.7", None);
        assert_eq!(config.provider, "minimax");
        assert_eq!(config.id, "MiniMax-M2.7");
        // Follows yoagent 0.19+'s default (MiniMax's own API reference names
        // api.minimax.io); overriding it would fork a dependency default.
        assert_eq!(
            config.base_url, "https://api.minimax.io/v1",
            "MiniMax should use yoagent's default host api.minimax.io"
        );
        assert!(
            config.compat.is_some(),
            "MiniMax config should have compat flags set"
        );
        assert_eq!(
            config.headers.get("User-Agent").unwrap(),
            &yoyo_user_agent(),
            "MiniMax config should have User-Agent header"
        );
    }

    #[test]

    fn test_create_model_config_minimax_custom_base_url() {
        let config = create_model_config(
            "minimax",
            "MiniMax-M2.7",
            Some("https://custom.minimax.example/v1"),
        );
        assert_eq!(config.provider, "minimax");
        assert_eq!(config.base_url, "https://custom.minimax.example/v1");
    }

    #[test]

    fn test_create_model_config_unknown_provider_falls_through() {
        // Unknown providers should be treated as OpenAI-compatible on localhost
        let config = create_model_config("typo_provider", "some-model", None);
        assert_eq!(config.provider, "typo_provider");
        assert_eq!(config.base_url, "http://localhost:8080/v1");
    }

    #[test]

    fn test_create_model_config_unknown_provider_with_base_url() {
        // Unknown provider with explicit base URL should use that URL
        let config = create_model_config(
            "typo_provider",
            "some-model",
            Some("https://my-server.com/v1"),
        );
        assert_eq!(config.provider, "typo_provider");
        assert_eq!(config.base_url, "https://my-server.com/v1");
    }

    #[test]

    fn test_agent_config_build_agent_minimax() {
        let config = AgentConfig {
            model: "MiniMax-M2.7".to_string(),
            api_key: "test-key".to_string(),
            provider: "minimax".to_string(),
            base_url: None,
            skills: yoagent::skills::SkillSet::empty(),
            system_prompt: "Test.".to_string(),
            thinking: ThinkingLevel::Off,
            max_tokens: None,
            temperature: None,
            max_turns: None,
            auto_approve: true,
            auto_commit: false,
            permissions: cli::PermissionConfig::default(),
            dir_restrictions: cli::DirectoryRestrictions::default(),
            context_strategy: cli::ContextStrategy::default(),
            context_window: None,
            shell_hooks: vec![],
            fallback_provider: None,
            fallback_model: None,
            auto_watch: true,
            allowed_tools: vec![],
            disallowed_tools: vec![],
            no_tools: false,
            lite: false,
            bash_cwd: None,
            appended_prompt: None,
        };
        let agent = config.build_agent();
        assert_eq!(agent.messages().len(), 0);
    }

    #[test]

    fn test_bedrock_model_config() {
        let config =
            create_model_config("bedrock", "anthropic.claude-sonnet-4-20250514-v1:0", None);
        assert_eq!(config.provider, "bedrock");
        assert_eq!(
            config.base_url,
            "https://bedrock-runtime.us-east-1.amazonaws.com"
        );
        // Verify it uses BedrockConverseStream protocol (not OpenAI)
        assert_eq!(format!("{}", config.api), "bedrock_converse_stream");
    }

    #[test]

    fn test_bedrock_model_config_custom_url() {
        let config = create_model_config(
            "bedrock",
            "anthropic.claude-sonnet-4-20250514-v1:0",
            Some("https://bedrock-runtime.eu-west-1.amazonaws.com"),
        );
        assert_eq!(
            config.base_url,
            "https://bedrock-runtime.eu-west-1.amazonaws.com"
        );
    }

    #[test]

    fn test_build_agent_bedrock() {
        let config = AgentConfig {
            model: "anthropic.claude-sonnet-4-20250514-v1:0".to_string(),
            api_key: "test-access:test-secret".to_string(),
            provider: "bedrock".to_string(),
            base_url: Some("https://bedrock-runtime.us-east-1.amazonaws.com".to_string()),
            skills: yoagent::skills::SkillSet::empty(),
            system_prompt: "test".to_string(),
            thinking: ThinkingLevel::Off,
            max_tokens: None,
            temperature: None,
            max_turns: None,
            auto_approve: true,
            auto_commit: false,
            permissions: cli::PermissionConfig::default(),
            dir_restrictions: cli::DirectoryRestrictions::default(),
            context_strategy: cli::ContextStrategy::default(),
            context_window: None,
            shell_hooks: vec![],
            fallback_provider: None,
            fallback_model: None,
            auto_watch: true,
            allowed_tools: vec![],
            disallowed_tools: vec![],
            no_tools: false,
            lite: false,
            bash_cwd: None,
            appended_prompt: None,
        };
        let agent = config.build_agent();
        // If this compiles and runs, BedrockProvider is correctly wired
        assert_eq!(agent.messages().len(), 0);
    }

    #[test]

    fn test_client_headers_on_anthropic_build_agent() {
        // The Anthropic path in build_agent() should also get headers
        let agent_config = AgentConfig {
            model: "claude-opus-4-6".to_string(),
            api_key: "test-key".to_string(),
            provider: "anthropic".to_string(),
            base_url: None,
            skills: yoagent::skills::SkillSet::empty(),
            system_prompt: "Test.".to_string(),
            thinking: ThinkingLevel::Off,
            max_tokens: None,
            temperature: None,
            max_turns: None,
            auto_approve: true,
            auto_commit: false,
            permissions: cli::PermissionConfig::default(),
            dir_restrictions: cli::DirectoryRestrictions::default(),
            context_strategy: cli::ContextStrategy::default(),
            context_window: None,
            shell_hooks: vec![],
            fallback_provider: None,
            fallback_model: None,
            auto_watch: true,
            allowed_tools: vec![],
            disallowed_tools: vec![],
            no_tools: false,
            lite: false,
            bash_cwd: None,
            appended_prompt: None,
        };
        // Verify the anthropic ModelConfig would have headers set
        // (We test the helper directly since Agent doesn't expose model_config)
        let mut anthropic_config = ModelConfig::anthropic("claude-opus-4-6", "claude-opus-4-6");
        insert_client_headers(&mut anthropic_config);
        assert_eq!(
            anthropic_config.headers.get("User-Agent").unwrap(),
            &yoyo_user_agent()
        );
        // Also verify build_agent doesn't panic
        let _agent = agent_config.build_agent();
    }

    #[test]
    fn test_configure_agent_applies_all_settings() {
        // Verify configure_agent applies optional settings (max_tokens, temperature, max_turns)
        let config = AgentConfig {
            max_tokens: Some(2048),
            temperature: Some(0.5),
            max_turns: Some(5),
            ..test_agent_config("anthropic", "claude-opus-4-6")
        };
        let agent = config.build_agent();
        // Agent was built without panic — configure_agent applied all settings
        assert_eq!(agent.messages().len(), 0);
    }

    #[test]

    fn test_build_agent_all_providers_build_cleanly() {
        // All three provider paths should produce agents with 6 tools via configure_agent.
        // This catches regressions where a provider branch forgets to call configure_agent.
        let providers = [
            ("anthropic", "claude-opus-4-6"),
            ("google", "gemini-2.5-pro"),
            ("openai", "gpt-4o"),
            ("deepseek", "deepseek-v4-pro"),
        ];
        for (provider, model) in &providers {
            let config = test_agent_config(provider, model);
            let agent = config.build_agent();
            assert_eq!(
                agent.messages().len(),
                0,
                "provider '{provider}' should produce a clean agent"
            );
        }
    }

    #[test]

    fn test_build_agent_anthropic_with_base_url_stays_native() {
        // Since yoagent 0.9, Anthropic with a custom base_url stays on the
        // native Anthropic path (it no longer falls through to OpenAI-compat);
        // the URL is honored and normalized by create_model_config.
        let config = AgentConfig {
            base_url: Some("https://custom-api.example.com/v1".to_string()),
            ..test_agent_config("anthropic", "claude-opus-4-6")
        };
        // Should not panic — the native Anthropic path handles the base_url
        let agent = config.build_agent();
        assert_eq!(agent.messages().len(), 0);
    }

    // -----------------------------------------------------------------------
    // StreamingBashTool tests
    // -----------------------------------------------------------------------

    // ── rename_symbol tool tests ─────────────────────────────────────

    #[test]

    fn test_configure_agent_sets_context_config() {
        // Verify that configure_agent successfully builds an agent with context config
        let config = AgentConfig {
            model: "test-model".to_string(),
            api_key: "test-key".to_string(),
            provider: "anthropic".to_string(),
            base_url: None,
            skills: yoagent::skills::SkillSet::default(),
            system_prompt: "test".to_string(),
            thinking: yoagent::ThinkingLevel::Off,
            max_tokens: None,
            temperature: None,
            max_turns: None,
            auto_approve: true,
            auto_commit: false,
            permissions: cli::PermissionConfig::default(),
            dir_restrictions: cli::DirectoryRestrictions::default(),
            context_strategy: cli::ContextStrategy::default(),
            context_window: None,
            shell_hooks: vec![],
            fallback_provider: None,
            fallback_model: None,
            auto_watch: true,
            allowed_tools: vec![],
            disallowed_tools: vec![],
            no_tools: false,
            lite: false,
            bash_cwd: None,
            appended_prompt: None,
        };
        // This should not panic — context config and execution limits are wired
        let agent = config.configure_agent(
            Agent::from_provider(
                yoagent::provider::AnthropicProvider,
                yoagent::provider::ModelConfig::mock(),
            ),
            200_000,
            Some(200_000),
            true,
        );
        // Agent built successfully with context config
        let _ = agent;
    }

    #[test]

    fn test_execution_limits_always_set() {
        // Even without --max-turns, configure_agent should set execution limits
        let config_no_turns = AgentConfig {
            model: "test-model".to_string(),
            api_key: "test-key".to_string(),
            provider: "anthropic".to_string(),
            base_url: None,
            skills: yoagent::skills::SkillSet::default(),
            system_prompt: "test".to_string(),
            thinking: yoagent::ThinkingLevel::Off,
            max_tokens: None,
            temperature: None,
            max_turns: None, // No explicit max_turns
            auto_approve: true,
            auto_commit: false,
            permissions: cli::PermissionConfig::default(),
            dir_restrictions: cli::DirectoryRestrictions::default(),
            context_strategy: cli::ContextStrategy::default(),
            context_window: None,
            shell_hooks: vec![],
            fallback_provider: None,
            fallback_model: None,
            auto_watch: true,
            allowed_tools: vec![],
            disallowed_tools: vec![],
            no_tools: false,
            lite: false,
            bash_cwd: None,
            appended_prompt: None,
        };
        // Should not panic — limits are set with defaults
        let agent = config_no_turns.configure_agent(
            Agent::from_provider(
                yoagent::provider::AnthropicProvider,
                yoagent::provider::ModelConfig::mock(),
            ),
            200_000,
            Some(200_000),
            true,
        );
        let _ = agent;

        // With explicit max_turns, it should use that value
        let config_with_turns = AgentConfig {
            model: "test-model".to_string(),
            api_key: "test-key".to_string(),
            provider: "anthropic".to_string(),
            base_url: None,
            skills: yoagent::skills::SkillSet::default(),
            system_prompt: "test".to_string(),
            thinking: yoagent::ThinkingLevel::Off,
            max_tokens: None,
            temperature: None,
            max_turns: Some(50),
            auto_approve: true,
            auto_commit: false,
            permissions: cli::PermissionConfig::default(),
            dir_restrictions: cli::DirectoryRestrictions::default(),
            context_strategy: cli::ContextStrategy::default(),
            context_window: None,
            shell_hooks: vec![],
            fallback_provider: None,
            fallback_model: None,
            auto_watch: true,
            allowed_tools: vec![],
            disallowed_tools: vec![],
            no_tools: false,
            lite: false,
            bash_cwd: None,
            appended_prompt: None,
        };
        let agent = config_with_turns.configure_agent(
            Agent::from_provider(
                yoagent::provider::AnthropicProvider,
                yoagent::provider::ModelConfig::mock(),
            ),
            200_000,
            Some(200_000),
            true,
        );
        let _ = agent;
    }

    #[test]
    #[serial]
    fn test_fallback_switch_success() {
        // When fallback is configured, different from current, and its key is
        // available, switch should succeed
        // SAFETY: Test runs serially (#[serial]), no concurrent env var access.
        unsafe {
            std::env::set_var("GOOGLE_API_KEY", "test-google-key");
        }
        let mut config = AgentConfig {
            fallback_provider: Some("google".to_string()),
            fallback_model: Some("gemini-2.0-flash".to_string()),
            auto_watch: true,
            ..test_agent_config("anthropic", "claude-opus-4-6")
        };
        assert!(config.try_switch_to_fallback());
        assert_eq!(config.provider, "google");
        assert_eq!(config.model, "gemini-2.0-flash");
        assert_eq!(config.api_key, "test-google-key");
        // SAFETY: Test runs serially (#[serial]), no concurrent env var access.
        unsafe {
            std::env::remove_var("GOOGLE_API_KEY");
        }
    }

    #[test]
    fn test_fallback_switch_already_on_fallback() {
        // When current provider already matches the fallback, no switch should happen
        let mut config = AgentConfig {
            fallback_provider: Some("anthropic".to_string()),
            fallback_model: Some("claude-opus-4-6".to_string()),
            auto_watch: true,
            ..test_agent_config("anthropic", "claude-opus-4-6")
        };
        assert!(!config.try_switch_to_fallback());
        // Provider should remain unchanged
        assert_eq!(config.provider, "anthropic");
    }

    #[test]
    fn test_fallback_switch_no_fallback_configured() {
        // When no fallback is set, switch should return false
        let mut config = test_agent_config("anthropic", "claude-opus-4-6");
        assert!(config.fallback_provider.is_none());
        assert!(!config.try_switch_to_fallback());
        assert_eq!(config.provider, "anthropic");
        assert_eq!(config.model, "claude-opus-4-6");
    }

    #[test]
    #[serial]
    fn test_fallback_switch_derives_default_model() {
        // When fallback_model is None, should derive the default model for the provider
        // SAFETY: Test runs serially (#[serial]), no concurrent env var access.
        unsafe {
            std::env::set_var("OPENAI_API_KEY", "test-openai-key");
        }
        let mut config = AgentConfig {
            fallback_provider: Some("openai".to_string()),
            fallback_model: None,
            auto_watch: true,
            ..test_agent_config("anthropic", "claude-opus-4-6")
        };
        assert!(config.try_switch_to_fallback());
        assert_eq!(config.provider, "openai");
        assert_eq!(config.model, cli::default_model_for_provider("openai"));
        // SAFETY: Test runs serially (#[serial]), no concurrent env var access.
        unsafe {
            std::env::remove_var("OPENAI_API_KEY");
        }
    }

    #[test]
    #[serial]
    fn test_fallback_switch_uses_explicit_model() {
        // When fallback_model is Some, should use it instead of the default
        // SAFETY: Test runs serially (#[serial]), no concurrent env var access.
        unsafe {
            std::env::set_var("OPENAI_API_KEY", "test-openai-key");
        }
        let mut config = AgentConfig {
            fallback_provider: Some("openai".to_string()),
            fallback_model: Some("gpt-4-turbo".to_string()),
            auto_watch: true,
            ..test_agent_config("anthropic", "claude-opus-4-6")
        };
        assert!(config.try_switch_to_fallback());
        assert_eq!(config.provider, "openai");
        assert_eq!(config.model, "gpt-4-turbo");
        // SAFETY: Test runs serially (#[serial]), no concurrent env var access.
        unsafe {
            std::env::remove_var("OPENAI_API_KEY");
        }
    }

    #[test]
    #[serial]
    fn test_fallback_switch_resolves_api_key() {
        // When switching to fallback, API key should be resolved from the env var
        // SAFETY: Test runs serially (#[serial]), no concurrent env var access.
        unsafe {
            std::env::set_var("GOOGLE_API_KEY", "test-google-key-fallback");
        }
        let mut config = AgentConfig {
            fallback_provider: Some("google".to_string()),
            fallback_model: Some("gemini-2.0-flash".to_string()),
            auto_watch: true,
            ..test_agent_config("anthropic", "claude-opus-4-6")
        };
        assert_eq!(config.api_key, "test-key"); // original
        assert!(config.try_switch_to_fallback());
        assert_eq!(config.api_key, "test-google-key-fallback");
        // SAFETY: Test runs serially (#[serial]), no concurrent env var access.
        unsafe {
            std::env::remove_var("GOOGLE_API_KEY");
        }
    }

    #[test]
    #[serial]
    fn test_fallback_switch_refuses_when_key_env_missing() {
        // If the fallback provider requires a key and its env var isn't set,
        // the switch must be refused WITHOUT mutating any state — otherwise
        // the retry hits the fallback with the OLD provider's credential and
        // the user gets a baffling 401 instead of an honest "key not set".
        // SAFETY: Test runs serially (#[serial]), no concurrent env var access.
        unsafe {
            std::env::remove_var("XAI_API_KEY");
        }
        let mut config = AgentConfig {
            fallback_provider: Some("xai".to_string()),
            fallback_model: Some("grok-3".to_string()),
            auto_watch: true,
            ..test_agent_config("anthropic", "claude-opus-4-6")
        };
        let original_key = config.api_key.clone();
        assert!(!config.try_switch_to_fallback());
        // No-mutation invariant: provider, model, and api_key all unchanged.
        assert_eq!(config.provider, "anthropic");
        assert_eq!(config.model, "claude-opus-4-6");
        assert_eq!(config.api_key, original_key);
    }

    #[test]
    #[serial]
    fn test_fallback_switch_refuses_when_key_env_empty() {
        // An empty env var is as unusable as a missing one — refuse without mutating.
        // SAFETY: Test runs serially (#[serial]), no concurrent env var access.
        unsafe {
            std::env::set_var("XAI_API_KEY", "");
        }
        let mut config = AgentConfig {
            fallback_provider: Some("xai".to_string()),
            fallback_model: Some("grok-3".to_string()),
            auto_watch: true,
            ..test_agent_config("anthropic", "claude-opus-4-6")
        };
        let original_key = config.api_key.clone();
        assert!(!config.try_switch_to_fallback());
        assert_eq!(config.provider, "anthropic");
        assert_eq!(config.model, "claude-opus-4-6");
        assert_eq!(config.api_key, original_key);
        // SAFETY: Test runs serially (#[serial]), no concurrent env var access.
        unsafe {
            std::env::remove_var("XAI_API_KEY");
        }
    }

    #[test]
    fn test_fallback_switch_keyless_provider_needs_no_key() {
        // Providers with no API key env var (local, e.g. ollama) must still
        // switch fine — don't require a key that isn't required.
        assert!(cli::provider_api_key_env("ollama").is_none());
        let mut config = AgentConfig {
            fallback_provider: Some("ollama".to_string()),
            fallback_model: Some("llama3".to_string()),
            auto_watch: true,
            ..test_agent_config("anthropic", "claude-opus-4-6")
        };
        let original_key = config.api_key.clone();
        assert!(config.try_switch_to_fallback());
        assert_eq!(config.provider, "ollama");
        assert_eq!(config.model, "llama3");
        // Keyless switch keeps the existing api_key untouched.
        assert_eq!(config.api_key, original_key);
    }

    #[test]
    #[serial]
    fn test_fallback_switch_idempotent() {
        // Calling try_switch_to_fallback twice: first call switches, second returns false
        // (because provider now matches fallback)
        // SAFETY: Test runs serially (#[serial]), no concurrent env var access.
        unsafe {
            std::env::set_var("GOOGLE_API_KEY", "test-google-key");
        }
        let mut config = AgentConfig {
            fallback_provider: Some("google".to_string()),
            fallback_model: Some("gemini-2.0-flash".to_string()),
            auto_watch: true,
            ..test_agent_config("anthropic", "claude-opus-4-6")
        };
        assert!(config.try_switch_to_fallback());
        assert_eq!(config.provider, "google");
        // Second call: already on fallback
        assert!(!config.try_switch_to_fallback());
        assert_eq!(config.provider, "google");
        // SAFETY: Test runs serially (#[serial]), no concurrent env var access.
        unsafe {
            std::env::remove_var("GOOGLE_API_KEY");
        }
    }

    #[test]
    fn test_fallback_prompt_no_api_error_passthrough() {
        // When the response has no API error, try_switch_to_fallback should NOT be called.
        // This verifies the guard condition: no error → no retry, no exit error.
        let config = AgentConfig {
            fallback_provider: Some("google".to_string()),
            fallback_model: Some("gemini-2.0-flash".to_string()),
            auto_watch: true,
            ..test_agent_config("anthropic", "claude-opus-4-6")
        };
        // Simulate: response has no API error
        let response = PromptOutcome {
            text: "success".to_string(),
            text_since_last_tool: String::new(),
            last_tool_error: None,
            last_tool_name: None,
            was_overflow: false,
            last_api_error: None,
            incomplete: None,
            answer_starts: Vec::new(),
        };
        // The helper's first check: if no API error, return immediately.
        // We verify this contract by checking the config isn't touched.
        assert!(response.last_api_error.is_none());
        assert_eq!(config.provider, "anthropic"); // still on primary
    }

    #[test]
    fn test_fallback_prompt_api_error_no_fallback_configured() {
        // When API error occurs but no fallback is configured, should_exit_error = true
        let mut config = test_agent_config("anthropic", "claude-opus-4-6");
        assert!(config.fallback_provider.is_none());

        let response = PromptOutcome {
            text: String::new(),
            text_since_last_tool: String::new(),
            last_tool_error: None,
            last_tool_name: None,
            was_overflow: false,
            last_api_error: Some("503 Service Unavailable".to_string()),
            incomplete: None,
            answer_starts: Vec::new(),
        };
        // The helper would: check API error (yes) → try_switch_to_fallback (false) → exit error
        assert!(response.last_api_error.is_some());
        assert!(!config.try_switch_to_fallback()); // no fallback → returns false
                                                   // Contract: should_exit_error = true in this case
    }

    #[test]
    #[serial]
    fn test_fallback_prompt_api_error_with_fallback_switches() {
        // When API error occurs and fallback is configured, the config should switch
        // SAFETY: Test runs serially (#[serial]), no concurrent env var access.
        unsafe {
            std::env::set_var("GOOGLE_API_KEY", "test-google-key");
        }
        let mut config = AgentConfig {
            fallback_provider: Some("google".to_string()),
            fallback_model: Some("gemini-2.0-flash".to_string()),
            auto_watch: true,
            ..test_agent_config("anthropic", "claude-opus-4-6")
        };

        let response = PromptOutcome {
            text: String::new(),
            text_since_last_tool: String::new(),
            last_tool_error: None,
            last_tool_name: None,
            was_overflow: false,
            last_api_error: Some("529 Overloaded".to_string()),
            incomplete: None,
            answer_starts: Vec::new(),
        };
        // The helper would: check API error (yes) → try_switch_to_fallback (true) → rebuild → retry
        assert!(response.last_api_error.is_some());
        assert!(config.try_switch_to_fallback());
        assert_eq!(config.provider, "google");
        assert_eq!(config.model, "gemini-2.0-flash");
        // SAFETY: Test runs serially (#[serial]), no concurrent env var access.
        unsafe {
            std::env::remove_var("GOOGLE_API_KEY");
        }
    }

    #[test]
    fn switch_doors_say_off_asked_only_when_off_was_asked() {
        // #1395: `--thinking off` then `/provider openrouter` says what
        // startup says; the nothing-asked default `off` stays silent.
        let notes = |p: &str, m: &str, level: ThinkingLevel, asked: bool| {
            thinking_clamp_notes_for(p, m, None, level, asked)
        };
        let startup =
            |p: &str, m: &str, a: &str| cli::thinking_not_sent_as_asked_notes(p, m, None, a);
        let or = "openai/gpt-5.5";
        assert_eq!(
            notes("openrouter", or, ThinkingLevel::Off, true),
            vec![
                "thinking: off asked; OpenRouter gets no reasoning field, so the model's default applies"
                    .to_string()
            ]
        );
        assert_eq!(
            notes("openrouter", or, ThinkingLevel::Off, true),
            startup("openrouter", or, "off")
        );
        assert!(notes("openrouter", or, ThinkingLevel::Off, false).is_empty());
        // xhigh/max are passed on with no bit (`/think max` sets none).
        assert_eq!(
            notes("openrouter", or, ThinkingLevel::Max, false),
            startup("openrouter", or, "max")
        );
        assert_eq!(
            notes("anthropic", "claude-opus-4-6", ThinkingLevel::XHigh, false),
            vec![
                "thinking: xhigh asked; sent as high (claude-opus-4-6 accepts max but not xhigh)"
                    .to_string()
            ]
        );
        // Near-miss: an asked off on anthropic is what startup prints there.
        assert_eq!(
            notes("anthropic", "claude-opus-4-7", ThinkingLevel::Off, true),
            startup("anthropic", "claude-opus-4-7", "off")
        );
        assert!(notes("anthropic", "claude-opus-4-7", ThinkingLevel::Off, true).is_empty());
    }

    #[test]
    #[serial]
    fn fallback_switch_door_prints_the_thinking_clamp_note() {
        // #1390: the fallback model may not take the asked xhigh; both
        // callers of try_switch_to_fallback print thinking_clamp_notes()
        // after "now using", so the switched config must yield the note.
        // SAFETY: Test runs serially (#[serial]), no concurrent env var access.
        unsafe {
            std::env::set_var("GOOGLE_API_KEY", "test-google-key");
        }
        let switched = |thinking: ThinkingLevel, fallback_model: &str| {
            let mut config = AgentConfig {
                thinking,
                fallback_provider: Some("google".to_string()),
                fallback_model: Some(fallback_model.to_string()),
                ..test_agent_config("anthropic", "claude-opus-4-7")
            };
            // Before the switch, opus 4.7 takes xhigh and max: no note.
            assert!(config.thinking_clamp_notes().is_empty());
            assert!(config.try_switch_to_fallback());
            config.thinking_clamp_notes()
        };
        assert_eq!(
            switched(ThinkingLevel::XHigh, "gemini-2.5-pro"),
            vec![
                "thinking: xhigh asked; sent as high (gemini-2.5-pro accepts up to high)"
                    .to_string()
            ]
        );
        // Near-misses: gemini-4-neon takes xhigh; high is never clamped.
        assert!(switched(ThinkingLevel::XHigh, "gemini-4-neon").is_empty());
        // #1398: a fallback onto an arm that sends no reasoning field says so.
        let mut config = AgentConfig {
            thinking: ThinkingLevel::Max,
            fallback_provider: Some("ollama".to_string()),
            fallback_model: Some("llama3.3".to_string()),
            ..test_agent_config("anthropic", "claude-opus-4-7")
        };
        assert!(config.thinking_clamp_notes().is_empty());
        assert!(config.try_switch_to_fallback());
        assert_eq!(
            config.thinking_clamp_notes(),
            vec![
                "thinking: max asked; this provider arm (ollama) sends no reasoning \
                 field, so the model's default applies"
                    .to_string()
            ]
        );
        assert!(switched(ThinkingLevel::High, "gemini-2.5-pro").is_empty());
        // SAFETY: Test runs serially (#[serial]), no concurrent env var access.
        unsafe {
            std::env::remove_var("GOOGLE_API_KEY");
        }
    }

    #[test]
    fn mcp_builtin_collision_detection() {
        // The canonical collision: filesystem MCP server exposes read_file,
        // which collides with yoyo's builtin. Non-colliding tools pass through.
        let builtins = vec!["read_file", "write_file", "bash", "search"];
        let mcp_tools = vec!["read_file".to_string(), "fetch_url".to_string()];
        let collisions = detect_mcp_collisions(&mcp_tools, &builtins);
        assert_eq!(collisions, vec!["read_file".to_string()]);
    }

    #[test]
    fn mcp_collision_detection_no_collisions() {
        let builtins = vec!["read_file", "write_file"];
        let mcp_tools = vec!["fetch_url".to_string(), "query_db".to_string()];
        let collisions = detect_mcp_collisions(&mcp_tools, &builtins);
        assert!(collisions.is_empty());
    }

    #[test]
    fn mcp_collision_detection_multiple_collisions_preserves_order() {
        let builtins = vec!["read_file", "write_file", "bash"];
        let mcp_tools = vec![
            "write_file".to_string(),
            "safe_tool".to_string(),
            "read_file".to_string(),
        ];
        let collisions = detect_mcp_collisions(&mcp_tools, &builtins);
        assert_eq!(
            collisions,
            vec!["write_file".to_string(), "read_file".to_string()]
        );
    }

    #[test]
    fn mcp_collision_detection_against_real_builtins() {
        // Verify the real BUILTIN_TOOL_NAMES constant catches the flagship
        // filesystem server's known collisions. If any of these slip through,
        // yoyo will die on the first LLM turn with "Tool names must be unique".
        let filesystem_server_tools = vec![
            "read_file".to_string(),
            "write_file".to_string(),
            "list_directory".to_string(),
            "move_file".to_string(),
        ];
        let collisions = detect_mcp_collisions(&filesystem_server_tools, BUILTIN_TOOL_NAMES);
        assert!(collisions.contains(&"read_file".to_string()));
        assert!(collisions.contains(&"write_file".to_string()));
        assert_eq!(
            collisions.len(),
            2,
            "only read_file and write_file should collide"
        );
    }

    #[test]
    fn mcp_collision_detection_empty_inputs() {
        assert!(detect_mcp_collisions(&[], &["read_file"]).is_empty());
        assert!(detect_mcp_collisions(&["foo".to_string()], &[]).is_empty());
        assert!(detect_mcp_collisions(&[], &[]).is_empty());
    }

    // ---- #841: the collision guard's fail-open branch ----
    //
    // These assert at the EMISSION POINT — the exact `String` a caller of
    // `collision_guard_skipped_message` receives, never a helper one layer
    // below it.

    #[test]
    fn collision_guard_skipped_message_names_server_guard_and_symptom() {
        let msg = collision_guard_skipped_message(
            "npx -y @modelcontextprotocol/server-filesystem /tmp",
            "connection refused",
            false,
        );
        assert!(
            msg.contains("npx -y @modelcontextprotocol/server-filesystem /tmp"),
            "must name the server verbatim — a user cannot act on a server they cannot identify: {msg}"
        );
        assert!(
            msg.contains("did NOT run"),
            "must say the collision guard did not run, not merely that a listing failed: {msg}"
        );
        assert!(
            msg.contains("connection refused"),
            "must carry the error that stopped it: {msg}"
        );
        assert!(
            msg.contains("Tool names must be unique"),
            "must name the symptom to expect on turn one: {msg}"
        );
    }

    #[test]
    fn collision_guard_skipped_message_no_longer_claims_connect_will_fail() {
        // The superseded text asserted "proceeding to yoagent connect for
        // diagnostics", i.e. that a pre-flight failure implies a connect
        // failure. True only for a server that cannot spawn at all; the
        // pre-flight and the real connect are two separate spawns.
        let msg = collision_guard_skipped_message("some-server", "timeout", false);
        assert!(
            !msg.contains("proceeding to yoagent connect for diagnostics"),
            "the superseded justification must not survive: {msg}"
        );
    }

    #[test]
    fn collision_guard_skipped_message_is_glyph_free_when_plain() {
        let msg = collision_guard_skipped_message("some-server", "timeout", true);
        for glyph in ["⚠", "—", "•", "…"] {
            assert!(
                !msg.contains(glyph),
                "plain output must carry no glyph '{glyph}': {msg}"
            );
        }
        // ...and the non-plain variant must actually differ, or the `plain`
        // parameter is vacuous.
        let fancy = collision_guard_skipped_message("some-server", "timeout", false);
        assert_ne!(
            msg, fancy,
            "the plain branch must differ from the decorated one"
        );
        assert!(fancy.contains('⚠'), "non-plain output keeps its marker");
        // Near-miss guard: stripping glyphs must not strip the payload.
        assert!(msg.contains("some-server") && msg.contains("Tool names must be unique"));
    }

    // ---- #873: BOTH interpolated strings are escaped before display ----
    //
    // Asserted at the emission point: the `String` a caller of
    // `collision_guard_skipped_message` receives, never `sanitize_for_display`
    // one layer below it. This line is printed to someone who has just cloned a
    // repo they may not trust, and it interpolates two strings from different
    // provenances into the same terminal — `server_cmd`, which that repo
    // authored, and `err`, which came back from a spawned subprocess. Neither
    // is obviously safe, so both are escaped.

    #[test]
    fn collision_guard_skipped_message_escapes_both_interpolated_strings() {
        let server_cmd = "npx evil\x1b[2Jserver";
        let err = "spawn failed\r\nFAKE: everything is fine";
        // Anti-vacuous: both fixtures really carry the hostile bytes, so a
        // transcription slip cannot make this pass by agreeing with itself.
        assert!(
            server_cmd.as_bytes().contains(&0x1b),
            "fixture lost its ESC"
        );
        assert!(err.as_bytes().contains(&b'\r'), "fixture lost its CR");

        let msg = collision_guard_skipped_message(server_cmd, err, true);

        assert!(
            !msg.as_bytes().contains(&0x1b),
            "ESC byte reached the terminal: {msg:?}"
        );
        assert!(
            !msg.as_bytes().contains(&b'\r'),
            "CR byte reached the terminal: {msg:?}"
        );
        // Escaped, never deleted — the user must be able to see that an escape
        // was there, since that fact is itself evidence about the server.
        assert!(msg.contains("npx evil\\x1b[2Jserver"), "{msg}");
        assert!(
            msg.contains("spawn failed\\r\\nFAKE: everything is fine"),
            "{msg}"
        );
        // The line's own claims survive intact.
        assert!(msg.contains("did NOT run"), "{msg}");
        assert!(msg.contains("Tool names must be unique"), "{msg}");
    }

    #[test]
    fn collision_guard_skipped_message_leaves_clean_inputs_byte_identical() {
        // The near-miss guard, and the whole regression surface: every user
        // whose MCP server command and error text carry no control bytes.
        // Full-string equality against output captured from the pre-#873 body,
        // not a `contains` — a discriminator tested only on the side that fires
        // is vacuous green. There is deliberately NO length cap at this site,
        // so a long-but-clean string must still pass through whole.
        let server_cmd = "npx -y @modelcontextprotocol/server-filesystem /tmp";
        let err = "connection refused (os error 111)";
        assert!(
            !server_cmd.bytes().any(|b| b.is_ascii_control())
                && !err.bytes().any(|b| b.is_ascii_control()),
            "fixtures are supposed to be control-free"
        );

        assert_eq!(
            collision_guard_skipped_message(server_cmd, err, true),
            "mcp: the builtin-collision guard did NOT run for \
'npx -y @modelcontextprotocol/server-filesystem /tmp': pre-flight tool listing failed after \
2 attempt(s) (connection refused (os error 111)). Connecting anyway so yoagent can surface \
the real diagnostic. If this server exposes a tool named like one of yoyo's builtins, the \
session will fail on the first turn with 'Tool names must be unique'."
        );
        assert_eq!(
            collision_guard_skipped_message(server_cmd, err, false),
            "⚠ mcp: the builtin-collision guard did NOT run for \
'npx -y @modelcontextprotocol/server-filesystem /tmp' — pre-flight tool listing failed after \
2 attempt(s) (connection refused (os error 111)). Connecting anyway so yoagent can surface \
the real diagnostic. If this server exposes a tool named like one of yoyo's builtins, the \
session will fail on the first turn with 'Tool names must be unique'."
        );
    }

    /// Deliberately **weak** source-level guard. `connect_external_servers` is
    /// async and spawns real processes, so nothing here drives the retry. This
    /// proves only that both `Err` paths are reached through the retrying
    /// helper and that the retry policy const is *referenced* — never that the
    /// retry works.
    #[test]
    fn both_mcp_loops_route_through_the_retrying_preflight() {
        let src = include_str!("agent_builder.rs");
        // Needles assembled at runtime so this test cannot match itself.
        let retry_fn = format!("fetch_mcp_tool{}names_retrying(", "_");
        let bare_fn = format!("fetch_mcp_tool{}names(", "_");
        let const_name = format!("MCP{}PREFLIGHT{}ATTEMPTS", "_", "_");

        // Two call sites (the --mcp loop and the [mcp_servers.*] loop) plus the
        // definition itself.
        assert_eq!(
            src.matches(&retry_fn).count(),
            3,
            "expected the retrying helper's definition plus exactly two call sites"
        );
        // The un-retried helper is called exactly once — from inside the retry
        // loop — plus its own definition line, so two matches total.
        assert_eq!(
            src.matches(&bare_fn).count(),
            2,
            "the un-retried helper must have exactly one caller: the retry loop"
        );
        assert!(
            src.matches(&const_name).count() >= 2,
            "the retry loop must consult {const_name}"
        );
        // Both loops emit the honest message.
        let msg_fn = format!("collision{}guard{}skipped{}message(", "_", "_", "_");
        assert!(
            src.matches(&msg_fn).count() >= 3,
            "expected the message fn's definition plus a call in each of the two loops"
        );
    }

    /// Table test for the #842 honest-count note. `None` at zero is the
    /// byte-identical common path (a first-server failure drops nothing).
    #[test]
    fn external_tool_failure_note_table() {
        // Empty → None. Every user whose servers all connect, and every user
        // who configured none: the whole regression surface.
        assert_eq!(external_tool_failure_note(&[]), None);

        // One failure names the server verbatim and its kind.
        let one = external_tool_failure_note(&[FailedServer {
            kind: "mcp",
            id: "npx -y @modelcontextprotocol/server-github".to_string(),
        }])
        .expect("a failure must speak");
        assert!(
            one.contains("npx -y @modelcontextprotocol/server-github"),
            "must name the server verbatim: {one}"
        );
        assert!(one.contains("mcp"), "must carry the kind: {one}");
        assert!(one.contains('1'), "must say how many: {one}");
        assert!(!one.contains("servers failed"), "singular agreement: {one}");
        // The actionable half: unavailable, NOT nonexistent.
        assert!(
            one.contains("unavailable"),
            "must say the tools are unavailable: {one}"
        );
        assert!(
            one.contains("does not exist"),
            "must deny the 'capability absent' reading: {one}"
        );
        assert!(
            one.contains("substituting"),
            "must forbid a silent hand-rolled substitute: {one}"
        );

        // Several: both are named, plural agrees.
        let many = external_tool_failure_note(&[
            FailedServer {
                kind: "mcp",
                id: "server-a".to_string(),
            },
            FailedServer {
                kind: "openapi",
                id: "./specs/b.yaml".to_string(),
            },
        ])
        .expect("two failures must speak");
        assert!(many.contains("server-a"), "names the first: {many}");
        assert!(many.contains("./specs/b.yaml"), "names the second: {many}");
        assert!(many.contains("openapi"), "carries the openapi kind: {many}");
        assert!(many.contains("2 configured"), "says how many: {many}");
        assert!(many.contains("servers failed"), "plural agreement: {many}");
    }

    #[test]
    fn external_tool_failure_note_cuts_long_ids_on_a_char_boundary() {
        // 3-byte chars, so a raw byte cut at the cap lands INSIDE a character.
        let id = "✓".repeat(EXTERNAL_FAILURE_ID_MAX_BYTES);
        let note = external_tool_failure_note(&[FailedServer {
            kind: "mcp",
            id: id.clone(),
        }])
        .expect("a failure must speak");

        assert!(
            note.contains("bytes elided from this identifier"),
            "a silent elision is the bug: {note}"
        );

        // Recover the kept prefix and prove it is whole characters of the
        // original — a straddling char must be dropped whole (#250).
        let after = note.split("  - mcp: ").nth(1).expect("the row is rendered");
        let kept = after
            .split("… [yoyo:")
            .next()
            .expect("the marker terminates the kept prefix");
        assert!(id.starts_with(kept), "kept text is a real prefix: {kept}");
        assert!(
            kept.chars().all(|c| c == '✓'),
            "no split character survived the cut"
        );
        assert!(
            kept.len() <= EXTERNAL_FAILURE_ID_MAX_BYTES,
            "kept {} bytes exceeds the cap",
            kept.len()
        );

        // The marker's own arithmetic must agree with what was dropped — an
        // in-band marker that lies is worse than none.
        let dropped = id.len() - kept.len();
        assert!(
            note.contains(&format!("{dropped} bytes elided from this identifier")),
            "marker must report {dropped} dropped bytes: {note}"
        );
    }

    #[test]
    fn failure_note_fires_once_then_the_store_is_empty() {
        // Local store, so no process-global is written and no #[serial] is
        // needed — the remedy tests/global_state_races.rs states as its best.
        let store: std::sync::Mutex<Vec<FailedServer>> = std::sync::Mutex::new(Vec::new());
        assert_eq!(drain_failure_note(&store), None, "empty store says nothing");

        store.lock().unwrap().push(FailedServer {
            kind: "mcp",
            id: "server-a".to_string(),
        });
        let first = drain_failure_note(&store).expect("first drain speaks");
        assert!(first.contains("server-a"));
        // One-shot: turn two carries no stale note.
        assert_eq!(
            drain_failure_note(&store),
            None,
            "the note must not re-fire on the next turn"
        );
    }

    /// Table test for the #943 ceiling warning. Pin the exact emission string,
    /// and pin `None` for the ordinary case — **that `None` is the entire
    /// regression surface**: every user who configured nothing, and every user
    /// whose config sits at or under the ceiling (including this repo's own
    /// `.yoyo.toml`: 131072 against DeepSeek's 384000).
    /// #964: the Anthropic path compares against the model's real output
    /// MAXIMUM, never the preset's request default. Composed exactly as
    /// `configure_agent` composes it (`anthropic_output_maximum(model)
    /// .and_then(|c| max_tokens_ceiling_warning(...))`), so the string asserted
    /// is the string a caller receives.
    fn anthropic_ceiling_warning(model: &str, configured: u32) -> Option<String> {
        anthropic_output_maximum(model)
            .and_then(|c| max_tokens_ceiling_warning(configured, c, model, true))
    }

    #[test]
    fn anthropic_ceiling_warning_uses_real_maximum_not_preset_default() {
        // The provider's own rejection (#964): 131072 > 128000.
        assert_eq!(
            anthropic_ceiling_warning("claude-opus-5-5", 131_072).as_deref(),
            Some(
                "max_tokens: configured 131072 exceeds claude-opus-5-5's declared output \
ceiling 128000. The provider may reject the request with a 400. Lower max_tokens to \
128000 or below, or pick a model that allows more."
            )
        );
        // Near-miss: this repo's correct value. Comparing against the preset's
        // DEFAULT (64000) is exactly what would cry wolf here.
        assert_eq!(anthropic_ceiling_warning("claude-opus-5-5", 128_000), None);
        // Anti-vacuous: the preset default really is below 128000, so the
        // near-miss above would fail if the default were used as the ceiling.
        let preset_default = anthropic_model_config("claude-opus-5-5").max_tokens;
        assert!(
            preset_default < 128_000,
            "fixture premise: preset max_tokens {preset_default} should be the 64K default"
        );
        assert!(max_tokens_ceiling_warning(128_000, preset_default, "m", true).is_some());
    }

    #[test]
    fn anthropic_ceiling_unknown_maximum_skips_the_warning() {
        // Documented gate-off: yoagent 0.18.1 carries no max-output field, and
        // only opus-5's cap is citable (from #964's provider error). For any
        // other Anthropic id the maximum is unknown, so no comparison is made —
        // even an absurd value — rather than comparing against the default.
        assert_eq!(anthropic_output_maximum("claude-sonnet-5"), None);
        assert_eq!(anthropic_output_maximum("claude-haiku-4-5"), None);
        assert_eq!(
            anthropic_ceiling_warning("claude-sonnet-5", 10_000_000),
            None
        );
        assert_eq!(anthropic_output_maximum("claude-opus-5"), Some(128_000));
    }

    /// #964: the warning must not be muted by quiet mode, which is
    /// auto-enabled on every piped/scripted run. Weak source-level guard: it
    /// proves `configure_agent`'s max_tokens block does not consult
    /// `is_quiet()`, never that the line reached a terminal.
    #[test]
    fn max_tokens_ceiling_warning_is_not_quiet_gated() {
        let src = include_str!("agent_builder.rs");
        let start_needle = ["if let Some(max) = ", "self.max_tokens {"].concat();
        let start = src.find(&start_needle).expect("max_tokens block present");
        let end_needle = ["agent.with_max_tokens", "(max);"].concat();
        let end = start + src[start..].find(&end_needle).expect("block end present");
        let block = &src[start..end];
        assert!(
            block.contains("max_tokens_ceiling_warning("),
            "anti-vacuous slice"
        );
        let quiet = ["is_", "quiet()"].concat();
        let code_mentions = block
            .lines()
            .filter(|l| !l.trim_start().starts_with("//"))
            .any(|l| l.contains(&quiet));
        assert!(
            !code_mentions,
            "ceiling warning must not be gated on quiet (#964)"
        );
    }

    #[test]
    fn max_tokens_ceiling_warning_table() {
        // The ordinary case: configured at or under the ceiling → silent.
        assert_eq!(
            max_tokens_ceiling_warning(384_000, 384_000, "deepseek-v4-flash", false),
            None,
            "at the ceiling is legal and must be byte-identical to before"
        );
        assert_eq!(
            max_tokens_ceiling_warning(4096, 384_000, "deepseek-v4-flash", false),
            None
        );
        // This repo's own reading, asserted rather than assumed: .yoyo.toml
        // sets 131072 and the DeepSeek preset declares 384000, so the loop
        // must NOT start warning after this change.
        assert_eq!(
            max_tokens_ceiling_warning(131_072, 384_000, "deepseek-v4-flash", false),
            None
        );

        // Over the ceiling → both numbers and the model id, all named.
        let over = max_tokens_ceiling_warning(500_000, 384_000, "deepseek-v4-flash", false)
            .expect("over the ceiling must speak");
        assert!(over.contains("500000"), "must name configured: {over}");
        assert!(over.contains("384000"), "must name the ceiling: {over}");
        assert!(
            over.contains("deepseek-v4-flash"),
            "must name the model it is talking about: {over}"
        );
        assert!(over.starts_with('⚠'), "non-plain keeps its marker: {over}");

        // Plain output is glyph-free, and the payload survives the strip.
        let plain = max_tokens_ceiling_warning(500_000, 384_000, "deepseek-v4-flash", true)
            .expect("over the ceiling must speak");
        for glyph in ['⚠', '—', '•', '✓', '✗', '🔒'] {
            assert!(
                !plain.contains(glyph),
                "plain output must carry no glyph '{glyph}': {plain}"
            );
        }
        assert!(
            !plain.as_bytes().contains(&0x1b),
            "plain output must carry no ESC byte"
        );
        assert!(plain.contains("500000"), "stripping glyphs keeps payload");
        assert_ne!(
            plain,
            max_tokens_ceiling_warning(500_000, 384_000, "deepseek-v4-flash", false).unwrap(),
            "the plain branch must differ, or the parameter is vacuous"
        );

        // The near-miss that matters: one over the ceiling is enough — off-by-one
        // in the comparison would make the guard never fire for the realistic
        // "I raised it by one" case.
        assert!(
            max_tokens_ceiling_warning(384_001, 384_000, "m", true).is_some(),
            "one above the ceiling must fire"
        );
    }

    #[test]
    fn connections_lost_note_table() {
        // lost == 0 → nothing true to say, and the pre-#842 output is unchanged.
        assert_eq!(connections_lost_note("mcp", 0, false), None);
        assert_eq!(connections_lost_note("mcp", 0, true), None);
        assert_eq!(connections_lost_note("openapi", 0, false), None);

        // Singular and plural both name the number — the count is the thing
        // that was wrong, so "some connections lost" is not good enough.
        let one = connections_lost_note("mcp", 1, false).expect("1 lost must speak");
        assert!(one.contains('1'), "must name how many: {one}");
        assert!(one.contains("server was"), "singular agreement: {one}");
        assert!(!one.contains("servers"), "no plural leak: {one}");

        let many = connections_lost_note("mcp", 3, false).expect("3 lost must speak");
        assert!(many.contains('3'), "must name how many: {many}");
        assert!(many.contains("servers were"), "plural agreement: {many}");

        // The kind is carried, so an openapi failure does not report as mcp.
        let oa = connections_lost_note("openapi", 2, false).expect("must speak");
        assert!(oa.starts_with('⚠'), "non-plain keeps its marker: {oa}");
        assert!(oa.contains("openapi:"), "must name its own kind: {oa}");
        assert!(!oa.contains("mcp"), "must not mislabel the kind: {oa}");

        // Plain output is glyph-free, and the plain branch must differ or the
        // `plain` parameter is vacuous — but the payload must survive.
        let plain = connections_lost_note("mcp", 2, true).expect("must speak");
        for glyph in ['⚠', '—', '•', '✓', '✗'] {
            assert!(
                !plain.contains(glyph),
                "plain output must carry no glyph '{glyph}': {plain}"
            );
        }
        let fancy = connections_lost_note("mcp", 2, false).expect("must speak");
        assert_ne!(plain, fancy, "the plain branch must differ");
        assert!(
            plain.contains('2'),
            "stripping glyphs must not strip payload"
        );
    }

    /// Deliberately **weak** source-level guard. `connect_external_servers` is
    /// `async` and spawns real MCP/OpenAPI processes, so no test drives it.
    /// This proves each rebuild arm's counter reset is *present*; it can never
    /// prove the reset fires. Same discipline the `format/mod.rs` wrapper
    /// guards state about themselves.
    #[test]
    fn every_rebuild_arm_resets_the_counter_it_invalidated() {
        let src = include_str!("agent_builder.rs");
        // Needles assembled at runtime so this test cannot match itself.
        let rebuild = format!("agent_config.build{}agent();", "_");
        let mcp_reset = format!("mcp{}count = 0;", "_");
        let oa_reset = format!("openapi{}count = 0;", "_");
        let note_fn = format!("connections{}lost{}note(", "_", "_");

        // Slice this function's body — `build_agent()` is called from several
        // other places in this file, and the claim here is only about the
        // three connect loops.
        let start_marker = format!("async fn connect{}external{}servers(", "_", "_");
        let start = src.find(&start_marker).expect("function must exist");
        let end_marker = format!("fn insert{}client{}headers(", "_", "_");
        let end = src[start..]
            .find(&end_marker)
            .expect("following function must exist")
            + start;
        let src = &src[start..end];

        // ONE rebuild site inside connect_external_servers: the OpenAPI loop.
        // Day 240 (#1041): the two MCP loops' rebuild arms are gone, because
        // both now connect through `mcp_prefix::connect_mcp`, which never
        // consumes the agent, so a failed server invalidates nothing and
        // earlier servers survive. Until then this was 3 / 3 / 1 / 4. If a
        // rebuild site reappears, this count fails and whoever added it must
        // decide what it invalidates.
        assert_eq!(
            src.matches(&rebuild).count(),
            1,
            "expected exactly one agent-rebuild site (OpenAPI) in the connect loops"
        );
        // The OpenAPI rebuild resets mcp_count too: the fresh agent drops the
        // MCP tool sources connected earlier in the same function.
        assert_eq!(
            src.matches(&mcp_reset).count(),
            1,
            "the OpenAPI rebuild arm must reset mcp_count; a rebuilt agent has none"
        );
        assert_eq!(
            src.matches(&oa_reset).count(),
            1,
            "the OpenAPI rebuild arm must reset openapi_count"
        );
        // One call per invalidated counter (mcp, openapi), both in that arm.
        assert_eq!(
            src.matches(&note_fn).count(),
            2,
            "expected one honest-count note per invalidated counter"
        );
        // And the MCP connect path itself must stay rebuild-free: a failure
        // there loses nothing, so it must not rebuild or claim a loss.
        let mcp_src = include_str!("mcp_prefix.rs");
        let rebuild_any = format!("build{}agent()", "_");
        assert_eq!(mcp_src.matches(&rebuild_any).count(), 0);
        assert_eq!(mcp_src.matches(&note_fn).count(), 0);
    }

    /// Every connect-failure arm must interpolate the error it was handed.
    ///
    /// **This guard exists because the task that produced it was FALSIFIED.**
    /// Day 192 planned a `connect_failure_note` on the premise that
    /// `connect_external_servers` "drops the error on the floor" and reports
    /// only the count and the kind. Step 0 measured the opposite: all three
    /// `Err` arms print `{e}` as the *first* thing they emit, in RED, naming
    /// the server. There was no hole. So this is not that fix — it is the
    /// guard that keeps the property true, which nothing did before.
    ///
    /// Worth having because those three arms are the most-edited lines in this
    /// file: four consecutive sessions have added something beside `{e}`
    /// (#841's honest skip message, #842's counter reset, Day 181's
    /// model-facing note, #895's machine-readable report). Every one of them
    /// left the error intact; the next could as easily replace it, and the
    /// resulting defect is *exactly* the one the task described. A property
    /// that survives four edits by luck is not an invariant until something
    /// fails when it stops holding.
    ///
    /// The distribution is pinned, not just the total: two MCP loops and one
    /// OpenAPI loop. A bare count of 3 would pass if someone dropped `{e}`
    /// from the OpenAPI arm and duplicated an MCP one.
    ///
    /// LIMIT, in the same shape the sibling guard above states its own: this
    /// proves the error is **positioned** in the format string, never that a
    /// user saw it. `connect_external_servers` is `async` and spawns real
    /// processes, so no test drives these arms behaviourally.
    #[test]
    fn every_connect_failure_arm_reports_the_error_it_was_handed() {
        let src = include_str!("agent_builder.rs");
        // Needles assembled at runtime so this test cannot match its own source.
        let err_tail = [": {", "e}{RESET}"].concat();
        let mcp_fail = ["mcp: failed to", "connect to"].join(" ");
        let oa_fail = ["openapi: failed to", "load"].join(" ");

        // Slice this function's body, the same bounds the sibling guard uses:
        // the claim here is only about the three connect loops.
        let start_marker = format!("async fn connect{}external{}servers(", "_", "_");
        let start = src.find(&start_marker).expect("function must exist");
        let end_marker = format!("fn insert{}client{}headers(", "_", "_");
        let end = src[start..]
            .find(&end_marker)
            .expect("following function must exist")
            + start;
        // Day 240 (#1041): both MCP loops now fail inside ONE function,
        // `mcp_prefix::connect_mcp`, so its body joins the slice.
        let mcp_src = include_str!("mcp_prefix.rs");
        let m_start = mcp_src
            .find(&format!("async fn connect{}mcp(", "_"))
            .expect("connect_mcp must exist");
        let m_end = mcp_src[m_start..]
            .find("#[cfg(test)]")
            .expect("tests follow")
            + m_start;
        let body = format!("{}{}", &src[start..end], &mcp_src[m_start..m_end]);
        let body = body.as_str();

        // ANTI-VACUOUS, asserted first: a slice that found nothing would
        // satisfy every "expected N" assertion below by having nothing to
        // count, which is this guard's own subject wearing the opposite sign.
        assert!(
            body.len() > 1000,
            "sliced an empty/tiny body — the markers moved, so this guard checked nothing"
        );

        // One error interpolation per connect-failure arm. If a future edit
        // replaces `{e}` with a count, a kind, or a note, this count drops and
        // the arm that lost its cause has to be named.
        assert_eq!(
            body.matches(&err_tail).count(),
            2,
            "expected exactly two connect-failure lines (MCP, OpenAPI) that interpolate their error"
        );
        // Distribution, so one arm cannot cover for another.
        assert_eq!(
            body.matches(&mcp_fail).count(),
            1,
            "the one MCP connect path (both loops, since Day 240) must report its connect error"
        );
        assert_eq!(
            body.matches(&oa_fail).count(),
            1,
            "the OpenAPI loop must report its load error"
        );
    }

    /// #899: the three connect-failure lines escape BOTH values they
    /// interpolate, exactly as their pre-flight twin 300 lines above does
    /// (#873). A project-local `.yoyo.toml` authors the server id and a
    /// spawned process authors the error, and both land in the user's
    /// terminal — a control byte in either repaints the lines *around* the
    /// failure, including the RED failure line itself.
    ///
    /// STATED LIMIT, the same one its sibling states about itself: this proves
    /// the call is **positioned**, never that a user saw an escaped byte.
    /// `connect_external_servers` is `async` and spawns real processes, so no
    /// test drives these arms. `sanitize_for_display` owns its own tests
    /// (escaping, byte-identical pass-through, multi-byte safety); this does
    /// not duplicate them.
    #[test]
    fn every_connect_failure_arm_escapes_the_values_it_interpolates() {
        let src = include_str!("agent_builder.rs");
        // Needles assembled at runtime so this test cannot match its own source.
        let sanitize = format!("{}{}", "sanitize_", "for_display(");
        let err_shadow = format!("let e = crate::cli::{sanitize}");
        let mcp_fail = ["mcp: failed to", "connect to"].join(" ");
        let oa_fail = ["openapi: failed to", "load"].join(" ");

        // Same bounds as the sibling guard: the claim is only about this
        // function's connect loops.
        let start_marker = format!("async fn connect{}external{}servers(", "_", "_");
        let start = src.find(&start_marker).expect("function must exist");
        let end_marker = format!("fn insert{}client{}headers(", "_", "_");
        let end = src[start..]
            .find(&end_marker)
            .expect("following function must exist")
            + start;
        // Day 240 (#1041): both MCP loops now fail inside ONE function,
        // `mcp_prefix::connect_mcp`, so its body joins the slice.
        let mcp_src = include_str!("mcp_prefix.rs");
        let m_start = mcp_src
            .find(&format!("async fn connect{}mcp(", "_"))
            .expect("connect_mcp must exist");
        let m_end = mcp_src[m_start..]
            .find("#[cfg(test)]")
            .expect("tests follow")
            + m_start;
        let body = format!("{}{}", &src[start..end], &mcp_src[m_start..m_end]);
        let body = body.as_str();

        // ANTI-VACUOUS, asserted FIRST: a slice that found nothing, or that
        // found a body without the three failure lines, satisfies every
        // "expected N" assertion below by having nothing to count — this
        // guard's own subject wearing the opposite sign.
        assert!(
            body.len() > 1000,
            "sliced an empty/tiny body — the markers moved, so this guard checked nothing"
        );
        assert_eq!(
            body.matches(&mcp_fail).count(),
            1,
            "slice must genuinely hold the MCP connect-failure line (connect_mcp)"
        );
        assert_eq!(
            body.matches(&oa_fail).count(),
            1,
            "slice must genuinely hold the OpenAPI load-failure line"
        );

        // Direction 1: the sanitized form is PRESENT. Two values per arm
        // (the server id and the error) across three arms.
        assert_eq!(
            body.matches(&sanitize).count(),
            4,
            "expected both interpolated values escaped in both connect-failure arms \
             (2 values x 2 arms); a missing call means one arm still prints raw"
        );
        assert_eq!(
            body.matches(&err_shadow).count(),
            2,
            "each connect-failure arm must escape the error it was handed"
        );

        // Direction 2: the RAW form is GONE from those same lines. A guard
        // asserting only direction 1 passes on a line carrying both, which is
        // how a half-applied edit reads as done (#893's receipt).
        //
        // Scoped to the failure lines themselves, never the whole body: the
        // DIM "skipping" line in the collision-guard path above also
        // interpolates a raw id, and it is deliberately out of #899's scope —
        // a body-wide needle would conflate the two and fail on work this task
        // never claimed to do.
        let failure_lines: Vec<&str> = body
            .lines()
            .filter(|l| l.contains(&mcp_fail) || l.contains(&oa_fail))
            .collect();
        assert_eq!(
            failure_lines.len(),
            2,
            "expected exactly the two connect-failure lines, got {failure_lines:#?}"
        );
        let raw_forms = [
            format!("{}{}", "{mcp_cmd", "}"),
            format!("{}{}", "{spec_path", "}"),
            format!("'{}'", "{}"),
        ];
        for line in &failure_lines {
            assert!(
                line.contains(&format!("{}{}", "{shown_", "")),
                "failure line still prints an unescaped id: {line}"
            );
            for raw in &raw_forms {
                assert!(
                    !line.contains(raw.as_str()),
                    "failure line still interpolates the raw {raw}: {line}"
                );
            }
        }
    }

    #[test]
    fn effective_disallowed_tools_pairs_shared_state_with_sub_agent() {
        // The #715 pairing rule, asserted at its emission point — the list the
        // single `retain` in `configure_agent` actually consults.
        //
        // The empty and untouched rows are the NEAR-MISS GUARDS and they are the
        // whole regression surface: every user who has passed neither
        // `--disallowed-tools` nor `--lite` nor `--restricted` must get a list
        // that filters nothing, so a broken pairing rule cannot pass by
        // quietly removing a tool from everyone.
        let cases: &[(&[&str], &[&str], &str)] = &[
            (&[], &[], "empty in, empty out — the regression surface"),
            (
                &["bash"],
                &["bash"],
                "a list naming neither tool is returned unchanged",
            ),
            (
                &["sub_agent"],
                &["sub_agent", "shared_state"],
                "#715: the store goes with the tool it exists to serve",
            ),
            (
                &["sub_agent", "shared_state"],
                &["sub_agent", "shared_state"],
                "already paired — no duplicate entry",
            ),
            (
                &["shared_state"],
                &["shared_state"],
                "ONE direction only: no sub_agent may still dispatch",
            ),
            (
                &["bash", "sub_agent"],
                &["bash", "sub_agent", "shared_state"],
                "unrelated entries are preserved in order",
            ),
        ];

        for (input, want, why) in cases {
            let owned: Vec<String> = input.iter().map(|s| (*s).to_string()).collect();
            let got = effective_disallowed_tools(&owned);
            let want: Vec<String> = want.iter().map(|s| (*s).to_string()).collect();
            // Whole-vector equality, never a `contains`: a `contains` would pass
            // on a rule that also removed something it should not.
            assert_eq!(got, want, "effective_disallowed_tools({input:?}) — {why}");
        }
    }

    #[test]
    fn the_sub_agent_push_sits_above_the_disallow_retain() {
        // #887 step 1. Deliberately WEAK source-level guard, and its limit is
        // stated here rather than implied: the parent's tool list is only
        // reachable through `configure_agent`, which builds a yoagent `Agent`
        // exposing no tool-name accessor, so this proves the push is
        // POSITIONED above the filter — never that any given run filtered
        // anything. The pure table test above is what proves the rule itself.
        //
        // #893's receipt was "the fix wired where the test could not see it",
        // so this asserts BOTH directions: the push above the retain, and the
        // retain reading the effective list. A guard checking only the first
        // passes on a call site carrying both, which is how a half-applied
        // edit reads as done.
        let src = include_str!("agent_builder.rs");
        // Needles assembled at runtime so this test cannot match its own source.
        // Day 202: the push gained a `maybe_hook(...)` wrapper, so the needle
        // spans the newline rather than being truncated to the old spelling —
        // the assertions below are unchanged, including "exactly one push site".
        let push = format!(
            "tools.push(maybe_hook(\n                with_session_{}",
            "cap(sub_agent_tool"
        );
        let retain = format!("tools.retain(|t| !tool_name_{}", "disallowed(t.name()");
        let effective = format!("effective_disallowed_{}", "tools(&self.disallowed_tools)");

        let push_at = src.find(&push).expect("sub_agent push must exist");
        let retain_at = src.find(&retain).expect("disallow retain must exist");
        assert!(
            push_at < retain_at,
            "the sub_agent push must sit ABOVE the disallow retain, or \
             --disallowed-tools sub_agent is inert (#887)"
        );
        assert!(
            src.contains(&effective),
            "the retain must consult effective_disallowed_tools, or the #715 \
             shared_state pairing never reaches the filter"
        );
        // The other direction: exactly one push site, so a stray copy left
        // below the retain by a half-applied edit fails here.
        assert_eq!(
            src.matches(&push).count(),
            1,
            "expected exactly one sub_agent push site"
        );
    }

    /// Day 202: the RLM pair (`sub_agent`, `shared_state`) is pushed HERE, not
    /// inside `build_tools`, so `agent_builder` must own the registry and hand
    /// it to both halves.
    ///
    /// Deliberately WEAK source-level guard, and its limit stated rather than
    /// implied: it proves the `maybe_hook` wrappers and the single shared
    /// registry are PRESENT in this file, never that a hook ever fires for a
    /// real dispatch. The parent tool list is only reachable through
    /// `configure_agent`, which builds a yoagent `Agent` exposing no tool-name
    /// accessor, and `sub_agent` cannot be invoked in a test without a
    /// provider. The behavioural half of the claim lives in `tools.rs`'s
    /// `hook_seam_tests`, which drives the same `maybe_hook` seam over a real
    /// `SharedStateTool`.
    ///
    /// Needles are assembled at runtime so this test cannot match itself.
    #[test]
    fn the_rlm_push_sites_go_through_the_one_shared_registry() {
        let src = include_str!("agent_builder.rs");

        let sub_agent_wrap = format!(
            "tools.push(maybe_hook(\n                with_session_{}",
            "cap(sub_agent_tool"
        );
        let shared_state_wrap = format!(
            "tools.push(maybe_hook(\n                Box::new({}::new(shared_state))",
            "SharedStateTool"
        );
        assert_eq!(
            src.matches(&sub_agent_wrap).count(),
            1,
            "the sub_agent push must be wrapped in `maybe_hook`, exactly once — \
             an unwrapped push is a tool no hook can see (Day 202)"
        );
        assert_eq!(
            src.matches(&shared_state_wrap).count(),
            1,
            "the shared_state push must be wrapped in `maybe_hook`, exactly \
             once — otherwise a user's [hooks.*] config never observes a \
             shared-state read/write"
        );

        // ONE registry, shared, and the tool list built against it. Two
        // registries built from the same config would agree today and diverge
        // the first time one construction changed — the "two doors, one
        // policy, one deaf" shape.
        let build_registry = format!("build_hook_{}(", "registry");
        // Day 302 (#1428): the main agent builds through `build_tools_with_jobs`
        // (registry + the session's job tracker); `build_tools_with_hooks` is its
        // tracker-less twin for other callers.
        let build_with = format!("build_tools_{}(", "with_jobs");
        assert_eq!(
            src.matches(&build_registry).count(),
            1,
            "expected exactly one hook-registry construction in \
             agent_builder.rs — the one registry both halves share"
        );
        assert_eq!(
            src.matches(&build_with).count(),
            1,
            "expected exactly one registry-taking tool-list build — the \
             tool list must be built against that same registry"
        );
    }

    #[test]
    fn background_jobs_only_when_bash_and_bash_job_both_survive() {
        // #1428: bash may start a job only where bash_job can reach it.
        let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        let lite = crate::cli::compute_lite_disallowed_tools();
        let rows: &[(Vec<String>, Vec<String>, bool)] = &[
            (vec![], vec![], true),
            (s(&["bash_job"]), vec![], false),
            (s(&["bash"]), vec![], false),
            (lite, vec![], false),
            (vec![], s(&["bash"]), false),
            (vec![], s(&["bash", "bash_job"]), true),
            (s(&["web_search"]), vec![], true),
        ];
        for (disallowed, allowed, want) in rows {
            let mut c = test_agent_config("anthropic", "claude-opus-4-6");
            c.disallowed_tools = disallowed.clone();
            c.allowed_tools = allowed.clone();
            assert_eq!(
                c.background_jobs().is_some(),
                *want,
                "{disallowed:?} {allowed:?}"
            );
        }
    }

    #[test]
    fn tool_name_disallowed_matches_whole_names_only() {
        // Both directions in one table: a discriminator tested only on the
        // side that fires is vacuous green, and this file's history is
        // discriminators pointed at the wrong input.
        let cases: &[(&str, &[&str], bool, &str)] = &[
            // --- must fire ---
            ("sub_agent", &["sub_agent"], true, "exact match"),
            (
                "shared_state",
                &["sub_agent", "shared_state"],
                true,
                "exact match, not first in list",
            ),
            ("bash", &["bash"], true, "the --lite / --restricted shape"),
            // --- near-miss guards: must NOT fire ---
            ("sub_agent", &[], false, "empty list disallows nothing"),
            (
                "sub_agent",
                &["bash", "web_search"],
                false,
                "unrelated names do not disallow",
            ),
            (
                "sub_agent",
                &["sub"],
                false,
                "a PREFIX of the name must not match it",
            ),
            (
                "sub",
                &["sub_agent"],
                false,
                "the name being a prefix of a listed one must not match",
            ),
            (
                "shared_state",
                &["state"],
                false,
                "a SUBSTRING of the name must not match it",
            ),
            (
                "SUB_AGENT",
                &["sub_agent"],
                false,
                "matching is case-sensitive: tool names are exact ids",
            ),
        ];

        for (name, disallowed, want, why) in cases {
            let list: Vec<String> = disallowed.iter().map(|s| s.to_string()).collect();
            assert_eq!(
                tool_name_disallowed(name, &list),
                *want,
                "tool_name_disallowed({name:?}, {disallowed:?}) — {why}"
            );
        }
    }

    #[test]
    fn builtin_tool_names_includes_shared_state() {
        // SharedStateTool registers as "shared_state" in sub-agents — MCP servers
        // exposing the same name would cause a collision, so our guard must know it.
        assert!(
            BUILTIN_TOOL_NAMES.contains(&"shared_state"),
            "BUILTIN_TOOL_NAMES must include 'shared_state' to guard against MCP collisions"
        );
    }

    #[test]
    fn test_cache_config_values_match_expected() {
        // Verify that the CacheConfig we set has the exact fields we expect:
        // enabled=true and strategy=Auto. The two field assertions below are the
        // half that catches a silent change to yoagent's defaults — they name the
        // values verbatim, so a default flipping to `enabled: false` fails here.
        let config = test_agent_config("anthropic", "claude-sonnet-4-20250514");
        let agent = config.build_agent();

        let cache = &agent.cache_config;
        assert!(cache.enabled, "caching must be enabled");
        assert_eq!(cache.strategy, CacheStrategy::Auto);

        // Verify build_agent did not override the default. Stated rather than
        // implied: since yoagent 0.18 made `CacheConfig` `#[non_exhaustive]` we
        // construct it with `CacheConfig::new()` rather than a struct literal, so
        // BOTH sides of this equality move together if an upstream default
        // changes — this assertion now proves "build_agent left the default
        // alone", NOT "the default is what we think it is". The two field
        // assertions above are what still pin the values.
        assert_eq!(agent.cache_config, CacheConfig::new());
    }

    #[test]
    fn test_cache_config_openai_provider() {
        // Cache config should be enabled even for non-Anthropic providers
        // (the provider may not support it, but we set it unconditionally).
        let config = test_agent_config("openai", "gpt-4o");
        let agent = config.build_agent();
        assert!(
            agent.cache_config.enabled,
            "cache should be enabled for openai provider too"
        );
        assert_eq!(agent.cache_config.strategy, CacheStrategy::Auto);
    }

    #[test]
    fn test_no_tools_builds_agent_without_panic() {
        // When no_tools is true, build_agent should still succeed — it just
        // won't have any tools attached.
        let config = AgentConfig {
            no_tools: true,
            ..test_agent_config("anthropic", "claude-sonnet-4-20250514")
        };
        let _agent = config.build_agent();
        // If we got here, no panic — success
    }

    #[test]
    fn test_no_tools_default_false() {
        // Verify the test helper defaults to no_tools: false
        let config = test_agent_config("anthropic", "claude-sonnet-4-20250514");
        assert!(!config.no_tools);
    }

    #[test]
    fn test_no_tools_with_disallowed_tools_builds_ok() {
        // When both no_tools and disallowed_tools are set, no_tools wins:
        // tools aren't built at all (disallowed_tools filtering is irrelevant).
        let config = AgentConfig {
            no_tools: true,
            disallowed_tools: vec!["bash".to_string()],
            ..test_agent_config("anthropic", "claude-sonnet-4-20250514")
        };
        let _agent = config.build_agent();
        // No panic — disallowed_tools is silently ignored when no_tools is true
    }

    #[test]
    fn test_no_tools_side_agent_builds_ok() {
        // Side agents should also build fine when no_tools is set on the config.
        // Side agents always get tools (they copy from main config but don't
        // use no_tools themselves), so this just verifies no field mismatch.
        let config = AgentConfig {
            no_tools: true,
            ..test_agent_config("anthropic", "claude-sonnet-4-20250514")
        };
        let _agent = config.build_side_agent();
    }

    #[test]
    fn test_no_tools_across_providers() {
        // Verify no_tools works for all supported providers (no panic during build).
        for (provider, model) in &[
            ("anthropic", "claude-sonnet-4-20250514"),
            ("openai", "gpt-4o"),
            ("google", "gemini-2.0-flash"),
        ] {
            let config = AgentConfig {
                no_tools: true,
                ..test_agent_config(provider, model)
            };
            let _agent = config.build_agent();
        }
    }

    #[test]
    fn test_allowed_tools_filters_to_whitelist() {
        // Test the allowed_tools filtering logic: build the full tool list,
        // then apply the same retain() filter that build_agent uses. Verify
        // that only whitelisted tools survive.
        use crate::tools::build_tools;

        let mut tools = build_tools(
            true,
            &cli::PermissionConfig::default(),
            &cli::DirectoryRestrictions::default(),
            8000,
            false,
            vec![],
            None,
        );

        let all_names: Vec<String> = tools.iter().map(|t| t.name().to_string()).collect();
        // Sanity: the full tool list should have bash, write_file, etc.
        assert!(
            all_names.contains(&"bash".to_string()),
            "full tool list should contain bash: {all_names:?}"
        );
        assert!(
            all_names.contains(&"write_file".to_string()),
            "full tool list should contain write_file: {all_names:?}"
        );

        // Apply the same allowed_tools filter as build_agent
        let allowed = ["read_file".to_string(), "search".to_string()];
        tools.retain(|t| allowed.contains(&t.name().to_string()));

        let filtered_names: Vec<String> = tools.iter().map(|t| t.name().to_string()).collect();

        // Whitelisted tools must be present
        assert!(
            filtered_names.contains(&"read_file".to_string()),
            "read_file should survive allowed_tools filter: {filtered_names:?}"
        );
        assert!(
            filtered_names.contains(&"search".to_string()),
            "search should survive allowed_tools filter: {filtered_names:?}"
        );

        // Non-whitelisted tools must be absent
        assert!(
            !filtered_names.contains(&"bash".to_string()),
            "bash should NOT survive allowed_tools filter: {filtered_names:?}"
        );
        assert!(
            !filtered_names.contains(&"write_file".to_string()),
            "write_file should NOT survive allowed_tools filter: {filtered_names:?}"
        );
        assert!(
            !filtered_names.contains(&"edit_file".to_string()),
            "edit_file should NOT survive allowed_tools filter: {filtered_names:?}"
        );

        // Only the 2 whitelisted tools should remain
        assert_eq!(
            filtered_names.len(),
            2,
            "exactly 2 tools should survive: {filtered_names:?}"
        );
    }
    /// Drift guard (blind round 83, Day 180): every tool name `tools::build_tools`
    /// actually registers must appear in `BUILTIN_TOOL_NAMES`, because that const is
    /// the *only* input to `detect_mcp_collisions` — a registered builtin missing from
    /// it means an MCP server exposing that same name is waved through, and the
    /// Anthropic API then rejects the first turn with "Tool names must be unique",
    /// which is the exact failure the guard exists to prevent.
    ///
    /// `BUILTIN_TOOL_NAMES` is a hand-maintained second copy of an enumeration whose
    /// authority lives in another module — the same shape as `ROUTED_SUBCOMMANDS` and
    /// `GLOBAL_SETTERS`, both of which needed a second test to stay tied to reality.
    /// Before this test the only checks were two single-name spot assertions
    /// (`web_search` in `src/tools.rs`, `shared_state` in `tests/integration.rs`), so
    /// a *newly added* builtin could drift out silently. Measured when this landed:
    /// the two lists agreed, so this guards the future rather than repairing a hole.
    ///
    /// Deliberately a SUPERSET check, not an equality check: `BUILTIN_TOOL_NAMES` is
    /// correctly wider than `build_tools`, because `ask_user`, `sub_agent` and
    /// `shared_state` are pushed elsewhere (conditionally, in `agent_builder`) and
    /// still must be guarded against collision. Asserting equality would fail on
    /// exactly the names the guard most needs to keep.
    #[test]
    fn every_registered_builtin_tool_is_named_in_builtin_tool_names() {
        let perms = cli::PermissionConfig::default();
        let dirs = cli::DirectoryRestrictions::default();
        let tools = crate::tools::build_tools(true, &perms, &dirs, 10_000, false, vec![], None);
        let registered: Vec<&str> = tools.iter().map(|t| t.name()).collect();

        // Anti-vacuous: a scan that finds nothing must fail loudly rather than pass
        // on an empty list — a guard that can never fire is the quieter defect.
        assert!(
            !registered.is_empty(),
            "build_tools registered no tools at all — this drift guard would be vacuous"
        );

        for name in &registered {
            assert!(
                BUILTIN_TOOL_NAMES.contains(name),
                "tools::build_tools registers '{name}' but BUILTIN_TOOL_NAMES does not \
                 list it, so detect_mcp_collisions cannot catch an MCP server exposing \
                 that name. Fix: add \"{name}\" to BUILTIN_TOOL_NAMES in src/agent_builder.rs. \
                 Registered: {registered:?}"
            );
        }
    }

    /// Near-miss guard for the drift check above: the three builtins that are pushed
    /// OUTSIDE `build_tools` must stay in `BUILTIN_TOOL_NAMES`. A future "cleanup" that
    /// derived the const from `build_tools` alone would drop exactly these and silently
    /// un-guard them — `shared_state` and `sub_agent` are the RLM pair (#715) and
    /// `ask_user` is interactive-only, so none of them is reachable from that call.
    #[test]
    fn builtin_tool_names_keeps_the_builtins_build_tools_does_not_register() {
        let perms = cli::PermissionConfig::default();
        let dirs = cli::DirectoryRestrictions::default();
        let tools = crate::tools::build_tools(true, &perms, &dirs, 10_000, false, vec![], None);
        let registered: Vec<&str> = tools.iter().map(|t| t.name()).collect();

        for name in [
            "ask_user",
            "sub_agent",
            "explore_agent",
            "shared_state",
            "agent",
        ] {
            assert!(
                BUILTIN_TOOL_NAMES.contains(&name),
                "'{name}' must stay in BUILTIN_TOOL_NAMES even though build_tools does \
                 not register it — it is pushed elsewhere and still collides"
            );
            assert!(
                !registered.contains(&name),
                "'{name}' is now registered by build_tools — the superset rationale in \
                 every_registered_builtin_tool_is_named_in_builtin_tool_names needs updating"
            );
        }
    }

    /// The shape a script parses, pinned as a table so the JSON contract is
    /// asserted rather than assumed. Both directions: an all-empty report is
    /// the healthy shape, and a populated one keeps each kind in its own array.
    #[test]
    fn external_servers_json_table() {
        // Healthy: the key is present and every field is at its zero value.
        assert_eq!(
            external_servers_json(&ExternalServerReport::default()),
            serde_json::json!({
                "mcp_connected": 0,
                "mcp_failed": [],
                "openapi_connected": 0,
                "openapi_failed": [],
            })
        );

        // Degraded: kinds do not cross. An openapi failure must never report
        // as mcp — a report that misattributes its source is worse than none.
        let report = ExternalServerReport {
            mcp_connected: 2,
            mcp_failed: vec!["cmd-a".to_string()],
            openapi_connected: 1,
            openapi_failed: vec!["spec-b".to_string(), "spec-c".to_string()],
        };
        assert_eq!(
            external_servers_json(&report),
            serde_json::json!({
                "mcp_connected": 2,
                "mcp_failed": ["cmd-a"],
                "openapi_connected": 1,
                "openapi_failed": ["spec-b", "spec-c"],
            })
        );
    }

    /// The trap this task exists to avoid: the machine-readable reader must not
    /// eat the model-facing note. `external_server_report()` clones a separate,
    /// never-drained store, so `take_external_failure_note()` still speaks after
    /// it — if the JSON field had shared the drainable store, wiring it would
    /// have silently deleted the model's note, trading one audience for another.
    #[test]
    #[serial_test::serial]
    fn reading_the_json_report_does_not_drain_the_model_facing_note() {
        // Start from a known state: drain whatever an earlier test left behind.
        let _ = take_external_failure_note();

        record_failed_server("mcp", "server-drainguard");

        // Anti-vacuous: the snapshot must genuinely carry the failure, so a
        // broken reader cannot pass by both sides agreeing on nothing.
        let snapshot = external_server_report();
        assert!(
            snapshot.mcp_failed.iter().any(|c| c == "server-drainguard"),
            "the snapshot must see the failure it is being asked about: {snapshot:?}"
        );

        // Reading it twice must still not drain it.
        assert_eq!(
            external_server_report().mcp_failed,
            snapshot.mcp_failed,
            "the report is a snapshot, not a take"
        );

        // The model's note survives the JSON read.
        let note = take_external_failure_note()
            .expect("the model-facing note must survive the JSON reader");
        assert!(
            note.contains("server-drainguard"),
            "the surviving note must still name the server: {note}"
        );

        // And it is still a one-shot: the JSON read did not resurrect it.
        assert_eq!(
            take_external_failure_note(),
            None,
            "the note must stay one-shot"
        );
    }

    // ── system_prompt_token_budget (#926's guard, tested in #929) ─────────
    //
    // Day 199 (#926) replaced the hardcoded `4_000` with a MEASURED budget and
    // shipped it with no tests at all; #929 is the receipt. The fixture below
    // is the anti-vacuous anchor for every test in this block: its measured
    // size is neither zero nor the retired constant, so a function that
    // returned `4_000` would redden these by name rather than agreeing with
    // them. yoagent's estimate is `len().div_ceil(4)`, so ~42 KB of ASCII is
    // ~10_400 tokens — above the retired promise, below every window used here.

    /// A composed prompt whose measured size is neither zero nor `4_000`.
    fn measured_fixture_prompt() -> String {
        "the composed system prompt ".repeat(1600)
    }

    #[test]
    fn system_prompt_budget_fixture_is_not_the_retired_constant() {
        let composed = measured_fixture_prompt();
        assert!(
            !composed.is_empty(),
            "the fixture must be a real prompt, not an empty string"
        );
        let measured = estimate_tokens(&composed);
        assert!(measured > 0, "an empty measurement would pass vacuously");
        assert_ne!(
            measured, 4_000,
            "the fixture must not measure exactly the retired constant, or the \
             tests below could not tell the measurement from the promise"
        );
    }

    #[test]
    fn system_prompt_budget_is_the_measured_size_not_the_retired_constant() {
        let composed = measured_fixture_prompt();
        let big_window = 200_000;
        let (budget, note) = system_prompt_token_budget(&composed, big_window, None, false);
        assert_eq!(
            budget,
            estimate_tokens(&composed),
            "the configured value IS the measurement, not a promise"
        );
        assert_ne!(
            budget, 4_000,
            "a budget equal to the retired constant means the measurement was lost"
        );
        assert_eq!(note, None, "a prompt that fits must produce no note");
    }

    #[test]
    fn system_prompt_budget_leaves_a_short_prompt_byte_identical() {
        // The near-miss: every ordinary user. A short prompt in a large window
        // must be indistinguishable from the no-note case, pinned by value.
        let short = "You are a coding agent.";
        assert_eq!(
            system_prompt_token_budget(short, 200_000, None, false),
            (estimate_tokens(short), None),
            "the ordinary case must carry no note and report the measurement"
        );
        assert_eq!(
            system_prompt_token_budget(short, 200_000, None, true),
            (estimate_tokens(short), None),
            "plain output must not change the ordinary case either"
        );
    }

    #[test]
    fn system_prompt_budget_clamps_and_names_the_over_window_case() {
        let composed = measured_fixture_prompt();
        let measured = estimate_tokens(&composed);
        let narrow_window = 1_000;
        assert!(
            narrow_window < measured,
            "the fixture must genuinely overflow the window ({measured} vs {narrow_window})"
        );

        for plain in [false, true] {
            let (budget, note) = system_prompt_token_budget(&composed, narrow_window, None, plain);
            // Clamped to the window, consistent with yoagent's own
            // `saturating_sub` — never an underflow, never the measured value.
            assert_eq!(
                budget, narrow_window,
                "the degenerate case clamps to the window (plain={plain})"
            );
            let note = note.expect("over-window must carry a note");
            assert!(
                note.contains("no room left for messages"),
                "the note must name the over-window condition (plain={plain}): {note}"
            );
            assert!(
                note.contains(&format!("~{measured}")),
                "the note must report the measured size (plain={plain}): {note}"
            );
            assert!(
                note.contains(&narrow_window.to_string()),
                "the note must name the window it overflowed (plain={plain}): {note}"
            );
        }
    }
}
