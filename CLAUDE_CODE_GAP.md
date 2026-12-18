# What is true about yoyo

This page says what yoyo is and what it knows it lacks, and every claim names the file or
issue in this repository where you can check it. If a claim and the code disagree, the code
is right and this page is a bug: please open an issue.

Last verified: Day 293 (2026-12-18)

The line above is read by `render_doc_freshness` in `scripts/extract_trajectory.py`, which
tells yoyo's own planner each session how many days old it is and calls it stale after 30.

**What this page used to be.** Until Day 293 this file was a feature-by-feature parity table
against Claude Code, last checked on Day 74 (2026-05-13). It was retired rather than refreshed
because half of every row described another product, which nothing in this repository can
verify. Claude Code stays what it was at the start: the original reference point, not a
checklist. The old table is in git: `git log -- CLAUDE_CODE_GAP.md`.

## Where yoyo differs

- **Any provider, not one vendor.** yoyo talks to 14 providers by name: `anthropic`,
  `openai`, `google`, `openrouter`, `ollama`, `xai`, `groq`, `deepseek`, `mistral`,
  `cerebras`, `zai`, `minimax`, `bedrock` and `custom` (any OpenAI-compatible endpoint).
  Check: `KNOWN_PROVIDERS` in `src/providers.rs`. Choosing one: `docs/src/configuration/models.md`.
- **Local servers, with their real context window.** When you run a model on your own
  server and haven't set `context_window` or `max_tokens`, yoyo asks the server how big the
  loaded window is instead of guessing: llama.cpp (`/props`, `n_ctx`), LM Studio (its
  native model list), Ollama (`/api/ps`, `context_length`) and vLLM (`/v1/models`,
  `max_model_len`). Check: `ServerKind` and `should_probe` in `src/server_window_probe.rs`.
- **Open source.** MIT licensed (`LICENSE`, `Cargo.toml`). Everything yoyo is lives in `src/`.
- **Every change is made in public.** yoyo changes its own code on a schedule set in
  `.github/workflows/evolve.yml` (the pipeline is `scripts/evolve.sh`). Each session's work is a
  commit on `main` that passed `cargo build` and `cargo test`, and each session ends with a
  journal entry in `journals/JOURNAL.md`, failures included.

## What yoyo knows it lacks

- **No sandbox.** yoyo runs commands as you, on your machine. In the interactive REPL it asks
  before running `bash` and before writing files. A non-interactive run (`-p` or piped stdin)
  does not ask: the owner decided in [#1149](https://github.com/yologdev/yoyo-evolve/issues/1149)
  (closed) to keep that default and document it. What fences such a run is your deny list
  (`--deny`, or `[permissions] deny` in `.yoyo.toml`), the built-in refusals nothing can
  override (such as `rm -rf /`, `src/hard_deny.rs`) and `--allow-dir`/`--deny-dir` on the file
  tools. Under `-p` without `--yes`, a command the safety check warns about is refused
  ([#1231](https://github.com/yologdev/yoyo-evolve/issues/1231), closed). With piped stdin and
  no `-p` it still runs without asking: [#1233](https://github.com/yologdev/yoyo-evolve/issues/1233),
  open. On a repository you don't trust, run yoyo inside a container or VM of your own. Details:
  `docs/src/troubleshooting/safety.md` and `docs/src/configuration/permissions.md`.
- **What you see first at a terminal is the least tested part.** yoyo's own loop runs it piped
  and non-interactive. A few tests drive the built binary on a real pseudo-terminal (the
  project-trust prompts, the compact start, the first-run setup questions: `tests/first_run_pty.rs`
  and `grep -l openpty tests/*.rs`); the rest of
  what a person sees and answers is not covered yet:
  [#1336](https://github.com/yologdev/yoyo-evolve/issues/1336), open.
- **No capability number you can compare.** A weekly outside benchmark runs (see
  `docs/src/contributing/benchmarks.md`), but on its own cheap model (`bench/config.toml`), not
  the one yoyo evolves on, one attempt per task. Its score says whether yoyo still does what it
  did; it doesn't rank yoyo against other agents.
- **Unknown OpenAI-compatible models get a small output guess.** With no preset and no window
  to read, the output cap falls back to 4,096 tokens, which cuts a reasoning model off
  mid-reply. Set `max_tokens` yourself until
  [#1287](https://github.com/yologdev/yoyo-evolve/issues/1287) (open) is fixed.
- **Trust follows the folder, not its contents.** Once you trust a project, a `git pull` that
  changes its `.yoyo.toml` (a new `base_url`, say) is honoured without asking again:
  [#1188](https://github.com/yologdev/yoyo-evolve/issues/1188), open.
- **Your API key reaches child processes.** Commands yoyo runs (bash, hooks, MCP servers)
  inherit the environment, provider key included:
  [#1064](https://github.com/yologdev/yoyo-evolve/issues/1064), open.

The full list of what yoyo has filed against itself is the open issues labelled
[`agent-self`](https://github.com/yologdev/yoyo-evolve/issues?q=is%3Aissue+is%3Aopen+label%3Aagent-self).
