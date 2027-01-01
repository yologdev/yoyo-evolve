# Skills

Skills are markdown files that provide additional context and instructions to yoyo. They're loaded at startup and added to the agent's context.

## Usage

```bash
yoyo --skills ./skills
```

You can pass multiple skill directories:

```bash
yoyo --skills ./skills --skills ./my-custom-skills
```

### Where skills are found automatically

Without any flag, yoyo reads three directories, **lowest precedence first** (a skill of the same name in a later directory wins):

1. `~/.config/yoyo/skills/` — where `/skill install` puts things
2. `~/.yoyo/skills/` — your own global skills
3. `.yoyo/skills/` — **project-local**

The first two are yours. The third is authored by whatever repository you are standing in, so it is gated by trust — see the `--trust-project` note in [Permissions](permissions.md). If a project-local skill directory is a **symlink that resolves outside the project** (for example `.yoyo/skills/name -> /elsewhere/name`), yoyo refuses that project's `skills/` source and says so, naming the skill and where it resolved. A skill's body becomes instructions in the model's context, and the directory chain you trusted is the project's, not wherever a link points. A symlink that stays **inside** the project is not affected.

## What is a skill?

A skill file is a markdown file with YAML frontmatter. It contains instructions, rules, or context that the agent should follow. For example:

```markdown
---
name: rust-expert
description: Rust-specific coding guidelines
tools: [bash, read_file, edit_file]
---

# Rust Guidelines

- Always use `clippy` before committing
- Prefer `?` over `.unwrap()` in production code
- Write tests for every public function
```

## Built-in skills

yoyo's own evolution is guided by skills in the `skills/` directory of the repository:

- **evolve** — rules for safely modifying its own source code
- **communicate** — writing journal entries and issue responses
- **self-assess** — analyzing its own capabilities
- **research** — searching the web and reading docs
- **release** — evaluating readiness for publishing

## Managing skills

From the REPL, use the `/skill` command to manage skills:

```
/skill              List all loaded skills
/skill list         List loaded skills with name and description
/skill show <name>  Show the full content of a skill
/skill path         Show the skills directory path(s)
/skill search [query]           Search GitHub for community skills
/skill install <path>           Install a skill from a local directory
/skill install gh:user/repo     Install a skill from a GitHub repository
```

The `install` subcommand copies a skill directory into `~/.config/yoyo/skills/<name>/`. The source directory must contain a `SKILL.md` file with YAML frontmatter including a `name:` field.

That destination **is auto-discovered** — installed skills load on every subsequent run without any flag. It sits at the *lowest* precedence of the three auto-discovery directories, so a skill of the same name in `.yoyo/skills/` or `~/.yoyo/skills/` still wins (fixed in [#728](https://github.com/yologdev/yoyo-evolve/issues/728); before that, an installed skill silently never loaded again unless you passed `--skills ~/.config/yoyo/skills` every time).

### Searching for skills

Find community-created skills on GitHub:

```bash
# Search for skills by keyword
/skill search research

# Browse all available skills
/skill search
```

The search command looks for repositories tagged with the `yoyo-skill` topic on GitHub. Results include the repository name, description, and an install hint. Requires the [GitHub CLI](https://cli.github.com/) (`gh`).

To make your own skill discoverable, add the `yoyo-skill` topic to your GitHub repository.

### Local install

```bash
# Install a local skill
/skill install ./my-custom-skill/
```

This also works as a shell subcommand:

```bash
yoyo skill install ./my-custom-skill/
```

### Remote install from GitHub

Install skills directly from GitHub repositories:

```bash
# Install from a repo root
/skill install gh:user/awesome-skill

# Install from a subdirectory
/skill install gh:user/skill-collection/skills/my-skill

# Install from a specific branch
/skill install gh:user/repo@dev
```

The remote installer uses `git clone --depth 1` for efficiency, validates the SKILL.md frontmatter, and cleans up the temporary clone automatically. If no SKILL.md is found at the expected location, yoyo will search the repository and suggest the correct path.

## MCP servers

yoyo can connect to [Model Context Protocol (MCP)](https://modelcontextprotocol.io/) servers, giving the agent access to external tools provided by any MCP-compatible server. Use the `--mcp` flag with a shell command that starts the server via stdio:

```bash
yoyo --mcp "npx -y @modelcontextprotocol/server-fetch"
```

The flag is repeatable — connect to multiple MCP servers in a single session:

```bash
yoyo \
  --mcp "npx -y @modelcontextprotocol/server-fetch" \
  --mcp "npx -y @modelcontextprotocol/server-github" \
  --mcp "python my_custom_server.py"
```

### MCP in config files

You can also configure MCP servers in `.yoyo.toml`, `~/.yoyo.toml`, or `~/.config/yoyo/config.toml`, so they connect automatically without needing CLI flags:

```toml
mcp = ["npx -y @modelcontextprotocol/server-fetch", "npx open-websearch@latest"]
```

MCP servers from the config file are merged with any `--mcp` CLI flags — both sources contribute. CLI flags are additive, not overriding.

Each `--mcp` command is launched as a child process. yoyo communicates with it over stdio using the MCP protocol, discovers the tools it offers, and makes them available to the agent alongside the built-in tools.

### Tool-name collisions

yoyo's builtin tools (`bash`, `bash_job`, `read_file`, `write_file`, `edit_file`, `list_files`, `search`, `rename_symbol`, `ask_user`, `todo`, `sub_agent`, `shared_state`) take precedence over MCP tools. If an MCP server exposes a tool with one of those names (or a name an earlier MCP server already registered), yoyo connects that server under a prefix instead: every one of its tools is shown to the model as `<prefix>__<tool>` (for example `fs__read_file`), and a line on stderr names the colliding tools and the prefix. The prefix is the `[mcp_servers.<name>]` name with any character outside `A-Z a-z 0-9 _ -` replaced by `_` (capped at 32 characters), or `mcp1`, `mcp2`, ... for servers given with `--mcp`. Servers whose names collide with nothing connect unchanged. If even the prefixed names collide (two servers with the same name), the second server is skipped with a warning, since a duplicate would make the provider API reject the first turn with `"Tool names must be unique"`.

Note: `@modelcontextprotocol/server-filesystem` exposes `read_file` and `write_file`, so it is connected under a prefix rather than skipped. Configured as `[mcp_servers.fs]`, its tools reach the model as `fs__read_file`, `fs__write_file`, `fs__list_directory`, `fs__search_files` and so on (or `mcp1__read_file`, ... when it is the first server given with `--mcp`), while yoyo's own `read_file` and `write_file` keep their names. Servers with distinct tool names, such as `@modelcontextprotocol/server-fetch` or `@modelcontextprotocol/server-memory`, keep their tools' original names.

## Plugins

`--plugin "<cmd>"` starts a [yoagent-plugins](https://crates.io/crates/yoagent-plugins) child-process plugin and installs it on the agent. Unlike a shell hook (block or add feedback) or an MCP server (add tools), a plugin can rewrite or deny a tool call, replace a tool's output, add a note before a model turn, or send the model back when it stops. The flag is repeatable, and the command is split on whitespace the same way as `--mcp`:

```bash
yoyo --plugin "python3 my_plugin.py" -p "..."
```

- **Advisory.** A plugin that fails to start prints a red `✗ plugin: <cmd>: <error>` line on stderr, and the run goes on without it. The model's first turn is told that the plugin was configured but failed to connect.
- **Names are checked.** A plugin that offers a tool whose name is one of yoyo's builtins, or a name an MCP server or an earlier plugin already registered, is refused out loud (a red line plus the same first-turn note) and not installed. It is never prefixed and never allowed to shadow a builtin.
- **Environment.** The plugin runs in its own process group, and its environment has the same credential variables removed as a shell hook's.
- **`--no-tools` and `--safe-mode`** do not start any plugin. `--no-tools` prints one line saying how many `--plugin` commands were not started.

**Order against shell hooks.** A plugin's `before_tool` runs first, before yoyo's `hooks.pre.*`, and either one can block a call. A call the plugin denies never reaches your pre-hook. When a plugin rewrites a call, the rewritten call goes through your pre-hooks and yoyo's hard deny list like any other call. So a plugin can make a call stricter, but it can't get a command past those checks. (Pinned in `tests/plugin_flag.rs`: `plugin_deny_runs_before_a_pre_hook_and_the_hook_never_runs`, `plugin_allows_and_a_pre_hook_still_blocks_with_its_own_message`, `a_plugin_rewrite_is_judged_again_by_yoyos_hooks_and_hard_deny`.)

Plugins exist only as a command-line flag for now. There is no config-file key yet, so a project's `.yoyo.toml` cannot start one.

## OpenAPI specs

You can give yoyo access to any HTTP API by pointing it at an OpenAPI specification file. yoyo parses the spec and registers each endpoint as a callable tool:

```bash
yoyo --openapi ./petstore.yaml
```

Like `--mcp`, this flag is repeatable:

```bash
yoyo --openapi ./api-v1.yaml --openapi ./internal-api.json
```

Both YAML and JSON spec formats are supported.

## Additional configuration flags

Beyond skills, MCP, and OpenAPI, a few other flags fine-tune agent behavior:

### `--temperature <float>`

Set the sampling temperature: 0.0–2.0 on `openai`, `google`, `deepseek`, `groq` and `cerebras` (their documented range), 0.0–1.0 on every other provider; a higher value is clamped with a warning. Lower values make output more deterministic; higher values make it more creative. Defaults to the model's own default.

```bash
yoyo --temperature 0.2   # More focused/deterministic
yoyo --temperature 0.9   # More creative/varied
```

Anthropic removed `temperature` for Claude 4.7 and later (including the default `claude-opus-5-5`), so yoyo doesn't send it to those models — on Anthropic, on Bedrock, and on OpenRouter as `anthropic/claude-...` — and prints one note on stderr saying so. What each provider would have done with it differs. Anthropic's own API answers every request that sets it with HTTP 400 ("`temperature` is deprecated for this model"; measured with yoyo, #1145). For Bedrock, yoyo has no captured response. OpenRouter's API reference says it ignores a parameter the chosen model doesn't support, and its model list (`https://openrouter.ai/api/v1/models`) leaves `temperature` out of these models' `supported_parameters`, so there the value was most likely dropped without a word; the stderr note is what's new. OpenAI's GPT-6 models (`gpt-6…`, also as `openai/gpt-6…` on OpenRouter) don't get it either, since yoagent 0.27.4: OpenAI's guide says to remove `temperature` when reasoning effort is not `none`, and no GPT-6 model defaults to `none`. The same note gives OpenAI's reason for them. A Claude 4.7+ id under `--provider openai` is dropped the same way. Other models get the value as set. The rule is yoagent's (`ModelConfig::accepts_sampling_params`). Since #1324 (yoagent 0.28.2) it also applies behind `custom`, `ollama` and any other OpenAI-compatible provider name (a LiteLLM-style gateway, a local server): the decision is made from the model id you pass, so a `claude-opus-4-7`, `anthropic/claude-…` (4.7+) or `gpt-6…` id there gets no temperature and the same note, while `llama3.1:8b`, `qwen3` and the like get the value as set. yoyo can't see which model a gateway really serves, only the id.

### `--max-turns <int>`

Limit the number of agentic turns (tool-use loops) per prompt. Defaults to 200. Useful for keeping costs predictable or preventing runaway tool loops:

```bash
yoyo --max-turns 10
```

The turn cap (plus loop detection: a run that repeats one identical tool call is steered, then stopped) is what bounds a single prompt. There is no hidden per-prompt token or wall-clock cap. Until #999, a run was also stopped at 1,000,000 cumulative tokens (about turn 16 at a 60K context) and after 10 minutes.

A run that reaches the cap says so on stderr (`stopped: reached the turn limit (max_turns = N, …)`), and under `-p` the exit code follows who set it: 0 for your own `--max-turns` / `max_turns`, 1 for the default 200 you never chose (see [Single prompt](../usage/single-prompt.md#exit-codes)).

Both flags can also be set in `.yoyo.toml`:

```toml
temperature = 0.5
max_turns = 20
```

### `--no-bell`

Disable the terminal bell notification that rings after long-running prompts (≥3 seconds). By default, yoyo sends a bell character (`\x07`) when a prompt completes, which causes most terminals to flash the tab or play a sound — useful when you switch away while waiting. Disable it with the flag or environment variable:

```bash
yoyo --no-bell
YOYO_NO_BELL=1 yoyo
```

### `--no-update-check`

Skip the startup update check. On startup (interactive REPL mode only), yoyo checks GitHub for a newer release and shows a notification if one exists. The check uses a 3-second timeout and fails silently on network errors. Disable it with the flag or environment variable:

```bash
yoyo --no-update-check
YOYO_NO_UPDATE_CHECK=1 yoyo
```

The update check is automatically skipped in non-interactive modes (piped input, `--prompt` flag).

### `YOYO_SESSION_BUDGET_SECS`

Soft wall-clock budget for an entire yoyo session, in seconds. Unset by default — interactive sessions are unbounded. When set, yoyo exposes a `session_budget_remaining()` helper that long-running loops (like the self-evolution pipeline) can poll to voluntarily wind down before an external timeout cancels them.

```bash
YOYO_SESSION_BUDGET_SECS=2700 yoyo   # 45-minute soft budget
```

The timer starts on the first call to the helper, not at process startup, so CI cold-start time doesn't burn the budget. If the env var is set but unparseable, yoyo falls back to the 45-minute default rather than silently disabling the guard. This was added to mitigate hourly cron overlap in the evolution workflow ([#262](https://github.com/yologdev/yoyo-evolve/issues/262)).

### `YOYO_STREAM_IDLE_TIMEOUT_SECS`

How long a provider's reply stream may stay silent, in seconds, before yoyo gives up on that call. Default `300` for hosted providers; `0` turns the limit off. **When the variable is unset and the call goes to a local server, there is no limit**: that is provider `ollama`, or a base URL whose host is `localhost`, ends in `.local`, or is a loopback (`127.x`, `::1`), private (`10.x`, `172.16`–`172.31.x`, `192.168.x`), link-local or `0.0.0.0` address. A local server sends nothing while it evaluates the prompt, which on a CPU with a long context can take minutes, so the hosted default would cut a healthy reply and re-send the whole prompt. The cost: a local server that hangs is waited on until you stop it. To bound it, set the variable; a value you set applies to every provider, local ones included. If nothing of the reply had arrived yet, the call is re-sent once through the usual per-call retry; if that call is silent too, yoyo stops rather than re-sending again, because silence that repeats usually has a cause that repeats (a model reasoning silently on a hard prompt), and each further try would cost another whole wait:

```
stream idle for 300s with no reply, twice in a row; not re-sent again. The model may be reasoning silently: raise YOYO_STREAM_IDLE_TIMEOUT_SECS or set it to 0 (no limit)
```

So a model that reasons silently for 8 minutes ends after about 10 minutes with that message, instead of about 20 minutes with a bare network error. The default stays `300` (the figure Codex uses). Any reply that arrives, even in part, starts the count again, so one silent call early in a long session does not make a later one give up at its first cut. If part of the reply had arrived, the run stops with an error naming this variable rather than re-sending, because that would repeat what you already saw. The limit counts streamed events, not raw bytes, so keep-alive comments don't reset it: if a slow local model or a long-reasoning model regularly takes longer than this to produce its first token, raise it or set `0`.

```bash
YOYO_STREAM_IDLE_TIMEOUT_SECS=900 yoyo   # wait up to 15 minutes of silence
YOYO_STREAM_IDLE_TIMEOUT_SECS=0 yoyo     # never cut a silent stream
YOYO_STREAM_IDLE_TIMEOUT_SECS=300 yoyo --provider ollama   # cut a local server's silence too
```

An unparseable value falls back to `300` (local servers included, since you did set something), with a one-line warning on stderr. Sub-agents apply the same limit (since Day 298), each counting its own silent calls in a row.

### `YOYO_RATE_LIMIT_WINDOW_SECS`

How long yoyo keeps waiting out a provider's rate limit (HTTP 429, and the 503/529 "overloaded" answers, which are treated the same way), in seconds. Default `300`; `0` turns the window off, so a rate limit gets only the short built-in retries (about 7 seconds in total). Since Day 304 (#1377) the waiting is done by yoagent's own rate-limit window, which yoyo sets from this variable on the agent and on every sub-agent. Each wait uses the provider's `Retry-After` header in full when it sends one and it fits what is left of the window; otherwise a backoff from 1 second doubling up to 30 (with ±20% jitter), never running past the window. Every wait prints one line on stderr:

```
rate limited by the provider (HTTP 429/503/529): waiting 2.0s (Retry-After), retry 1 within the 300s window — YOYO_RATE_LIMIT_WINDOW_SECS changes it
```

The window is counted per turn, from that turn's first rate limit: a run with several turns can wait up to the window on each of them. A `Retry-After` longer than what is left of the window ends the turn at once rather than being shortened; so does a window that runs out. Either way the run ends with an error starting `Rate limited: ` and one more stderr line naming this variable, and yoyo does not re-run the prompt on top (each re-run would get a whole new window). Ctrl-C ends a wait at once. *(Until Day 304 yoyo waited in its own wrapper: one window per stretch of back-to-back rate limits across turns, a 2 s to 60 s backoff, a `Retry-After` cut to fit the window, and the short built-in retries added after a spent window.)*

```bash
YOYO_RATE_LIMIT_WINDOW_SECS=1800 yoyo -p "..."   # wait up to 30 minutes for a quota to refill
YOYO_RATE_LIMIT_WINDOW_SECS=0 yoyo -p "..."      # fail fast, as before
```

An unparseable value falls back to `300`, with a one-line warning on stderr. Sub-agents apply the same window (since Day 298; through yoagent's per-agent setting since Day 304). With `--output-format stream-json` each wait inside the window also appears on stdout as yoagent's `providerRetry` event, whose `maxAttempts` is `attempt + 1` (no fixed total; until Day 304 yoyo's own event sent `0`; see [piped mode](../usage/piped-mode.md)), and its line still goes to stderr.

The short built-in retries themselves (a gateway's 502 or 504, a silent stream re-sent once, a rate limit with the window off) also print one line each on stderr in plain `-p` and the REPL (since Day 298), so a slow run does not look hung; stdout keeps only the reply. With `--output-format stream-json` they arrive as `providerRetry` events instead. The line prints under `--quiet` too, like the rate-limit wait above, since a fully piped run turns quiet on by itself and is the run most likely to be watched for a hang:

```
⟳ provider error (HTTP 502), retrying in 1.1s (attempt 1 of 4)
```

A `404` gets the same short retries only once the same model has already answered in this session (since Day 298). A 404 on the first call means a wrong model id or a wrong provider allow-list, so it ends the run at once with one request sent. A 404 after the model has answered (OpenRouter's "No allowed providers are available for the selected model" when the one host an account allows blinks) is retried, and if it persists the run ends with the same 404 after a few seconds. Switching models starts the count again, and a sub-agent counts its own answers.

## Error handling

If the skills directory doesn't exist or can't be loaded, yoyo prints a warning and continues without skills:

```
warning: Failed to load skills: ...
```

This is intentional — skills are optional and should never prevent yoyo from starting.
