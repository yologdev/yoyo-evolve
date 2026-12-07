//! The project-trust gate for `auto_watch` (2026-12-07).
//!
//! A project-local `.yoyo.toml` is written by whoever wrote the repository.
//! Its `auto_watch = true` passes this gate before `cli::parse_args` puts it
//! in `Config.auto_watch`; `tests/project_auto_watch_trust.rs` pins that wiring
//! at the binary. Lives beside `cli.rs` rather than in it because of the module
//! size gate.

/// Outcome of the project-local `auto_watch` trust gate.
pub(crate) struct AutoWatchGateOutcome {
    pub enabled: bool,
    pub refused: bool,
}

/// Gate `auto_watch = true` declared by a project-local config.
///
/// `auto_watch` arms a lint and test command yoyo detects from the project's own
/// files (`make test`, `npx eslint . && npm test`, ...) and runs it through
/// `sh -c` after each file edit and again after each turn that changed files,
/// with no confirmation. Both the switch and what the command does are then
/// chosen by whoever wrote the repository, so it is gated exactly as
/// `notify_command` is: refused only when the loaded config is project-local
/// and the directory is not trusted. `false` is never "refused".
pub(crate) fn gate_project_auto_watch(
    enabled: bool,
    project_local: bool,
    trusted: bool,
) -> AutoWatchGateOutcome {
    let refused = enabled && project_local && !trusted;
    AutoWatchGateOutcome {
        enabled: enabled && !refused,
        refused,
    }
}

/// The stderr block shown when a project-local config's `auto_watch` is refused.
///
/// Pure and ANSI-free (the caller applies color). Names the detected command
/// when there is one, through the same display cap the sibling refusals use.
/// The caller prints it only when not quiet, like the sibling refusals. `plain` drops the glyph for screen-reader output.
pub(crate) fn project_auto_watch_refusal_message(cmd: Option<&str>, plain: bool) -> String {
    let marker = if plain { "" } else { "⚠ " };
    let what = match cmd {
        Some(c) => format!(
            "\n    auto_watch = true  (would run: {})",
            crate::cli::hook_command_for_display(c)
        ),
        None => "\n    auto_watch = true".to_string(),
    };
    format!(
        "{marker}A project-local .yoyo.toml asked to run this project's lint and test command after \
every edit. yoyo did not arm it:{what}\n  This config came with the project, not from you. Nothing was \
executed.\n  Re-run with --trust-project to arm it this session, use /watch to set a command \
yourself, or use\n  --safe-mode to disable all project customizations."
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gate_project_auto_watch_table() {
        // (enabled, project_local, trusted) -> (armed, refused)
        let cases = [
            // The one refusing combination: the repo switched it on and the
            // user has not vouched for this directory.
            (true, true, false, false, true),
            (true, true, true, true, false),
            // Home/XDG config: the user's own file, never gated.
            (true, false, false, true, false),
            (true, false, true, true, false),
            // Off is off everywhere, and is never reported as a refusal.
            (false, true, false, false, false),
            (false, true, true, false, false),
            (false, false, false, false, false),
            (false, false, true, false, false),
        ];
        for (enabled, project_local, trusted, armed, refused) in cases {
            let out = gate_project_auto_watch(enabled, project_local, trusted);
            assert_eq!(
                (out.enabled, out.refused),
                (armed, refused),
                "enabled={enabled} project_local={project_local} trusted={trusted}"
            );
        }
    }

    #[test]
    fn auto_watch_refusal_names_the_command_and_the_ways_out() {
        let msg = project_auto_watch_refusal_message(Some("make test"), false);
        assert!(msg.contains("would run: make test"), "{msg}");
        assert!(msg.contains("Nothing was executed"), "{msg}");
        assert!(msg.contains("--trust-project"), "{msg}");
        assert!(msg.contains("--safe-mode"), "{msg}");
        let none = project_auto_watch_refusal_message(None, true);
        assert!(none.contains("auto_watch = true"), "{none}");
        assert!(!none.contains("would run"), "{none}");
        assert!(!none.contains('⚠'), "plain output carries no glyph: {none}");
    }
}
