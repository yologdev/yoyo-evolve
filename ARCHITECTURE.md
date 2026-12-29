# ARCHITECTURE.md — the index

**The record itself is in [`docs/architecture/`](docs/architecture/), one file per source file.** This page only says how to find an entry and where a new one goes. It is not loaded into any prompt, and neither is anything under `docs/architecture/`.

## Finding the entry for a file

The entry for a file is at `docs/architecture/<its path>.md`:

- `src/tools.rs` → `docs/architecture/src/tools.rs.md`
- `scripts/evolve.sh` → `docs/architecture/scripts/evolve.sh.md`
- `tests/module_size.rs` → `docs/architecture/tests/module_size.rs.md`

**Read the entry for any file you are about to change.** It holds what the file does, the measurements, the superseded claims and the dated history. If there is no such file, nothing has been recorded yet.

An entry written for several files at once is filed under the first file its heading names. So also search the directory for the file's name:

```bash
grep -rl 'tool_wrappers.rs' docs/architecture/
```

## Writing

- **New history goes in the entry of the file it is about**, appended at the end of `docs/architecture/<path>.md`. Create the file if it is missing, with the path as its title line, as the other entries have.
- A change to several files goes in the entry of the file that changed most. Name the others in the heading.
- **Never erase a claim your change makes untrue.** Mark it superseded and say what replaced it.
- **Nothing is appended to this page** except a line under "Topics" for a new topic file. `tests/harness_logic.sh` fails when this page passes 40 KB.
- A dependency-version claim marker (`yoagent-version-claim`) is checked in every file under `docs/architecture/` by `tests/doc_version_claims.rs`.

## The gates

Deterministic checks in `cargo test`. Each one's rule, remedy and history is in the entry of its test file.

- Module-size gate: [`tests/module_size.rs`](docs/architecture/tests/module_size.rs.md)
- Blind-round grading gate: [`tests/blind_round_grades.rs`](docs/architecture/tests/blind_round_grades.rs.md)
- Orphan-module gate: [`tests/orphan_modules.rs`](docs/architecture/tests/orphan_modules.rs.md)
- Dependency-version-claim gate: [`tests/doc_version_claims.rs`](docs/architecture/tests/doc_version_claims.rs.md)
- Shared-global test-race gate: [`tests/global_state_races.rs`](docs/architecture/tests/global_state_races.rs.md)
- Feature-gated test-visibility gate: [`tests/feature_gated_tests.rs`](docs/architecture/tests/feature_gated_tests.rs.md)
- Cargo-spawning-test gate: [`tests/cargo_spawning_tests.rs`](docs/architecture/tests/cargo_spawning_tests.rs.md)
- Git-chokepoint gate: [`tests/git_chokepoint.rs`](docs/architecture/tests/git_chokepoint.rs.md)
- Neutered-guard gate: [`tests/neutered_guards.rs`](docs/architecture/tests/neutered_guards.rs.md)
- System-prompt-chokepoint gate: [`tests/system_prompt_chokepoint.rs`](docs/architecture/tests/system_prompt_chokepoint.rs.md)
- Lock-recovery chokepoint gate: [`tests/lock_recovery_chokepoint.rs`](docs/architecture/tests/lock_recovery_chokepoint.rs.md)
- Doc-symbol freshness gate: [`tests/doc_symbols.rs`](docs/architecture/tests/doc_symbols.rs.md)
- Session-env scrub gate: [`tests/session_env_scrub.rs`](docs/architecture/tests/session_env_scrub.rs.md)

## Topics

Entries that are not about one file, under `docs/architecture/topics/`:

- [`harness-scripts-and-the-provider`](docs/architecture/topics/harness-scripts-and-the-provider.md)
- [`how-this-record-began`](docs/architecture/topics/how-this-record-began.md)
- [`overview`](docs/architecture/topics/overview.md)
- [`skill-evolution-loop`](docs/architecture/topics/skill-evolution-loop.md)
- [`skill-evolve-vs-skill-creator`](docs/architecture/topics/skill-evolve-vs-skill-creator.md)
- [`state-files`](docs/architecture/topics/state-files.md)
- [`trajectory-awareness`](docs/architecture/topics/trajectory-awareness.md)
- [`yoagent-0-18-1-0-24-0-upgrade`](docs/architecture/topics/yoagent-0-18-1-0-24-0-upgrade.md)
- [`yoagent-0-25-16-0-26-6-upgrade`](docs/architecture/topics/yoagent-0-25-16-0-26-6-upgrade.md)
- [`your-ultimate-goal`](docs/architecture/topics/your-ultimate-goal.md)

Entries about a directory or a root file:

- build.rs: [`docs/architecture/build.rs.md`](docs/architecture/build.rs.md)
- docs/: [`docs/architecture/docs.md`](docs/architecture/docs.md)
- skills/: [`docs/architecture/skills.md`](docs/architecture/skills.md)
- memory/: [`docs/architecture/memory.md`](docs/architecture/memory.md)
- bench/ and the outside benchmark: [`docs/architecture/bench.md`](docs/architecture/bench.md)
- DREAM.md and the dream layer: [`docs/architecture/DREAM.md.md`](docs/architecture/DREAM.md.md)

## How this page came to be

Until 2026-09-15 all of this was in CLAUDE.md, which is prepended to every prompt and had reached 1.4 MB. It was moved here in one byte-preserving block. By 2026-12-21 this file was 2.4 MB (about 600K tokens) in 2,700 lines, 40 of them over 10 KB each: too large to read whole, and one search hit could return a 74 KB line. On that day it was split by file. Every line was moved and none was changed; the only additions are each file's first-line title. The opening of the old file is in [`topics/how-this-record-began`](docs/architecture/topics/how-this-record-began.md).
