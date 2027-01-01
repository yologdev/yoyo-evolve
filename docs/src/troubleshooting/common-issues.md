# Common Issues

## Quick fix: Safe mode

If something is broken and you can't start yoyo normally (e.g., an MCP server crashes, a skill
causes errors, or a config setting is wrong), start yoyo in safe mode:

```bash
yoyo --safe-mode
```

This disables all customizations — MCP servers, skills, custom commands, permissions, and
auto-context — giving you a clean baseline session with only builtin tools. You'll see:

```
⚠ Safe mode: MCP servers, skills, custom commands, and config disabled
```

Project-authored text is kept out of the system prompt too: instruction files
(`CLAUDE.md`, `YOYO.md`, `.yoyo/instructions.md`), `.yoyo/memory.json`, and the
project goal file `.yoyo/goal.md`. If a goal file exists, yoyo says so on stderr
rather than dropping it silently:

```
⚠ goal file .yoyo/goal.md not loaded into the prompt — --safe-mode skips project-authored text (/goal show still reads it)
```

Use safe mode to:
- **Isolate problems**: determine whether an issue is caused by your config or yoyo itself
- **Recover from broken MCP servers**: if a server crashes on startup, safe mode skips it
- **Debug skill issues**: if a skill causes unexpected behavior, safe mode runs without skills
- **Work around config errors**: if `.yoyo.toml` has a typo or bad permission rule, safe mode ignores it

Once you've identified the problem, fix the offending config/skill/server and restart normally.

## "error: config file is not valid TOML"

Every config file yoyo loads (`.yoyo.toml`, `~/.yoyo.toml`, the user config) is first read by a real TOML parser. If it is not valid TOML, yoyo stops with this error and **exit code 2**, before any API call. The message names `file:line:column`, gives the parser's reason, and shows the line with a caret under the problem:

```
error: .yoyo.toml:1:9: config file is not valid TOML: string values must be quoted, expected literal string
  |
1 | model = m1
  |         ^^
```

Common causes: a string value without quotes (`model = m1` must be `model = "m1"`), a quote that never closes, a `[section` header with no `]`, or the same key written twice (`model = "a"` then `model = "b"`; earlier versions silently used the last one). git, cargo and Python's `tomllib` refuse the same files.

Every command that reads the config refuses the same way: starting a session (the REPL, `yoyo -p`, piped input, `yoyo review`) and the inspection commands (`yoyo config show`, `yoyo config get`, `yoyo doctor`, `yoyo model`, `yoyo permissions`, `yoyo version -v`); `yoyo config show` exits 1 rather than 2. Values read from a file that is not TOML would be guesses, so none of them shows or uses them.

To get going: fix the named line in your editor, or move the file aside (`mv .yoyo.toml .yoyo.toml.bak`); yoyo then uses the next config file it finds, or its defaults.

## "error: no CA certificates could be loaded"

```
error: no CA certificates could be loaded, so yoyo cannot open any HTTPS connection (including to the model provider).
  SSL_CERT_FILE is "/etc/corp/ca.pem", which is empty.
Point SSL_CERT_FILE at a PEM CA bundle, or unset it.
```

**Cause:** on Linux, when `SSL_CERT_FILE` or `SSL_CERT_DIR` is set, yoyo's HTTPS client trusts *only* the certificates in those paths, not the system store. If they load none (the file is missing, empty, a directory, or holds no PEM `-----BEGIN CERTIFICATE-----` block; the directory is missing, empty, or holds no PEM files), every connection would fail, even to an `http://` local model. Corporate-proxy setups often set these variables. Before this check, yoyo crashed mid-turn with a `panicked at ... No CA certificates were loaded` line and `(reply cut off ...)`. Since yoagent 0.27.1 that crash is gone (a check this one misses gets the library's `cannot build the HTTP client` error instead), but this check stays: it refuses at startup rather than after your first REPL turn, and names which variable and path is wrong.

yoyo now refuses with this message and **exit code 1** before any agent is built (REPL, `yoyo -p`, piped input, `yoyo review`). It asks the same certificate loader the HTTPS client uses, so it only refuses when *nothing* loads: a bad `SSL_CERT_FILE` next to a working `SSL_CERT_DIR` (or the reverse) is left alone, because it works. Other commands (`yoyo doctor`, `yoyo grep`, ...) are not affected.

**Fix:** point the named variable at a real PEM CA bundle (often `/etc/ssl/certs/ca-certificates.crt`, or the bundle your IT team gave you) or a directory of PEM certificates, or `unset SSL_CERT_FILE SSL_CERT_DIR` to use the system store. On macOS and Windows yoyo's HTTPS client does not read these variables, so the check does not run there.

## "note: no CA certificates found on this system; using yoyo's built-in Mozilla roots"

**Cause:** on Linux, neither `SSL_CERT_FILE` nor `SSL_CERT_DIR` is set and the system has no CA store at all (a slim container image without the `ca-certificates` package). Before, yoyo stopped at its first model call with `cannot build the HTTP client (... No CA certificates were loaded from the system)`. Now yoyo's own HTTPS connections (the model provider, OpenAPI tool servers, price downloads, the local-server window probe) trust Mozilla's root certificates, which ship inside the yoyo binary (the `webpki-root-certs` crate). yoyo prints this one line on stderr and carries on. Nothing is written to disk and no environment variable is set. Nothing is printed when the system store loads.

**Things to know:**
- The fallback is only taken when you configured nothing. If you set `SSL_CERT_FILE` or `SSL_CERT_DIR` (even to an empty `SSL_CERT_FILE=`) and it loads no certificates, yoyo still refuses with the error above: it will not swap its own roots in behind a setting you chose. (`SSL_CERT_DIR=` empty counts as unset, as it does for the certificate loader.)
- To use your own roots instead (a corporate CA, for example), install the system's CA bundle or set `SSL_CERT_FILE` to a PEM bundle; then the fallback is never used.
- The roots stay inside yoyo. Programs yoyo starts (the bash tool, hooks, MCP servers run as commands, `/run`, `/bg`) keep the host's own trust, which on such a host is none, so their HTTPS fails with their own error, as it would without yoyo. That includes the features yoyo runs through `curl`: the update check, the `web_search` tool, `/web` and `/docs`. To give them roots, install `ca-certificates` or point `SSL_CERT_FILE` at a bundle.
- If the built-in roots cannot be loaded (not expected; it would be a bug), yoyo exits 1 with the error above and the reason.

## "No API key found"

```
error: No API key found.
Set OPENAI_API_KEY env var, use --api-key <key>, or add api_key to .yoyo.toml.
```

The variable it names is the provider's own (`ANTHROPIC_API_KEY` for the default `anthropic` provider, `OPENAI_API_KEY` above for `--provider openai`).

**Fix:** set that variable, for example:
```bash
export ANTHROPIC_API_KEY=sk-ant-api03-...
```

yoyo checks the provider's own variable first, then the generic `API_KEY`, then `api_key` in a config file. One must be set and non-empty. `ANTHROPIC_API_KEY` counts only for `--provider anthropic`: having it set does not satisfy `--provider openai` (or any other provider), because yoyo no longer sends your Anthropic key to other vendors (#1170).

## "No input on stdin"

```
No input on stdin.
```

This happens when you pipe empty input to yoyo:
```bash
echo "" | yoyo
```

**Fix:** Make sure your piped input contains actual content.

## "is not a regular file (FIFO)"

```
pipe.txt is not a regular file (FIFO): reading it could block forever or never end; read_file only reads regular files
```

The `read_file` tool only reads regular files (symlinks to regular files are fine). It refuses FIFOs (named pipes), character and block devices (such as `/dev/null` or a tty) and sockets, because reading one can block forever or never end, which used to hang a `-p` run until it was killed. This applies with or without `--allow-dir`/`--deny-dir`. Directories and missing paths get the tool's own error, as before.

The same check covers two other readers. At startup, a project instruction file (`YOYO.md`, `CLAUDE.md`, `.yoyo/instructions.md`, `AGENTS.md`, `.cursorrules`, `.github/copilot-instructions.md`) that is not a regular file is skipped with a `project instruction file … not loaded` warning, so the session still starts. `/add` refuses one with `could not read …: … is not a regular file (FIFO)`. The goal files are covered too: a non-regular `.yoyo/goal.md` is skipped with a `goal file … not loaded into the prompt` warning, `.yoyo/goal_verify.md` with `verify command … not loaded`, and a non-regular `.yoyo/memory.json` with `project memories not loaded`; each run continues as if the file were absent. A non-regular `.yoyo.toml` is skipped with `warning: config file skipped - .yoyo.toml is not a regular file (FIFO)`, and yoyo goes on to load `~/.yoyo.toml` (or the XDG config) instead; `/cd` into a directory holding one reports that its `.yoyo.toml` could not be read. `yoyo config get` prints the same `config file skipped` warning and reports the key as unset; `yoyo config show` prints `Failed to read config file .yoyo.toml: … is not a regular file (FIFO)` on stderr and exits 1; and `/config set` (or saving an "always allow" choice) refuses with an error naming the file instead of reading from or writing into the pipe.

**Fix:** If you meant to read what flows through a pipe or device, capture it to a regular file first (for example `cat pipe.txt > out.txt` in another shell) and read that.

## Model errors

```
  error: [API error message]
```

This appears when the Anthropic API returns an error. To check a setup before you prompt,
run `yoyo doctor` (or `/doctor`): its **API** row sends one minimal request and says whether
the key was rejected, the model or endpoint was not found, or the host can't be reached.
Google's and xAI's bad-key `400`s show there as `rejected the API key (HTTP 400)`, read with
the same check a run uses for its auth hint. Common causes:

- **Invalid API key** — check your key is correct and active
  (Google reports a bad key as `400` with `API_KEY_INVALID` / "API key not valid" rather
  than 401; yoyo treats that as an auth failure too and names the variable to set, e.g.
  `GEMINI_API_KEY` / `GOOGLE_API_KEY`; xAI's bad-key reply is also a `400`,
  "Incorrect API key provided", and gets the same hint naming `XAI_API_KEY`)
- **Rate limiting** — you're sending too many requests; wait and retry
- **Model unavailable** — the model you specified doesn't exist or you don't have access
- **A model id from another vendor's family** — `--provider` and `--model` resolve
  independently, so `--model claude-opus-5` with `provider = "deepseek"` sends an Anthropic
  id to `https://api.deepseek.com/v1`, and the 401 from the wrong endpoint is the only clue
  you get. yoyo warns once at startup when it sees this, naming the model, the resolved
  provider, and the endpoint requests will actually go to. Fix it by passing
  `--provider anthropic`, or pass `--base-url` if the endpoint is deliberate — a proxy or
  gateway serving another vendor's ids is a supported setup and stays silent.

**Automatic retry:** yoyo automatically retries transient errors (rate limits, server errors, network issues) with exponential backoff — up to 6 attempts, waiting roughly 1s, 2s, 4s, 8s and 17s between them (measured Day 247). You'll see a dim message like `⚡ retrying (attempt 2/6, waiting 1s)...` when this happens. Network errors are also retried a few times inside each attempt by the agent library underneath, before yoyo sees them. Auth errors (401, 403) and invalid requests (400) are shown immediately without retrying.

**Local server not running:** if the endpoint is on this machine (`localhost`, `127.x.x.x`, `[::1]`) and the connection is *refused*, nothing is listening on that port, and backing off won't start it. yoyo stops after the library's own few quick retries (about 7s, enough for a server that is just starting) and says so:

```
  error: connection refused at http://localhost:11434/v1/chat/completions: nothing is listening there. Is the server running? (for Ollama: `ollama serve`)
```

Start your local server (Ollama, LM Studio, llama.cpp…) or fix `--base-url`, then run again. A refused connection to a *remote* host still takes the normal retry path, because there (a deploy, a load balancer) waiting can work.

**Placeholder host name:** if `--base-url` points at a name reserved by RFC 6761 (anything ending in `.invalid`, `.test`, `.example` or `.localhost`), the name can never resolve, so yoyo stops after the library's quick retries with `could not resolve <host>: it is a reserved name (RFC 6761)...` and asks you to check `--base-url`. Other DNS failures keep the normal retries, since a resolver outage can pass.

**Tool error auto-recovery:** When a tool execution fails during a natural-language prompt, yoyo automatically retries the prompt with error context appended (up to 2 times). This lets the agent self-correct — for example, retrying a failed file read with a corrected path. You'll see `⚡ auto-retrying after tool error...` when this kicks in.

**Rate limits with a known reset time:** when a provider's error names *when* the limit
resets (e.g. `retry after Some(14454000)ms`, or an HTTP `retry-after:` header), yoyo reads
it instead of guessing. A short reset is waited out. A long one — more than ~2 minutes, or
more than the session has left — stops **on purpose**, with a message naming when the limit
reopens, rather than burning the remaining attempts on ≤90s sleeps against the same refusal.

If you'd rather leave the terminal open and wait the limit out, pass `--wait-for-reset`:

```bash
yoyo --wait-for-reset
```

That raises the ceiling to 6 hours (still capped by your session budget, if one is set), and
prints a line telling you how long it's about to wait. It is **off by default** — a process
that can silently sleep for hours is not a safe default — and it only makes the *running*
process wait; it does not resume or reschedule anything.

Use `/retry` to manually re-send the last prompt after a non-transient error is resolved.

## Context window full

```
    ⚠ Context is getting full. Consider /clear or /compact.
```

Your conversation is approaching the 200,000-token context limit.

**Fix:** Use `/compact` to compress the conversation, or `/clear` to start fresh.

yoyo auto-compacts at 80% capacity, but you can compact earlier if you prefer.

**Auto-recovery from overflow:** If the API returns a context overflow error (e.g., "prompt is too long"), yoyo automatically compacts the conversation and retries the prompt once. You'll see:
```
  ⚡ context overflow detected — auto-compacting and retrying...
```
This handles the case where the context grows past the limit mid-conversation without you noticing. If the retry also fails, yoyo suggests using `/compact` manually.

## "warning: Failed to load skills"

```
warning: Failed to load skills: [error]
```

The `--skills` directory couldn't be read. yoyo continues without skills.

**Fix:** Check that the path exists and contains valid skill files.

## "unknown command: /foo"

```
  unknown command: /foo
  type /help for available commands
```

You typed a command yoyo doesn't recognize. If it's a typo, yoyo will suggest the closest match:

```
  unknown command: /hlep
  did you mean /help?
  type /help for available commands
```

**Fix:** Check the suggestion, or type `/help` to see all available commands.

## "not in a git repository"

```
  error: not in a git repository
```

You used `/diff` or `/undo` outside a git repo.

**Fix:** Navigate to a directory that's inside a git repository before starting yoyo.

## Ctrl+C behavior

- **First Ctrl+C** — cancels the current response; you can type a new prompt
- **Second Ctrl+C** (or Ctrl+D) — exits yoyo

If a tool execution is hanging, Ctrl+C will abort it.

On Linux and macOS, stdio MCP servers run in their own process group, so the first Ctrl+C (cancel this response) does not reach them and their tools stay available afterwards. When yoyo exits (`/quit`, end of input, the end of a `-p` or piped run, an error exit, or SIGTERM/SIGHUP/SIGQUIT), it closes every connected server by killing its process group, so a server that ignores a closed stdin is stopped too. Exit waits at most 2 seconds for this; a server still busy with a call that never returned is left running past that. A crash (a panic) or a SIGKILL of yoyo itself skips the close, and then a server that ignores a closed stdin can keep running after yoyo is gone.

## Background jobs started by the bash tool

When a bash command finishes, yoyo keeps reading its output for up to 2 more seconds, then stops. Anything the command started in the background (`server &`, `(sleep 30 &)`) keeps running, and yoyo does not wait for it. Before this fix, a background job still writing to the tool's output kept `yoyo -p` from exiting until the job ended.

If such a job writes to that output after those 2 seconds, the write fails and the job will usually die of `SIGPIPE`. So to keep a server running, send its output somewhere else: `npm run dev >dev.log 2>&1 &`.

## "note: bash is not installed (not on PATH); this ran under /bin/sh"

**Cause:** the machine has no `bash` (slim images such as `python:3.12-alpine` or `alpine` ship only busybox `sh`). Before, every bash tool call failed with `Failed to spawn: No such file or directory (os error 2)` and a hint to check the command, which pointed at your command rather than at the missing shell.

Now, when `bash` cannot be found, the bash tool runs the command under `sh -c` (the first `sh` on `PATH`, else `/bin/sh`) and every result starts with this note, so the model knows bash-only syntax (`[[ ]]`, arrays, `<(...)`, brace expansion) will not work. `pipefail` is kept when that `sh` accepts it (busybox and dash 0.5.12+ do) and dropped when it does not. Permission and safety checks are the same as under bash. When bash is installed nothing changes.

If there is no `sh` either, the tool returns `Cannot run shell commands: neither bash nor sh was found on PATH (PATH=...)` and is not retried; `read_file`, `write_file` and `edit_file` still work.

**Fix:** to get bash semantics, install bash (`apk add bash` on Alpine). Background jobs (`run_in_background`), hooks, `/run` and `/bg` do not fall back yet (#1457).

## Session file errors

```
  error saving: [error]
  error reading yoyo-session.json: [error]
  error parsing: [error]
```

Session save/load failed. Common causes:

- **Disk full** — free space and try again
- **Permission denied** — check file permissions
- **Corrupt file** — delete the session file and start fresh
