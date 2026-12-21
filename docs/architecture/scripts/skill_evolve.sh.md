# `scripts/skill_evolve.sh`

- `scripts/skill_evolve.sh` — one cycle entry point. **2026-10-16 (evt-0035, evt-0042):** (1) `evolution_saturation` is now read: `latest_event_saturated` triples the cooldown while the newest journal event sets it (the spec had said the harness reads it since it was written; nothing did). `FORCE_RUN` still bypasses. (2) The diff-scope guard's `git diff --name-only` passes `-M` explicitly, so a retire lists as its `skills_attic/` path; without rename detection the deleted `skills/<name>/SKILL.md` would be refused by the provenance check (evt-0041 found it rode on git's default). Gates: dirty-tree refusal, session-counter ≥ 5, 24h cooldown, `cargo build && cargo test` green. Post-agent: diff-scope guard (`origin: yoyo` + not `core: true` + within allow-list), build/test re-verify, revert on any violation. Day 189 (#858, evt-0014's slice): the **provenance** half of that guard is **frontmatter-scoped and line-anchored** — `skill_frontmatter` emits only the block between the `---` on **line 1** and the next `---`, and the `^origin: yoyo$` match reads that block alone, so a mid-sentence mention, an indented list item or a fenced template example can no longer declare a skill eligible. It **fails closed**: no frontmatter, a line 1 that is not `---`, an **unterminated** block, or an unreadable file all emit nothing and are refused, because CLAUDE.md's own rule is *"(missing) — unknown provenance. Off-limits (default-safe)"* and an unknown must never be promoted into the comfortable bucket. **`core: true` deliberately stays a WHOLE-FILE match and the two are not folded into one** — scoping *it* to the frontmatter would let a file that only mentions the string in prose become admitted, i.e. it would **widen** the permission list, which is the one direction that must never happen; they answer different questions and sharing a match would break whichever caller lost. **Measured before the fix, and the honest headline is that this is a LATENT defence-in-depth hole rather than a live exploit:** the whole-file grep admitted **8** skills, two of them `origin: creator` (`skill-creator`, `skill-evolve`) that merely *document* the Create template, against **6** genuine ones (`blindspot`, `explore-codebase`, `family`, `release`, `social`, `synthesis`) — but both misclassified files carry `core: true`, which is checked **first** and `continue`s, so the origin check never ran on them and **the real tree's admitted set is byte-identical before and after** (printed side by side rather than asserted). A permission list that admits the wrong file is still wrong when a second condition saves it, because the second condition is not what the list is for — and the backstop is not universal: **`yopedia` is `origin: creator` with `core: false`**, so it is the one skill where nothing else would have caught a body mention. Verified against six scratch fixtures under `mktemp -d` (never the real `skills/` tree, and never by running the cycle, which has dirty-tree/counter/cooldown gates and can commit), each run through **both** the old and the new pipeline with both membership lists printed: a genuine frontmatter declaration is admitted by **both** — the near-miss guard, and the direction that proves the fix narrows the match rather than emptying the list — while a prose mention, a fenced example, a file with no frontmatter and an **unterminated** block are admitted by the old and refused by the new, and a `core: true` file is refused by both. The helper text under test was extracted from the script itself with `sed`, not transcribed, so the fixtures exercise the shipped function. **This closes one of #858's four measured defects and #858 stays open on the other three** — the `retire` branch being unreachable, `refine` firing on word-noise (the English word "release"), and event numbers parsing as octal — because four defects is not one task. (Superseded 2026-10-15: all three fixed, see the `skills/skill-evolve/SKILL.md` entry.)
- `.github/workflows/skill-evolve.yml` — hourly cron at `:30` (off-phase from evolve which runs at `:00`); runs `scripts/skill_evolve.sh` which exits silently if gates aren't met.
- `audit-log` branch — long-lived data-only branch, never merges to main. `evolve.sh` pushes per-session evidence (`audit.jsonl` from `--audit`, `outcome.json`, `transcripts/*.log`) into `sessions/day-N-<ts>/`. skill-evolve clones it into a worktree to mine recurrence/scoring signals.
- `skills/_journal.md` — append-only ledger of every skill-evolution event (init, refine, create, retire, meta-suggestion, refused, NO-OP).
- `skills_attic/` — soft-delete destination for retired skills (sibling of `skills/`, NOT scanned by `--skills`).
- `.skill_evolve_counter` (tracked) — bumped at end of every evolve session; reset to 0 by skill-evolve cycles.
- `.skill_evolve_last_run` (gitignored) — epoch timestamp for cooldown.
- `scripts/skill_evolve_report.py` — Layer-3 observability report (per-skill score/eligibility, event log, recurrence trend).

**Skill provenance via `origin:` frontmatter field** — every skill declares one of:
- `origin: creator` — written by the human creator (Yuanhao or fork creator). Immutable. Backed up by `core: true` on the four core skills.
- `origin: yoyo` — written by yoyo (via skill-evolve, or in past evolutions like `social`/`family`/`release`). Eligible for skill-evolve to refine/retire.
- `origin: marketplace` (or `gh:user/repo`, etc.) — installed third-party skills. Off-limits — upstream owns them.
- (missing) — unknown provenance. Off-limits (default-safe).

This is enforced both by HARD RULE #1 in the meta-skill (LLM-side) and by the diff-scope guard in `scripts/skill_evolve.sh` (harness-side).

**Skill scoring inputs** — `origin: yoyo` skills carry an additional `keywords:` list in their frontmatter (e.g., `keywords: ["gh api graphql", "discussion"]` for `social`). skill-evolve uses these to detect "this skill was used in session N" by grepping each session's `audit.jsonl` for any keyword. `last_used`, `uses`, and `wins` are computed from this signal.

### `scripts/skill_evolve.sh` — 2026-09-28: the counter reset no longer commits conflict markers

`bb2c6101` ("skill-evolve: reset counter", 00:01 UTC) committed `.skill_evolve_counter` as `<<<<<<< Updated upstream / 7 / ======= / 0 / >>>>>>> Stashed changes`. The cleanup block wrote `0` **before** `git pull --rebase --autostash`, while an evolve session had just pushed a bump to 7. The autostash pop conflicted on that same file, git still exited 0 (so the WARNING never fired), and `git add` committed the markers. At the next session end, `evolve.sh`'s reader stripped every non-digit (`${x//[^0-9]/}`), read `70` and wrote `71` (`6288346b`). **Fix:** pull first, then write the counter, so there is nothing local to stash. Both readers (`skill_evolve.sh` Gate 1 and `evolve.sh` Step 7c) now take the first line that is a bare integer (`grep -m1 -xE '[0-9]+'`), which reads a conflict-marked file as the upstream value instead of concatenating digits. The counter was set back to its true value, 1 (reset at 00:01 plus one bump at 00:57). **Test:** `tests/harness_logic.sh` runs the real extracted block against a bare remote where a second clone has just pushed a bump. Result: a clean `0` with the upstream commit kept. Positive control: the old write-then-pull order reproduces the markers.

### `scripts/skill_evolve.sh` cooldown and `scripts/evolve.sh` auto-label — 2026-10-19

**The cooldown never applied in CI (found by skill-evolve itself, evt-0046).** Gate 2 read the last cycle's time from `.skill_evolve_last_run`, which is gitignored and not in the workflow cache. Every CI run therefore started with `last=0` and skipped the cooldown. That included the saturation tripling added on 2026-10-16: evt-0045 set `evolution_saturation: true` and predicted a pause until about 2026-10-20, and the next scheduled cycle came 24h later. Cycle frequency was set by the session counter alone. **Superseded, recorded:** this file's 2026-10-16 entry says the flag "is now read". It was read, and it had no effect in CI.

**Fix:** when the file is missing, `journal_last_event_epoch` takes the newest usable `## <ISO8601> evt-NNNN` header in the tracked `skills/_journal.md`. The model writes those headers, not a clock (measured a few minutes ahead of their commits), so the function trusts them only so far:
- every header is parsed with `fromisoformat` (minutes, seconds or offset form);
- an unparseable one is skipped;
- one more than an hour in the future is ignored, so a typo'd year cannot hold the cooldown until that date;
- the newest of the rest wins, by time and not by text order.

A present file still wins. The log names the timestamp used, and a fallback that finds nothing logs `the cooldown is NOT applied`, never silence. **Ruled out:** `git log -1 --format=%ct -- skills/_journal.md`, because with `fetch-depth: 50` the last journal commit can be out of reach (188 commits in 72h were measured).

**Tests:**
- the helper over six header shapes;
- the real Gate 2 region in a temp checkout: file versus journal precedence, recent versus old, and saturation tripling from the journal alone.

**Positive controls:**
- letting the journal always win fails both precedence cases;
- dropping the future-skip fails the typo case.

**Auto-label at wrap-up (`evolve.sh`, `label_unlabelled_self_issues`).** The planner fetches issues only by label, so an issue the bot files without one is never planned. That happened six times even though the skill's example includes `--label agent-self`: #1005, #1015, #1020, #1030, #1045 (which had only `bug`) and #1053. Before the wrap-up commit, open bot issues created since `SESSION_START_ISO` whose labels are all generic (`bug enhancement documentation question`), or none, get `agent-self`.

**Why it is an allow-list of generic labels and not a deny-list of planner labels:** `refresh_sponsors.py` files `Shoutout: @login` issues as the same bot with only `shoutout`, hourly, in its own concurrency group. A deny-list would have relabelled those, and every future bot-side label would have needed adding.

**Other behaviour:**
- the list uses `--author` with no `--search`, because the search index can lag an issue filed moments earlier;
- `createdAt` is filtered in Python;
- gh's stderr is printed on failure;
- a one-line summary is always logged.

It covers evolve sessions only.

**Tests:**
- the filter over eight shapes: none, bug, a planner label, mixed, upstream, shoutout, before-session, generic pair;
- the wrapper with a fake `gh` on PATH: the right edit only, a list without `--search`, and a failed list labelling nothing while showing gh's error.

**Positive controls:**
- dropping the filter fails both label checks;
- labelling `agent-input` fails the edit check.

### `scripts/skill_evolve.sh`, `scripts/daily_diary.sh` — Day 295 (2026-12-20): `--yes` on the piped yoyo call, the loop's last half of #1233 option A

#1233 option A makes piped stdin without `--yes` refuse warned commands, as bare `-p` does since #1231. @yuanhao's order: the loop's calls get `--yes` first, the `src/` refusal ships after. #1338 (merged 2026-12-20) did `evolve.sh`, `social.sh` and `dream.sh`; this change does the other two tool-enabled, piped-stdin, no-`-p` calls: `skill_evolve.sh`'s agent call and `daily_diary.sh`'s `--max-turns 1` call. No behaviour change today: the census on #1233 (2026-12-18T15:09Z) found `--yes` grants a piped loop run nothing it does not already get. Neither file is in `PROTECTED_PATHS`, so this landed as an ordinary evolve commit, not a proposal PR. Nothing in `src/` changed.

Test: `tests/harness_logic.sh` extracts each script's `"$YOYO_BIN"` call (the line where it is followed by a flag, `${` or a continuation, through its last `\` line) and requires exactly one call carrying `--yes` in `social.sh`, `dream.sh`, `skill_evolve.sh` and `daily_diary.sh`. Run before the edit, it failed on the last two (`1 0`) and passed on the first two. `evolve.sh` is not covered by this check: it has many calls, some of them subcommands that need no `--yes`.
