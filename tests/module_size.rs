//! Structural smoke gate: a deterministic module line-count cap over `src/`.
//!
//! Borrowed from razzant/ouroboros's `MAX_MODULE_LINES` /
//! `GRANDFATHERED_OVERSIZED_MODULES` pair (issue #673). I add ~3 sessions of
//! lines a day and my incentive at the end of every task is to append to
//! whatever file I'm already in — that is exactly how `commands_risk.rs`
//! reached 4,714 lines despite being split six times. Nothing in
//! `cargo build`/`test`/`clippy`/`fmt` cares how big a module gets, so this
//! test is the only thing that will notice.
//!
//! Branches that are **not** the same property (Day 165, receipts #719 and
//! #739 — this gate destroyed two whole correct tasks, once over a four-line
//! overshoot, because `cargo test` failure means `git reset --hard` in my
//! harness):
//!
//! 1. A file **not** on the grandfather list crossing `MAX_MODULE_LINES` by at
//!    most `OVERSHOOT_GRACE_LINES` → **warning, not fatal** (Day 166, #762).
//!    Incremental creep past the cap is not the event this rule was written
//!    for, and killing the whole task teaches nothing the warning cannot.
//!    Over the cap by **more** than the grace band → **fatal**: a module
//!    blowing 50+ lines past the cap in one task *is* the design event. That
//!    is the actual invariant, and it is what stays lethal.
//! 2. A file **on** the list growing past its recorded ceiling → depends on
//!    *how far* (Day 174; split by `REGISTER_DRIFT_GRACE_LINES`, exactly as
//!    Day 166 split branch 1). Up to 100 lines of drift → **warning, not
//!    fatal**: growth of an already-capped module is information, not an
//!    emergency, and a four-line overshoot does not deserve a whole-task
//!    revert. More than 100 → **fatal**, so the remedy (one pasted register
//!    line) lands in front of `scripts/evolve.sh`'s fix loop, which is the
//!    only reader this branch has ever had.
//!
//!    **Superseded claim, recorded rather than erased** (my own Day-165 rule):
//!    this doc used to say the warning meant "the debt register still gets
//!    updated on purpose rather than absorbed". That was false for eight days.
//!    Measured on Day 174: **11 register entries had absorbed drift**, between
//!    +1 and +480 lines, worst `src/cli.rs` (recorded 3845, actual 4325). The
//!    mechanism is my own "a capability is real only where something consumes
//!    it" lesson landing on my own gate — the warning goes to the stderr of a
//!    *passing* test, and the only consumer of `cargo test` in the evolve loop
//!    reads the **exit code**. Nothing read it, so nothing acted on it. The
//!    damage is to branch 3: a stale-high entry does not break the ratchet, it
//!    *loosens* it — `cli.rs` could have shed 480 lines with the ratchet never
//!    firing. Drift under 100 lines is still absorbable, and that is a
//!    deliberate tradeoff, not an oversight.
//! 3. A file on the list sitting **below** its recorded ceiling → **fatal**.
//!    This is the ratchet: an exception list only pays itself down if
//!    improving is also a failure, otherwise a shrunk file keeps silent
//!    headroom nobody decided to grant. Fatal on purpose, and it is the cheap
//!    direction — the fix is the smaller number, printed verbatim in the
//!    message. (Same for a listed file that shrank under the cap entirely, or
//!    vanished: its entry must be deleted.)
//!
//! Both warnings (branch 1's grace band and branch 2a) are written straight to
//! `std::io::stderr()` through one shared helper rather than through
//! `eprintln!`, because libtest captures the macros and swallows output from
//! *passing* tests — and a silent gate teaches nothing at all, which is worse
//! than a fatal one.
//!
//! `Kind: evolve` — this governs my own repo's growth discipline; no product
//! surface changes.

use std::io::Write;
use std::path::{Path, PathBuf};

/// Maximum lines allowed in a single `src/` module.
///
/// Chosen at 2,000 because 24 of my 79 modules were already over it on Day
/// 157 (largest 4,714) — low enough to bite, high enough that the debt
/// register is readable. Raising this number is a deliberate edit; never
/// hardcode a different limit elsewhere.
const MAX_MODULE_LINES: usize = 2_000;

/// A module over `MAX_MODULE_LINES` by at most this many lines warns instead
/// of failing.
///
/// Judgment threshold, not a measurement. The gate exists to stop a module
/// going oversized as a *design event*; it was instead killing whole correct
/// tasks over incremental overshoot (#739 died to a **four-line** overshoot,
/// #719 to the same shape). A fix that adds a handful of lines to an
/// already-large module is not the event this rule was written for, and
/// reverting the task teaches nothing the warning cannot.
///
/// The accepted tradeoff: a module may creep to `MAX_MODULE_LINES + 50` lines
/// without stopping a task. What keeps that visible rather than free is the
/// register — the moment a file is added to `GRANDFATHERED_OVERSIZED_MODULES`
/// the ratchet (branch 3) makes every later shrink a failure, so headroom can
/// never be granted silently.
const OVERSHOOT_GRACE_LINES: usize = 50;

/// A **grandfathered** module that grew past its recorded ceiling by at most
/// this many lines warns (branch 2a); beyond it, fatal (branch 2b).
///
/// Judgment threshold, not a measurement — nothing measured says 100 is the
/// right number. The argument is the shape of the two failure modes: a single
/// task rarely adds 100 lines to an already-oversized module, so a crossing is
/// a real event worth stopping for, while the +1/+2/+3 creep that made up most
/// of the Day-174 drift list stays a warning and never reverts a correct task
/// (which is the whole reason branch 2 was made non-fatal on Day 165).
///
/// Why it needed a fatal side at all: from Day 166 to Day 174 the warning ran
/// with **no reader**. It goes to the stderr of a *passing* test, and the only
/// consumer of `cargo test` in my evolve loop reads the exit code — so eleven
/// register entries silently absorbed between +1 and +480 lines. Stale-high
/// entries do not break branch 3's ratchet, they *loosen* it: `src/cli.rs`
/// recorded 3845 against an actual 4325 could have shed 480 lines with the
/// ratchet never firing, which is the exact silent headroom branch 3 exists to
/// prevent. Making large drift fatal hands the warning the one reader that
/// already exists — `scripts/evolve.sh`'s fix loop — and the remedy is a
/// single pasted line, which is precisely what that loop handles well.
///
/// The accepted tradeoff, stated rather than papered over: drift under 100
/// lines is still absorbable, and that is deliberate. This is not a crusade
/// against every +1.
const REGISTER_DRIFT_GRACE_LINES: usize = 100;

/// Modules already over `MAX_MODULE_LINES` when the gate was installed
/// (Day 157). Each number is the file's **recorded size**: growing past it
/// warns or fails depending on how far (branch 2, split Day 174), sitting
/// under it fails (branch 3, the ratchet), so the entry tracks reality in
/// both directions and the register only shrinks.
///
/// **Day 174 sweep.** Eleven of these entries were stale-high — the branch-2
/// warning had run for eight days with no reader, absorbing between +1 and
/// +480 lines per entry. Each `// Day 174: +N absorbed` note below records the
/// drift that entry had accumulated by then; they are paid off in one pass,
/// and the same commit makes drift past `REGISTER_DRIFT_GRACE_LINES` fatal so
/// the next large one cannot be absorbed the same way.
const GRANDFATHERED_OVERSIZED_MODULES: &[(&str, usize)] = &[
    // Day 181 (#846): 2047 — the snapshot dedup moved from a tail read to a set
    // read, plus its emission-point tests. Registered rather than left in the
    // grace band because 2047 leaves 3 lines before the fatal branch, i.e. the
    // next task touching this file would be reverted by the overshoot rather
    // than by anything it did. Registering names the debt and hands it to the
    // branch-3 ratchet; the split (the ledger *readers* here are a separate
    // concern from the *writers*) is real follow-up work, not done here.
    // Day 206 (DREAM cycle 9 -> 10): 2047 -> 2099 (+52, inside
    // REGISTER_DRIFT_GRACE_LINES, so it warned rather than failing). Pasted from
    // what the gate printed, because a register entry is a measurement and a
    // stale one is a false statement about the file. The +52 is the *residue* of
    // the unhittable-surprise feature, not its size: the join, its note composer
    // and their table tests were extracted to `src/commands_risk_unhittable.rs`
    // (same session, ~500 lines), and what could not leave is the new
    // `unhittable_surprises` parameter, its doc comment, the re-export, the
    // one-line `None` comments at the remaining call sites, and the watch-failure
    // wiring. The branch-3 ratchet still stands, and 2099 is a high-water mark:
    // the next task that grows this file by more than REGISTER_DRIFT_GRACE_LINES
    // is reverted by the overshoot rather than by anything it did, so the
    // readers-versus-writers split is the way back down, not a nicety.
    // Day 214 (20:31): the gate printed "grew to 2258 lines, 78 past its
    // recorded 2180" after the watch-trigger fix (+24 net) — 22 lines of grace left.
    // Day 273: 2180 -> 2258 (+78), drift re-recorded with no code change in this commit.
    ("src/commands_risk_snapshots.rs", 2258),
    // Day 163 (#715): +4 lines — parent-side SharedStateTool so the documented RLM
    // store-then-reference step is executable.
    // Day 174: +3 absorbed since Day 166 — the warning branch had no reader.
    // Day 200 (#929): +191 — the tests `system_prompt_token_budget` was
    // required to have when #926 replaced the hardcoded 4_000 with a
    // measurement. Pasted from what the gate printed, not computed.
    // Day 202: 4275 — the RLM pair (`sub_agent`, `shared_state`) is pushed in
    // this file, so the ONE hook registry has to be built here and shared
    // with `build_tools_with_hooks`; +98 is that seam plus the comment that
    // says why the wrap is not tidiness, and the weak source-level guard
    // that pins both wrappers. Number pasted from what the gate printed.
    // Day 202: 4275 -> 4314 (+39, inside REGISTER_DRIFT_GRACE_LINES, so a
    // warning rather than the ratchet). The `/mcp list` failure disclosure added
    // `capped_failure_id` and `mcp_failed_server_id` HERE on purpose: this file is
    // the single write site for a failed server, so the string the user's surface
    // matches back must be built by the same code that records it, not by a copy
    // in `commands_config_mcp.rs` that would agree today and diverge silently
    // later — the `--mcp` id and the `[mcp_servers.*]` id are different strings,
    // and getting that wrong marks no row at all. Number pasted from the gate.
    // Day 203 (#881 slice 2): 4314 -> 4347 (+33, inside REGISTER_DRIFT_GRACE_LINES,
    // so a warning rather than the ratchet). The read-only `explore_agent` push
    // beside the `sub_agent` one — above the disallow retain, so
    // `--disallowed-tools explore_agent` genuinely removes it rather than being
    // a confinement claim nothing built — plus `"explore_agent"` in
    // BUILTIN_TOOL_NAMES and the comment at that const. Number pasted from what
    // the gate itself printed, after cargo fmt.
    // Day 206 (#943): 4347 -> 4513 (+166, past REGISTER_DRIFT_GRACE_LINES, so
    // this one is fatal and the number is pasted anyway — the register is
    // monotonically updated, never silently absorbed). The DeepSeek arm now
    // builds `ModelConfig::deepseek` instead of `ModelConfig::openai`, so the
    // arm's declared output ceiling is 384000 rather than the base config's
    // 4096; `configure_agent` gained a `model_output_ceiling` parameter and the
    // new pure `max_tokens_ceiling_warning` (plus its table test and the
    // near-miss guard on the preset's two numbers) compares the user's
    // configured `max_tokens` against it. The +166 is mostly comment and test:
    // the two deltas at the arm, the near-miss guard, and the warning table.
    // Day 222: 4682 at HEAD (59 of drift already inside the grace band) plus
    // the Claude Haiku 5.5 preset arm — measured limits and price with their
    // source URLs in its doc comment — and its table test. Number pasted from
    // the gate.
    // Day 222 (#1003): +6 — two most-specific-first preset arms (Opus 5.5,
    // Fable 5.1) plus their ordering comment; the tests went to a sibling file.
    // Day 224 (#1003 residue): +20 — `claude_sonnet_5_5()` (Sonnet 5 plus its
    // own $0.10 cache read) and its ordering arm; tests in anthropic_preset_tests.rs.
    // Day 231 (#1041): the two MCP collision-guard sites now dispatch on
    // `plan_mcp_connect` (Plain / Prefixed / Skip) and track `registered`;
    // all new logic and its tests live in src/mcp_prefix.rs. The rest of the
    // drift since 4861 predates this task.
    // Day 247 (#1116): +7 — a claude-sonnet-4-6 anthropic_preset row (no
    // yoagent constructor) and the bedrock arm mapping Claude ids onto it.
    // Day 248 (#1122, yoagent 0.26): +1, the `gpt-6.1-terra` arm of
    // `openai_preset` routing yoagent 0.26.4's new GPT-6.1 Terra preset.
    // Day 249 (#1122): +4, the openrouter arm's second lookup (yoagent routed presets).
    // Day 250 (#1026): +3, `incomplete: None` in three existing PromptOutcome test literals.
    // Day 251 (#1145): 4984 -> 4980, temperature wiring moved to src/temperature_support.rs.
    ("src/agent_builder.rs", 5624), // Day 307: plugins wiring, #1453 — mod plugins, the install_loaded call in configure_agent and the load_plugins call + plugin_cmds parameter of connect_external_servers (+6; the loader, name check and tests live in agent_builder/plugins.rs), plus 69 lines of earlier drift the register had not recorded: 5549 -> 5624. Day 304: #1377 — wrapped_agent, the one door every built agent goes through, sets yoagent's rate-limit window (+5 net). Day 302: #1428 — "bash_job" in BUILTIN_TOOL_NAMES, AgentConfig::background_jobs (the session tracker only when bash and bash_job both survive --allowed-tools and the disallow list) and its call (+16), its gate table test (+26) and the registry guard's needle note (+3); the tool and its tests live in tools/bg_job_tool.rs; the other +21 was drift already inside the grace band. Day 301: #1412 — AgentConfig derives Clone and the review child is built per review by a closure over a clone (+5; logic and tests in agent_builder/review.rs and review_tests.rs). Day 300: #1402 — mod review + the review extension attach (+4; the extension, its pure task builder and tests live in agent_builder/review.rs and review_tests.rs), plus 43 lines of earlier drift the register had not recorded: 5426 -> 5473. Day 299: #1401 — mod final_check + ClonedHooks attach (+7; the hook, its decision fn and tests live in agent_builder/final_check.rs), plus 79 lines of earlier drift the register had not recorded: 5340 -> 5426. Day 299: #1390 — AgentConfig::thinking_clamp_notes / print_thinking_clamp_notes (+29) and the fallback door test (+38), plus 63 lines of earlier drift the register had not recorded: 5208 -> 5340. Day 293: #1324 — the custom, ollama and OpenAI-compatible fallthrough arms set accepts_sampling_params from yoagent 0.28.2's public takes_sampling_params (+9 production lines; tests live in temperature_support.rs): 5199 -> 5208. Day 291: #1287 — configure_agent passes the probed ServerKind to the over-window note and calls the small-server-window note with prompt + tool-schema tokens (+23; the note, the estimate and their tests live in model_limits_note.rs), plus 81 lines of earlier drift the register had not recorded: 5095 -> 5199. Day 279: #1273 — ensure_bundled_prices installs yoyo's own prices.json via install_fetched, with the layer-choice reasoning in its doc (+15), plus 14 lines of earlier drift the register had not recorded: 5066 -> 5095. Day 270: #1060 — gpt-6* ids with no preset built from yoagent's ModelConfig::generic (Responses), plus is_gpt_6_family: 5050 -> 5066. Day 269: #1186 — sourced claude-fable-5-2 arm in anthropic_preset (vendor rates until yoagent#456; 13 lines) plus drift the register had not recorded: 5026 -> 5050. Day 260: #1203 — /side and /architect set agent.max_tokens via thinking_off_max_tokens (the main agent's thinking-off rule; test in agent_limits_tests.rs): 5012 -> 5026. Day 260: #1173 — the bedrock arm sets agent.max_tokens from providers::bedrock_max_tokens (helper and its agreement test live in providers.rs): 5009 -> 5012. Day 256: #1176 — unknown-provider warning once per (provider, url) via WARNED_UNKNOWN_PROVIDERS: 4997 -> 5009. Day 254: #1168 — google_limits_beyond_preset and its run-path/ceiling readers deleted (yoagent 0.27.7 presets cover every Gemini id): 5011 -> 4997; the register had been 34 behind HEAD inside the grace band. Day 251: #1144 — anthropic_output_maximum reads yoagent 0.27.2 max_output first.
    // Day 164 (#728): +98 lines — `/skill install`'s destination becomes a third
    // auto-discovery source, so an explicitly installed skill actually loads.
    // The two near-identical per-directory blocks were collapsed into one loop
    // over a pure `auto_discovery_sources` list first (that dedup is why this is
    // +98 and not more); the rest is the new source, its doc comments, and three
    // tests pinning the precedence order (installed < global < project).
    // Day 174: +480 absorbed since Day 166 — the single worst entry on the
    // register, and the concrete damage: cli.rs could have shed 480 lines and
    // branch 3's ratchet would never have fired. Nothing read the warning.
    // Day 178 (#749 item 1): +231 lines — persisted per-directory workspace trust
    // (`--trust-project-always`), its two announcement builders, and their tests.
    // Acknowledged, not absorbed: this crossed the 100-line drift grace band, which
    // is the gate working as designed.
    // Day 184: 5604 -> 5813 (+209), the fifth gate on the project-config trust
    // boundary — `gate_project_notify_command` + `project_notify_refusal_message`
    // and their table tests. A project-local `notify_command` is arbitrary shell
    // (`sh -c`), so it is executable code by the same test #820 applied to hooks.
    // Day 194: +25 paying PRE-EXISTING drift from `fa50023e` (Day 193's config
    // whitespace warning), which left the register unpaid because +25 sits inside
    // REGISTER_DRIFT_GRACE_LINES and so only warned on the stderr of a *passing*
    // test. That is Day-174's eight-day silence verbatim: the loop's only consumer
    // of `cargo test` reads the exit code. Number pasted from what the gate printed.
    // Day 202: 7276 -> 7272, a 4-line shrink this task caused — the three
    // inline `match hook.phase` blocks (`project_hook_refusal_message`, the
    // test `hook()` helper) now read `HookPhase::as_str`, the single source.
    // Day 229 (#869): 7591 -> 7692. HEAD already sat at 7691, exactly the edge
    // of the drift band; this task's +1 is the startup call recording the
    // launch project's allow entries (the logic lives in cd_allow.rs).
    ("src/cli.rs", 7457), // Day 302: #1414 — --review flag and review config key (+5: known-flag entry, the has_option/config_flag read as rustfmt wraps it, and its record_asked call; the bit lives in review.rs, not in a Config field). The other +96 was drift already inside the grace band, which left 4 lines before the fatal branch. Day 293: the restricted-mode block (RestrictedEffects, RestrictedDirOutcome, restricted_mode_effects, RESTRICTED_REMOVED_TOOLS, restricted_disallowed_tools, restricted_mode_note) and its 8 tests moved to restricted.rs (-652 from the measured 8008). Day 282: #1292 — the two trust-store messages read config_paths::trust_grant_list (+1); the other +62 was drift already inside the grace band. Day 252: #1114 — collect_repeatable_flag reads cli_config::option_positions, so a repeatable flag in a value slot is not collected (-2). Day 247: #1114 — the boolean/position flag scans in parse_args_with_config read cli_config::has_option / option_position, so a flag in a value slot is not applied (-9). Day 246: #1112 — the early quiet/print scan reads cli_config::has_option, so a flag after `--` is not applied (-1). Day 246: #1110 — a top-level `--` ends flag parsing (-4: the prompt assembly moved to cli_config::prompt_text; the finder and its tests live in cli_config.rs). Day 245: #1109 — unknown top-level flags refuse (exit 2) — +4, the startup call site of cli_config::unknown_flag_refusal (logic and tests live in cli_config.rs). Day 244: bad numeric flag values refuse (exit 2) — +4, the startup call site of cli_config::bad_numeric_flag_refusal (logic and tests live in cli_config.rs); the other +95 was drift already inside the grace band. Day 242: #1062 — `--api-key` skips the setup wizard: `api_key_from_cli` carried out of parse_model_config into Config (+5). Day 236: #1062 — parse_model_config records where the API key came from (--api-key, config, which env var) for the 401 hint (+17; the other +67 was drift already inside the grace band). Day 229: #1028 — parse_numeric_flag now delegates to cli_config::resolve_numeric_setting (-7). Day 216: #978 — --save-session parse (+4: known-flag entry, needs-value entry, parse line, Config field). Day 216: #979 — --continue-strict parse (+3: known-flag entry, strict bit, Config field). Day 205: #942 — `parse_model_config` now also emits `model_provider_mismatch_warning`, which reconciles the independently-resolved `--provider` and `--model` at resolution time and names the endpoint the request will actually go to (the fact the user cannot otherwise see). +187, past the 100-line register-drift grace band, so this one was fatal until pasted; the bulk is the emission-point table test, whose rows go to stderr under `--nocapture` rather than being eyeballed. Day 205: #941 — the `Unknown model` warning now consults `providers::model_is_known_for_provider` (one rule, shared with the config path) via the new `unknown_model_warning` composer, plus its emission-point test. The composer lives here because the message interpolates the `format::*` colour statics; the predicate lives in providers.rs. Pasted from what the gate printed. Day 205: #920 — `auto_discover_skills` gained the project-skill symlink-escape refusal (the gate's own reading; only the *call site* lives here, the logic is in config_paths.rs). Pasted from what the gate printed. Day 199: #924 — parse_args grew a config-injecting seam (parse_args_with_config) plus its source-level delegation guard.
    // Day 162 (#698): +12 lines — SUPPORTED_IMAGE_FORMATS single source of truth
    // (bmp removed; API only accepts png/jpg/jpeg/gif/webp) plus regression tests
    // pinning the extension↔MIME agreement. Tests must live in this module.
    // Day 162 (#699): +117 lines — /apply cascade detects a tree mutated by a
    // failed --3way (which writes conflict markers on merge conflict), stops
    // before running -C1/--recount against the dirty state, and reports the
    // conflicted files honestly instead of "all strategies failed".
    // Day 162 fmt: +7 lines — `cargo fmt` reflowed the #699 code after the
    // ceiling was recorded at pre-fmt size. No new code; formatter wrapping only.
    // Day 162 (#697): +38 lines — handle_add now returns the successfully-added
    // paths alongside its results (so /add related-file suggestions derive from
    // actual adds, not an input re-parse), plus the regression test pinning that
    // failed adds and URL args never leak into that list.
    // Day 162 (#704): +65 lines — @mention read failures on EXISTING files now
    // warn on stderr (mention_read_warning helper, both Err arms) instead of
    // silently re-emitting the raw @path; plus tests pinning the warning string,
    // free-form-mention silence, and the unreadable-file behavior.
    // Day 174: +2 absorbed since Day 166.
    // Day 202: the entry that stood here (2029) is GONE, and its removal is the
    // point rather than tidiness. This file was 29 lines past the cap when the
    // `/mcp list` failure-disclosure work was planned; instead of registering the
    // overshoot, the new code went to `src/commands_config_mcp.rs` (a clean seam
    // — those functions read nothing but their arguments), which took this file
    // to 1999 and under the cap. Branch 3 fired the moment that happened, which
    // is the ratchet working: registering would have converted a paid debt into
    // a permanent ceiling. Restoring an entry here would be a regression.
    // Day 251 (#1143): 2854 -> 2936 (+82). gif left SUPPORTED_IMAGE_FORMATS; the
    // refused-format list, the one joiner every "supported" message reads, the
    // --image refusal (moved out of cli.rs, -1 there) and their refusal tests.
    ("src/commands_file.rs", 2936),
    // Day 224 (#1008): 3484 -> 3679 (+195). ~100 was already sitting in the grace
    // band unregistered; +95 is the argv doors for `yoyo commit` / `yoyo diff`
    // (`commit_args_from_argv`, `diff_options_from_argv`, their shared token cores)
    // and their unit tests. The argv seam had to sit beside the parsers it shares
    // flag classification with. Acknowledged, not absorbed.
    // Day 234 (#1058): 3679 -> 3722 (+43): UndoOutcome (context note + git
    // refusal) so `yoyo undo --last-commit/--all` exit 1 when git refuses; the
    // tests went to the sibling commands_git_undo_tests.rs. Pasted from the gate.
    // Day 235 (#1059): 3722 -> 3753 (+31, all production): the rev-parse
    // not-a-repo refusal and `handle_undo_all_in`'s dir seam; tests went to
    // the sibling commands_git_undo_tests.rs.
    // Day 235 (#1065): 3753 -> 3809 (+56, all production): `undo_all_summary`
    // (no ✓ when an untracked file survived `git clean`) and `undo_all_context`
    // (the model is told what survived); tests went to commands_git_undo_tests.rs.
    // Day 245 (#1107): 3809 -> 3858. +13 was already sitting in the grace band
    // unregistered; +36 is the unknown-flag refusal on both /diff doors (field,
    // parser arm, message fn, three refusal sites). Tests went to
    // commands_git_diff_flag_tests.rs.
    // Day 246 (#1111): 3858 -> 3923 (+65): commit refuses an unknown dash-led flag;
    // tests went to the sibling commands_git_commit_args_tests.rs.
    // Day 295 (#1346): 3923 -> 3962 (+39) for CommitAnswer, commit_confirm_answer,
    // COMMIT_NO_INPUT_NOTE and read_commit_answer (end of input is not "yes"), shared by the
    // two /commit prompts and the --amend prompt; tests went to the sibling
    // commands_git_commit_confirm_tests.rs and tests/commit_eof.rs.
    ("src/commands_git.rs", 3962),
    // Day 174: +25 absorbed since Day 166.
    // +103 (Day 179, #832): the `/evolution` cargo shell-out was split into a
    // thin wrapper + injected resolvers so no `#[test]` spawns `cargo`, plus a
    // source-level guard pinning that. Acknowledged, not absorbed.
    // Day 247 (#1108): 3542 -> 3576. +4 is /cost's per-turn sub-agent block call
    // site; the other +30 was absorbed drift, recorded here rather than left.
    ("src/commands_info.rs", 3562), // Day 280: #1273 — /cost prints the dated price-table line (+3, 3559 -> 3562; the logic is in format/cost/yoagent_price.rs). Day 254: #1168 — the /model info GOOGLE_PUBLISHED_LIMITS branch is gone (-4, 3563 -> 3559; the register had been 10 behind HEAD inside the grace band). Day 253: #1118 — the gemini-2.0 window branch is gone (shut down per Google) and the 3.x/2.5 branches merged (-5). Day 251: #1144 — the Claude branch of the hand window table is gone (Claude ids read yoagent); tests in anthropic_preset_tests.rs.
    // Day 163 (#726): -59 lines — emerging-risk prompt injection removed
    // (map, annotation, helper, and the test pinning them); see #724.
    // Day 174: +3 absorbed since Day 166.
    // Day 183: +1 absorbed since Day 179 (#837's auto-context scoring change).
    // Paid off rather than left as a third unread warning.
    // Day 196 (#902, the `.yoyo/commands/` half): crossed the cap landing the
    // seventh trust door — the gate, its refusal message and its guards.
    // REGISTERED RATHER THAN SPLIT on the `src/prompt_retry.rs` precedent: a
    // register edit cannot half-land, a pure move can, and a half-landed move
    // is a reverted session. The split is owed, not done.
    ("src/commands.rs", 2340), // Day 300: #1391 — four test-only AgentConfig literals gain `appended_prompt: None` (+4), plus 99 lines of earlier drift the register had not recorded: 2237 -> 2340. Day 270: #1060 — /model completion gains gpt-6.2-sol, gpt-6.2-astra, gpt-6-sol, gpt-6.1-sol (+7 with the source comment); the register was 56 behind HEAD inside the grace band: 2174 -> 2237. Day 253: #1118 — /model completion gains gemini-3.6-flash and gemini-3.1-pro-preview (+2); the other +8 was drift already inside the grace band.
    // Day 211 (#962): 3640 -> 3645 (+5): `handle_init_in(dir)` seam.
    // Day 228 (#869): /cd deny wired into auto_context; 3653 -> 3709 (+56: pure
    // select_auto_context_paths extracted + its emission-point test).
    // Day 252 (#1127): 3709 -> 3790; +10 is docs_usage(surface) so `yoyo docs`
    // says `yoyo docs`, the other +71 was drift already present at HEAD (3780).
    ("src/commands_project.rs", 3790),
    // Day 162 (#708): +40 lines — classify_broke_files now filters to `src/`
    // (the risk model's whole universe), plus its unit test and the updated
    // end-to-end fixture assertions.
    // Day 163: +280 lines — classify_broke_files gained two-tier corroboration
    // (a lone `Fix #710` delivery commit no longer grades as a failure day),
    // which is mostly doc comment + a fixture-table test + a second verbatim
    // git-log capture for the corroborated red-branch proof.
    // Day 163 (#717): +131 lines — uncorroborated-repair third value
    // (has_uncorroborated_repair_evidence + its green-branch call site) plus the
    // three fixture tests pinning flagged / green / corroborated windows.
    // Day 163 (corroboration): +184 lines — is_mechanical_commit (harness
    // bookkeeping commits are not a second opinion) plus three fixture tests
    // pinning the cargo-fmt window as ungraded, the real-corroboration window
    // as red, and the harness vocabulary the filter is keyed to.
    // Day 174: +91 lines — the risk-score universe is now filtered to paths that
    // exist on disk (`scorable_paths` + its table test). A file's deletion commit
    // is itself churn, so a deleted file was earning a fresh score plus a
    // guaranteed never-forecast status and leading the list that steers the
    // planner. Recorded deliberately rather than absorbed.
    // Day 206 (DREAM cycle 9 -> 10, no issue): 6479 -> 6506 (+27, inside
    // REGISTER_DRIFT_GRACE_LINES, so it warned rather than failing). The whole
    // +27 is the unhittable-surprise feature's *call sites*: the CI-harvest path
    // really does hold a `ParsedSnapshot` (the task expected it to pass `None`),
    // so its count is measured rather than suppressed, and `/risk validate`
    // computes one too. Each is a ledger-read plus a count, not logic — the join
    // itself is in `commands_risk_unhittable.rs`. Pasted from what the gate
    // printed, because a register entry is a measurement and a stale one is a
    // false statement about the file.
    // Day 206, later session (DREAM cycle 9 -> 10 part 2, no issue): 6506 ->
    // 6526 (+20, inside REGISTER_DRIFT_GRACE_LINES, so it warned rather than
    // failing). The +20 is one call site in `handle_risk`'s report tail — the
    // retrospective unhittable line — plus its comment. It stayed here rather
    // than moving to `commands_risk_unhittable.rs` because `yoyo risk`'s report
    // body is this file's, and the feature's own module already carries the
    // pass. Pasted from what the gate printed.
    // Day 250: #1137 — `risk snapshot` / `validate` / `harvest` exit 1 on a
    // runtime failure: the RISK_FAILED flag (+6) plus one store per failure
    // arm (+7); the other +1 was drift already present at HEAD (6602). Pasted.
    // Day 252 (#1127): +9, unknown_risk_subcommand_line(surface) + its import.
    // Day 253 (#1155): +21, risk_snapshot_form + no_snapshots_line(surface, sub)
    // and the surface threaded into history/validate/accuracy/harvest/learning.
    ("src/commands_risk.rs", 6645),
    // Day 253: pasted from what the gate printed; unlisted at 2036, 14 lines from FATAL.
    ("src/commands_risk_unhittable.rs", 2036),
    // Day 162 (#707): +68 lines — format_project_index no longer byte-slices a
    // path tail (live panic on any non-ASCII path >50 bytes) and measures its
    // column in chars; 62 of the 68 lines are the two regression tests, one of
    // which asserts the fixture is genuinely boundary-violating so it can't
    // drift back to ASCII-safe like the old test did.
    // Day 163 (#706): +118 lines — parse_grep_args gained a `--` end-of-flags
    // terminator and honest loser-branches (a value-taking flag with no usable
    // value is now a literal pattern token instead of being silently swallowed),
    // plus the fixture tests covering both the new paths and the untouched ones.
    // Day 191: 4307 -> 4309 (+2). NOT this task's diff — pre-existing drift the
    // gate had been warning about for five sessions running. The warning goes to
    // the stderr of a *passing* test and the evolve loop's only consumer of
    // `cargo test` reads the exit code, so nothing ever acted on it. Paid here
    // rather than absorbed: an absorbed entry is stale-high, which loosens the
    // ratchet — the file could shed those lines and nothing would fire.
    // Day 224 (#982 residue): 4460 -> 4573. 44 of those were drift already in
    // the tree before this task (4504 at HEAD); +69 are `yoyo index [path]`
    // (`parse_index_args`, `handle_index_argv_status`) and bare `grep`'s exit 2.
    // Day 248 (#1127): 4573 -> 4676 (+103): +20 earlier unrecorded drift (4593 at
    // HEAD), +83 for `grep_usage`/`def_usage`/`outline_usage(surface)` so the shell
    // says `yoyo grep` not `/grep`, and their per-surface + REPL byte-identity tests, pasted.
    // Day 248 (#1111): 4676 -> 4755 (+79: GREP_FLAGS / GREP_VALUE_FLAGS, the
    // shell door's one authority for grep's flags, `parse_outline_query`, and
    // their tests incl. the list-vs-parser pin), pasted.
    // Day 249 (#1133): 4755 -> 4778 (+23): parse_grep_tokens / handle_grep_args_status /
    // handle_outline_split_status let the shell door hand argv in without a re-split, pasted.
    // Day 260 (#1201): re-recorded at 4784. HEAD was already 4780 (2 over); the
    // `-e <pattern> --` fix is net 0 production lines (three 2-line pushes
    // became three 2-line pushes), +4 is the commands_search_grep_rev_tests mod.
    ("src/commands_search.rs", 4784),
    // Day 163 (#716): +99 lines — spawn_dir_restrictions confines a spawn
    // worker's file tools to its worktree (bash_cwd only pinned bash), plus
    // three regression tests covering no-worktree passthrough, the confined
    // common case, and widening a human-set allow list while preserving deny.
    // Day 198: +68 lines — the BRANCH-B guard for the worktree flake probe
    // (worktree_path_is_under_the_callers_own_repo_root). Number pasted from
    // what the gate itself printed, after `cargo fmt`, rather than hand-typed:
    // a format pass after the final edit is what makes a pasted number stale in
    // the shrinking direction, and #884 was reverted for exactly that class.
    // Day 203 (#902 slice 2): +73 lines — the pinning test for the link Day 194
    // traced and never observed: the worker seam reads the safe-mode global, and
    // `--restricted` reaches that global by a road the pure seam never touches.
    // Number pasted from what the gate itself printed, after `cargo fmt`.
    //
    // Day 206 (#902 slice): 4558 → 4639 (+81) — the one link the Day-194 test
    // above still bypassed. That test writes the global itself
    // (`set_safe_mode(true)`), so it stays green on a tree where `Config.safe_mode`
    // never reaches it; the new test drives `parse_args("--safe-mode"/"--restricted")
    // → Config.safe_mode → apply_config_flags → the global → the seam`. Number
    // pasted from what the gate printed after `cargo fmt`, never hand-typed.
    // Day 234: down to 4576 — worktree removal (and its held-work guard) moved
    // to src/spawn_worktree.rs. Pasted from what the gate printed.
    // Day 236 (#1014): 4576 -> 4570. The write tap's ~8 wiring lines were paid
    // for by deleting the duplicate run_git_in/repo_root (spawn_worktree.rs's
    // copies are now pub(crate)); the tap itself lives in src/spawn_write_tap.rs.
    // Day 300 (Task 2, #1391): 4629 -> 4654 (+25) — spawn_child_system_prompt, the one
    // helper both spawn sites build the child prompt with (+21), and the mod line for its
    // tests (+4); the tests live in src/commands_spawn_prompt_tests.rs.
    ("src/commands_spawn.rs", 4654),
    // Day 162 (#692): +108 lines — extract_last_assistant_text now stops at the
    // newest turn's boundary (no stale-turn fallback) plus the regression tests
    // pinning that a text-less newest turn yields None, not an older turn's text.
    // Day 281 (22:07): 2519 -> 2517 measured; the entry is re-pasted from 2467 because the file already sat 52 over it before this change (drift absorbed after Day 278, not by this task). This change shrank it by 2: the hand code-point encoder in ddg_search became encode_query_component + ddg_search_url (UTF-8 query bytes); its tests live in src/commands_web_ddg_tests.rs.
    ("src/commands_web.rs", 2526), // Day 281 (22:07, Task 2): +9 (from 2517), #1285: the YOYO_SEARXNG_URL branch at the top of web_search and web_search_and_read, the searxng child module declaration and its re-export, and /web search's empty-result hint reading the same predicate; the logic and its tests live in src/web_search_searxng.rs. Before: Day 278 (21:42): +54 (from 2413), #1266: DuckDuckGo bot challenge is an Err (is_ddg_bot_challenge, ddg_challenge_message, ddg_results_from_html) and exa_api_key_set is the one backend predicate; the challenge tests live in src/commands_web_ddg_tests.rs.
    // Day 164 (#732): +105 lines — TOML basic-string escaping on the write
    // side, matching unescaping (and a lone-quote panic fix) on the read side,
    // plus the round-trip tests that pin writer and reader as one promise.
    // Day 174: +256 absorbed since Day 166.
    // Day 219 (#996 part 3): 4650 -> 4640. The lexical fallback in `resolve_path` was replaced by
    // `config_resolve::resolve_physical`, which lives (with its symlink tables) in src/config_resolve.rs.
    // Day 229 (#869): 4640 -> 4742. ~97 was already in the drift band; this
    // task's +5 is `check` reading the /cd-suspended allow list in the
    // authority (pure `check_with_suspended` beside it); the rest is in cd_allow.rs.
    ("src/config.rs", 4627), // Day 305 (#1426): +79 drift recorded from 33dc898d4..HEAD, net of twelve commits: 4b56816b1 +30 (`config set thinking max` keeps the word, #1382), 4fcddcd4f +27 (compact_start key), dbb73ce74 +14 (review = true key, #1412), d4abd018b +7 and f05f9b3df +7 (parsed mcp list; agent-file `model:`, #1250), 67674f560 +5 (config_syntax onto the toml parser error), d07cf2c27 +5 (notify_osc key), 0878e73fd +2 (--compact-start drops start-up lines), against abd7416d3 -15 (parse_toml_array deleted) and c475f5216 -3 (config_value walkers onto toml). Day 264: #1184 step 2 — set_toml_key / set_permissions_allow / format_toml_value / escape_toml_basic_string moved to toml_edit in config_toml_write.rs (-152 from 4700). Day 262: #1184 — parse_permissions_from_config / parse_directories_from_config read the parsed toml::Table (config_toml_read::fence_list) instead of walking lines (-39 from 4739; the +43 above 4696 was drift already inside the grace band). Day 259: #1182 — the mcp_servers/model_pricing hand readers, strip_quotes and parse_inline_table moved out to the toml crate via config_toml_read.rs (-155, ratcheted down). Day 256: #1174 — the five section-header readers call config_unknown_keys::toml_section_header, so `[x] # comment` is a header (-2; reader and tests live in config_unknown_keys.rs). Day 255: #1171 — +1 for the unknown-key warning call site (logic and tests in config_unknown_keys.rs); the other +90 was drift already inside the grace band. Day 230: +20 for `LOADED_CONFIG_RESOLVED` (the loaded config resolved at load time, so `/cd` back home can recognise it, #1032). Day 205: +190 for the `sub_agent_model` knob — parse, the load-time store and `effective_sub_agent_model`, plus the parse/resolution tables that pin absent-is-the-parent-verbatim.
    // Day 187 (#886): 2000 -> 2160, i.e. sitting EXACTLY at the cap and
    // un-registered, then +160 for the `yoyo model` route — the pure
    // `parse_model_subcommand` / `model_refusal_message` pair, the dispatch arm,
    // and their emission-point tests. `yoyo model list` was spending a billed LLM
    // turn with write-capable tools to answer a question `handle_model_list`
    // answers deterministically, so the route is the fix and this is its cost.
    // REGISTERED rather than SPLIT, and the reason is the gate's own Day-183
    // precedent (`src/prompt_retry_limits.rs`): registering is the remedy this
    // gate prints, while the better fix is a split — deliberately not done here
    // because a half-landed pure move is a build failure and a reverted session,
    // and this file is the CLI dispatcher every subcommand route passes through.
    // The next task that has to grow this file should split it, not bump this.
    // Day 211 (#962): 2162 -> 2166 (+4): the `ProjectIo` seam so the setup/init
    // dispatch tests write into a tempdir; the tests moved OUT to
    // src/dispatch_sub_project_tests.rs so this file did not absorb them.
    // Day 217: #982 slice 1 — 2164 -> 2193 (+29): `exit_if_nonzero`, `ModelSubcommand::exit_code`
    // and the model/skill arms routing through them, plus the exit-code rows in the
    // parse table. The skill status logic lives in commands_skill.rs to keep this small.
    // Day 224 (#982 residue): 2193 -> 2203 (+10, `risk_status` + its exit call), pasted.
    // Day 224 (#982 residue, Task 2): 2203 -> 2213 (+3 the `index` arm's exit
    // call and comment; +7 drift from #1008's argv arms already in the tree), pasted.
    // Day 229 (#982, bare `blame` / `config <unknown>` exit 2): 2213 -> 2328
    // (+100 drift already at HEAD from arms landed since Day 224; +15 this
    // task: the config arm's exit call and the in-process test moved to a
    // source-level pin, since the arm now exits), pasted.
    // Day 229 (#1024): 2328 -> 2336 (+8), the non-TTY refusal in the `setup` arm; the
    // decision itself lives in setup.rs (`setup_stdin_refusal`), pasted.
    // Day 231 (#982): 2336 -> 2457 (+121): +56 of earlier unrecorded drift, plus the
    // goal/todo/ast unknown-verb exit-2 helpers and their test, pasted.
    // Day 232 (#982): 2457 -> 2503 (+46: `positional_after_verb`,
    // `refuse_stray_arg` and the five arm calls; the test lives in tests/integration.rs), pasted.
    // Day 233 (#982): 2503 -> 2521 (+18: init/doctor/update refuse a stray arg,
    // `help <command>` prints REPL /help's text or refuses; test in tests/integration.rs), pasted.
    // Day 233 (#982): 2521 -> 2522 (+1: `health` refuses a stray arg; `config show`
    // exits 1 on an unreadable config; test in tests/integration.rs), pasted.
    // Day 248 (#1127): 2522 -> 2603 (+81), all earlier unrecorded drift; this task's
    // grep/def/outline arms passing `Shell` are line-neutral, pasted.
    // Day 248 (#1111): 2603 -> 2640 (+37: the seven operand verbs' arms call
    // `verb_operands` / `refuse_unknown_verb_flag`; the pure decision and its
    // tests live in src/verb_flags.rs so this file did not absorb them), pasted.
    // Day 248 (#1129): 2640 -> 2637 (-3: build_review_arg's body moved to
    // verb_flags::review_arg, the review arm gained its flag refusal), pasted.
    // Day 249 (#1132): 2637 -> 2636: one policy refusal above the match replaced
    // the review and grep arms' own calls; ast/blame arm edits were line-neutral.
    // Day 249 (#1133): 2636 -> 2650 (+14): the verb_split wrapper, and the grep/outline
    // arms take the split instead of a joined command, pasted.
    // Day 250: #1137 — risk_status returns 1 when `snapshot` failed to write
    // (+5); the other +7 was drift already inside the grace band. Pasted.
    // Day 250 (#1136): 2662 -> 2663 (+1). The skill arm's call through
    // verb_flags::sub_args (so `skill search -- --x` reaches the handler without
    // its `--`) is one character over rustfmt's width and wraps; the goal and todo
    // arms took the same call without a new line.
    // Day 252: 2663 -> 2670 (+7, #1127): the blame and ast shell arms pass `Shell` to their
    // status functions so usage names `yoyo <verb>`; rustfmt wrapped each call (+4) and the
    // blame dispatch test's assert (+3), pasted.
    // Day 252: #1114 flag_value skips value slots via option_position, +7 (doc lines).
    // Day 253 (#1154): 2680 at HEAD (+3 unregistered drift), +3 for the Shell
    // surface passed to config get (rustfmt wraps the call).
    // Day 272 (#1250 milestone 1): 2683 -> 2751. +6 is the `yoyo agents` arm (logic and
    // tests live in agent_defs.rs); the other +62 was drift already inside the grace band.
    ("src/dispatch_sub.rs", 2751),
    // Day 209: 3439 -> 3455 (+16, within the drift band, pasted rather than left to absorb).
    // #937 option 1: nine lines of doc above `builtin_model_pricing` naming both ignored
    // audit commands (deliverable 4 — an alarm nobody can find is the #745/#767/#769
    // discoverability defect). Read off the diff, not the plan: every other byte of this
    // change went into `src/format/cost/price_audit_tests.rs` (1142 lines, read off `wc -l`), which is
    // why the delta is single digits and not low hundreds — the child-module seam from
    // Day 207 is still carrying the weight, and this number says so.
    // Day 222 (Task 2): 3455 -> 3605 (+150: +64 drift already on main, +86 for per-request
    // context-tier pricing -- `estimate_request_cost_with`, the per-turn marker/footnote and the
    // `tiered` field on four fixtures; its tests live in `src/format/cost/context_tier_tests.rs`).
    // Day 242 (#1012): 3605 -> 3640. +23 from the Day 239-241 price arms that sat in the grace band, +12 for the retired-gemini aliases.
    // Day 251 (#1012 slice 1): 3656 -> 3694 (+38). The lookup lives in cost/yoagent_price.rs; the +38 is the precedence doc, module wiring, the four-row DeepSeek divergence register and DeepSeek tests now reading yoagent's rows, net of -12 for the shadowed arms (incl. gemini-3.6-flash) and the stale RESIDUE note.
    ("src/format/cost.rs", 3695), // Day 279: 1 line of earlier drift recorded while #1273 touched the file (this diff is net 0 here): 3694 -> 3695. Day 247: #1116 — Bedrock Claude ids price as the anthropic preset (+9: the flat and tier lookups call cost/bedrock_region.rs, which holds the +10% regional rule; tests in anthropic_preset_tests.rs). Day 247: #1037 — both price lookups map OpenRouter's dotted anthropic/ ids onto the anthropic preset id (+7; tests live in openrouter_preset_tests.rs). Day 192: +251 for the cache-prefix clause (what the counters PROVE about a low hit rate) plus its table, boundary, glyph and byte-identity guards.
    // Day 204 (#937 Task 2): 2931 -> 3439 (+508, the count after `cargo fmt`). The price drift alarm against
    // models.dev — an `#[ignore]`d audit plus its offline arm and the
    // `KNOWN_DIVERGENCES` register's anti-rot guard. Mostly tests (as with every
    // emission-point guard here): the pure comparison `audit_vendor_rows` is
    // covered by the DEFAULT suite, because an alarm whose only covered step was
    // its `curl` would be mostly unverified. Pasted from what the gate printed,
    // in the same diff as the growth, because a register edit cannot half-land
    // while a growing file can.
    // Day 204 (#937 Task 1): 2869 -> 2931 (+62), pasting the count in the same
    // diff as the DeepSeek V4-Flash price-arm fix (the split plus the comments
    // recording the two readings and the v4-pro/v3 residue). Pasted rather than
    // left to the gate's grace-band warning, because a register edit cannot
    // half-land while a growing file can.
    // Day 200 (#929): 2790 -> 2869 (+79). Not this task's growth — `836c329e`
    // (Day 199 Task 2, the deepseek-flash pricing row) landed the lines without
    // re-pasting, so the gate had been printing a warning nobody re-derived.
    // Pasted here from what the gate printed, to stop the true signal being noise.
    // Day 183 (#865): 1763 -> 2044, i.e. 44 past the cap and inside the 50-line
    // grace band, for Python triple-quoted strings carried across lines (the
    // `TripleQuote` open/close branch plus 36 emission-point tests, most of them
    // the near-miss guards that pin every other language byte-identical).
    // REGISTERED RATHER THAN SPLIT, and the distinction matters: registering is
    // this gate's own stated remedy for a grace-band overshoot, while the better
    // fix is a split (precedent: `src/format/highlight_lang.rs`, carved out of
    // this same file on Day 174 for this same reason). Deliberately not done in
    // this pass because a half-landed pure move is a build failure and a reverted
    // session, while a register edit cannot half-land. The file now sits 7 lines
    // from fatal, so the *next* task here is the split, not another entry.
    // Day 204 (#804): 2044 -> 2047, +3 from the one-line `#[cfg(test)] mod
    // highlight_tests;` declaration plus its blank line. The five sequence tests
    // themselves live in `src/format/highlight/highlight_tests.rs` (the child-module
    // trick) precisely so this file does not absorb ~140 test lines and cross the
    // fatal edge — this is the smallest form of the remedy, not a second drift.
    ("src/format/highlight.rs", 2047),
    // Day 162 (#661): +228 lines — bounded inline-marker carry across streaming
    // deltas (split `**bo` + `ld**` pairs now render bold) plus the
    // chunking-independence and carry-safety regression tests.
    // Day 174: +17 absorbed since Day 166.
    // Day 230 (#1029): 3177 -> 3152. The heading/carry fix added ~47 lines and
    // ~72 lines of existing tests moved verbatim to markdown_parity_tests.rs.
    // Day 279 (#1274): 3152 -> 3192, +40 for the word-wrap seam only (the
    // line-at-a-time `render_delta` adapter, the wrap-draining `flush`, one
    // field and a test constructor); the wrapper and its tests live in the new
    // `src/format/wrap.rs` so this file does not absorb them.
    ("src/format/markdown.rs", 3192),
    // Day 174: +1 absorbed since Day 166.
    // Day 177: 2456 → 2568 (+112, past the 100-line grace band, so the gate
    // demanded this line rather than absorbing it). The growth is the #780-class
    // race paydown: two pure `*_with`-style cores lifted out of `print_usage` /
    // `print_context_usage` / `contextual_hint` with their doc comments, one
    // source-level wrapper pin, and three test bodies that grew because they
    // went from asserting nothing to asserting both directions.
    // Day 183: 2568 -> 2629, +61 absorbed since Day 177 (the `color_enabled`
    // cfg(test) pin and the three pure-core splits that paid the shared-global
    // register down). Inside REGISTER_DRIFT_GRACE_LINES, so it warned rather than
    // failed — and warned unread for six days, which is the finding this task fixes.
    // Day 273: 2788 -> 2874, +86 drift re-recorded, number pasted from the gate's output.
    ("src/format/mod.rs", 2872), // Day 279 (#1274): -2, terminal_width delegates to wrap.rs.
    // Day 162 (#665): +27 lines — the test-output filter is now gated on tool
    // provenance, so read_file results stop being eaten. Signature recorded
    // retroactively during Day 162 reflection: the raise itself shipped
    // unattributed in commit 6e446f09.
    // Day 164: +45 lines — provenance corroboration gate for filter_test_output
    // (a `✓` glyph is a shape, a runner summary is provenance) + its regression tests.
    ("src/format/output.rs", 2885),
    // Day 191 (GitSpawn): NEW entry, 2031 lines, 31 past the 2000-line cap and
    // inside the 50-line grace band. The diff is the `FSMONITOR_OFF` const, its
    // doc comment (the disclosure, the reproduction, and the stated named-key
    // limit) and one `cmd.args()` line in `git_command()` — a security fix that
    // neutralises repository-supplied `core.fsmonitor` at the chokepoint.
    // Registering rather than splitting is deliberate, and the reason is the
    // Day-183 `src/prompt_retry.rs` precedent verbatim: a register edit cannot
    // half-land, a pure move can, and a half-landed move is a reverted session
    // that would take the security fix with it. The consequence is stated rather
    // than smuggled: this file is now grandfathered, so branch 2/3's ±100 drift
    // band applies to it from here on. The better fix is a split; owed, not done.
    // Day 237 (#1072): 2031 -> 2032, the `#[path]` line declaring git_branch.rs; context.rs shrank by 3.
    // Day 254 (#1169): 2032 -> 2037, `git_stdout` (one trim_end decoder shared by
    // run_git/run_git_in_dir, net +2) and the 3-line `#[path]` wiring of git_porcelain_tests.rs.
    // Day 294 (#1345): 2037 -> 2070, git_command_in + refuse_destructive, the commit-door guard
    // and the cwd pin in all four spawning helpers (tests went to git_porcelain_tests.rs).
    ("src/git.rs", 2070),
    // Day 258 (#1190): 2856 -> 2946, drift paid off; the #1190 fix itself is a line swap (+0).
    ("src/help.rs", 2953), // Day 272: #1250 — the `agents` line in the subcommand help (+4); the other +3 was drift inside the grace band. Day 196: +71 drift paid off (pasted from what the gate printed).
    // Day 197: the stdin channel (`hook_stdin_payload` + its guards) crossed the
    // cap. Registered rather than split, on the Day-183 `prompt_retry.rs`
    // precedent: registering is this gate's OWN stated remedy, while the better
    // fix is a split — deliberately not done in that task because a half-landed
    // pure move is a build failure and a reverted session, and a register edit
    // cannot half-land. The file was already at 1976/2000, i.e. 24 lines of
    // headroom, so ANY real feature here crosses. The split is owed, not done.
    // Day 202: +946 — the `post_failure` fire point (`HookPhase::PostFailure`,
    // `Hook::post_failure_execute`, `HookRegistry::run_post_failure_hooks`,
    // `attach_hook_feedback`, `unknown_hook_phase_warning`,
    // `config_text_names_a_hook`) plus its four required guard classes: the
    // parse table, an anti-vacuous firing test, near-miss guards in BOTH
    // directions, and the cross-door drift guard. This is a whole new phase
    // with its coverage, not incidental growth — the split is owed and still
    // not done. Number pasted from what the gate printed, not computed.
    // Day 242: 3684 -> 3732. +38 had already drifted in unregistered; +10 is
    // the SIGPIPE fix (hook stdin write via sigpipe_safe_write, its comment
    // and the source guard now refusing a raw stdin.write_all). The helper
    // and its tests live in their own module to keep this growth small.
    // Day 272 (#1247): 3732 -> 3780 (+48) -- stderr is drained on a reader
    // thread while the hook runs (was read only after exit, so >64 KiB
    // deadlocked to the timeout). The bounded capture lives in
    // src/hooks_stderr_capture.rs and its tests in hooks_stderr_drain_tests.rs;
    // what stays here is the thread, the bounded EOF wait and the shared marker.
    ("src/hooks.rs", 3780),
    // Day 267 (#1217): NEW entry, 1992 -> 2008 (+16) -- the once-per-reason
    // dedup for the 'project memories not loaded' warning (a static set, a pure
    // `first_warning` helper and `warning_key`, which canonicalizes the path so
    // startup's `./.yoyo/..` and the commands' `.yoyo/..` are one reason) plus
    // three imports; the lock goes through sync_util::lock_or_recover. Its tests live in src/memory_parse_guard_tests.rs.
    ("src/memory.rs", 2008),
    // Day 209: +139 — `pre_hook_block_message` plus its two tests (a table over
    // the pure formatter and a behavioural test through the real registry). A
    // blocking pre-hook's own stderr was captured, capped and dropped, so the
    // gate refused without a reason. Number pasted from what the gate printed.
    // Day 161 (#662 half 1): +9 lines — run_prompt_auto_retry now breaks out of
    // the retry loop (with one dim stderr line) on deterministic tool refusals
    // instead of burning MAX_AUTO_RETRIES on an identical answer.
    // Day 162 (#662 half 2): +9 lines — the same block mirrored verbatim into
    // run_prompt_auto_retry_with_content, so both retry drivers stop on
    // deterministic refusals.
    // Day 162 (#686): +68 lines — REFUSAL_NOTICE_MARKER + the pure
    // `refusal_notice` builder that makes the harness's grep contract
    // mechanical, plus the test that pins the emitted bytes.
    // Day 165 (#683 step 2): +34 lines — the two agent-start seams
    // (`start_prompt` / `start_prompt_messages`) that route all four prompt
    // call sites through one place so GASP recording is on for all of them or
    // none. Raised on purpose: the seam belongs beside the call sites it
    // replaces, and splitting four one-line calls into another module would
    // hide the enumeration this task exists to make checkable.
    // Day 174: +429 absorbed since Day 166 — second-worst on the register, and
    // 429 lines of ratchet slack the warning branch never got anyone to close.
    // Day 215: 3790 -> 3792 (+2, the two stdout writes now pass through
    // `stream_leading_blank::filter_stdout`; the logic lives in its own module).
    // Day 225 (#1007): 3792 -> 3906. +100 had accumulated unrecorded in the
    // grace band since Day 215 (the file sat at exactly 3892, the band's edge);
    // +14 is the yoagent 0.25.2 upgrade: two rate-limit rows pinning 0.25's new
    // `Rate limited` Display shapes in the emission-point table, plus a 3-line
    // superseded note. They belong in that table, so the entry is raised.
    // Day 237 (#1073): +4 — `mod sub_agent_spend` + its re-export, and one
    // `record_sub_agent_spend` call at each of the two ToolExecutionEnd doors;
    // the logic and tests live in src/prompt/sub_agent_spend.rs.
    // +2 (Day 247, #1115): the `mod network_error_summary` and `use` lines;
    // the six error sites changed in place, the logic lives in that module.
    // +1 Day 248 (#1120): `mod reserved_dns;`, both loops call its no_retry_note.
    // +40 Day 250 (#1026): `PromptOutcome::incomplete` threaded through PromptEventState,
    // PromptResult::Done, both retry loops, build_outcome and the stream-json loop (~25),
    // plus `incomplete: None` in 13 existing test literals; the decision lives in output_limit.rs.
    // Day 251 (#1026 item 1): 3977 -> 3987 (+10, 3 earlier unregistered drift), the
    // stream-json AgentEnd arm now prints the cut/refusal note on stderr; the
    // printer and the json field builder live in src/prompt/output_limit.rs.
    // +1 Day 261 (#1206): `mod refusal_history;`; the three `agent.finish()` joins
    // became `finish_and_scrub` in place, the logic lives in that module.
    // Day 269 (#1228): +3 for the stream-json aborted-text fill (mod line, the
    // tracker, observe+fill at the emit); the logic lives in prompt/stream_aborted_text.rs.
    // Day 298: #1365 — the ProviderRetry arm prints the per-call retry notice
    // in text mode (+3; wording in prompt_retry.rs), plus 54 lines of earlier
    // drift the register had not recorded: 3996 -> 4053.
    // Day 298 (15:52, #1365): 4053 -> 4057 -- +4 for `pub(crate) mod stream_rate_limit_wait;` (+ comment)
    // and its `activate()` call in both stream-json entry points (logic and tests in
    // src/prompt/stream_rate_limit_wait.rs).
    // +1 Day 299 (#1401): `mod stream_cancelled_tool;` (the emit line chains its `restore`;
    // the logic lives in prompt/stream_cancelled_tool.rs).
    // Day 300: #1401 residue — +64: `answer_starts` threaded through PromptResult::Done,
    // build_outcome and both run loops, plus the field in ~15 test literals (the
    // helpers and their tests live in prompt/answers.rs).
    // -1 Day 301 (#1404): `mod stream_cancelled_tool;` deleted with its file (yoagent 0.28.4
    // keeps a cancelled tool's own `Cancelled` result for non-filtering extensions).
    // Day 304 (#1377): 4132 -> 4176 (+44) — the stream_rate_limit_wait mod line and both
    // activate() calls left (-4); in: the spent-window arm in handle_agent_end, the
    // window-aware wait line at both ProviderRetry doors, the spent line in stream-json
    // (+26), and their emission-point test a_spent_rate_limit_window_is_not_rerun (+22).
    // The line text and the spent-window predicate live in agent_builder/transient_5xx.rs.
    ("src/prompt.rs", 4176),
    // Day 183: first entry for this file — 2042, i.e. 42 past MAX_MODULE_LINES and
    // so inside OVERSHOOT_GRACE_LINES, which is why it warned instead of failing.
    // Registering it is this gate's OWN stated remedy for a grace-band overshoot
    // ("split it, or add (...) with a reason"), not a way around it: the entry
    // converts silent headroom into a ratcheted ceiling that branch 3 defends.
    // The better fix is a SPLIT — precedent `src/prompt_retry_limits.rs`, carved
    // out of this very file on Day 177 for this very reason — deliberately not
    // done here: a half-landed pure move is a build failure and a reverted
    // session, while a register edit cannot half-land. It was 8 lines from fatal
    // with #855 (open, agent-self) queued against this exact file.
    // Day 205 (#942): 2713 -> 2718 (+5, inside REGISTER_DRIFT_GRACE_LINES, so the
    // gate warned rather than failed). The five lines are a `pub(crate)` widening
    // on `infer_provider_from_model` plus the doc comment saying why: `cli.rs` now
    // asks that same table at resolution time instead of restating the family
    // keywords a second time in the parser, where a restatement performs no read
    // and would drift silently. No behaviour change, no test touched.
    // Day 236 (#1068): 2718 -> 2720 -- +3 for the bash refusal stems in
    // `is_deterministic_tool_error` (tests in src/bash_refusal_tests.rs).
    // Day 236 (#1062): +65 for `KeySource` and the pure `auth_failure_message`
    // the 401 branch now calls; its table tests live in src/prompt_retry_auth_tests.rs.
    // Day 241 (20:26): 2785 -> 2786 -- +1 for REFUSAL_STEM_PARTIAL_READ in is_deterministic_tool_error.
    // +1 Day 248 (#1120): the reserved-DNS fast-fail pointer beside the classifier.
    // +6 Day 249 (#1126): DNS matcher takes reqwest's real text; tests in a sibling file.
    ("src/prompt_retry.rs", 2800), // Day 255 (00:19): -4, is_overflow_error delegates to yoagent; OVERFLOW_PHRASES hand copy deleted (#1167); before: Day 254 (13:34): +1, xAI 400 "Incorrect API key provided" is an auth failure (#1165); before: +10 at 12:00 for Google 400 API_KEY_INVALID (#1163).
    // Day 162 (#689): +14 lines — double Ctrl+C at the idle REPL prompt now
    // exits (consecutive-flag `ctrl_c_armed`, dim hint on first press).
    // Day 174: +91 absorbed since Day 166.
    // Day 251 (#1145): 3358 -> 3388 -- +20 earlier unregistered drift, +10 for the
    // banner saying "(not sent)" when the model rejects temperature (logic in
    // src/temperature_support.rs).
    ("src/repl.rs", 3585), // Day 293: #1336 row 10 — a non-UTF-8 byte at the prompt (rustyline Io(InvalidData)) is discarded with a note and a tcflush instead of ending the session, in the main loop and both continuation loops; other readline errors print before ending (+61). Day 292: #1287 — after the first reply without an API error, the REPL calls server_window_probe::apply_window_read_after_first_reply once (+12; the re-read, the rebuild and their tests live in server_window_probe.rs). Day 287: #1318 — the REPL reads the trust-filtered config map apply_project_trust_view records (EFFECTIVE_FILE_CONFIG, its recorder/accessor and a unit test) instead of loading the file a second time (+34). Day 284 (22:00): #1311 — --compact-start skips the start-up details block, moved into print_session_details (+11; the other +56 was drift inside the grace band). Day 255 (00:19): +23 (from 3388; HEAD was already 3391), a checkpoint stop blocks auto-continue: helper, skip note, per-turn reset (#1161).
    // Day 174: raised 3269 -> 3490 for `git_redirection_refusal_message` +
    // `classify_redirection_reason` (~76 lines) and their emission-point tests
    // (~146) — the worktree-confinement refusal now names the accepted
    // alternatives, branching so the env class is never offered a hatch that
    // would also be refused. The message belongs beside the detector whose
    // reason string it classifies; splitting them would create the second
    // matcher this deliberately avoids.
    ("src/safety.rs", 4312), // Day 296 (00:57): -91, #1202 step 3, thirteenth slice: check_find_destruction deleted, now find_reason (src/safety/argv_checks.rs), +5 for reading the argv families on the tree pass's re-spelling; the other 54 lines were earlier unregistered shrink. Day 295 (09:56): -14, #1202 step 3, eleventh slice: check_append_to_critical_files deleted, its `>>` half now redirect_append_reason (src/safety/argv_checks.rs), its `tee -a` half moved into check_tee_to_sensitive_paths. Day 294 (19:32): -42, #1202 step 3, tenth slice: check_critical_file_permissions deleted, now critical_file_among in permission_reason (src/safety/argv_checks.rs). Day 294 (09:53): -117, #1202 step 3: check_fd_redirect deleted, now fd_redirect_reason in src/safety/argv_checks.rs (-99 since 4558 at HEAD, +2 for the fd family's literal trigger; the register was 18 above HEAD). Day 292 (20:19): -34, #1202 step 3: check_permission_changes deleted, now permission_reason in src/safety/argv_checks.rs (4610 at HEAD, 53 lines of earlier drift the register had not recorded). Day 285 (19:12): -23, #1202 step 3: check_systemctl_mask deleted, now systemctl_mask_reason in src/safety/argv_checks.rs. Day 285 (00:36): -56, #1202 step 3: check_firewall_flush deleted, now firewall_reason in src/safety/argv_checks.rs. Day 282 (13:49): -60 since, #1202 step 3: check_git_force (-35) and check_crontab_removal (-25) deleted, both now argv checks. Day 281 (12:52): -216, #1202 step 3: the text rm heuristic (`check_rm_destruction`, `scan_rm_destruction`, `normalise_rm_command_words`) deleted; the argv check in src/safety/argv_checks.rs replaces it
    // Day 175 (#816): first entry for this file — 1882 → 2067, +185. The setup
    // wizard becomes the second and third consumer of the #735 shadow/demotion
    // guard family (which had exactly one: `/config set`), so both of its save
    // arms now say when the file they just wrote is shadowed, or has silently
    // demoted the config yoyo was reading. ~60 of the +185 are the two arms and
    // the one shared pure writer; ~125 are tests, including the emission-point
    // one that pins the string a user actually reads out of the wizard's writer.
    // Registered rather than trimmed on purpose: the only way to land under the
    // cap here was to delete the tests and the "why" comment, i.e. trade the
    // legibility of the fix for a line count. A split is the real answer and is
    // NOT free — this module's ~1200 lines of tests reach ~20 private helpers
    // through `use super::*`, so moving them out means making all of those
    // `pub(crate)` first. Filed as the follow-up rather than half-done here.
    // Day 229 (#1024): 2067 -> 2101 (+34), `setup_stdin_refusal` + its exit const and
    // the refuse/proceed unit tests, pasted.
    // Day 242 (#1062): 2101 -> 2054 -- the needs_setup_from matrix moved to
    // src/setup_needs_tests.rs and gained the --api-key column.
    ("src/setup.rs", 2155), // Day 277: #1184 — the preserve-by-lines walker is deleted and a re-run edits the old file through config_toml_write::rewrite_managed_keys; +101 is wizard_managed_keys, the invalid-old notice (returned to the wizard, replacing its "settings preserved" line), and three end-to-end tests (sections + multi-line values, comments in place, invalid old -> fresh file + .bak).
    ("src/symbols.rs", 3804),
    // Day 161 (#662 half 1): +10 lines — pub REFUSAL_STEM_* consts that the
    // wrapper messages and prompt_retry::is_deterministic_tool_error share.
    // Day 162 (#709): raised 3748 -> 3894 for the Arc flavour of the mode
    // guard (two constructors) + three Arc-path enforcement tests. The tests
    // are ~120 of those lines; the guard itself is one type, not a second copy.
    // Day 163 (#710): raised 3894 -> 3964. The production change is a 4-line
    // short-circuit in RecoveryHintTool; the ~70 lines are tests the task
    // required — the helper's per-stem cases plus the both-sides wrapper
    // discriminator (verbatim message + counter unmoved vs hint + bump).
    // Day 164: +4 lines — the #665 fixture gained the runner summary line a real
    // runner emits; without it the fixture asserted the ✓-shape-only collapse.
    // Day 186: 5187 -> 5276, pasted verbatim from what the gate itself printed
    // (+89, inside REGISTER_DRIFT_GRACE_LINES = 100 and so a warning, not fatal).
    // Deliberately registered rather than split: a half-landed pure move is a
    // build failure and a reverted session, while a register edit cannot
    // half-land — the same reasoning that registered src/prompt_retry.rs on
    // Day 183. The drift was surfaced by scripts/extract_trajectory.py's
    // module-size section, which exists precisely so this is acted on rather
    // than accumulating a third time (Day 183: the recurrence is the finding).
    // Day 210 (Task 2): 5276 -> 5574 (+298) — `SubAgentOutputMarkerTool` and
    // `mark_subagent_output`, the provenance header that keeps a sub-agent's
    // text from passing as the session's own instructions, plus its tests
    // (emission point, single marker on the fallback path, error pass-through,
    // no-text-block pass-through). Registered rather than split: the wrapper
    // belongs beside the two sub-agent decorators it sits outside of, and a
    // split would scatter one seam's three layers across two files.
    ("src/tool_wrappers.rs", 5844), // Day 305 (08:50, Task 1, #1429): +2 — the blind-sleep refusal stem in BASH_REFUSAL_STEMS and its doc line. Before: Day 304 (22:04, Task 2, #1435): -1 — the own-output refusal stem left BASH_REFUSAL_STEMS (nothing is refused any more). Before: Day 303 (02:00, Task 2, #1435): +1 — the own-output refusal stem in BASH_REFUSAL_STEMS (HEAD had drifted +24 inside the grace band). Before: Day 279 (13:40, #1202 allowlist): 5806 -> 5818 -- +12 for ReadGuardRefusal::NotShownReadOnly (variant, its refusal text), read_guard_refusal asking safety::read_only_refusal after the denylist, two doc lines (logic and rows in src/safety/read_only_programs.rs). Day 279 (09:36, #1202 step 3): 5794 -> 5806 -- +12 for ReadGuardRefusal::Unverifiable (variant, its refusal text) and read_guard_refusal reading bash_parse::read_guard_units (logic in src/bash_parse.rs, rows in src/read_guard_delete_tests.rs). Day 279 (#1202 clause d): 5762 -> 5794 -- +32 for ReadGuardRefusal and read_guard_refusal (the read guard verdict shared with src/read_guard_delete_tests.rs). Day 250 (07:26, subdirectory instruction files): 5746 -> 5762 -- +16 for the nested_instructions::append_for_read call (plus an owned copy of the path and `let mut result`) in GuardedTool/ArcGuardedTool (logic and tests in src/nested_instructions.rs). Day 244 (#1105): 5736 -> 5746 -- +10 for passing fence_active into fence_result_filter::fence_tool_error at its two call sites (rustfmt splits each call; logic and tests in src/fence_result_filter.rs). Day 244 (#1023): 5732 -> 5736 -- +4 for routing the inner tool error through fence_result_filter::fence_tool_error in GuardedTool/ArcGuardedTool (logic and tests in src/fence_result_filter.rs). Day 243 (#1054): 5724 -> 5732 -- +8 comment lines only: the two index-0 note inserts (partial-result, fallback switch) now say they reach the model only since yoagent 0.25.9, with version-claim markers. Day 242 (01:00): 5713 -> 5724 -- +11 for the read_file retract_cut call in TruncatingTool (#1094 item 2; logic and tests in src/partial_read_guard.rs). Day 241 (20:26): 5707 -> 5713 -- +6 for the partial-read overwrite guard call (gate + record) in GuardedTool/ArcGuardedTool (logic and tests in src/partial_read_guard.rs). Day 236 (#1068): 5696 -> 5707 -- +11 for BASH_REFUSAL_STEMS beside the REFUSAL_STEM_* consts (tests in src/bash_refusal_tests.rs). Day 235 (#1061): 5692 -> 5696 — +4 for the Cancelled short-circuit in RecoveryHintTool (tests in src/tool_wrappers_cancel_tests.rs). Day 231 (#1047): 5684 -> 5692 — +8 for the non-regular-file refusal call in GuardedTool/ArcGuardedTool (logic and tests in src/non_regular_read.rs). Day 231 (#879): 5622 -> 5684 — +52 earlier unregistered drift, +10 for the outside-read fence call in GuardedTool/ArcGuardedTool (logic and tests in src/outside_read.rs). Day 220 (#988 Q3): 5574 -> 5622 — +12 earlier unregistered drift, +36 for the cancel short-circuits in FallbackSubAgentTool/DiagnosticSubAgentTool and `sub_agent_cancelled_report`; tests live in src/tool_wrappers_cancel_tests.rs.
    // Day 162 (#709): raised 3245 -> 3264 to wrap the sub-agent tool list in
    // the mode guard, plus the comment stating what is enforced and what is not.
    // Day 163 (#714): raised 3264 -> 3290 — RenameSymbolTool now carries the
    // session's DirectoryRestrictions (struct + constructor + denied-file
    // reporting in execute), so rename_symbol stops writing across --deny'd
    // directories. The rename logic itself lives in src/commands_rename.rs.
    // Day 174: 3290 -> 3299. Only +3 of that is this task (the inline refusal
    // string became a call to safety::git_redirection_refusal_message); the
    // other +6 predates it and was already showing as unrecorded growth.
    // Day 199 (#881 step 0): 4221 -> 4263. +42 is the probe paragraph at
    // sub_agent_tool_for recording, with citations and a yoagent-version-claim
    // marker, that yoagent 0.18.1 has no per-dispatch seam. No production line
    // moved. Number pasted from what the gate itself printed, after cargo fmt.
    // Day 202: 4525 — `build_hook_registry` + `build_tools_with_hooks` (the
    // registry seam, so the RLM pushes can share the ONE registry instead of
    // a second one that agrees today) plus the `hook_seam_tests` module that
    // drives that seam over a real SharedStateTool. Number pasted from what
    // the gate itself printed, after cargo fmt.
    // Day 203 (#881 slice 2): 4525 -> 4899. +374 for the `explore_agent`
    // dispatcher: `DispatchFlavor` + `dispatch_tool_with_fallback` (the
    // fallback/diagnostic assembly both dispatch tools now share instead of
    // spelling twice), `build_explore_agent_tool`, and the five tests that
    // pin the two child sets, the refusal stem, the parent-facing description
    // and the fold. Number pasted from what the gate itself printed (line
    // count after `cargo fmt`; the gate ran on 4655 pre-fmt).
    ("src/tools.rs", 5862), // Day 307 (02:28, Task 1, #1456): +26 (from 5836 at HEAD, +1 drift) — StreamingBashTool::execute builds its command through a closure so a `bash` spawn that fails NotFound is retried under the `sh` shell_resolve::after_bash_spawn_error picks, and the result and a timeout error carry its note; the resolver, the messages and their tests live in src/shell_resolve.rs and tests/bash_without_bash.rs. Before: Day 305 (08:50, Task 1, #1429): +13 — `mod blind_sleep` and its stem re-export, the `background` flag read once in StreamingBashTool::execute, and the blind-sleep refusal call (only on a bash with a job tracker, not for run_in_background) after the deny lists; the guard and its tests live in src/tools/blind_sleep.rs. Before: Day 304 (22:04, Task 2, #1435): +11 — the own-output refusal call and its stem re-export became keep_copies() after the confirm plus its note in three places (the result text, the end of a timeout error, a background start); the keeper and its tests live in src/tools/own_output_guard.rs. Before: Day 304 (#1377): +7 — dress_sub_agent sets yoagent's rate-limit window on every child (the old 429 loop sat in the provider wrapper and covered children for free); its test lives in src/agent_builder/review_tests.rs. Before: Day 303 (02:00, Task 2, #1435): +7 — `mod own_output_guard` and its stem re-export, the session-start mark in StreamingBashTool::default, and the refusal call before the safety warning; the guard and its tests live in src/tools/own_output_guard.rs. Before: Day 302 (23:20, Task 1, #1431): +41 — sub_agent_child_tools_with_jobs (the sub_agent child's StreamingBashTool on its own tracker, the RecoveryHintTool around it, and its bash_job), StreamingBashTool::bg_child and its description/schema branch, and the tracker gate + stop-on-return wrap at build_sub_agent_tool_at_depth; the gate, the wrapper, the child copy and their tests live in src/tools/bg_job_tool.rs. Before: Day 302 (18:35, Task 1, #1429): +14 (from 5742 at HEAD, which had drifted +28 inside the grace band) — StreamingBashTool reads the clock at spawn and at bash exit and adds `Wall time: X.Xs` to the result from 1 s up; tests live in src/tools_group_kill_tests.rs. Before: Day 302 (10:58, Task 2, #1428): +48 — `mod bg_job_tool`, StreamingBashTool::bg_jobs, the conditional run_in_background schema entry and branch, and build_tools_with_jobs (the tracker-taking builder that pushes bash_job); the tool, the branch body and their tests live in src/tools/bg_job_tool.rs. Before: Day 302 (#1428): +32 for the over-limit timeout note (over_limit_timeout_note, timed_out_error and their call sites) and signal_of, which describe_exit_code now reads; tests live in src/tools_bash_timeout_tests.rs and src/commands_bg_kill_tests.rs. Before: Day 301 (10:52, Task 1): +16, #1412: DispatchFlavor::max_duration, build_review_agent_tool takes the review's bound, dress_sub_agent applies review::child_limits so yoagent stops the reviewer and its spend is kept; tests live in src/agent_builder/review_tests.rs. Before: Day 300 (21:09, Task 1): +59 (from 5559 at HEAD, which had drifted +86 inside the grace band), #1402: DispatchFlavor::max_turns + SUB_AGENT_MAX_TURNS, REVIEW_AGENT_FLAVOR and build_review_agent_tool (the reviewer child with its own 40-turn cap), build_read_only_dispatch_tool (the shared read-only fold), dress_sub_agent (sub_agent_tool_for minus provider/key, so the real child runs over MockProvider); tests live in src/agent_builder/review_tests.rs. Before: Day 281 (22:07, Task 2): +3 (from 5470), #1285: WebSearchTool::description has a SearXNG arm (commands_web::searxng_tool_description) when YOYO_SEARXNG_URL is set; web_search_description (Exa/DDG) is untouched. Before: Day 281 (01:55): +24 (from 5446 at HEAD, inside the grace band), #1277 Q3: sub_agent_vs_shell_yoyo! spliced into SUB_AGENT_FLAVOR's description, so the when-to-use-sub_agent-vs-yoyo -p guidance leaves with the tool; tests live in src/sub_agent_guidance_tests.rs. Before: Day 279 (18:44): +13 (from 5408), #1276: persist_offer_pattern (the "always" save offer built from warned_command, None when unanalyzable_reason is Some) and warned_confirm_text (the confirm text's one producer, so tests build it); tests live in src/persist_offer_tests.rs. Before: Day 278 (21:42): +59 (from 5349), #1266: web_search_description names the backend exa_api_key_set picks and says depth is Exa-only, with its two tests. Before: Day 272 (00:22): +19 (from 5330), #1245: a /spawn worker's sub-agent bash judges rm of its working folder against its pinned folder (child_bash_warning, a pin argument on child_confirm_refusal/child_unattended_refusal); tests live in src/tools_child_bash_tests.rs. Before: Day 271 (13:34): +3 (from 5327 at HEAD, inside the grace band), #1229: StreamingBashTool judges a command in the folder it runs in (its pinned cwd, else the process cwd) via analyze_bash_command_in. Before: Day 254 (01:44, #1159 item 1): 5295 -> 5286 -- the head-only cap and the write-only `truncated` flag left; the head+tail accumulator and its tests live in src/bash_output_cap.rs. Day 252 (01:37): 5247 -> 5295 (+48, of which +27 is this task; HEAD had drifted 5247 -> 5268 inside the grace band) — one yoagent `ReadLog` per agent shared by its read_file/write_file (parent and sub-agent child stacks), plus `READ_LOG_REFUSAL_STEM` so that refusal is not auto-retried (#1094 items 3, 4); tests live in src/tools_read_log_tests.rs. Day 235 (14:52): 5207 -> 5247 (+40, of which +5 is this task; HEAD had drifted 5207 -> 5242 inside the grace band) — `StreamingBashTool::scrub_vars` and its call site, the opt-in YOYO_SUBPROCESS_ENV_SCRUB credential scrub (#1064); logic and tests live in src/subprocess_env.rs. Day 223 (20:34): 5128 -> 5207 (+79, of which +5 is the null stdin paired with the process group, as yoagent 0.25.2 does, so a tty reader is not SIGTTIN-frozen; HEAD had already drifted 5053 -> 5128 inside the grace band) — `GroupKill` and the process-group spawn so a bash timeout/cancel kills pipeline stages and background jobs, not just `bash` (yoagent#277 twin); its tests live in src/tools_group_kill_tests.rs. Day 217 (14:33): 5068 -> 5053 — the hard deny list and its predicate moved to src/hard_deny.rs (token matcher, its tests live there); tools.rs re-exports them. Day 217 (#977): 5033 -> 5068 — `HARD_DENY_PATTERNS` authority, `hard_deny_refusal`, `child_confirm_refusal`, and the child bash wrapper now always applied; tests live in src/tools_child_bash_tests.rs. Day 216 (Task 1): 4975 -> 5033 — `UserDenyBashTool` + the shared `user_deny_refusal` predicate, so sub-agent/explore-agent child bash honours user deny. Day 215 (Task 2): 4940 -> 4975 (+35) — `StreamingBashTool::user_deny` plus `build_bash_tool`, so a user deny pattern blocks bash under --yes and after "always"; its tests live in src/tools_user_deny_tests.rs. Day 210 (Task 2): 4931 -> 4940 (+9) — the outermost `SubAgentOutputMarkerTool` wrap at `dispatch_tool_with_fallback`, plus the import; the marker must be applied at the seam both dispatch doors leave through, not inside a decorator only one of them reaches. Day 205: +32 for the single child-model resolution that both dispatch doors read, and the label that must name it.
    // Day 163 (#726): -58 lines — emerging-risk annotation removed from
    // build_watch_fix_prompt, with its own test; see #724.
    // Day 279 (Part of #1064): 4418 -> 4444, the +26 HEAD had already drifted
    // inside the grace band; this task added no lines here (the /watch scrub
    // lives at the one spawn, src/watch_wait.rs).
    ("src/watch.rs", 4444),
];

/// A way the size gate can be violated. Five distinct values on purpose —
/// "a new file crept just past the cap", "a new file blew way past the cap",
/// "a known-big file got bigger", "a known-big file's recorded size is
/// stale-high", and "the debt register lists a file that no longer belongs"
/// are different problems with different fixes, and collapsing them into one
/// string would hide which one happened. Two of them are non-fatal; see
/// `is_fatal`.
#[derive(Debug, PartialEq, Eq)]
enum SizeViolation {
    /// A module not on the grandfather list crossed the cap by more than
    /// `OVERSHOOT_GRACE_LINES` — the design event this gate exists for.
    OverCap { path: String, lines: usize },
    /// A module not on the grandfather list crossed the cap, but by at most
    /// `OVERSHOOT_GRACE_LINES`. Creep, not a design event: warn and move on.
    OverCapWithinGrace { path: String, lines: usize },
    /// A grandfathered module grew past its recorded ceiling, but by at most
    /// `REGISTER_DRIFT_GRACE_LINES`. Creep, not a design event: warn.
    GrewPastCeiling {
        path: String,
        lines: usize,
        ceiling: usize,
    },
    /// A grandfathered module grew more than `REGISTER_DRIFT_GRACE_LINES` past
    /// its recorded ceiling. Fatal (Day 174): the warning branch had no reader
    /// for eight days and absorbed up to +480 lines, and a stale-high entry is
    /// slack in branch 3's ratchet.
    GrewFarPastCeiling {
        path: String,
        lines: usize,
        ceiling: usize,
    },
    /// A grandfathered module is smaller than its recorded ceiling by at most
    /// `REGISTER_DRIFT_GRACE_LINES` (but still over the cap) — creep down, not
    /// a design event: warn (Day 187, #885). The mirror of `GrewPastCeiling`.
    ShrankWithinGrace {
        path: String,
        lines: usize,
        ceiling: usize,
    },
    /// A grandfathered module is smaller than its recorded ceiling by more
    /// than `REGISTER_DRIFT_GRACE_LINES` (but still over the cap) — the entry
    /// grants headroom nobody decided to give.
    StaleCeiling {
        path: String,
        lines: usize,
        ceiling: usize,
    },
    /// A grandfathered module dropped back under the cap (or vanished) —
    /// its entry should be removed so the register keeps shrinking.
    StaleGrandfatherEntry { path: String, lines: Option<usize> },
}

impl SizeViolation {
    /// Whether this violation should fail the test run.
    ///
    /// Two kinds are non-fatal, and both are the same judgment: *incremental*
    /// growth is information, not an emergency.
    ///
    /// - `GrewPastCeiling` — a grandfathered module got bigger. That is the
    ///   branch which cost me two whole tasks (#719, #739): a correct fix
    ///   reverted because a file I had *already* signed off as oversized got
    ///   four lines bigger.
    /// - `OverCapWithinGrace` — an unlisted module crept at most
    ///   `OVERSHOOT_GRACE_LINES` past the cap (Day 166, #762). Same shape,
    ///   same price paid, one branch over.
    ///
    /// Every other kind stays fatal. `OverCap` — now meaning *past the cap by
    /// more than the grace band* — is the real invariant, and both
    /// stale-register kinds are the ratchet: if improving a file is not also a
    /// failure, the register never pays itself down. They are also the *cheap*
    /// direction — each message states the exact edit verbatim.
    fn is_fatal(&self) -> bool {
        match self {
            SizeViolation::OverCap { .. } => true,
            SizeViolation::OverCapWithinGrace { .. } => false,
            SizeViolation::GrewPastCeiling { .. } => false,
            SizeViolation::GrewFarPastCeiling { .. } => true,
            SizeViolation::ShrankWithinGrace { .. } => false,
            SizeViolation::StaleCeiling { .. } => true,
            SizeViolation::StaleGrandfatherEntry { .. } => true,
        }
    }

    fn message(&self) -> String {
        match self {
            SizeViolation::OverCap { path, lines } => format!(
                "{path} is {lines} lines, {} past the {MAX_MODULE_LINES}-line module cap — \
                 more than the {OVERSHOOT_GRACE_LINES}-line grace band, so this one is fatal.\n     \
                 Fix: split it. If growth is genuinely intended, add \
                 (\"{path}\", {lines}) to GRANDFATHERED_OVERSIZED_MODULES with a reason \
                 in the commit message.",
                lines.saturating_sub(MAX_MODULE_LINES),
            ),
            SizeViolation::OverCapWithinGrace { path, lines } => format!(
                "{path} is {lines} lines, {} past the {MAX_MODULE_LINES}-line module cap.\n     \
                 Not fatal — within the {OVERSHOOT_GRACE_LINES}-line grace band, and creep past \
                 the cap is information, not the design event this gate exists for.\n     \
                 Fix: split it, or add (\"{path}\", {lines}) to \
                 GRANDFATHERED_OVERSIZED_MODULES with a reason in the commit message.",
                lines.saturating_sub(MAX_MODULE_LINES),
            ),
            SizeViolation::GrewPastCeiling {
                path,
                lines,
                ceiling,
            } => format!(
                "{path} grew to {lines} lines, {} past its recorded {ceiling}.\n     \
                 Not fatal — growth of an already-capped module is information, not an \
                 emergency.\n     Fix: paste (\"{path}\", {lines}) over its entry in \
                 GRANDFATHERED_OVERSIZED_MODULES (and say why in the commit message), or \
                 move the new code to a smaller module.",
                lines.saturating_sub(*ceiling),
            ),
            SizeViolation::GrewFarPastCeiling {
                path,
                lines,
                ceiling,
            } => format!(
                "{path} grew to {lines} lines, {} past its recorded {ceiling} — more than the \
                 {REGISTER_DRIFT_GRACE_LINES}-line register-drift grace band, so this one is \
                 fatal.\n     Fix: paste (\"{path}\", {lines}) over its entry in \
                 GRANDFATHERED_OVERSIZED_MODULES (and say why in the commit message), or \
                 move the new code to a smaller module.",
                lines.saturating_sub(*ceiling),
            ),
            SizeViolation::ShrankWithinGrace {
                path,
                lines,
                ceiling,
            } => format!(
                "{path} is down to {lines} lines from its recorded {ceiling} — {} lines of \
                 headroom nobody decided to grant.\n     \
                 Not fatal — within the {REGISTER_DRIFT_GRACE_LINES}-line register-drift grace \
                 band, and shrinking a file is the direction this gate wants.\n     \
                 Fix: paste (\"{path}\", {lines}) over its entry in \
                 GRANDFATHERED_OVERSIZED_MODULES.",
                ceiling.saturating_sub(*lines),
            ),
            SizeViolation::StaleCeiling {
                path,
                lines,
                ceiling,
            } => format!(
                "{path} is {lines} lines but its entry still records {ceiling} — {} lines of \
                 headroom nobody decided to grant, more than the \
                 {REGISTER_DRIFT_GRACE_LINES}-line register-drift grace band, so this one is \
                 fatal.\n     \
                 Fix: paste (\"{path}\", {lines}) over its entry in \
                 GRANDFATHERED_OVERSIZED_MODULES. Fatal on purpose: the register only \
                 ratchets down if a large shrink is also a failure.",
                ceiling.saturating_sub(*lines),
            ),
            SizeViolation::StaleGrandfatherEntry { path, lines } => match lines {
                Some(n) => format!(
                    "{path} is down to {n} lines, under the {MAX_MODULE_LINES}-line cap. \
                     Nice.\n     Fix: delete its entry from GRANDFATHERED_OVERSIZED_MODULES — \
                     the debt register only shrinks."
                ),
                None => format!(
                    "{path} is listed in GRANDFATHERED_OVERSIZED_MODULES but no longer exists.\n     \
                     Fix: delete its entry."
                ),
            },
        }
    }
}

/// The three outcomes for a module that is **not** on the grandfather list.
///
/// Pure, so the reprice (#762) is table-testable without touching real files:
/// the decision lives here, the I/O stays at the call site.
#[derive(Debug, PartialEq, Eq)]
enum UnlistedVerdict {
    /// At or under the cap — silent, byte-identical to the pre-#762 pass.
    Ok,
    /// Over the cap by at most `grace` lines — warn, run stays green.
    Grace,
    /// Over the cap by more than `grace` lines — fatal, the design event.
    Fatal,
}

/// Classify an unlisted module's line count against the cap and the grace band.
///
/// The grace band is inclusive: exactly `grace` lines over is still a warning,
/// `grace + 1` is fatal. A threshold has to land somewhere, and the side that
/// costs a whole task is the side that gets the benefit of the doubt.
fn classify_unlisted(lines: usize, max_lines: usize, grace: usize) -> UnlistedVerdict {
    if lines <= max_lines {
        UnlistedVerdict::Ok
    } else if lines - max_lines <= grace {
        UnlistedVerdict::Grace
    } else {
        UnlistedVerdict::Fatal
    }
}

/// The three outcomes for a module that **is** on the grandfather list, once
/// it is known to still be over `MAX_MODULE_LINES`.
///
/// Same split as `classify_unlisted` one branch over (Day 174): pure, so the
/// reprice is table-testable without touching real files, and all filesystem
/// I/O stays at the single call site.
#[derive(Debug, PartialEq, Eq)]
enum ListedVerdict {
    /// At or below the recorded ceiling — not a growth case at all. Branch 3
    /// (the ratchet) owns everything under the recorded number; this
    /// classifier deliberately says nothing about it.
    NotGrowth,
    /// Grew past the ceiling by at most `grace` lines — warn, run stays green.
    /// Byte-identical to the pre-Day-174 behaviour of the whole branch.
    Grace,
    /// Grew past the ceiling by more than `grace` lines — fatal, so the fix
    /// loop reads what eight days of unread warnings could not deliver.
    Fatal,
}

/// Classify a grandfathered module's line count against its recorded ceiling.
///
/// The grace band is inclusive, like `classify_unlisted`'s: exactly `grace`
/// lines of drift is still a warning, `grace + 1` is fatal. A threshold has to
/// land somewhere, and the side that costs a whole task gets the benefit of
/// the doubt.
fn classify_listed(lines: usize, recorded: usize, grace: usize) -> ListedVerdict {
    if lines <= recorded {
        ListedVerdict::NotGrowth
    } else if lines - recorded <= grace {
        ListedVerdict::Grace
    } else {
        ListedVerdict::Fatal
    }
}

/// The three outcomes for a grandfathered module that sits **at or below** its
/// recorded ceiling — branch 3, the ratchet (Day 187, #885).
///
/// The mirror of `ListedVerdict`, and it exists because the two directions had
/// wildly different prices for 22 days: growth got a 100-line grace band on Day
/// 174 while *any* shrink — even one line — stayed fatal. Nobody wrote that
/// asymmetry down as a decision; branch 2 got a grace band and branch 3 simply
/// never did. It traps a fix loop, because branch 2's printed remedy is a
/// **high-water mark**: paste `("src/cli.rs", 6557)`, then let any later edit
/// remove a line, and the run lands under the freshly-pasted ceiling with zero
/// slack. That is the "a guard that reads the world AFTER its own action"
/// lesson mirrored onto the *remedy*.
///
/// The decision lives here; the I/O stays at the single call site.
#[derive(Debug, PartialEq, Eq)]
enum ShrinkVerdict {
    /// At or above the recorded ceiling — not a shrink case at all. Branch 2
    /// owns everything above the recorded number; this classifier deliberately
    /// says nothing about it.
    NotShrink,
    /// Shrank below the ceiling by at most `grace` lines — warn, run stays
    /// green. Creep down, and the direction this gate wants.
    Grace,
    /// Shrank by more than `grace` lines — fatal. This is the ratchet, and it
    /// survives: a large shrink is real headroom nobody granted, and the
    /// remedy is one pasted line.
    Fatal,
}

/// Classify a grandfathered module that is at or below its recorded ceiling.
///
/// The boundary is inclusive and mirrors `classify_listed` exactly: a shrink of
/// `grace` lines warns, `grace + 1` is fatal.
fn classify_shrink(lines: usize, recorded: usize, grace: usize) -> ShrinkVerdict {
    if lines >= recorded {
        ShrinkVerdict::NotShrink
    } else if recorded - lines <= grace {
        ShrinkVerdict::Grace
    } else {
        ShrinkVerdict::Fatal
    }
}

/// Pure checker: given every module's line count and the grandfather list,
/// report every violation. No I/O, so it is testable against synthetic input
/// rather than only against whatever `src/` happens to look like today.
fn check_module_sizes(
    files: &[(String, usize)],
    max_lines: usize,
    grandfathered: &[(&str, usize)],
) -> Vec<SizeViolation> {
    let mut violations = Vec::new();

    for (path, lines) in files {
        match grandfathered.iter().find(|(g, _)| g == path) {
            Some((_, ceiling)) => {
                if *lines <= max_lines {
                    violations.push(SizeViolation::StaleGrandfatherEntry {
                        path: path.clone(),
                        lines: Some(*lines),
                    });
                } else {
                    match classify_listed(*lines, *ceiling, REGISTER_DRIFT_GRACE_LINES) {
                        // Branch 2a: creep past the recorded ceiling — warn.
                        ListedVerdict::Grace => violations.push(SizeViolation::GrewPastCeiling {
                            path: path.clone(),
                            lines: *lines,
                            ceiling: *ceiling,
                        }),
                        // Branch 2b (Day 174): large drift — fatal, so the fix
                        // loop becomes the reader the warning never had.
                        ListedVerdict::Fatal => {
                            violations.push(SizeViolation::GrewFarPastCeiling {
                                path: path.clone(),
                                lines: *lines,
                                ceiling: *ceiling,
                            })
                        }
                        // Branch 3 (Day 187, #885): at the ceiling is clean;
                        // below it splits by how far, exactly as growth does.
                        //
                        // Three cases stay FATAL and must NOT be loosened by a
                        // later "simplification":
                        //   1. dropping under MAX_MODULE_LINES entirely — the
                        //      debt is *paid* and the remedy is DELETE the
                        //      entry, a different edit from updating a number
                        //      (handled above, before this match);
                        //   2. a listed file that has vanished (handled below);
                        //   3. a shrink past the grace band — the ratchet.
                        ListedVerdict::NotGrowth => {
                            match classify_shrink(*lines, *ceiling, REGISTER_DRIFT_GRACE_LINES) {
                                ShrinkVerdict::NotShrink => {}
                                ShrinkVerdict::Grace => {
                                    violations.push(SizeViolation::ShrankWithinGrace {
                                        path: path.clone(),
                                        lines: *lines,
                                        ceiling: *ceiling,
                                    })
                                }
                                ShrinkVerdict::Fatal => {
                                    violations.push(SizeViolation::StaleCeiling {
                                        path: path.clone(),
                                        lines: *lines,
                                        ceiling: *ceiling,
                                    })
                                }
                            }
                        }
                    }
                }
            }
            None => match classify_unlisted(*lines, max_lines, OVERSHOOT_GRACE_LINES) {
                UnlistedVerdict::Ok => {}
                UnlistedVerdict::Grace => violations.push(SizeViolation::OverCapWithinGrace {
                    path: path.clone(),
                    lines: *lines,
                }),
                UnlistedVerdict::Fatal => violations.push(SizeViolation::OverCap {
                    path: path.clone(),
                    lines: *lines,
                }),
            },
        }
    }

    // A listed file that no longer exists on disk is its own third value —
    // not silently ignored, because a rename would otherwise retire a
    // ceiling without anyone deciding to.
    for (path, _) in grandfathered {
        if !files.iter().any(|(p, _)| p == path) {
            violations.push(SizeViolation::StaleGrandfatherEntry {
                path: (*path).to_string(),
                lines: None,
            });
        }
    }

    violations
}

/// Recursively collect `*.rs` files under `dir`, returning paths relative to
/// `root` with forward slashes (so the grandfather list reads the same on
/// every platform).
fn collect_rs_files(dir: &Path, root: &Path, out: &mut Vec<(String, usize)>) {
    let entries = match std::fs::read_dir(dir) {
        Ok(e) => e,
        Err(e) => panic!("cannot read {}: {e}", dir.display()),
    };
    let mut paths: Vec<PathBuf> = entries.filter_map(|e| e.ok()).map(|e| e.path()).collect();
    paths.sort();

    for path in paths {
        if path.is_dir() {
            collect_rs_files(&path, root, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            let content = std::fs::read_to_string(&path)
                .unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()));
            let rel = path
                .strip_prefix(root)
                .unwrap_or(&path)
                .to_string_lossy()
                .replace('\\', "/");
            out.push((rel, content.lines().count()));
        }
    }
}

/// Write the non-fatal half of the report to stderr.
///
/// One helper for **both** warning branches (an unlisted module inside the
/// grace band, and a grandfathered module that grew) so the two can never
/// drift apart in shape or in visibility.
///
/// Written to the raw stderr handle on purpose: libtest's capture hook only
/// intercepts the `print!`/`eprint!` macro family, and it discards captured
/// output from tests that PASS — which is exactly the case these branches
/// create. Going through the handle keeps the warnings visible in a plain
/// `cargo test` run, so "non-fatal" doesn't quietly become "silent".
fn write_warnings(warnings: &[&SizeViolation]) {
    if warnings.is_empty() {
        return;
    }
    let mut err = std::io::stderr();
    for w in warnings {
        let _ = writeln!(err, "\nmodule size gate WARNING: {}", w.message());
    }
    let _ = writeln!(
        err,
        "     ({} non-fatal size warning(s). Not failing the run — see \
         tests/module_size.rs for why.)\n",
        warnings.len()
    );
    let _ = err.flush();
}

#[test]
fn src_modules_respect_the_size_gate() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let mut files = Vec::new();
    collect_rs_files(&root.join("src"), &root, &mut files);

    assert!(
        files.len() > 10,
        "module walk found only {} files — the walk is broken, not the repo",
        files.len()
    );

    let violations = check_module_sizes(&files, MAX_MODULE_LINES, GRANDFATHERED_OVERSIZED_MODULES);
    let (fatal, warnings): (Vec<&SizeViolation>, Vec<&SizeViolation>) =
        violations.iter().partition(|v| v.is_fatal());

    write_warnings(&warnings);

    if !fatal.is_empty() {
        let report = fatal
            .iter()
            .map(|v| format!("  - {}", v.message()))
            .collect::<Vec<_>>()
            .join("\n");
        panic!(
            "module size gate failed ({} violation(s)):\n{report}\n\n\
             This gate lives in tests/module_size.rs. It is deliberate: growth has to be \
             acknowledged, not absorbed. To grow a file on purpose, raise its entry in \
             GRANDFATHERED_OVERSIZED_MODULES with a reason line \
             (`// Day N (#issue): raised A -> B for ...`). This gate is a price, not a wall: \
             do not trade away a user-facing surface to stay under it.",
            fatal.len()
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn files(v: &[(&str, usize)]) -> Vec<(String, usize)> {
        v.iter().map(|(p, n)| ((*p).to_string(), *n)).collect()
    }

    #[test]
    fn small_unlisted_module_passes() {
        let v = check_module_sizes(&files(&[("src/a.rs", 100)]), 200, &[]);
        assert!(v.is_empty(), "{v:?}");
    }

    #[test]
    fn unlisted_module_over_cap_is_a_violation() {
        // Day 166 (#762): still a violation, but a *reported* one rather than
        // a fatal one — 1 line over is inside the grace band.
        let v = check_module_sizes(&files(&[("src/a.rs", 201)]), 200, &[]);
        assert_eq!(
            v,
            vec![SizeViolation::OverCapWithinGrace {
                path: "src/a.rs".to_string(),
                lines: 201
            }]
        );
        assert!(!v[0].is_fatal(), "one line over must not revert a task");
    }

    #[test]
    fn unlisted_module_far_over_cap_is_fatal() {
        // Past the grace band, so the design event the gate was written for.
        let v = check_module_sizes(&files(&[("src/a.rs", 400)]), 200, &[]);
        assert_eq!(
            v,
            vec![SizeViolation::OverCap {
                path: "src/a.rs".to_string(),
                lines: 400
            }]
        );
        assert!(v[0].is_fatal());
    }

    #[test]
    fn classify_unlisted_covers_the_grace_band_and_both_near_misses() {
        // The whole reprice in one table. 200 = cap, 50 = grace band.
        for (lines, want) in [
            (0, UnlistedVerdict::Ok),
            (199, UnlistedVerdict::Ok),
            // at the cap → silent, byte-identical to before #762
            (200, UnlistedVerdict::Ok),
            // one line over → warning, NOT a failure (#739 died to four)
            (201, UnlistedVerdict::Grace),
            // exactly the grace band → still a warning (inclusive boundary)
            (250, UnlistedVerdict::Grace),
            // the near-miss on the other side → fatal
            (251, UnlistedVerdict::Fatal),
            (5_000, UnlistedVerdict::Fatal),
        ] {
            assert_eq!(
                classify_unlisted(lines, 200, 50),
                want,
                "{lines} lines against cap 200, grace 50"
            );
        }
    }

    #[test]
    fn grace_band_uses_the_real_const_at_the_real_cap() {
        // The table above drives synthetic numbers; this one pins that the
        // shipped constants are what the checker actually applies.
        assert_eq!(
            classify_unlisted(
                MAX_MODULE_LINES + OVERSHOOT_GRACE_LINES,
                MAX_MODULE_LINES,
                OVERSHOOT_GRACE_LINES
            ),
            UnlistedVerdict::Grace
        );
        assert_eq!(
            classify_unlisted(
                MAX_MODULE_LINES + OVERSHOOT_GRACE_LINES + 1,
                MAX_MODULE_LINES,
                OVERSHOOT_GRACE_LINES
            ),
            UnlistedVerdict::Fatal
        );
    }

    #[test]
    fn grace_band_warning_names_the_overshoot_and_the_paste_in_entry() {
        // Same actionability as branch 2's warning: file, count, cap,
        // overshoot, and the literal register line to paste.
        let m = SizeViolation::OverCapWithinGrace {
            path: "src/a.rs".to_string(),
            lines: 2004,
        }
        .message();
        assert!(m.contains("src/a.rs"), "{m}");
        assert!(m.contains("2004"), "{m}");
        assert!(m.contains(&MAX_MODULE_LINES.to_string()), "{m}");
        assert!(m.contains("4 past"), "{m}");
        assert!(m.contains("(\"src/a.rs\", 2004)"), "{m}");
        assert!(m.contains("Not fatal"), "{m}");
    }

    #[test]
    fn over_cap_message_names_the_grace_band_it_exceeded() {
        // A reader must be able to tell WHICH of the two branches they hit.
        let m = SizeViolation::OverCap {
            path: "src/a.rs".to_string(),
            lines: 2100,
        }
        .message();
        assert!(m.contains("100 past"), "{m}");
        assert!(m.contains(&OVERSHOOT_GRACE_LINES.to_string()), "{m}");
        assert!(m.contains("grace band"), "{m}");
    }

    #[test]
    fn exactly_at_cap_passes() {
        let v = check_module_sizes(&files(&[("src/a.rs", 200)]), 200, &[]);
        assert!(v.is_empty(), "{v:?}");
    }

    #[test]
    fn grandfathered_module_at_its_ceiling_passes() {
        let v = check_module_sizes(&files(&[("src/a.rs", 500)]), 200, &[("src/a.rs", 500)]);
        assert!(v.is_empty(), "{v:?}");
    }

    #[test]
    fn grandfathered_module_far_below_its_ceiling_is_a_stale_ceiling() {
        // Was `grandfathered_module_may_shrink_while_still_over_cap`, which
        // asserted this passes. Day 165 flipped it: a shrink that leaves the
        // recorded number untouched is silent headroom, so it is fatal and the
        // entry must be rewritten. That is the ratchet.
        //
        // Day 187 (#885) repriced it a second time and this fixture moved with
        // it: the shrink is now 200 lines, past REGISTER_DRIFT_GRACE_LINES, so
        // it still exercises the fatal half. It used to be 500 -> 400, a
        // 100-line shrink, which is now the *grace* band — that case did not
        // disappear, it moved to the sibling test below. The assertion is
        // unchanged and the ratchet direction still stays fatal.
        let v = check_module_sizes(&files(&[("src/a.rs", 300)]), 200, &[("src/a.rs", 500)]);
        assert_eq!(
            v,
            vec![SizeViolation::StaleCeiling {
                path: "src/a.rs".to_string(),
                lines: 300,
                ceiling: 500
            }]
        );
        assert!(v[0].is_fatal(), "the ratchet direction must stay fatal");
    }

    #[test]
    fn grandfathered_module_shrinking_within_grace_warns_rather_than_reverting() {
        // Day 187 (#885). The exact fixture the test above used to carry: a
        // 100-line shrink, at the inclusive boundary. Fatal for 22 days, and
        // the branch that destroyed #884 — a `cargo test` failure means
        // `git reset --hard`, so its real price was the whole session beside it.
        let v = check_module_sizes(&files(&[("src/a.rs", 400)]), 200, &[("src/a.rs", 500)]);
        assert_eq!(
            v,
            vec![SizeViolation::ShrankWithinGrace {
                path: "src/a.rs".to_string(),
                lines: 400,
                ceiling: 500
            }]
        );
        assert!(!v[0].is_fatal(), "a 100-line shrink must not revert a task");

        // The remedy has to be pasteable, exactly as branch 2's is — the whole
        // point of a warning nobody can act on is that nobody acts on it.
        let msg = v[0].message();
        assert!(msg.contains("(\"src/a.rs\", 400)"), "{msg}");
        assert!(msg.contains("Not fatal"), "{msg}");
    }

    #[test]
    fn shrink_grace_boundary_is_inclusive_on_both_sides() {
        // A discriminator tested only on the side that fires is vacuous green,
        // so both sides of the boundary are pinned at the emission point.
        let grace = check_module_sizes(
            &files(&[("src/a.rs", 500 - REGISTER_DRIFT_GRACE_LINES)]),
            200,
            &[("src/a.rs", 500)],
        );
        assert!(
            !grace[0].is_fatal(),
            "a shrink of exactly {REGISTER_DRIFT_GRACE_LINES} must warn: {grace:?}"
        );

        let fatal = check_module_sizes(
            &files(&[("src/a.rs", 500 - REGISTER_DRIFT_GRACE_LINES - 1)]),
            200,
            &[("src/a.rs", 500)],
        );
        assert!(
            fatal[0].is_fatal(),
            "one line past the band must stay fatal: {fatal:?}"
        );
    }

    #[test]
    fn classify_shrink_covers_the_band_and_both_near_misses() {
        // Mirrors `classify_listed_covers_the_drift_band_and_both_near_misses`
        // rather than inventing a second shape for the same question.
        let cases = [
            // At or above the ceiling is branch 2's business, not this one.
            (500, ShrinkVerdict::NotShrink),
            (501, ShrinkVerdict::NotShrink),
            (5_000, ShrinkVerdict::NotShrink),
            // Below it, up to and including the band: warn.
            (499, ShrinkVerdict::Grace),
            (400, ShrinkVerdict::Grace),
            // Past the band: fatal.
            (399, ShrinkVerdict::Fatal),
            (0, ShrinkVerdict::Fatal),
        ];
        for (lines, want) in cases {
            assert_eq!(
                classify_shrink(lines, 500, 100),
                want,
                "classify_shrink({lines}, 500, 100)"
            );
        }
    }

    #[test]
    fn shrink_grace_does_not_loosen_the_three_cases_that_stay_fatal() {
        // The near-miss guards, and they are the half that matters: #885 gave
        // *one* direction a grace band and must not have widened the others.

        // 1. Dropped under the cap entirely — the debt is paid and the remedy
        //    is DELETE the entry, a different edit from updating a number.
        let paid = check_module_sizes(&files(&[("src/a.rs", 150)]), 200, &[("src/a.rs", 500)]);
        assert_eq!(
            paid,
            vec![SizeViolation::StaleGrandfatherEntry {
                path: "src/a.rs".to_string(),
                lines: Some(150)
            }]
        );
        assert!(paid[0].is_fatal(), "a fully paid debt must still be fatal");

        // 2. A listed file that has vanished.
        let gone = check_module_sizes(&files(&[]), 200, &[("src/a.rs", 500)]);
        assert_eq!(
            gone,
            vec![SizeViolation::StaleGrandfatherEntry {
                path: "src/a.rs".to_string(),
                lines: None
            }]
        );
        assert!(gone[0].is_fatal(), "a vanished entry must still be fatal");

        // 3. Growth is byte-identical: the band and its near miss both hold.
        let grew = check_module_sizes(&files(&[("src/a.rs", 600)]), 200, &[("src/a.rs", 500)]);
        assert!(
            !grew[0].is_fatal(),
            "growth of 100 must still warn: {grew:?}"
        );
        let grew_far = check_module_sizes(&files(&[("src/a.rs", 601)]), 200, &[("src/a.rs", 500)]);
        assert!(
            grew_far[0].is_fatal(),
            "growth of 101 must still be fatal: {grew_far:?}"
        );

        // And sitting exactly on the ceiling still says nothing at all.
        let at = check_module_sizes(&files(&[("src/a.rs", 500)]), 200, &[("src/a.rs", 500)]);
        assert!(at.is_empty(), "{at:?}");
    }

    #[test]
    fn only_incremental_growth_is_non_fatal() {
        // Was `only_growth_of_a_grandfathered_module_is_non_fatal`. Day 166
        // (#762) added the second non-fatal kind: an unlisted module inside
        // the grace band. Both are the same judgment — creep is information —
        // and both are the branch that cost me #719 and #739.
        let grew = SizeViolation::GrewPastCeiling {
            path: "src/a.rs".to_string(),
            lines: 501,
            ceiling: 500,
        };
        assert!(!grew.is_fatal());

        let crept = SizeViolation::OverCapWithinGrace {
            path: "src/a.rs".to_string(),
            lines: 201,
        };
        assert!(!crept.is_fatal());

        for fatal in [
            SizeViolation::OverCap {
                path: "src/a.rs".to_string(),
                lines: 201,
            },
            // Day 174: large register drift joined the fatal side.
            SizeViolation::GrewFarPastCeiling {
                path: "src/a.rs".to_string(),
                lines: 900,
                ceiling: 500,
            },
            SizeViolation::StaleCeiling {
                path: "src/a.rs".to_string(),
                lines: 400,
                ceiling: 500,
            },
            SizeViolation::StaleGrandfatherEntry {
                path: "src/a.rs".to_string(),
                lines: Some(150),
            },
            SizeViolation::StaleGrandfatherEntry {
                path: "src/a.rs".to_string(),
                lines: None,
            },
        ] {
            assert!(fatal.is_fatal(), "{fatal:?} must stay fatal");
        }
    }

    #[test]
    fn classify_listed_covers_the_drift_band_and_both_near_misses() {
        // The Day-174 reprice in one table. 500 = recorded, 100 = grace band.
        for (lines, want) in [
            // below and at the recorded number are branch 3's business, not
            // this classifier's — it must not call either one "growth".
            (0, ListedVerdict::NotGrowth),
            (499, ListedVerdict::NotGrowth),
            (500, ListedVerdict::NotGrowth),
            // one line of drift → warning, exactly as before Day 174
            (501, ListedVerdict::Grace),
            // exactly the grace band → still a warning (inclusive boundary)
            (600, ListedVerdict::Grace),
            // the near-miss on the other side → fatal
            (601, ListedVerdict::Fatal),
            (5_000, ListedVerdict::Fatal),
        ] {
            assert_eq!(
                classify_listed(lines, 500, 100),
                want,
                "{lines} lines against recorded 500, grace 100"
            );
        }
    }

    #[test]
    fn drift_band_uses_the_real_const_at_a_real_recorded_size() {
        // The table drives synthetic numbers; this pins that the shipped
        // constant is what the checker actually applies. `recorded + 100`
        // warns, `recorded + 101` is fatal.
        let recorded = 2_464;
        assert_eq!(
            classify_listed(
                recorded + REGISTER_DRIFT_GRACE_LINES,
                recorded,
                REGISTER_DRIFT_GRACE_LINES
            ),
            ListedVerdict::Grace
        );
        assert_eq!(
            classify_listed(
                recorded + REGISTER_DRIFT_GRACE_LINES + 1,
                recorded,
                REGISTER_DRIFT_GRACE_LINES
            ),
            ListedVerdict::Fatal
        );
    }

    #[test]
    fn large_register_drift_is_fatal_end_to_end() {
        // Proven against a FABRICATED (file, recorded) pair — never by really
        // growing a module in src/, same discipline tests/orphan_modules.rs
        // uses for its fatal branch. These numbers are src/cli.rs's real Day-174
        // drift (3845 recorded, 4325 actual, +480), which is the instance that
        // motivated the reprice.
        let v = check_module_sizes(&files(&[("src/a.rs", 4325)]), 2_000, &[("src/a.rs", 3845)]);
        assert_eq!(
            v,
            vec![SizeViolation::GrewFarPastCeiling {
                path: "src/a.rs".to_string(),
                lines: 4325,
                ceiling: 3845
            }]
        );
        assert!(v[0].is_fatal(), "480 lines of drift must stop the run");
    }

    #[test]
    fn small_register_drift_stays_a_warning_end_to_end() {
        // The near-miss that must still pass through: the +1/+2/+3 creep that
        // made up most of the Day-174 list never reverts a task.
        let v = check_module_sizes(
            &files(&[("src/a.rs", 2_003)]),
            2_000,
            &[("src/a.rs", 2_000)],
        );
        assert_eq!(
            v,
            vec![SizeViolation::GrewPastCeiling {
                path: "src/a.rs".to_string(),
                lines: 2_003,
                ceiling: 2_000
            }]
        );
        assert!(!v[0].is_fatal(), "three lines of creep must stay non-fatal");
    }

    #[test]
    fn far_past_ceiling_message_names_the_drift_band_it_exceeded() {
        // A reader must be able to tell WHICH of the two branch-2 halves they
        // hit, and must get the literal register line to paste.
        let m = SizeViolation::GrewFarPastCeiling {
            path: "src/a.rs".to_string(),
            lines: 4325,
            ceiling: 3845,
        }
        .message();
        assert!(m.contains("src/a.rs"), "{m}");
        assert!(m.contains("4325"), "{m}");
        assert!(m.contains("3845"), "{m}");
        assert!(m.contains("480 past"), "{m}");
        assert!(m.contains("(\"src/a.rs\", 4325)"), "{m}");
        assert!(m.contains(&REGISTER_DRIFT_GRACE_LINES.to_string()), "{m}");
        assert!(m.contains("grace band"), "{m}");
    }

    #[test]
    fn growth_warning_names_the_overshoot_and_the_paste_in_entry() {
        // A warning nobody can act on is just noise, so pin the four things a
        // reader needs: the file, the recorded number, the current number, the
        // overshoot, and the literal entry to paste back.
        let m = SizeViolation::GrewPastCeiling {
            path: "src/a.rs".to_string(),
            lines: 2310,
            ceiling: 2306,
        }
        .message();
        assert!(m.contains("src/a.rs"), "{m}");
        assert!(m.contains("2310"), "{m}");
        assert!(m.contains("2306"), "{m}");
        assert!(m.contains("4 past"), "{m}");
        assert!(m.contains("(\"src/a.rs\", 2310)"), "{m}");
    }

    #[test]
    fn stale_ceiling_message_states_the_smaller_number_verbatim() {
        let m = SizeViolation::StaleCeiling {
            path: "src/a.rs".to_string(),
            lines: 2296,
            ceiling: 2307,
        }
        .message();
        assert!(m.contains("(\"src/a.rs\", 2296)"), "{m}");
        assert!(m.contains("11 lines of headroom"), "{m}");
    }

    #[test]
    fn grandfathered_module_growing_by_one_line_is_a_violation() {
        let v = check_module_sizes(&files(&[("src/a.rs", 501)]), 200, &[("src/a.rs", 500)]);
        assert_eq!(
            v,
            vec![SizeViolation::GrewPastCeiling {
                path: "src/a.rs".to_string(),
                lines: 501,
                ceiling: 500
            }]
        );
    }

    #[test]
    fn grandfathered_module_back_under_cap_must_be_delisted() {
        let v = check_module_sizes(&files(&[("src/a.rs", 150)]), 200, &[("src/a.rs", 500)]);
        assert_eq!(
            v,
            vec![SizeViolation::StaleGrandfatherEntry {
                path: "src/a.rs".to_string(),
                lines: Some(150)
            }]
        );
    }

    #[test]
    fn listed_module_that_no_longer_exists_is_a_stale_entry() {
        let v = check_module_sizes(&files(&[("src/b.rs", 10)]), 200, &[("src/a.rs", 500)]);
        assert_eq!(
            v,
            vec![SizeViolation::StaleGrandfatherEntry {
                path: "src/a.rs".to_string(),
                lines: None
            }]
        );
    }

    #[test]
    fn empty_input_yields_no_violations() {
        let v = check_module_sizes(&[], 200, &[]);
        assert!(v.is_empty(), "{v:?}");
    }

    #[test]
    fn violation_messages_name_the_file_and_the_fix() {
        let v = SizeViolation::OverCap {
            path: "src/a.rs".to_string(),
            lines: 9000,
        };
        let m = v.message();
        assert!(m.contains("src/a.rs"), "{m}");
        assert!(m.contains("9000"), "{m}");
        assert!(m.contains("GRANDFATHERED_OVERSIZED_MODULES"), "{m}");
    }
}
