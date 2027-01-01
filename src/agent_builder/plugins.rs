//! `--plugin "<cmd>"` (#1453 slice 1): a yoagent-plugins child-process plugin,
//! installed on the main agent as one yoagent `Extension`.
//!
//! The crate does the protocol, the process, the hook-failure rules and the
//! tool-name merge. What yoyo adds is what the crate leaves to its host:
//!
//! - **The command.** Split on whitespace exactly like `--mcp "<cmd>"` (no
//!   quoting), spawned with its own process group (so a terminal Ctrl-C that
//!   cancels a turn does not kill it, as for MCP servers) and with the same
//!   credential variables removed from its environment as a hook or MCP
//!   server gets (`subprocess_env::hook_scrub_vars`).
//! - **Advisory**, the crate's default: a hook that fails is logged and the
//!   run goes on (a failing `before_tool` still denies; that is the crate's
//!   rule, not yoyo's).
//! - **Failure said out loud.** A plugin that does not start is a red
//!   `✗ plugin:` line and a row in the store `take_external_failure_note`
//!   drains, so the model's first turn reads that it was configured and
//!   failed rather than that it never existed.
//! - **Names checked.** yoagent drops an extension tool whose name a builtin
//!   or a tool source already has, logging it through `tracing` only, which
//!   yoyo does not print. So a plugin offering such a name is refused here,
//!   whole and out loud, rather than loaded with a hole in it.
//!
//! A plugin that loaded is kept in [`LOADED`] and installed again by every
//! `build_agent`, so a rebuild (`/model`, a fallback switch, the OpenAPI
//! rebuild) keeps it; MCP connections do not survive a rebuild.

use std::sync::Mutex;
use std::time::Duration;

use yoagent::agent::Agent;
use yoagent_plugins::{Plugin, PluginOptions};

use super::{detect_mcp_collisions, record_failed_server, BUILTIN_TOOL_NAMES};
use crate::format::{DIM, GREEN, RED, RESET};

/// Plugins that started and passed the name check this session.
static LOADED: Mutex<Vec<Plugin>> = Mutex::new(Vec::new());

/// The names in `tools` that a builtin or an earlier server/plugin
/// (`registered`) already offers. One rule with the MCP guard: it reads
/// `detect_mcp_collisions` over `BUILTIN_TOOL_NAMES`, never a copy of it.
pub(crate) fn plugin_name_collisions(tools: &[String], registered: &[String]) -> Vec<String> {
    let mut hits = detect_mcp_collisions(tools, BUILTIN_TOOL_NAMES);
    for t in tools {
        if registered.contains(t) && !hits.contains(t) {
            hits.push(t.clone());
        }
    }
    hits
}

/// The red line for a refused plugin, naming every colliding tool.
pub(crate) fn collision_refusal(cmd: &str, collisions: &[String]) -> String {
    let names: Vec<String> = collisions.iter().map(|n| format!("`{n}`")).collect();
    format!(
        "✗ plugin: {cmd}: refused: it offers {}, a name yoyo or an earlier server already has; \
         rename the plugin's tool",
        names.join(", ")
    )
}

/// Install every loaded plugin on `agent`. Called by `build_agent`; a no-op
/// (nothing locked but an empty list) when no `--plugin` loaded.
pub(crate) fn install_loaded(mut agent: Agent) -> Agent {
    for plugin in crate::sync_util::lock_or_recover(&LOADED).iter() {
        agent = agent.with_extension(plugin.clone());
    }
    agent
}

/// Start each `--plugin` command, check its tool names, and install the ones
/// that pass. `registered` is the MCP guard's list of names already offered;
/// a loaded plugin's tool names join it.
pub(crate) async fn load_plugins(
    mut agent: Agent,
    cmds: &[String],
    registered: &mut Vec<String>,
) -> Agent {
    for cmd in cmds {
        let parts: Vec<&str> = cmd.split_whitespace().collect();
        let Some((program, args)) = parts.split_first() else {
            eprintln!("{RED}  ✗ plugin: empty --plugin command, skipped{RESET}");
            continue;
        };
        let shown = crate::cli::sanitize_for_display(cmd);
        eprintln!("{DIM}  plugin: starting {shown}...{RESET}");
        let mut command = tokio::process::Command::new(program);
        command.args(args);
        for var in crate::subprocess_env::hook_scrub_vars() {
            command.env_remove(var);
        }
        let options = PluginOptions::new().own_process_group(true);
        let plugin = match Plugin::spawn_with(command, options).await {
            Ok(p) => p,
            Err(e) => {
                let e = crate::cli::sanitize_for_display(&e.to_string());
                eprintln!("{RED}  ✗ plugin: {shown}: {e}{RESET}");
                record_failed_server("plugin", cmd);
                continue;
            }
        };
        let names: Vec<String> = plugin
            .info()
            .tools()
            .iter()
            .map(|t| t.name.clone())
            .collect();
        let collisions = plugin_name_collisions(&names, registered);
        if !collisions.is_empty() {
            eprintln!("{RED}  {}{RESET}", collision_refusal(&shown, &collisions));
            let first = &collisions[0];
            record_failed_server(
                "plugin",
                &format!("{cmd} (refused: its tool `{first}` has a name already taken)"),
            );
            plugin.close(Duration::from_secs(2)).await;
            continue;
        }
        registered.extend(names);
        let name = crate::cli::sanitize_for_display(plugin.info().name());
        eprintln!("{GREEN}  ✓ plugin: {name} loaded ({shown}){RESET}");
        agent = agent.with_extension(plugin.clone());
        crate::sync_util::lock_or_recover(&LOADED).push(plugin);
    }
    agent
}

/// The line `--no-tools` prints instead of starting any plugin.
pub(crate) fn no_tools_skip_note(count: usize) -> String {
    let s = if count == 1 { "" } else { "s" };
    format!("note: --no-tools: {count} --plugin command{s} not started (plugins are skipped with every other tool source)")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn collisions_cover_builtins_and_earlier_names_once_each() {
        let registered = names(&["mcp1__read", "lookup"]);
        let tools = names(&["bash", "lookup", "fresh", "read_file"]);
        assert_eq!(
            plugin_name_collisions(&tools, &registered),
            names(&["bash", "read_file", "lookup"])
        );
        assert!(plugin_name_collisions(&names(&["fresh"]), &registered).is_empty());
        assert!(plugin_name_collisions(&[], &registered).is_empty());
    }

    #[test]
    fn refusal_names_every_tool() {
        let line = collision_refusal("python3 p.py", &names(&["bash", "todo"]));
        assert_eq!(
            line,
            "✗ plugin: python3 p.py: refused: it offers `bash`, `todo`, a name yoyo or an \
             earlier server already has; rename the plugin's tool"
        );
    }

    #[test]
    fn no_tools_note_counts() {
        assert!(no_tools_skip_note(1).contains("1 --plugin command not started"));
        assert!(no_tools_skip_note(2).contains("2 --plugin commands not started"));
    }
}
