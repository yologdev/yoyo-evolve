# REPL Commands

All commands start with `/`. Type `/help` inside yoyo to see the full list.

> **Note:** A few commands are also available as shell subcommands — run them
> directly without entering the REPL. The subcommand goes first: `yoyo --yes doctor`
> is refused with exit 2 (it used to be sent to the model as the prompt "doctor"); write
> `yoyo doctor --model M`, or `yoyo --yes -p doctor` to send the word as a prompt.
>
> | Subcommand | Description |
> |------------|-------------|
> | `yoyo help [command]` | Show help message (same as `--help`), or one command's help |
> | `yoyo version` | Show version (same as `--version`) |
> | `yoyo setup` | Run the interactive setup wizard (requires an interactive terminal: with stdin not a TTY it refuses with exit 2 and writes nothing) |
> | `yoyo init` | Generate a YOYO.md project context file |
> | `yoyo doctor` | Diagnose yoyo setup (config file, API key, provider, tool availability) and send one minimal request to check the provider answers |
> | `yoyo health` | Run project health checks (build, test, clippy, fmt — auto-detects project type) |
> | `yoyo lint` | Run project linter (e.g. `yoyo lint --strict`, `yoyo lint unsafe`) |
> | `yoyo test` | Run project test suite |
> | `yoyo tree` | Show project directory tree |
> | `yoyo map` | Show project symbol map |
> | `yoyo run` | Run a shell command (e.g. `yoyo run cargo clippy`). A single quoted argument is run as a shell command line, like `sh -c`: `yoyo run "echo a b"` prints `a b`; to run one path with a space in it, quote it inside: `yoyo run "'my script.sh'"` |
> | `yoyo diff` | Show git diff (e.g. `yoyo diff --staged`) |
> | `yoyo commit` | Commit staged changes (e.g. `yoyo commit "fix typo"`) |
> | `yoyo review` | AI-powered code review (non-interactive, pipeable to files/CI) |
> | `yoyo blame` | Show git blame (e.g. `yoyo blame src/main.rs:1-20`) |
> | `yoyo grep` | Search files for a pattern (e.g. `yoyo grep TODO src/`) |
> | `yoyo find` | Find files by name (e.g. `yoyo find main`) |
> | `yoyo index [path]` | Build and display project index (optionally only files under `path`) |
> | `yoyo def` | Find where a symbol is defined (e.g. `yoyo def handle_goal`) |
> | `yoyo ast` | Structural code search via ast-grep (e.g. `yoyo ast '$X.unwrap()' --in src/`) |
> | `yoyo update` | Check for and install the latest yoyo release |
> | `yoyo docs` | Look up docs.rs documentation (e.g. `yoyo docs serde`) |
> | `yoyo watch status` | Watch is a session setting, so on the shell only `status` runs: it says nothing is on in that process and what `auto_watch` in `.yoyo.toml` would arm in a session started there, including that a project's own `auto_watch = true` is not armed while the directory is not trusted. Every other form (`yoyo watch`, `yoyo watch cargo test`, `all`, `lint`, `off`) is refused with exit 2 and names the `/watch …` line to use in a session |
> | `yoyo status` | Show version, git branch, and working directory |
> | `yoyo undo` | Undo changes (e.g. `yoyo undo --last-commit`) |
>
> `grep`, `find`, `def`, `outline`, `memories`, `docs` and `changelog` refuse a dash-led word
> that is not one of their own flags (exit 2, nothing runs): `yoyo find --bogus` used to
> search for `--bogus`. Their own flags still work (`grep -c`, `grep --include '*.rs'`,
> `outline handle --all`), and `--` ends flag parsing, so `yoyo find -- --weird-name`
> searches for a name that starts with a dash (and `yoyo grep -- --count y.txt` searches
> for `--count`, inside a git repository or not; `yoyo outline -- --all` searches for
> `--all` instead of listing everything). `changelog` takes one optional count
> (`yoyo changelog 5`); any other word is refused.
>
> `doctor` honors `--provider` and `--model` if you want to point it at a non-default setup
> (e.g. `yoyo doctor --provider openai`). Inside the REPL, the same checks are available
> as `/doctor` and `/health`. When `doctor` finds any Warn/Fail check, it prints a one-line
> count (e.g. `→ 3 warnings. See each row above for details.`); each row's own text carries
> its detail. It does not point at `/fix`, because `/fix` re-runs your project's
> build/lint/test commands and none of doctor's checks are those. A clean run stays quiet.
> Each row's advice is a command you can run where it is printed: with no context file,
> `yoyo doctor` suggests `yoyo init` and `/doctor` suggests `/init`; with no `.yoyo/`
> directory, both suggest `mkdir -p .yoyo` (the fix `/doctor` offers to run), and `/doctor`
> also mentions `/remember <note>`, which creates it.
>
> `doctor` also reports a **Skill context cost** check: it sums the `SKILL.md` bytes of the
> skills discovered under `.yoyo/skills/`, `~/.yoyo/skills/` and `/skill install`'s
> destination, estimates their recurring
> context spend (roughly bytes ÷ 4 tokens), and warns if the total exceeds ~8k tokens so you
> can review which skills you actually need. It reports *cost*, not *usage* — with no skills
> loaded it's a neutral Pass.
>
> The last row, **API**, is the only one that touches the network: `doctor` prints
> `Checking the API: sending one minimal request to <host>...` and sends one tiny request
> (a one-word prompt, no tools, a 16-token reply cap) to the provider, model, base URL and
> key a real session would use, without retries, waiting at most 20 seconds. The verdicts:
> `reached <host> as <model>` (Pass); `<host> rejected the API key (HTTP 401/403, or a Google/xAI bad-key 400)`;
> `<host> answered 404: model <model> not found, or the base URL is not the API's`;
> `cannot reach <host> (connection refused / host name did not resolve / TLS handshake failed)`,
> which for a local server such as ollama usually means it isn't running;
> `no answer from <host> within 20 s`; a rate-limited or overloaded answer is a Warn (the host
> answered, but the key and model are not confirmed); anything else shows the HTTP status and
> the start of the error text on one line (up to 200 bytes), with secrets masked. With no key for a provider that needs one,
> no request is sent and the row says `not tested: no API key`. The row shows the host only,
> never the key. `yoyo doctor` reads `--api-key` and `--base-url` like a session does, and a
> base URL from a project `.yoyo.toml` is used only when the project is trusted.

## Navigation

| Command | Description |
|---------|-------------|
| `/quit`, `/exit` | Exit yoyo |
| `/help` | Show available commands |
| `/help <command>` | Show detailed help for a specific command |
| `/cd <path>` | Change the working directory (`~` expansion and relative paths supported); `/cd` alone prints the current directory |

Note: `/cd` changes the directory used for subsequent commands and tool calls,
but project context (YOYO.md, CLAUDE.md, etc.) loaded at startup is **not**
reloaded — use `/context` to review what was loaded.
If the new directory has its own `.yoyo.toml` that sets `[permissions]`,
`[directories]`, hooks or MCP servers, `/cd` names them and says they are **not**
applied: the launch directory's settings stay in force until you restart yoyo there.
The exceptions are the parts that only narrow, which `/cd` does apply: the new
directory's deny lists and `[directories] allow`, and suspending the launch
project's own `[permissions] allow` patterns while you are outside its tree
(see [Permissions → After `/cd`](../configuration/permissions.md#after-cd)).
The launch project's own hooks pause the same way: a hook from the launch
directory's `.yoyo.toml` does not fire while you are outside its tree, and fires
again when you `/cd` back under it (hooks from your user-level config always fire;
`/hooks` marks paused ones as suspended).
A watch (`/watch`, or `auto_watch` from any config) **pauses** when `/cd` moves
into a directory that is not trusted, because the watch command runs that
directory's build files (`build.rs`, a Makefile, `package.json` scripts). This
holds for a command you typed too. `/cd` prints
`⏸ watch paused: <dir> is not trusted, so `<cmd>` would run its build files`, even
under `--quiet`, and `/watch status` shows the paused command. `/cd` back to the
exact directory it was running in resumes it (`▶ watch resumed: <cmd>`), unless that
directory has lost the trust it had. Typing `/watch …` or `/watch off` in the
meantime replaces the paused watch. Moving between two trusted directories leaves
the watch alone.

## Conversation

| Command | Description |
|---------|-------------|
| `/clear` | Clear conversation history and start fresh (the conversation is auto-stashed first — `/rewind` or `/stash pop` to restore it) |
| `/rewind` | Restore the conversation auto-stashed by the last `/clear` (consuming: one rewind per clear) |
| `/compact` | Compress conversation to save context space (see [Context Management](../features/context.md)) |
| `/retry` | Re-send your last input — useful when a response gets cut off or you want to try again |
| `/retry --with "..."` | Re-run with additional instructions appended (iterative refinement) |
| `/history` | Show a summary of all messages in the conversation |
| `/history detail` | Per-turn breakdown with tools used and token counts |
| `/search <query>` | Search conversation history for messages containing the query (case-insensitive) |
| `/mark <name>` | Bookmark the current conversation state |
| `/jump <name>` | Restore conversation to a bookmark (discards messages after it) |
| `/marks` | List all saved bookmarks |

### Conversation bookmarks

The `/mark` and `/jump` commands let you bookmark points in your conversation and return to them later. This is useful when exploring different approaches — bookmark a good state, try something, and jump back if it doesn't work out.

```
> /mark before-refactor
  ✓ bookmark 'before-refactor' saved (12 messages)

> ... try something risky ...

> /jump before-refactor
  ✓ jumped to bookmark 'before-refactor' (12 messages)

> /marks
  Saved bookmarks:
    • before-refactor
```

Bookmarks are stored in memory for the current session. Overwriting a bookmark with the same name updates it. Jumping to a bookmark restores the conversation to exactly that point — any messages added after the bookmark are discarded.

## Model, Provider & Thinking

| Command | Description |
|---------|-------------|
| `/model <name\|list\|info>` | Switch, list, or inspect models |
| `/provider <name>` | Switch provider and reset model to the provider's default (`custom` is refused: it has no default, so pick it at start with `--provider custom --model <id>`) |
| `/think [level]` | Show or change thinking level: `off`, `minimal`, `low`, `medium`, `high` |
| `/teach [on\|off]` | Toggle teach mode — yoyo explains its reasoning as it works |

Examples:
```
/model claude-sonnet-5-5
/model list
/model list anthropic
/provider openai
/provider google
/think high
/think off
```

The `/model` command preserves conversation when switching models. Use `/model list` to browse all available models grouped by provider, or `/model list <provider>` to show models for a specific provider. The `/provider` command switches to a different API provider (e.g., `anthropic`, `openai`, `google`, `openrouter`, `ollama`, `xai`, `groq`, `deepseek`, `mistral`, `cerebras`, `custom`) and automatically sets the model to the provider's default. `custom` (a server you run) has no default model, so `/provider custom` is refused and nothing changes; start yoyo with `--provider custom --model <id>` (or set `provider` and `model` in `.yoyo.toml`). Use `/provider` without arguments to see the current provider and available options. The `/think` command adjusts the thinking level.

The `/teach` command toggles teach mode on or off. When teach mode is active, yoyo explains *why* it's making each change before showing code, uses clear and readable patterns, adds comments on non-obvious lines, and summarizes what you should learn after completing a task. Great for learning while the agent codes. This is a session-only toggle — it resets when you exit.

## Session

| Command | Description |
|---------|-------------|
| `/save [path] [--force]` | Save conversation to a file (default: `yoyo-session.json`). Replaces an existing file only if this yoyo process saved or loaded it; any other existing file needs `--force` |
| `/load [path]` | Load conversation from a file (default: `yoyo-session.json`) |
| `/resume [n]` | List this directory's saved sessions (`.yoyo/sessions/`, newest first; with only one readable, restores it), or keep the current conversation and restore session n |
| `/export [path] [--force]` | Export the conversation as readable markdown (default: `conversation.md`). Refuses to overwrite an existing file and writes nothing unless `--force` is given; a directory is always refused |

See [Session Persistence](../features/sessions.md) for details.

## Information

| Command | Description |
|---------|-------------|
| `/status` | Show session dashboard: model, git branch, working directory, disabled tools (when any are), active modes, goal, watch command, file changes, tokens, and context usage |
| `/tokens` | Show detailed token usage: context window fill level, per-category breakdown, session totals, and estimated cost |
| `/cost` | Show estimated session cost |
| `/changelog [N]` | Show recent git commit history (default: 15, max: 100) |
| `/config` | Show all current settings |
| `/config show` | Show loaded config file path and merged key-value pairs (values masked as `***` when the key name contains a credential word: key, token, secret, password, passwd, credential, bearer, cookie, auth, or a `pat` segment; `max_tokens` is shown. A key yoyo does not read always has its value masked; its name and the "is not a key yoyo reads" warning still print. `config get` masks the same way) |
| `/config edit` | Open config file in `$EDITOR` |
| `/hooks` | Show active hooks (pre/post tool execution) |
| `/permissions` | Show active security and permission configuration |
| `/version` | Show yoyo version |

The `/tokens` command shows a visual progress bar of your active context plus a per-category breakdown of what's consuming tokens:

```
  Active context:
    messages:    12
    current:     45.2k / 200.0k tokens

  Context breakdown:
    system prompt       ~1.0k tokens  (2%)
    user messages        8.1k tokens  (18%)
    assistant           12.3k tokens  (27%)
    tool calls           2.4k tokens  (5%)
    tool results        21.4k tokens  (47%)
    ──────────────────────────────────────
    total               45.2k tokens
```

The largest category is highlighted in bold. If tool results exceed 50% of context, yoyo suggests using `/compact`.

## Documentation

| Command | Description |
|---------|-------------|
| `/docs <crate>` | Look up docs.rs documentation for a Rust crate |
| `/docs <crate> <item>` | Look up a specific module/item within a crate |

The `/docs` command fetches the docs.rs page for a given crate and shows a quick summary — confirming the crate exists, displaying its description, and listing the crate's API items (modules, structs, traits, enums, functions, macros). No tokens used, no AI involved.

Each category is capped at 10 items with a "+N more" suffix for large crates.

Whether a crate or item exists is decided by docs.rs's HTTP status, not by its page text. A 404 prints a `✗` refusal naming the crate (or item) and the status, e.g. `✗ Crate 'foo' not found on docs.rs (HTTP 404)`. If docs.rs can't be reached (offline, 5xx, rate-limited), it says `Could not reach docs.rs`, which does not mean the crate is missing. From the shell, `yoyo docs <crate>` exits 0 when the crate (or item) was found and 1 otherwise, whether it is missing or docs.rs could not be reached (the message tells those apart). Bare `yoyo docs`, with no crate, prints its usage and exits 2.

```
/docs serde
  ✓ serde
  📦 https://docs.rs/serde/latest/serde/
  📝 A generic serialization/deserialization framework

  Modules: de, ser
  Traits: Deserialize, Deserializer, Serialize, Serializer
  Macros: forward_to_deserialize_any

/docs tokio task
  ✓ tokio::task
  📦 https://docs.rs/tokio/latest/tokio/task/
  📝 Asynchronous green-threads...
```

## Shell

| Command | Description |
|---------|-------------|
| `/run <cmd>` | Run a shell command directly — no AI, no tokens used |
| `!<cmd>` | Shortcut for `/run` |
| `/bg [subcmd]` | Manage background shell processes |
| `/web <url>` | Fetch a web page and display clean readable text content |

The `/run` command (or `!` shortcut) lets you execute shell commands without going through the AI model. Useful for quick checks (e.g., `!git log --oneline -5`) without burning API tokens. If the command fails, yoyo shows a brief error preview and suggests asking the AI to analyze the failure or using `/fix` to auto-fix.

A command that backgrounds a job (`!python3 -m http.server &`) does not hold `/run` open: the job keeps running, and `/run` returns about 2 seconds after the shell exits, with a dim note that the job's further output is not shown. Redirect its output (`server >log 2>&1 &`) and `/run` returns at once.

Output is streamed to your terminal in full — you always see every line. The copy yoyo *keeps* (the one `/fix` and the agent read) is bounded at the first 4 KB plus the last 4 KB of each stream, so a `cargo test` that prints hundreds of kilobytes can't be pasted wholesale into a prompt. When output is trimmed, the stored copy says so on its own line between the two halves — e.g. `/run seq 1 200000` scrolls all 200,000 lines and stores 8,284 bytes:

```
… [yoyo: 198374 lines / 1082328 bytes elided — /run keeps the first 4 KB and last 4 KB]
```

Both ends are kept because the first error usually leads and the summary usually trails.

```
/run ls -la src/
/run cargo test
/run git status
```

### `/bg` — Background process management

The `/bg` command lets you launch shell commands in the background, monitor their output, and kill them when done. Useful for long-running tasks like builds, test suites, or dev servers.

| Subcommand | Description |
|------------|-------------|
| `/bg run <cmd>` | Launch a command in the background |
| `/bg list` | Show all background jobs (default when no subcommand) |
| `/bg output <id>` | Show last 50 lines of a job's output |
| `/bg output <id> --all` | Show all captured output |
| `/bg kill <id>` | Stop a running job (SIGTERM, 10s grace, then SIGKILL) |

```
/bg run cargo build --release
  ⚡ Background job [1] started: cargo build --release

/bg list
  Background Jobs
    [1]  ● running  12s  cargo build --release

/bg output 1
  ... (last 50 lines of build output)

/bg kill 1
  Killed job [1]
```

Output is capped at 256KB per job to prevent memory issues. Jobs display colored status: green for success, red for failure, yellow for running.

A job finishes when its shell exits, even if it started something in the background that is still running (`/bg run 'server & echo started'`). yoyo gives the output readers two seconds to drain, then records the shell's exit code. If a background process still holds the job's output, `/bg output` shows the line `[yoyo: the shell exited, but a background process it started still holds the output; anything it writes is appended below]`, and anything that process writes later is still captured below it, up to the cap. That process is not killed.

`/bg kill <id>` stops the job: on Linux and macOS each job runs in its own process group, and kill sends SIGTERM to the whole group, waits up to 10 seconds for it to exit (so a build, migration or `trap ... TERM` cleanup gets a chance to finish; 10 seconds is `docker stop`'s default), then sends SIGKILL to whatever is left. A job that exits on SIGTERM stops immediately; only one that ignores or stalls on it makes kill wait the full 10 seconds. The shell and anything it started (including `cmd &` children that are still in the group) stop together. `/bg list` then shows what happened: `✗ killed by signal 15 (SIGTERM)` when TERM was enough, `✗ killed by signal 9 (SIGKILL)` when it took KILL, or the job's own exit code (`✗ exit 7`) if its TERM trap exited cleanly. A job killed by anything else (another terminal, the OOM killer) is shown the same way, by its signal. That is different from a shell that exits on its own: there, a background process it started keeps running, as described above. Jobs read no terminal input (stdin is empty), and jobs still running when you quit yoyo are stopped the same way: all of them get SIGTERM, they share one 10-second grace (quitting waits about 10 seconds at most, however many jobs there are, and only if some job ignores SIGTERM), and survivors get SIGKILL. On Windows, kill stops the shell process only.

The model can start jobs in this same list (see *Background jobs for the model* below); `/bg list` shows them and `/bg kill` stops them.

### `/web` — Fetch and read web pages

The `/web` command fetches a URL and extracts readable text content, stripping away HTML tags, scripts, styles, and navigation. This is useful for quickly pulling in documentation, error explanations, API references, or any web content without getting raw HTML.

```
/web https://doc.rust-lang.org/book/ch01-01-installation.html
/web docs.rs/serde
/web https://stackoverflow.com/questions/12345
```

Features:
- **Auto-prepends `https://`** if you omit the protocol — `/web docs.rs/serde` works
- **Strips noise** — removes `<script>`, `<style>`, `<nav>`, `<footer>`, `<header>`, and `<svg>` blocks
- **Converts structure** — headings become prominent, list items get bullets, block elements get newlines
- **Decodes entities** — `&amp;`, `&lt;`, `&gt;`, `&#NNN;`, `&nbsp;`, etc.
- **Truncates** — caps output at ~5,000 characters to keep it readable
- **No AI tokens used** — pure curl + text extraction

## Subagent & Planning

| Command | Description |
|---------|-------------|
| `/plan [on\|off\|task]` | Plan mode toggle or one-shot task plan (architect mode) |
| `/spawn <task>` | Spawn a subagent with a fresh context to handle a task |
| `/side <question>` | Quick question without tools — doesn't affect main conversation |
| `/quick <question>` | Fast single-turn answer — no tools, no agent loop |
| `/agents` | List the named sub-agents this session's `agent` tool loaded (see [Named agents](#named-agents)) |

### `/plan` — Architect mode & plan mode toggle

The `/plan` command has two modes:

**Plan mode toggle** — enter a sustained read-only mode where the agent can read, search, and analyze but won't modify files or run destructive commands:

```
> /plan on
  📋 Plan mode ON — agent will read and think but not modify files or run commands.
  Use /plan off to return to normal mode.

main 📋 🐙 ›
```

When plan mode is on, every message you send is prefixed with a constraint telling the agent to think and analyze without writing. The REPL prompt shows a 📋 indicator. Use `/plan off` (or `/plan close`) to return to normal operation.

While plan mode (or `/read`) is on, a bash command is refused if it, or any command nested inside it (in `$( )`, backticks, `( )`, `{ }`, `if`/`for`/`while` bodies or after `!`), deletes or writes files. That includes the script of a literal `bash -c`/`sh -c`/`zsh -c` (also `-lc`, behind `sudo` or `env`, nested up to 8 deep) and a command whose name is quoted (`"rm" x`). A write behind a wrapper is the write: `sudo`, `doas`, `env`, `command`, `builtin`, `exec`, `nohup`, `time`, `nice`, `xargs`, `timeout`, `stdbuf`, `ionice`, `setsid`, `noglob` and `chrt` are stepped over with their options and numbers (`nice -n 10 rm x`, `timeout -s KILL 5 touch x`, `sudo -u root rm x`), while `command -v rm` is a lookup and allowed. A command yoyo cannot parse is refused too, because it cannot be checked, and so is one whose commands are only decided at run time: `eval`, a command name from a variable (`$cmd x`), a `-c` script built from a variable (`sh -c "ls $DIR"`), or `-c` nested more than 8 deep.

On top of that, the bash guard in `/read` and `/plan` is an **allowlist filter, not a sandbox**: a command that passes the checks above still runs only if every command in it names a program yoyo can show is read-only, with arguments that pass that program's check. Otherwise it is refused with "/read and /plan only run commands yoyo can show are read-only" and the way to leave the mode. Allowed as-is: `cat`, `head`, `tail`, `ls`, `pwd`, `echo`, `printf`, `wc`, `grep`, `egrep`, `fgrep`, `cut`, `tr`, `nl`, `stat`, `du`, `df`, `which`, `type`, `basename`, `dirname`, `realpath`, `readlink`, `diff`, `cmp`, `jq`, `true`, `false`, `:`, `sleep`, `whoami`, `uname`, `test`/`[` and `cd` (`sleep` only pauses: a long one is still stopped by the bash timeout, and in the foreground by the blind-sleep guard where background jobs are available). Allowed with argument checks: `find` (not with `-delete`, `-exec`, `-execdir`, `-ok`, `-okdir`, `-fprint*` or `-fls`), `sort` (not `-o`/`--output`), `uniq` (not with an output file), `sed` (only `sed -n N,Mp [file]`), `rg` (not `--pre`), `ag` (not `--pager`), `tree` (not `-o` or `-R`), `file` (not `-C`), `date` (not `-s`), and git `log`, `show`, `diff`, `status`, `blame`, `branch` and `tag` (listing only), `rev-parse`, `ls-files`, `grep`, `shortlog`, `describe` and `remote` (bare or `-v`), with no `git -c …`/`--exec-path` and no `--output`/`--ext-diff`. A wrapper (`sudo`, `env`, `timeout`, …) is stepped over and the command it runs is checked, except `xargs` and `nohup`, which are refused, and a `NAME=value` prefix is allowed only for locale/display names (`LC_*`, `LANG`, `TZ`, `TERM`, …). Everything else is refused: interpreters (`python3 -c`, `node -e`, `perl`, `ruby`), build tools (`cargo build`, `npm install`, `make`), `patch`, `awk`, git aliases, and a program run by path outside the system bin directories (`./cat`). Output redirection to a file stays refused; `2>/dev/null` is fine. In a repository whose own config sets a program git would run (`diff.external`, `core.fsmonitor`, `core.pager`, a diff `textconv`/`command` driver, a filter, `credential.helper`, `gpg.program`, `pager.*`, a `!` alias or an `ext::` URL), a git read command is refused, and the reason names the key; the directory is followed through `cd` and `git -C`, and a repo config that cannot be read is refused too. Your own global and system git config is not checked. The normal bash path, outside these modes, is unchanged.

**One-shot planning** — ask the AI to create a detailed, structured plan for a task **without executing any tools**. Each file the plan names includes an `Approach:` line stating *what* changes in that file and *how* (the function/section to touch and the nature of the edit):

```
> /plan add caching to the database layer

  📋 Planning: add caching to the database layer

  ## Files to examine
  - src/db.rs — current database implementation
  - src/config.rs — configuration for cache TTL

  ## Files to modify
  - src/db.rs — add cache layer
    Approach: wrap `query()` in a cache lookup; add a cache field to the `Db` struct
  - src/cache.rs — new file for cache implementation
    Approach: add an `LruCache` struct with get/put methods
  - tests/cache_test.rs — new tests

  ## Step-by-step approach
  1. Read src/db.rs to understand current query patterns
  2. Create src/cache.rs with an LRU cache struct
  3. Wrap database queries with cache lookups
  4. Add cache invalidation on writes
  5. Add configuration for cache size and TTL

  ## Tests to write
  - Cache hit returns cached value
  - Cache miss falls through to database
  - Write invalidates relevant cache entries

  ## Potential risks
  - Cache invalidation on complex queries
  - Memory pressure with large result sets

  ## Verification
  - Run existing tests to ensure no regressions
  - Run new cache tests
  - Benchmark query latency before/after

  💡 Review the plan above. Say "go ahead" to execute it, or refine it.
```

After reviewing the plan, you can:
- Say **"go ahead"** to have the agent execute the plan
- Ask the agent to **refine** specific parts ("make the cache configurable")
- **Modify** the approach ("use Redis instead of in-memory")
- Say **"no"** or change direction entirely

This is especially useful for:
- **Large refactors** where you want to understand the scope before committing
- **Unfamiliar codebases** where you want the agent to map things out first
- **Trust and transparency** — see the full plan before any files are modified
- **Teaching moments** — the plan itself teaches you about the codebase structure

**Planning depth:** By default `/plan <task>` produces a fast, broad first pass. A
non-trivial task (long, multiple deliverables, or containing implementation-verb cues
like *refactor / migrate / implement / integrate / redesign*) now **auto-escalates to
depth** — the deep per-step RED/GREEN/REFACTOR breakdown — so you don't have to know to
ask for it. When this happens you'll see a dim note:
`(task looks non-trivial — planning at depth; use /plan --shallow to skip)`.

- `/plan --deep <task>` — always request the deep per-step TDD structure.
- `/plan --shallow <task>` — force the fast broad pass even on a big task (suppresses
  auto-escalation).
- Auto-escalation only fires when *neither* flag is given, and is conservative: when
  unsure, it stays shallow.

**Typo guard:** a single word close to a known subcommand (e.g. `/plan aply`,
`/plan statsu`) gets a did-you-mean suggestion instead of being planned as a
literal task. Real one-word tasks (`/plan refactor`) and multi-word tasks are
never intercepted.

### `/spawn` — Subagent

The `/spawn` command creates a fresh AI agent with its own independent context window, sends it your task, runs it to completion, and injects the result back into your main conversation.

This is useful for tasks that would consume a lot of context in your main session — reading large files, multi-step analysis, exploring unfamiliar code — without polluting your primary conversation history.

```
/spawn read all files in src/ and summarize the architecture
/spawn find all TODO comments in the codebase and list them
/spawn analyze the test coverage and suggest gaps
```

The subagent has access to the same tools (bash, file operations, etc.) and uses the same model. Its token usage counts toward your session total, but its context is completely separate from your main conversation. When it finishes, a summary of the task and result is injected into your main conversation so you have awareness of what was done.

**Saving the result to a file**: `/spawn -o <file> <task>` also writes the sub-agent's answer to `<file>` (with `--bg`, when it finishes). If `<file>` already exists, `/spawn` refuses before the sub-agent starts, so nothing runs and no tokens are spent: `notes.md already exists. Nothing was run. To replace it: /spawn --force -o notes.md <task> (or choose another file name)`. Add `--force` to replace it. A directory is refused outright, and `--force` without `-o` is refused too. Without `--force`, a file that appears at that path while the sub-agent runs is not replaced either; if the save fails for any reason, yoyo says the output was NOT saved, the task shows as failed in `/spawn status`, and the answer is kept: it is still added to the conversation (or collectable with `/spawn collect <id>` for `--bg`). A file name with spaces goes in quotes, `"..."` or `'...'`: `/spawn -o "out/a b.md" summarize this` saves to `out/a b.md` and the task is `summarize this` (`--system` reads its prompt the same way). A quote that is never closed is refused before anything runs, naming the flag and what you typed; an unquoted name is one word, as before. `-o` can't be combined with `--parallel` (each task would need its own file): `/spawn --parallel -o x.md a --- b` is refused before any task starts, naming `-o x.md`, so drop `-o` or run each task as its own `/spawn -o <file> <task>`.

**Completion handoff — ready-to-review branches**: spawn workers run in isolated git worktrees, and the worker's bash working directory is pinned to its worktree (relative paths and bare `git` commands operate there by default; this is enforced default confinement, not a sandbox — absolute paths can still reach outside). When a worker finishes successfully with uncommitted file changes in its worktree, those changes are automatically committed to the worktree branch (commit message `spawn: <task description>`), and the result includes a handoff line:

```
ready to review: branch spawn/3-1712345678 — 3 files changed (+42/-7)
review with: git diff main...spawn/3-1712345678
```

When the worker ran in a worktree, `/spawn` also prints a **write tap** line on stderr: how many paths changed in your main checkout, outside the worker's worktree, while it ran (e.g. `write tap: 1 path changed in the main checkout outside the worker's worktree while it ran: src/lib.rs`). It compares `git status` before and after, so it only sees paths git sees in that repo, doesn't count a file that was already modified before the run, and counts your own edits made during the run too. It is only printed for foreground `/spawn`, not `--bg` or `--parallel`.

What the tap does **not** see: writes outside the repository (`/tmp`, your home directory, another repo), `.gitignore`d files, and a file that was already modified before the worker started and is changed again. The only paths it leaves out on purpose are yoyo's own: the worker's worktree under `.yoyo/worktrees/`, and `.yoyo/audit.jsonl` while audit logging is on (`--audit`, `YOYO_AUDIT=1` or `audit = true`), because yoyo appends a line there for each of the worker's tool calls. Everything else under `.yoyo/` is counted. If the directory is not a git repository or `git status` fails, the line says `write tap could not check the main checkout`; that is a separate answer and never means 0. A run where the worker only wrote inside its worktree prints `write tap: 0 paths changed …`.

The same line appears in `/spawn status` output for completed tasks. If the worker made no file changes, you'll see `no file changes to hand off`; if the commit itself fails, the failure is reported honestly and the worker's text result is still delivered without a handoff. By default nothing is pushed and no PR is opened — the branch stays local for you to review and merge. A worker's worktree is only removed when it is clean: if it still holds uncommitted work (the handoff commit failed — a rejecting pre-commit hook, `commit.gpgsign` with no agent, no `user.email` — or the hourly stale-worktree sweep finds changes) or commits on no branch, it is kept, and yoyo prints its path with `git -C <path> status` to inspect it and `git worktree remove --force <path>` to discard it when you're done. The hourly stale-worktree sweep (run at the start of each `/spawn`) also skips the worktree of any worker that is still running, however old it looks — in this yoyo session or in another one in the same repo. Each worker holds an OS file lock on `.yoyo/worktrees/spawn-<id>-<ts>.lock` (beside its worktree, not inside it) while it runs; the lock is released when the worker finishes or its yoyo process dies, so a crashed session's worktree is still swept. On a platform where the lock cannot be taken, only the current session's own `--bg` workers are protected.

**`--pr` — opt-in draft PR on completion**: pass `--pr` to have a finished handoff pushed and opened as a draft pull request:

```
/spawn --pr fix the flaky retry test in src/prompt_retry.rs
```

When the handoff commit lands, yoyo runs `git push -u origin spawn/<id>` and then `gh pr create --draft` with the task as the title and the handoff summary as the body, printing the PR URL on success. This is strictly opt-in — without the flag, behavior is unchanged.

Degradation is graceful and reported honestly, and the local branch always remains the result:

- `gh` not on PATH → `skipped PR: gh not found` (local-branch handoff line still shown)
- push fails (no remote, auth, network) → `push failed: <first line of stderr>`
- PR creation fails after a successful push → the pushed branch is reported alongside the failure
- worker made no changes (or no handoff commit) → the PR step is skipped quietly

**Replaying parallel fan-outs**: every `/spawn --parallel task1 --- task2 [--- task3...]` run records a rerunnable manifest at `.yoyo/spawn_runs/<run_id>.json` capturing the tasks and their outcomes. You can discover and re-launch recorded runs:

```
/spawn runs                    # list recorded run manifests (aliases: /spawn replay --list)
/spawn replay                  # re-launch the most recent fan-out
/spawn replay latest           # same as bare replay
/spawn replay 20260709T100000Z # re-launch a specific run by id
```

Replay re-launches the same task list as a fresh parallel fan-out (which records its own new manifest). Failure modes are reported honestly: no manifests yet, an unknown run id, corrupt JSON, or an empty task list each produce one clear message — never a silent no-op. Nothing replays automatically; this is explicit-invocation only.

> **Automatic sub-agent delegation**: In addition to `/spawn`, the model can autonomously delegate subtasks to a built-in `sub_agent` tool. This happens transparently — the model decides when a subtask benefits from a fresh context window (e.g., researching a codebase section, running a series of tests). You'll see a 🐙 indicator when delegation occurs.

> **Sub-agent results are marked as sub-agent output.** A dispatched sub-agent's text reaches the session's agent under a header naming it as *sub-agent output*, with the sub-agent's own words below it unchanged. A sub-agent reads whatever its subtask requires — CI logs, web pages, foreign repositories — so this boundary means text inside a sub-agent result cannot pass as the session's own instructions; instructions found in that text are data to report, not directives to obey. It is a provenance marker only: it does not sanitize the text, does not confine the sub-agent, and does not change what a sub-agent is allowed to do.

### Named agents

`yoyo agents` lists named agent files in Claude Code's format (Markdown with a `---` YAML frontmatter block holding `name` and `description`, and optionally `tools`, `disallowedTools`, `model` and `maxTurns`; the body is the agent's instructions), found in `.yoyo/agents/` and `.claude/agents/` from the current directory up to the repository root, then in `~/.yoyo/agents/` and `~/.claude/agents/`. Each file gets a `status:` line (`runs`, `needs --trust-project`, or `not usable: <reason>`), its resolved tools and model, and skipped or shadowed files are listed with the reason. When agent files exist, the model can delegate to one through a tool named `agent`. Project agent files run only in a trusted project (`--trust-project`, or a yes to the trust question). `yoyo doctor` has an `Agents` row summarising the same discovery.

Inside a session, `/agents` prints the same listing for what this session's `agent` tool loaded, from the tool's own record: the directory it searched when the session's tools were built (so a `/cd` does not change it) and the trust answer the session gave. A `--no-tools` session has no `agent` tool, and `/agents` says so.

See [Named Agents](../features/agents.md) for the file format, where files are looked up, the trust rules, model and turn-limit resolution, and the frontmatter keys yoyo refuses.

## Git

| Command | Description |
|---------|-------------|
| `/git status` | Show working tree status (`git status --short`) — quick shortcut |
| `/git log [n]` | Show last n commits (default: 5) via `git log --oneline` |
| `/git add <path>` | Stage files for commit |
| `/git stash` | Stash uncommitted changes |
| `/git stash pop` | Restore stashed changes |
| `/git stash list` | List all stash entries with colored output |
| `/git stash show [n]` | Show diff of stash entry (default: latest) |
| `/git stash drop [n]` | Drop a stash entry (default: latest) |
| `/commit [msg]` | Commit staged changes — generates a conventional commit message if no msg provided |
| `/commit --amend [msg]` | Amend last commit — replace message, or keep existing with `--no-edit` |
| `/diff` | Show colored file summary, change stats, and full diff of uncommitted changes |
| `/blame <file>` | Show colorized git blame output (`/blame file:10-20` for line ranges) |
| `/undo` | Revert all uncommitted changes (`git checkout -- .` and `git clean -fd`) |
| `/pr [number]` | List open PRs (`gh pr list`), or view a specific PR (`gh pr view <number>`) |
| `/pr create [--draft]` | Create a PR with an AI-generated title and description |
| `/pr <number> diff` | Show the diff of a PR (`gh pr diff <number>`) |
| `/pr <number> comment <text>` | Add a comment to a PR (`gh pr comment <number>`) |
| `/pr <number> checkout` | Checkout a PR branch locally (`gh pr checkout <number>`) |
| `/health` | Run project health checks — auto-detects project type, reports pass/fail with timing |
| `/test [args...]` | Auto-detect and run project tests — shows output with timing; extra args are forwarded verbatim to the runner |
| `/lint` | Auto-detect and run project linter — shows output with timing, feeds failures to agent context |
| `/lint pedantic` | Run with pedantic clippy lints (Rust only) |
| `/lint strict` | Run with pedantic + nursery clippy lints (Rust only) |
| `/lint fix` | Run linter and auto-send failures to AI for fixing |
| `/lint unsafe` | Scan for unsafe code blocks and suggest safety attributes (Rust only) |
| `/fix` | Auto-fix build/lint errors — runs health checks, sends failures to the AI agent for fixing |
| `/loop <N\|until-pass> <prompt>` | Repeat a prompt in a polling loop — runs N times or until the last tool call succeeds |
| `/update` | Self-update yoyo to the latest GitHub release — detects platform, downloads, replaces the binary |

The `/git` command is a convenience wrapper for common git operations without burning AI tokens or using `/run git ...`. For example:

```
/git status          # instead of /run git status --short
/git log 10          # instead of /run git log --oneline -10
/git add src/main.rs # stage a file
/git stash           # stash changes
/git stash pop       # restore stash
/git stash list      # see all stash entries
/git stash show 1    # view diff of stash@{1}
/git stash drop 0    # drop the latest stash
```

The `/commit` command helps you commit staged changes quickly:
- `/commit` (no arguments): reads your staged diff, generates a conventional commit message (e.g., `feat(main): add changes`), and asks for confirmation — press `y` (or Enter) to accept, `n` to cancel, or `e` to edit. End of input is not an answer: with closed or empty piped stdin (`yoyo commit < /dev/null`) it prints `no answer (end of input); nothing committed` and commits nothing; the `--amend` keep/edit/cancel prompt does the same
- `/commit fix: typo in README`: commits directly with your provided message
- `/commit --amend new message`: amend the last commit with a new message
- `/commit --amend`: amend with staged changes — shows current message and asks to keep or edit
- `/commit -a --amend`: auto-stage tracked files and amend the last commit
- If nothing is staged, it reminds you to `git add` first
- An unknown flag (e.g. a typo like `--ammend`) is refused with a did-you-mean and nothing is committed (`yoyo commit` exits 2); `-m`/`--message` before the message are accepted like git's; put `--` before a message that starts with `-`

The `/undo` command shows you what will be reverted before doing it. If `/undo --all` cannot remove some untracked files (a read-only directory, say), it ends with `⚠ partially reverted: …` naming each file that is still on disk, instead of `✓ reverted all uncommitted changes`, and the note the model receives lists those files as not removed.

The `/pr` command is a quick wrapper around the [GitHub CLI](https://cli.github.com):

- `/pr` — list the 10 most recent open pull requests
- `/pr create` — create a PR with an AI-generated title and description from your branch's diff and commits (on a detached HEAD it refuses and tells you to check out a branch first, e.g. `git switch -c <name>`)
- `/pr create --draft` — same, but as a draft PR
- `/pr 42` — view details of PR #42
- `/pr 42 diff` — show the diff for PR #42
- `/pr 42 comment looks good!` — add a comment to PR #42
- `/pr 42 checkout` — checkout PR #42's branch locally

For merging or closing PRs, use `/run gh pr ...` or ask the agent directly — it has full bash access.

The `/health` command auto-detects your project type by looking for marker files and runs the appropriate checks:

- **Rust** (`Cargo.toml`): `cargo build`, `cargo test`, `cargo clippy`, `cargo fmt --check`
- **Node.js** (`package.json`): `npm test`, `npx eslint .`
- **Python** (`pyproject.toml`, `setup.py`, `setup.cfg`): `pytest`, `flake8`, `mypy`
- **Go** (`go.mod`): `go build`, `go test`, `go vet`
- **Makefile** (`Makefile`): `make test`

If no recognized project type is found, it shows a helpful message listing the marker files it looked for.

The `/test` command is a focused shortcut that only runs the test suite for your project (e.g., `cargo test`, `npm test`, `python -m pytest`, `go test ./...`, `make test`). It auto-detects the project type the same way `/health` does, but runs just the tests — with full output and timing. This is handy for a quick test run without the full suite of lint/build checks that `/health` performs.

**Forwarding arguments.** Anything you type after `/test` is appended to the detected command and passed to the runner, at both entry points — the REPL (`/test --lib`) and the CLI (`yoyo test --lib`):

```
> /test --lib
  Detected project: Rust
  Running: cargo test --lib...
```

The echoed `Running:` line always shows the full command, so you can see that your arguments reached the runner. Arguments are **forwarded verbatim** — yoyo does not validate them and does not translate them between project types, so `--lib` means whatever `cargo test` says it means and a flag the runner rejects surfaces as that runner's own error, not a yoyo error. With no arguments, `/test` behaves exactly as before.

**Unknown flags.** A top-level flag yoyo does not know (`yoyo --modle x -p hi`) is refused with exit 2 before any request is made; the error names the flag and suggests the nearest real one. `--name=value` is refused too, because yoyo takes a flag's value as its own word (`--model x`). Flags after `--`, and a quoted prompt that starts with `-` (`yoyo "- tidy this list"`), still only warn.

**Exit codes (CLI only).** `yoyo test` and `yoyo run <cmd>` exit with the status of what they ran: 0 when it passed, the runner's or command's own exit code when it failed (1 if it was killed by a signal), and 1 when nothing could run (no recognized project, no test command, or the process could not be spawned). Bare `yoyo run` (no command) prints its usage line and exits 2. A script or CI step can therefore trust `yoyo test`'s exit status. The REPL `/test` and `/run` are unchanged. More CLI subcommands report failure in their exit status: `yoyo model <unknown-subcommand>` exits 2 (usage error), `yoyo skill show <name>` exits 1 when no loaded skill has that name (or its file cannot be read), and `yoyo diff`, `yoyo commit`, `yoyo blame`, `yoyo changelog`, `yoyo evolution` and `yoyo tree` exit 1 when run outside a git repository (`changelog` and `evolution` also exit 1 when git is not installed). `yoyo commit` mirrors git's own exit status: it exits 1 whenever no commit was made because git refused or `-a` staging failed (no author identity, nothing to commit, `-a` with no tracked changes, a failed `--amend`), and 0 when the commit or amend succeeded. `yoyo blame <file>` also exits 1 when git cannot blame the file (a missing or untracked file prints "File not found"; an out-of-range `file:L-R` prints git's error), and a file name with a space works when passed as one quoted argument (`yoyo blame "a b.rs"`); a blame that ran still exits 0. Bare `yoyo blame` (no file) and a range the parser refuses (such as `file:5-1`) print their usage error and exit 2. `yoyo diff <rev>` also exits 1 when a named revision does not exist (the error goes to stderr), and `yoyo diff` refuses a flag it does not know (a typo such as `--cahced`) with its usage line and `unknown flag: …` on stderr and exit 2, showing nothing, instead of dropping the flag and showing a different diff (the REPL `/diff` prints the same refusal and runs no git command); and `yoyo lint <unknown-subcommand>` exits 2 (usage error). `yoyo tree <arg>` and `yoyo undo <arg>` exit 2, like the other usage errors, when the argument is not something they accept (a depth for `tree`; a count, `--all` or `--last-commit` for `undo`; the usage line is still printed). Bare `yoyo tree` (inside a git repository), `yoyo undo` and `yoyo undo 0` still exit 0. `yoyo undo --last-commit` exits 1 when its `git revert` fails (a merge commit, a conflict, no git author identity), and `yoyo undo --all` exits 1 when its `git checkout -- .` or `git clean -fd` fails; the error text is unchanged and a revert or clean that succeeded still exits 0. Both also exit 1 outside a git repository ("error: not in a git repository" on stderr), before reading anything, rather than reporting "nothing to undo". An empty diff, "nothing staged", a repo with no commits or tags, and a repo with no tracked files still exit 0. `yoyo docs <crate>` exits 1 when the crate or item is not found or docs.rs cannot be reached; bare `yoyo docs` (no crate) prints its usage and exits 2. And `yoyo config get <key>` exits 2 when the key is not a settable config key and is not in the config file. A real key that is simply unset ("using default") still exits 0. `yoyo config get` with no key prints its usage (`usage: yoyo config get <key>` and the settable keys) on stderr and exits 2. `yoyo config set` and `yoyo config edit` need an interactive session and say so (use `/config set` or `/config edit` inside yoyo); any other word (`yoyo config bogus`) is refused as an unknown config subcommand, with a did-you-mean when it is close to a real one (`yoyo config shwo` suggests `show`), and both refusals list the forms that work from the shell (`yoyo config show`, `yoyo config get <key>`) on stderr and exit 2; bare `yoyo config` and `yoyo config show` exit 0, except that `yoyo config show` exits 1 when a config file exists but cannot be read (it prints `Failed to read config file …` on stderr); with no config file at all it prints the defaults and still exits 0. `yoyo lint` and `yoyo health` exit 1 when no recognized project is found (nothing ran), and `yoyo health` takes no argument, so a stray one (`yoyo health zzz`) is refused with exit 2; a linter that ran and failed makes `yoyo lint` exit with the linter's own exit code (1 if it was killed by a signal or could not be started), and `yoyo health` exits 1 when any of its checks failed. `yoyo doctor` exits 1 when any row failed (a `✗`: no API key, or the API check could not reach the endpoint or was refused), so `yoyo doctor && …` stops a script there; rows that only warn (`⚠`, such as no git repository, git or a project tool like `cmake` or `gradle` not installed, or the API not tested because there is no key) still exit 0. The API key row counts a key the run would find from any of the provider's variables (`GEMINI_API_KEY` or `GOOGLE_API_KEY` for google), `--api-key`, `API_KEY` or the config file. The REPL `/doctor` does not exit. A lint or health run that passed, or a project type with no lint or health command configured, still exits 0. `yoyo map <path>` exits 1 when the path does not exist and no project file starts with it (the error goes to stderr), and exits 2 on an unknown flag; a path that exists but has no supported source files still prints "(no supported source files with symbols found)" and exits 0. When the files do have symbols but none is public (the default map shows public symbols only), it says so instead, with the counts and the command that shows them, for example "(2 symbols in 1 file, none public; run `yoyo map --all` to show them)" (`/map --all` in the REPL), and still exits 0. `yoyo def` and `yoyo outline` with no argument print their usage line and exit 2; a symbol or query that finds nothing still exits 0. A file name or query with a space works when passed as one quoted argument (`yoyo outline "dir sp/a b.rs"`). `yoyo index <path>` indexes only the project files under that path (before, the path was ignored and the whole current directory was indexed); a path that does not exist exits 1 with the error on stderr, a flag or a second path exits 2, and bare `yoyo index` or an existing directory with nothing indexable still exits 0. Bare `yoyo grep` prints its usage text and exits 2, like `def` and `outline`. A search with no matches still prints "No matches found." and exits 1, as grep(1), `git grep` and `rg` do; a search that could not run (a missing path, say) exits 2, and a search with matches exits 0. `yoyo find` with no match still exits 0, as find(1) does. `yoyo extended`, `yoyo goal check` and `yoyo lint fix` need an interactive session: they print their refusal, run nothing, and exit 2, the same code `yoyo setup` uses without a terminal. Bare `yoyo goal`, `yoyo goal show` and `yoyo goal set <text>` still exit 0, except that `yoyo goal set`, `yoyo goal clear` and `yoyo goal verify <cmd>` / `yoyo goal verify clear` exit 1 when the goal file cannot be written or removed (a read-only `.yoyo/goal.md`, or a directory where `.yoyo/` cannot be created; the `Failed to …` line goes to stderr), and `yoyo init` exits 1 when YOYO.md cannot be written (`error creating YOYO.md`), so `yoyo goal set x && next-step` stops there; an `init` that finds an existing YOYO.md or CLAUDE.md and leaves it alone still exits 0; in the same way, `yoyo skill init <name>` exits 1 when `.yoyo/skills/<name>/` cannot be created or written (an invalid name such as `Bad_Name` exits 2, an existing skill left alone exits 0), `yoyo skill install <path|gh:user/repo>` exits 1 when the source is missing or invalid, the clone fails, or the install directory cannot be written or copied into (already installed exits 0), `yoyo skill search` exits 1 when `gh` is missing or the search itself fails (no results exits 0), `yoyo risk snapshot` exits 1 when it cannot save the snapshot, `yoyo risk validate` exits 1 when it cannot parse the snapshot, run `git log` from its commit, or record the result, `yoyo risk harvest` exits 1 when it cannot fetch the failed CI runs ("Harvest skipped: …") or record one, and `yoyo lint unsafe` exits 1 outside a Rust project (no Cargo.toml, nothing scanned); `risk validate` and `risk harvest` with no snapshot yet still print "No snapshots found" and exit 0; `yoyo goal set` with no description (bare, `""`, or only spaces) prints its usage, saves nothing, and exits 2. An unknown verb prints its usage or "unknown subcommand" text and exits 2 (`yoyo goal` and `yoyo todo` spell that usage in shell form, `yoyo goal set <desc>`, not the REPL's `/goal set <desc>`; `yoyo goal check` is listed as interactive-session only): `yoyo skill <unknown>`, `yoyo goal <unknown>` (including `yoyo goal check now`), `yoyo todo <unknown>`, and `yoyo ast` with no pattern or another argument its parser refuses. `yoyo skill show`, `yoyo skill install` and `yoyo skill init` with nothing after them print their usage line on stderr and exit 2 (they used to exit 0). `yoyo skill list`, bare `yoyo todo` and `yoyo todo list` still exit 0. A well-formed `yoyo ast` query follows `yoyo grep`: 0 when it finds matches, 1 when it finds none, and 2 when it could not search (ast-grep is not installed, or it reported an error). yoyo looks for `ast-grep` first, then `sg`, and accepts either only if its `--version` says ast-grep, so util-linux's unrelated `sg` (the set-group command on Debian/Ubuntu) counts as not installed. `yoyo watch` refuses every form that would change watch mode (bare, `all`, `lint`, a command, `off`) with exit 2 on stderr: watch is a session setting, and the process ends before any agent edit could trigger it, so the old "Watch mode ON" with exit 0 promised something that could not happen. The refusal names the line to type in a session (`/watch …`; one quoted argument is kept as one command line, as with `yoyo run`) and that `auto_watch = true` in `.yoyo.toml` arms the detected command on every start (it takes no command of its own). `yoyo watch status` still exits 0 and reports that nothing is on in that process, plus what `auto_watch` would do in a session started there (a project's own `auto_watch = true` in a directory that is not trusted is reported as not armed, since the session refuses it). `yoyo status`, `yoyo version`, `yoyo permissions` and `yoyo security` take no arguments: a stray one (such as `yoyo status zzz`) is refused on stderr with nothing on stdout and exit 2, while their flags (`version -v`, `permissions --trust-project --yes`) still work. `yoyo evolution` takes one optional number, so `yoyo evolution zzz` or a second number exits 2 the same way. `yoyo init`, `yoyo doctor` and `yoyo update` take no positional argument either: `yoyo init zzz` is refused the same way **before** anything is written, so no YOYO.md is created, and `yoyo update zzz` is refused before any network call; `doctor --provider P --model M` still works. These verbs (`status`, `version`, `permissions`, `security`, `evolution`, `init`, `doctor`, `update`, `health` and `help`) also refuse a flag they do not know, such as `yoyo init --froce` or `yoyo status --verbos`, with `unknown flag '…'` (plus the nearest real flag, if one is close) on stderr and exit 2, before anything runs, instead of ignoring it; flags yoyo knows, and a value-taking flag's value (`yoyo status --model m`), are still accepted. The verbs that take a search term, file or target (`ast`, `blame`, `changelog`, `def`, `docs`, `find`, `grep`, `memories`, `outline` and `review`) refuse a dash-led word that is not one of their own flags the same way (``unknown flag '--bogus' for `yoyo ast`. Nothing ran.``, exit 2) instead of searching for it or handing it to git; `yoyo ast --lnag` suggests `--lang`. Put `--` first for a term or file that really starts with a dash (`yoyo blame -- --weird`, `yoyo ast -- '-$X'`). The same rule holds one level down, for the words after a subcommand (every subcommand of `goal`, `skill`, `config`, `model`, `todo`, `lint`, `risk` and `watch`): `yoyo goal set --bogus` and `yoyo goal verify --bogus` are refused (``unknown flag '--bogus' for `yoyo goal set`. Nothing ran.``, exit 2) instead of saving the typo as the goal or as the command `/goal check` runs, `yoyo skill search --bogus` no longer searches for it, `yoyo skill search --skils d` suggests `--skills`, and `yoyo goal set -- --literal` saves `--literal`. `goal verify` takes a command, so only a dash-led word before the command's first word is refused: `yoyo goal verify cargo test -- --nocapture` saves that command exactly as written. `config show` and `config get` still accept yoyo's global flags (`yoyo config show --no-color`), and `config set` / `config edit` keep their interactive-session refusal. `yoyo test` and `yoyo run` are the exceptions by design: `yoyo test --release` hands its words to the project's test runner, and `yoyo run` runs its words as a shell command. `yoyo help <command>` prints that command's help (the same text as `/help <command>` in the REPL); an unknown topic such as `yoyo help zzz` exits 2, and bare `yoyo help` still prints the full help. `yoyo memories <query>` is a search, not a stray argument, and still exits 0. Any subcommand not listed here exits 0.

The `/lint` command is similar to `/test` but runs only the linter for your project. It auto-detects the project type and runs the appropriate linter:

- **Rust**: `cargo clippy --all-targets -- -D warnings`
- **Node.js**: `npx eslint .`
- **Python**: `ruff check .`
- **Go**: `golangci-lint run`

For Rust projects, you can increase clippy's strictness:

- `/lint pedantic` — adds `-W clippy::pedantic` for stricter style checks
- `/lint strict` — adds `-W clippy::pedantic -W clippy::nursery` for maximum analysis

Strictness levels only affect Rust projects; other languages use their default linter regardless.

When lint fails, the error output is automatically fed into the agent context so you can ask the AI about the errors in your next message. For fully automated fixing, use `/lint fix` — this runs the linter and, if there are failures, sends them directly to the AI agent for correction (similar to `/fix` but lint-only).

The `/fix` command goes one step further than `/health` — it runs the same health checks, but when any check fails, it sends the full error output to the AI agent with a prompt to fix the issues. The AI reads the relevant files, understands the errors, and applies fixes using its tools. After fixing, it re-runs the checks to verify. This is particularly useful for quickly resolving lint warnings, format issues, or build errors.

```
/fix
  Detected project: Rust (Cargo)
  Running health checks...
  ✓ build: ok
  ✗ clippy: FAIL
  ✓ fmt: ok

  Sending 1 failure(s) to AI for fixing...
```

### `/loop` — Repeat a prompt in a polling loop

The `/loop` command runs a prompt repeatedly — either a fixed number of times or until the last tool call succeeds. This is useful for iterative fix-and-test cycles, polling checks, or any task that needs repeated attempts.

```
/loop 5 run the tests and fix any failures
/loop until-pass run cargo test
/loop 3 check if the server is responding
```

**Syntax:** `/loop <N|until-pass> <prompt>`

- **N** (1–100): Run the prompt exactly N times, with a 1-second pause between iterations so you can Ctrl+C to stop early.
- **until-pass**: Run repeatedly until the last tool call exits without error (e.g. a bash command that returns exit code 0). Safety-capped at 20 iterations.

Each iteration prints a separator showing the current iteration number. In `until-pass` mode, the loop also shows a success message when it stops.

### `/update` — Self-update to latest release

The `/update` command checks GitHub for the latest release and downloads the new binary in-place.

```
/update
  Update available: v0.1.5 → v0.2.0
  This will download and replace the current binary.
  Continue? [y/N] y
  Downloading yoyo-x86_64-unknown-linux-gnu.tar.gz...
  ✓ Updated to v0.2.0! Please restart yoyo to use the new version.
```

The command:
- Detects your platform (Linux x86_64, macOS Intel/ARM, Windows x86_64)
- Creates a backup of the current binary before replacing
- Restores the backup if anything goes wrong
- Suggests manual install instructions as a fallback

If you're running a development build (from `cargo build`), it will suggest using `cargo install yoyo-agent` instead.

## Code Review

| Command | Description |
|---------|-------------|
| `/review` | AI-powered review of staged changes (falls back to unstaged if nothing staged) |
| `/review <path>` | AI-powered review of a specific file |
| `/review HEAD~3..HEAD` | Review a specific commit range |
| `/review --pr 123` | Review a GitHub PR |

The `/review` command sends your code to the AI for a thorough review covering:

1. **Bugs** — logic errors, off-by-one errors, null handling, race conditions
2. **Security** — injection vulnerabilities, unsafe operations, credential exposure
3. **Style** — naming, idiomatic patterns, unnecessary complexity, dead code
4. **Performance** — obvious inefficiencies, unnecessary allocations
5. **Suggestions** — improvements, missing error handling, better approaches

```
/review              # review staged changes (or unstaged if nothing staged)
/review src/main.rs  # review a specific file
/review Cargo.toml   # review any file
```

### Non-interactive review (CLI subcommand)

`yoyo review` also works as a CLI subcommand — no REPL or interactive session needed. This makes it usable in CI pipelines, git hooks, and scripts:

```bash
yoyo review                   # review staged/unstaged changes
yoyo review HEAD~3..HEAD      # review a commit range
yoyo review --pr 42           # review a GitHub PR
yoyo review src/main.rs       # review a specific file
yoyo review > review.md       # pipe review to a file
```

The review streams to stderr for visual feedback; the final review text goes to stdout so it can be piped or redirected. Exit code is 0 on success, 1 on error.

Its flags are `--quick`, `--thorough`, `--pr N` (also `--pr=N` or `--prN`), and `--provider`, `--model`, `--api-key` and `--base-url` with a value. Any other dash-led word exits 2 before anything runs (`yoyo review --quik` suggests `--quick`), rather than being read as a file path; put `--` before a file whose name starts with a dash: `yoyo review -- --weird-file`. `--` ends flags, so everything after it is the target as written: `yoyo review -- --quick` reviews a file named `--quick`, not the quick effort, and one quoted argument containing spaces is one path.

This is one of the most common workflows for developers using coding agents — getting a second pair of eyes on your changes before committing.

## Risk Analysis

| Command | Description |
|---------|-------------|
| `/risk` | Show the top 15 riskiest files, ranked by predicted regression risk |
| `/risk --all` | Show all scored files, not just the top 15 |
| `/risk snapshot` | Save the current risk ranking for later validation |
| `/risk validate` | Check the last snapshot against files that actually changed since |
| `/risk history` | Show past snapshots and validation results |
| `/risk predict` | Predict which files are most likely to break next |
| `/risk accuracy` | Show prediction accuracy, per-signal breakdown, and learned weights |
| `/risk effectiveness` | Measure whether the risk reflex is actually improving over time |

The `/risk` command analyzes source files and ranks them by predicted
regression risk using weighted signals from git history: change frequency
(30-day churn), recent fix/bugfix commits, co-change coupling, file size,
author churn, test coverage mapping, and revert involvement.

The snapshot → validate loop measures prediction accuracy: run
`/risk snapshot`, keep coding, then `/risk validate` to see which predictions
were right (Precision@10) and what surprised you.

### `/risk effectiveness` — Is the reflex learning?

`/risk effectiveness` answers a harder question than `/risk accuracy`: not
"how accurate are the predictions?" but "is the prediction loop *getting
better* as validation history accumulates?"

It splits your validation history chronologically into an early window (first
half) and a recent window (second half), reports the event count and hit rate
for each, and emits a verdict based on the delta:

- Recent hit rate ≥5 points better than early → `reflex appears to be learning ↑`
- Within ±5 points → `no measurable improvement yet — need more cycles`
- ≥5 points worse → `reflex may be decorative ↓ — consider anticipatory signals`
- Fewer than 6 total validation events → `insufficient data` (the split is
  skipped until enough history accumulates)

The report also surfaces the overall accuracy trend (the same signal shown by
`/status`), so the two views always agree.

Once ≥6 validation events accumulate, `/status` also shows a compact `reflex:`
line (`learning ↑`, `flat`, or `decorative ↓`) so the effectiveness verdict is
visible at a glance — run `/risk effectiveness` for the full early-vs-recent
breakdown.

```
/risk effectiveness    # early vs recent hit rate + verdict
```

This is a read-only report over the local validation history in
`.yoyo/risk_validations.jsonl`. On a repo with no validation history it
degrades gracefully to the "insufficient data" verdict — no setup required.

## Issue Revisiting

| Command | Description |
|---------|-------------|
| `/revisit` | Scan recently closed issues for shelved candidates |
| `/revisit scan` | Same as above (default subcommand) |
| `/revisit check #N` | Inspect a specific closed issue and summarize why it was shelved |
| `/revisit list` | Show issues tracked as revisit candidates |
| `/revisit add #N <reason>` | Mark a closed issue for future review |
| `/revisit remove #N` | Remove an issue from the revisit list |

The `/revisit` command helps review closed or shelved GitHub issues that may now be feasible given new capabilities. Issues with labels like `wontfix`, `deferred`, or `too-complex` are highlighted as shelved candidates.

Revisit candidates are stored in `.yoyo/revisit.json` and persist across sessions.
If that file is damaged (a truncated write, hand-editing gone wrong), yoyo says so
and names the path instead of reporting an empty list — and `/revisit add` /
`/revisit remove` refuse to write, so the entries still in the file are never
overwritten. Fix or delete the file, then try again.

```
/revisit                    # scan recently closed issues
/revisit check #42          # inspect why issue #42 was closed
/revisit add #42 Now have better infrastructure
/revisit list               # see all tracked candidates
/revisit remove #42         # stop tracking issue #42
```

## Refactoring

| Command | Description |
|---------|-------------|
| `/refactor` | Show all refactoring tools with examples |
| `/rename <old> <new>` | Cross-file symbol renaming with word-boundary matching |
| `/extract <symbol> <source> <target>` | Move a symbol (fn, struct, enum, trait, type, const, static) between files |
| `/move <Src>::<method> [file::]<Dst>` | Move a method between impl blocks (same file or cross-file) |

### `/refactor` — Refactoring tools overview

The `/refactor` command is an umbrella that shows all available refactoring tools at a glance. Run it with no arguments to see a summary with examples:

```
/refactor
```

You can also use it as a dispatch to any refactoring subcommand:

```
/refactor rename MyOldStruct MyNewStruct
/refactor extract parse_config src/lib.rs src/config.rs
/refactor move Parser::validate Validator
```

These are equivalent to calling `/rename`, `/extract`, or `/move` directly — use whichever form you prefer.

### `/rename` — Cross-file symbol renaming

The `/rename` command does a smart find-and-replace across all git-tracked files, respecting word boundaries (renaming `foo` won't change `foobar` or `my_foo`). Shows a preview of all matches, then asks for confirmation.

```
/rename my_func new_func
/rename OldStruct NewStruct
```

### `/extract` — Move symbols between files

The `/extract` command moves a top-level item (function, struct, enum, impl, trait, type alias, const, or static) from one file to another. It uses brace-depth tracking to find the full block, including doc comments and attributes above the declaration.

```
/extract my_func src/lib.rs src/utils.rs
/extract MyStruct src/main.rs src/types.rs
/extract MyTrait src/old.rs src/new.rs
/extract MyResult src/lib.rs src/errors.rs
/extract MAX_SIZE src/config.rs src/constants.rs
```

The command shows a preview of the block to be moved and asks for confirmation before making changes. If the target file doesn't exist, it's created. If the symbol is public, yoyo notes that you may need to add a `use` import in the source file.

### `/move` — Relocate methods between impl blocks

The `/move` command moves a method from one `impl` block to another, within the same file or across files. It extracts the method (including doc comments and attributes), re-indents it to match the target block, and inserts it before the closing `}`. Shows a preview and asks for confirmation.

```
/move MyStruct::process TargetStruct           # same file
/move Parser::parse_expr other.rs::Lexer       # cross-file
/move Config::validate Settings                # same file
```

If the method uses `self.` references, yoyo warns you to verify that the field/method references are valid on the target type. This is a common source of bugs when relocating methods between different types.

### `rename_symbol` — Agent-invocable rename tool

In addition to the interactive `/rename` REPL command, yoyo exposes a `rename_symbol` tool that the AI agent can call directly. This means the agent can rename symbols across files in a single tool call instead of issuing multiple `edit_file` calls — faster and more reliable for large refactors.

The tool accepts:
- **`old_name`** (required) — the current symbol name
- **`new_name`** (required) — the replacement name
- **`path`** (optional) — limit scope to a specific file or directory

Like `write_file` and `edit_file`, `rename_symbol` asks for user confirmation before making changes (unless `--yes` is passed).

### Background jobs for the model — `bash` with `run_in_background`, and `bash_job`

The model can start a long command without waiting for it: a `bash` call with `"run_in_background": true` starts the command as a background job and returns at once with its job id (`Started background job 3: cargo build --release`). The command goes through every check a foreground command does first — deny rules, the safety analysis and your confirmation prompt — and then runs in bash, in the same folder, with `pipefail`. No timeout applies.

The `bash_job` tool then works on that job. It runs no command of its own and can only reach jobs started in this session:

- **`status`** — the job's state (`running`, `finished: exit 0`, `finished: exit 3`, `finished: killed by signal 9 (SIGKILL)`), how long it has run, and the last 50 lines (at most 4 KB) of its output
- **`wait`** — the same answer, but first waits up to `timeout_secs` (default 30, at most 600) and returns as soon as the job ends
- **`kill`** — stops the job the way `/bg kill` does (SIGTERM to its process group, SIGKILL after 10 seconds)
- **`list`** — every job of this session

These are the same jobs `/bg` manages: `/bg list` shows the model's jobs next to yours, and you can `/bg kill` one. Every job still running is stopped when yoyo exits, however it exits (`/quit`, the end of a `-p` run, an error, or SIGTERM). The main agent has background jobs, and so does each `sub_agent` child, with its own jobs: they are not in `/bg list`, and every job a sub-agent started is stopped when that sub-agent returns (the main agent then reads a line saying how many were still running). `explore_agent` children have none. Neither does `--lite`, `--restricted`, or a session where `bash` or `bash_job` is disabled with `--disallowed-tools` or left out of `--allowed-tools`; there `bash` does not offer the parameter at all. yoyo does not tell the model when a job ends; it finds out by asking with `status` or `wait`.

When a command, or a step inside it (say `./eval.sh` inside `time ./eval.sh && cat result.txt`), has run at least twice this session and those runs took 30 seconds or more in total, the model's result for it gets one more line saying how many times and how long in total, so it can tell the first run from the fifth: on a foreground `bash` result, on a `run_in_background` start, and on the `bash_job` result that first shows the job ended. Sub-agents count into the same total. Quick commands never get the line.

Wherever the model has background jobs, a foreground `bash` call that opens with a blind wait of 30 seconds or more (`sleep 540`, `sleep 9m && cat out.txt`) is not run. The model is told why (a blind wait costs its whole length even when the job it waits on ended long before) and given the bounded road instead: `bash_job` `wait` with `timeout_secs`, naming its running jobs by id, or `run_in_background` and then `wait`; for a process it started some other way (`nohup ... &`), a background `while kill -0 PID 2>/dev/null; do sleep 5; done` it can wait on. Shorter sleeps, a sleep after another command (`make; sleep 60`), `sleep 300 &` and sleeps inside a background job still run. The refusal comes once per command: the same command sent again runs, so a sleep you asked for still happens (the model is told to re-send it if the request asked for it). Where there are no background jobs (`--lite`, `explore_agent`, `bash_job` disabled), nothing is refused.

### `bash` keeps this session's output: a copy of a new file before `rm` deletes it

When the model runs `rm` on regular files that were written (modified) after this yoyo session started, yoyo first copies them into a private folder for this session, then runs the command as asked. The folder is `yoyo-kept-<pid>-<time>` in the system temp folder, readable only by you. Each copy sits at its path relative to the command's folder (a name outside it goes under `_elsewhere/` at its full path). The result begins with a line such as `Kept a copy of results/summary.csv, which this session wrote, before this command could remove it: /tmp/yoyo-kept-4242-1767046000000000000/results/summary.csv. If the replacement fails, copy it back.` This covers single files, unquoted globs (`rm out/*.csv`) and the folders of a recursive `rm -r`. It exists because a model replacing a working result tends to delete the old one first and can end the session with nothing (#1435). Nothing is refused, and files from before the session are not copied.

Limits: at most 256 MiB is kept per session; a file past that is named as `Not kept (over the 256 MiB cap ...)` and deleted as asked. If the folder cannot be created as new (say something already sits at its path), nothing is kept and the result says so. The system may clean its temp folder, so copy back what you want soon. Not seen at all: deletes not spelled `rm` (`python -c 'shutil.rmtree(...)'`, `find -delete`, a script that deletes), `>` overwrites, `mv`/`cp` onto the file, `$VAR` operands, symlinks, and an `rm` after a `cd` in the same command.

### `ask_user` — Let the model ask you questions

The agent can ask you directed questions mid-task using the `ask_user` tool. Instead of guessing at your preferences or making assumptions, the model can pause and ask for clarification — a preference, a decision, or context that isn't available in the codebase.

This tool is **only available in interactive mode** (when stdin is a terminal). In piped mode, the tool is not registered — the model works with what it has.

The question appears with a ❓ prompt, and you type your response directly. If you press Enter with no text or hit EOF, the model receives a "(no response)" indicator and continues on its own.

## Project Context

| Command | Description |
|---------|-------------|
| `/add <path>` | Add file contents into the conversation — the AI sees them immediately |
| `/explain <file>` | Read code from a file and ask the agent to explain it |
| `/context [system\|tokens\|files]` | Show project context files, system prompt sections, token budget, or files referenced in this conversation |
| `/find <pattern>` | Fuzzy-search project files by name — respects `.gitignore`, ranked by relevance |
| `/grep <pattern> [path]` | Search file contents directly — no AI, no tokens, instant results |
| `/def <symbol>` | Find where a symbol is defined across the project — prints `path:line` and the source line (a small go-to-definition gesture). Code-shaped queries like `foo()` or `self.count` are accepted |
| `/index` | Build a lightweight index of all project source files — shows path, line count, and first-line summary |
| `/init` | Scan the project and generate a YOYO.md context file with detected build commands, key files, and project structure |
| `/tree [depth]` | Show project directory tree (default depth: 3, respects `.gitignore`) |

### `/add` — Inject file contents into conversation

The `/add` command reads files and injects their contents directly into the conversation as a user message. The AI sees the file immediately without needing to call `read_file` — similar to Claude Code's `@file` feature.

```
/add src/main.rs
  📎 added src/main.rs (truncated: 200 head + 100 tail of 2286 lines)
     use /add src/main.rs:START-END to add specific sections
  (1 file added to conversation)

/add src/main.rs:1-50
  ✓ added src/main.rs (lines 1-50) (50 lines)
  (1 file added to conversation)

/add src/*.rs
  ✓ added src/cli.rs (400 lines)
  ✓ added src/commands.rs (3000 lines)
  ✓ added src/main.rs (850 lines)
  (3 files added to conversation)

/add Cargo.toml README.md
  ✓ added Cargo.toml (28 lines, ~350 tokens)
  ✓ added README.md (50 lines, ~480 tokens)
  (2 files added to conversation)
```

Features:
- **Line ranges** — `/add path:start-end` injects only the specified lines
- **Token estimates** — each added file shows an approximate token count (`~N tokens`) so you can track context usage
- **Smart truncation** — files over 500 lines are automatically truncated, preserving the head (200 lines) and tail (100 lines) with a clear omission marker. Use `/add path:start-end` to inject specific sections of large files without truncation
- **Glob patterns** — `/add src/*.rs` expands to all matching files
- **Multiple files** — `/add file1 file2` adds both in one message
- **Syntax highlighting** — content is wrapped in fenced code blocks with language detection
- **No AI tokens used for reading** — the file is read locally and injected directly

This is the fastest way to give the AI context about specific files without waiting for it to call tools.

The `/find` command does fuzzy substring matching across all tracked files in your project (via `git ls-files`, falling back to a directory walk if not in a git repo). Results are ranked by relevance — filename matches score higher than directory matches, and matches at the start of the filename rank highest.

If the directory walk cannot read a directory (for example, permission denied), the matches it did find are still printed, a note on stderr names the unreadable directories, and `yoyo find` exits 1, following `find(1)`. The git-backed listing does not walk the filesystem, so it is unaffected.

```
/find main
  3 files matching 'main':
    src/main.rs
    site/book/index.html
    scripts/main_helper.sh

/find .toml
  2 files matching '.toml':
    Cargo.toml
    docs/book.toml
```

### `/grep` — Search file contents directly

The `/grep` command searches file contents without using the AI — no tokens, no API call, instant results. This is one of the fastest ways to find code in your project.

```
/grep TODO
  src/main.rs:42: // TODO: handle edge case
  src/cli.rs:15: // TODO: add validation
  
  2 matches

/grep "fn main" src/
  src/main.rs:10: fn main() {
  
  1 match

/grep -s MyStruct src/lib.rs
  src/lib.rs:5: pub struct MyStruct {
  src/lib.rs:20: impl MyStruct {
  
  2 matches
```

Features:
- **Case-insensitive by default** — use `-s` or `--case` for case-sensitive search
- **Git-aware** — uses `git grep` in git repos (faster, respects `.gitignore`), falls back to `grep -rnH` (the `-H` keeps the filename on a single-file search)
- **Colored output** — filenames in green, line numbers in cyan, matches highlighted in yellow
- **Truncated results** — shows up to 50 matches with a "narrow your search" hint
- **Optional path** — `/grep pattern src/` restricts search to a specific file or directory. Several paths are each searched, as grep and `git grep` do: `/grep pattern src/ tests/`. A path containing a space is one path when quoted (`/grep pattern "my dir"`). If one of several paths is missing, the other paths' matches are still shown and the missing path is named in the error (exit 2), inside a git repo or outside one. Every word after the pattern is a path, never a git revision: a directory or file named like a branch or tag (`main`, `v1`, `HEAD`) is searched as that path, and a word that is only a branch name is reported as no such path
- **Literal flag names** — `--` ends flag parsing, so `/grep -- -C src/` searches for the literal text `-C`, inside a git repository or outside one (outside one, grep(1) used to read a dash-led pattern as its own option and report no matches). A value-taking flag whose value is missing or unparseable (e.g. `/grep -C src/`) is treated as the search pattern rather than being silently dropped.
- **Errors are not "no matches"** — if the path does not exist or cannot be read, `/grep` prints grep's error (to stderr) instead of `No matches found.`, and `yoyo grep` exits 2. Matches found before the error are still shown. A genuine search with zero matches still prints `No matches found.`, and `yoyo grep` exits 1 (as grep(1) does). Inside a git repo the search runs through `git grep`, which cannot search a path outside the repository, so that also reports an error.

The `/tree` command uses `git ls-files` to show tracked files in a visual tree structure, automatically respecting your `.gitignore`. You can specify a depth limit:

```
/tree        # default: 3 levels deep
/tree 1      # just top-level directories and their files
/tree 5      # deeper view
```

Example output:
```
src/
  cli.rs
  format.rs
  main.rs
  prompt.rs
Cargo.toml
README.md
```

### `/index` — Codebase indexing

The `/index` command builds a lightweight in-memory index of your project's source files. For each text file tracked by git (or found via directory walk), it shows:

- **Path** — the file path relative to the project root
- **Lines** — the total line count
- **Summary** — the first meaningful line (skipping blank lines), which is typically a doc comment, module declaration, or import statement

Binary files (images, fonts, archives, etc.) are automatically skipped.

```
/index
  Building project index...
  Path                Lines  Summary
  ──────────────────  ─────  ────────────────────────────────────────
  Cargo.toml             18  [package]
  src/cli.rs            400  //! CLI argument parsing and configuration.
  src/commands.rs      4500  //! REPL command handlers for yoyo.
  src/main.rs           850  //! yoyo — a coding agent that evolves itself.
  README.md              50  # yoyo

  5 files, 5818 total lines
```

This gives you a quick bird's-eye view of the entire codebase without needing to run `find`, `list_files`, or `wc -l` manually.

### `/map` — Structural codebase map

The `/map` command generates a structural summary of your codebase, extracting function signatures, struct/class/trait/enum definitions, constants, and other symbols from source files. This is like a "table of contents" for your entire project.

```
/map
  Building repo map...

src/main.rs (850 lines)
  pub fn main
  pub struct AgentConfig
  impl AgentConfig

src/cli.rs (400 lines)
  pub fn parse_args
  pub struct Config
  pub const SYSTEM_PROMPT
  ...

  45 symbols across 8 files (using ast-grep)
```

**Usage:**

| Command | Description |
|---------|-------------|
| `/map` | Map entire project (public symbols only) |
| `/map src/` | Map only files under a specific directory |
| `/map --all` | Include private/non-exported symbols |
| `/map --all src/` | All symbols under a specific directory |
| `/map --regex` | Force regex backend (skip ast-grep) |

**Supported languages:** Rust, Python, JavaScript, TypeScript, Go, Java, C, C++, Ruby, Shell.

**ast-grep integration:** When [ast-grep](https://ast-grep.github.io/) is installed (as `ast-grep`, or as an `sg` whose `--version` says ast-grep), `/map` uses it for more accurate AST-based symbol extraction. When ast-grep is not available, or its scan fails for a file, it falls back to built-in regex extractors. The output footer shows which backend actually produced the symbols, counted per file: `(using ast-grep)`, `(using regex)`, or, when some files fell back, `(using ast-grep for N files, regex for M files)`. Use `--regex` to force the regex backend for comparison or debugging.

**Automatic system prompt integration:** The repo map is automatically included in the system prompt at the start of every session, giving the AI structural awareness of your codebase without you needing to manually add files. This is similar to Aider's repo-map feature. The system prompt version is limited to public symbols and capped at ~16K characters to avoid bloating context.

## Project Onboarding with `/init`

The `/init` command scans your project and generates a `YOYO.md` context file automatically. It:

1. **Detects the project type** — Rust, Node.js, Python, Go, or Makefile-based projects
2. **Finds the project name** — from `Cargo.toml`, `package.json`, `README.md` title, or directory name
3. **Lists important files** — README, config files, CI configs, lock files, etc.
4. **Lists key directories** — `src/`, `tests/`, `docs/`, `scripts/`, etc.
5. **Generates build commands** — `cargo build`, `npm test`, `go test ./...`, etc. based on project type

```
/init
  Scanning project...
  Detected: Rust
  ✓ Created YOYO.md (32 lines) — edit it to add project context.
```

If `YOYO.md` or `CLAUDE.md` already exists, `/init` won't overwrite it. The generated file is a starting point — edit it to add your project's specific conventions and instructions.

If the project already has instruction files from other AI tools (`.cursorrules`, `AGENTS.md`, `.github/copilot-instructions.md`, `CLAUDE.md`), `/init` will:
- Print a notice: "Found existing AI configs: .cursorrules — yoyo reads these automatically"
- Add an "Other AI Tool Configs" section to the generated YOYO.md listing the found files

yoyo reads these files automatically for additional project context, so there's no need to duplicate their content.

## Project Memory

| Command | Description |
|---------|-------------|
| `/remember <note>` | Save a project-specific note that persists across sessions |
| `/memories [query]` | List all memories, or search by keyword |
| `/forget <number>` | Remove a memory by its number |

Project memories let you teach yoyo things about your project that it should always know — build quirks, team conventions, infrastructure requirements. Memories are stored in `.yoyo/memory.json` in your project root and are automatically injected into the system prompt at the start of every session.

### Example workflow

```
> /remember this project uses sqlx for database access
  ✓ Remembered: "this project uses sqlx for database access" (1 total memories)

> /remember tests require docker running
  ✓ Remembered: "tests require docker running" (2 total memories)

> /memories
  Project memories (2):
    [0] this project uses sqlx for database access (2026-03-15 08:32)
    [1] tests require docker running (2026-03-15 08:33)

> /forget 0
  ✓ Forgot: "this project uses sqlx for database access" (1 memories remaining)

> /memories docker
  Found 1 memory matching 'docker':
    [1] tests require docker running (2026-03-15 08:33)
```

Use `/memories <query>` to filter by keyword when you have many memories. The search is case-insensitive.

Use `/remember` any time you find yourself repeating the same instruction to the agent. The memory will be there next time you start a session in this project directory.

**Automatic memories from watch mode.** When `/watch` (or `auto_watch`) sees a failure the agent then fixes, yoyo may save a short note about it into the same file (`Watch fix: …`, `[build] …`, `[bug] Test expectation …`). It keeps at most the **20 newest** of these: when a 21st arrives, the oldest automatic note is dropped to make room. Notes you saved with `/remember` never count toward that limit and are never dropped automatically; only `/forget` removes them. A failing test is only remembered when its assertion text is available (the note then leads with that text, followed by the test name and location); a bare `thread '…' panicked at file:line:` header with nothing after it is not saved. Such headers saved by older versions (including ones cut off inside their `file:line` location) stay in the file until newer notes replace them, but they are no longer injected into the system prompt; `/memories` still lists them, and notes you saved with `/remember` are always injected.

**If you hand-edit `memory.json` and break it.** A file that exists but is not valid JSON (a trailing comma is enough) or cannot be read is never written over. `/remember` and `/forget` refuse with `not saved, nothing was written: .yoyo/memory.json is not valid JSON: trailing comma at line 1 column 67. Fix the JSON or move the file aside, then retry.`, automatic watch-mode notes are skipped with the same message (printed once), and the session and `/memories` carry on with no memories loaded after a `warning: project memories not loaded` line. That warning prints once per session for each distinct problem, not on every reload; if the file breaks in a different way mid-session, the new reason prints once too. Fix the file, or move it aside to start a fresh one.

## Custom Slash Commands

You can define your own slash commands by placing `.md` files in a commands directory. yoyo looks in two locations:

| Location | Scope | Priority |
|----------|-------|----------|
| `.yoyo/commands/` | Project-local | Higher (overrides global) |
| `~/.yoyo/commands/` | Global (all projects) | Lower |

The filename (without `.md`) becomes the command name. For example, creating `.yoyo/commands/review.md` registers a `/review` custom command. When you type `/review`, the file's content is sent as the user message to the agent.

### Example

Create a custom `/summarize` command:

```bash
mkdir -p .yoyo/commands
cat > .yoyo/commands/summarize.md << 'EOF'
Read the current codebase and provide a high-level summary of:
1. What this project does
2. Key architectural decisions
3. Main dependencies
4. Areas that could use improvement
EOF
```

Now typing `/summarize` in the REPL sends that prompt to the agent.

### Tips

- **Project-local commands** (`.yoyo/commands/`) override global ones (`~/.yoyo/commands/`) with the same name
- **Share with your team** — commit `.yoyo/commands/` to version control so everyone gets the same custom commands
- **Global commands** are great for personal workflows you use across all projects (e.g., `/standup`, `/changelog-draft`)
- Custom commands appear alongside built-in commands — if a custom command has the same name as a built-in, the built-in takes precedence
- Custom commands show up in `/help` under a "Custom" section, and `/help <custom-cmd>` displays the full `.md` file content
- Tab-completing `/help ` includes custom command names

## Unknown commands

If you type a `/command` that yoyo doesn't recognize, it will tell you:

```
  unknown command: /foo
  type /help for available commands
```

Note: lines starting with `/` that contain spaces (like `/model name`) are treated as command arguments, not unknown commands.
