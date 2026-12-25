# Interactive Mode (REPL)

Interactive mode is the default when you run yoyo in a terminal. It gives you a read-eval-print loop where you can have a multi-turn conversation with the agent.

## Starting

```bash
yoyo
# or
cargo run
```

### A quieter start (`--compact-start`)

`yoyo --compact-start` replaces the start-up banner with one line, `yoyo v<version> — a coding agent growing up in public`. It leaves out the project line, the `/help` hint, the provider/model/base_url/cwd block, the update and resume hints, the web-search key hint and the auto-watch suggestion. Important notices still print: project-authored instructions being loaded, an untrusted project's ignored settings, failed MCP or tool connections, a missing API key or unknown model, the auto-loaded-skills line, and an armed auto-watch. `/status` shows the model and working directory. `/context` lists the loaded context files and `/config show` names the loaded config file, so the `context: …` and `config: …` lines are left out too. The `🔒 Disabled tools: …` line is left out as well: `/status` names the same tools on its `disabled:` line.

To start this way every time, set `compact_start = true` in your user config (`~/.config/yoyo/config.toml`, or `yoyo config set compact_start true`). A project's `.yoyo.toml` can set it too, but only once you trust that project: from an untrusted project the key is ignored and named in the "ignored" notice, because a repo you just cloned should not decide what you are shown when you open yoyo in it. When the key comes from your user config, or from a project trusted by `--trust-project` or the trust store, the `config: …` line is left out as well; a project you trust at the start-up prompt is trusted only after that line has printed, so it still shows.

## The prompt

The prompt shows your current git branch (if you're in a git repo):

```
main 🐙 › _
```

If you're not in a git repo, you get a plain prompt:

```
🐙 › _
```

## Line editing & history

yoyo uses [rustyline](https://crates.io/crates/rustyline) for a full readline experience:

- **Arrow keys**: Navigate within the current line (← →) and through command history (↑ ↓)
- **Inline hints**: As you type a slash command, a dimmed suggestion appears after the cursor showing the completion and a short description — e.g. typing `/he` shows `lp — Show help for commands`. Press Tab or → to accept.
- **Tab completion**: Type `/` and press Tab to see available slash commands with descriptions — each command is shown alongside a short summary of what it does. Partial matches work too — `/he<Tab>` suggests `/help` and `/health`. After typing a command + space, argument-aware completions kick in:
  - `/model <Tab>` — suggests known model names (Claude, GPT, Gemini, etc.)
  - `/provider <Tab>` — suggests known provider names (anthropic, openai, google, etc.)
  - `/think <Tab>` — suggests thinking levels (off, minimal, low, medium, high, xhigh, max)
  - `/git <Tab>` — suggests git subcommands (status, log, add, diff, branch, stash)
  - `/pr <Tab>` — suggests PR subcommands (list, view, diff, comment, create, checkout)
  - `/save <Tab>` and `/load <Tab>` — suggest `.json` session files in the current directory
  - File paths also complete — type `src/ma<Tab>` to get `src/main.rs`, or `Cargo<Tab>` to get `Cargo.toml`. Directories complete with a trailing `/` for easy continued navigation.
- **History recall**: Previous inputs are saved across sessions
- **Keyboard shortcuts**: Ctrl-A (start of line), Ctrl-E (end of line), Ctrl-K (kill to end), Ctrl-W (delete word back)
- **History file**: Stored at `$XDG_DATA_HOME/yoyo/history` (defaults to `~/.local/share/yoyo/history`)

## How it works

1. You type a message
2. yoyo sends it to the LLM along with conversation history
3. The LLM may call tools (read files, run commands, etc.)
4. Tool results are streamed back — you see each tool as it executes
5. The final text response is printed
6. Token usage and cost are shown after each turn

In a terminal, paragraphs, list items, headings and quotes are wrapped at word
boundaries to the terminal's width, re-read at the start of each line (so a
resize applies from the next line on). Set `COLUMNS` to override the width. A
wrapped quote repeats its `│` bar on every line, and a tab counts to the next
multiple of 8 columns. Code blocks and tables keep their own line breaks (a
table row is left alone on purpose: breaking a cell would push the rest of the
row out of its columns), a single word longer than the line (a URL or path) is
printed whole, and piped output and `--screen-reader` are never wrapped.

### Auto-continue

If the model stops mid-work (e.g., it says "Next, I'll fix the tests..." but stops), yoyo automatically sends a follow-up prompt to continue. You'll see:

```
  ⚡ auto-continuing (1/3 — response appears incomplete)...
```

This happens up to 3 times per user turn. Auto-continue won't fire if:
- The model encountered an error
- The session budget is exhausted
- The response doesn't show clear signs of being incomplete

### Turn-end marker

When a turn actually did work (it changed at least one file), yoyo prints one
dim line to stderr saying *why it believes it stopped*. It's a stated belief,
not ground truth — but a stated one can be argued with:

```
  ✓ done — nothing queued
  ⏸ stopped with no summary — type "continue" if this looks unfinished
  ⏸ auto-continue budget spent (3/3) — type "continue" to resume
```

- **done** — nothing pending, no error, and the turn closed with a real summary.
- **stopped** — the turn hit an error, still has queued follow-up work, or went
  quiet right after tool activity without wrapping up. Send `continue` if the
  work looks unfinished.
- **budget spent** — auto-continue used all its attempts while work was still
  queued.

The marker is *only informational* — it never changes what yoyo does. It's
suppressed for plain conversational replies (no file changes), silent under
`--quiet`, and prints glyph-free wording under `--screen-reader`.

#### Seeing the raw stop state (`--verbose`)

The marker is a *verdict*, and a verdict you can't audit is worth less than the
signals behind it. Run with `--verbose` (or `-v`) and yoyo prints the raw inputs
its classifier consumed, immediately above the verdict:

```
  turn state: queue=0 tools=yes error=no continues=0/5 final_text=412ch -> done
```

Facts only — no glyphs, no advice, plain ASCII (so it reads identically under
`--screen-reader`). Unlike the marker itself, this line prints on **every** turn
that ends, including turns the verdict stays silent about, so you can judge the
stop state yourself instead of trusting the classifier.

### Acting on silence (`--continue-on-silence`)

The marker *tells* you a turn went quiet after doing work. This flag makes yoyo
*act* on it:

```bash
yoyo --continue-on-silence
```

With the flag on, auto-continue also fires when **all** of these hold:

- the turn **used tools** (it did work),
- the final text is **empty or near-empty** (under 20 characters, trimmed),
- the follow-up queue is **empty**, and
- the turn ended **without an error**.

A turn that used no tools and returned nothing is *not* continued — that's a
model declining to speak, not work left on the table.

**Why it's off by default.** yoyo can't distinguish "stopped mid-work" from
"finished quietly" — some providers legitimately end a tool-using turn with no
closing prose. Turning this on for everyone would make those providers loop.
The worst case is bounded, not infinite: the existing auto-continue budget (5
per prompt, `max_auto_continues` in config, a whole number from 0 to 20; a
value outside that, like `"abc"` or `500`, prints a startup warning and falls
back to 5 or caps at 20) still applies, so a quiet-finishing
provider costs you up to 5 extra turns of wasted tokens per prompt — annoying,
not runaway. If your provider chats normally at the end of a turn, you'll never
notice the flag; if it goes silent mid-task, this is the knob.

With the flag off, behaviour is exactly what it was before the flag existed
(pinned by a default-off invariance test in `src/repl.rs`).

**A checkpoint stop is never auto-continued.** Under `--context-strategy
checkpoint`, the turn that hits the 70% stop is left stopped (in the REPL and in
piped mode with `--continue-on-silence`), and the REPL prints
`auto-continue skipped: the checkpoint stop asked for a restart, not more turns`.

## Shell passthrough

Prefix a line with `!` to run a shell command directly — no API call, no tokens, no confirmation prompt:

```
🐙 › !git status
🐙 › !ls -la src/
```

Output streams live to your terminal (via `sh -c` on Unix, `cmd /C` on Windows), and the exit code is shown only when non-zero. A bare `!` prints a usage hint.

### `!?` — ask about the last command's output

`!` commands never enter the conversation, but sometimes you *want* yoyo to look at what just happened. Type `!?` to feed the last `!` command — its command line, exit code, and output tail (last ~200 lines / 8KB, captured as a tee while it streamed) — into the conversation:

```
🐙 › !cargo test
   ... (output streams live) ...
   exit 101
   command failed (exit 101) — type !? to ask yoyo about the output
🐙 › !? why did the second test fail
```

- Bare `!?` uses a default question: after a failure, "explain what went wrong and how to fix it"; after a success, "summarize this output".
- `!? <question>` asks your own question about the output.
- Works after successful commands too (the failure hint just doesn't appear).
- If no `!` command has run yet, `!?` prints a one-liner and does nothing.
- The capture is non-consuming — you can ask `!?` follow-ups about the same output more than once.

This is fully opt-in: nothing enters the conversation (and no tokens are spent) unless you type `!?`.

## Tool output

When yoyo uses tools, you'll see status indicators:

```
  ▶ $ cargo test ✓ (2.1s)
  ▶ read src/main.rs ✓ (42ms)
  ▶ edit src/lib.rs ✓ (15ms)
  ▶ $ cargo test ✗ (1.8s)
```

- `✓` means the tool succeeded
- `✗` means the tool returned an error
- The duration shows how long the tool took

## Token usage

After each response, you'll see a compact token summary:

```
  ↳ 3.2s · 1523→842 tokens · $0.0234
```

Use `--verbose` (or `-v`) for the full breakdown including session totals and cache info.

This shows:
- Wall-clock time for the response
- Input→output tokens for this turn
- Estimated cost for this turn

## Contextual tips

After some turns yoyo prints one dim tip on stderr (for example, suggesting `/watch` or `/compact`). Turn these off with `--no-hints` or `hints = false` in `.yoyo.toml`. This does not affect the inline completion hints you see while typing a slash command.

## Interrupting

Press **Ctrl+C** to cancel the current response. The agent will stop, the text it had already streamed stays in the conversation, and you can type a new prompt. To exit, press Ctrl+C twice at the prompt (the first press only shows `(press Ctrl+C again to exit)`), or use Ctrl+D or `/quit`.

## Completion notifications

When a prompt takes more than a few seconds, yoyo rings the terminal bell so you notice the finish even if you switched windows (disable with `no_bell = true` or `--no-bell`).

The bell, the desktop notification and `notify_command` fire **once per turn**, when yoyo is back at the prompt — not once per automatic retry or auto-continue inside that turn — and only for inputs that ran the model, so a slow slash command like `/config edit` never rings. `yoyo -p` and piped runs notify once per run, the same way.

They also fire when yoyo stops mid-turn to wait on you, for an `ask_user` question or a permission prompt (a bash command, a file write, or a read outside the directory yoyo was launched in), with the message "yoyo is waiting: …". The same switches and thresholds apply, measured from when you submitted the turn, so a prompt that appears within a few seconds while you're still watching doesn't ring. Nothing fires unless stdin and stderr are both terminals. `notify_command` sees `YOYO_EVENT=waiting_for_user` instead of `prompt_completed`. A turn that waits and then finishes notifies twice, once for each event.

For an actionable desktop alert, set the opt-in `notify_command` config key — a shell command yoyo runs (fire-and-forget) whenever a long prompt finishes, at the same threshold as the bell:

```toml
# .yoyo.toml — Linux
notify_command = "notify-send 'yoyo' 'done'"

# macOS
notify_command = "osascript -e 'display notification \"done\" with title \"yoyo\"'"
```

Or set it from inside the REPL:

```
/config set notify_command notify-send 'yoyo' 'done'
```

Details:

- **Opt-in and inert by default** — when the key is absent (or empty), nothing is spawned and no tools are probed.
- Runs via `sh -c` on Unix and `cmd /C` on Windows, fully detached: yoyo never waits on it and its output is discarded, so it can never block the REPL.
- The command receives two environment variables so one script can serve multiple purposes: `YOYO_EVENT=prompt_completed` (or `waiting_for_user` when yoyo stops on a question or permission prompt, including the outside-launch-directory prompt) and `YOYO_ELAPSED_SECS=<seconds>` (seconds since the turn started).
- If the command fails to spawn, yoyo stays silent by default (one-line warning with `--verbose`).
- Setting it to an empty string clears it: `/config set notify_command ""`.

### Notifications through the terminal (`notify_osc`)

By default the desktop notification is sent by spawning `notify-send` (Linux) or `osascript` (macOS). With the opt-in key

```toml
notify_osc = true
```

yoyo instead writes the notification to the terminal as an **OSC 9** escape sequence (`ESC ] 9 ; message ESC \`), and the terminal shows it. This reaches your own machine over SSH, where a spawned `notify-send` would fire on the remote host. It covers every place yoyo notifies: the end of a long turn and each wait for you (`ask_user`, permission prompts, a read outside the launch directory). It replaces the spawned notifier rather than adding to it, so one event shows one notification. The bell and `notify_command` are unchanged.

- Terminals known to render OSC 9: iTerm2, kitty, WezTerm, Ghostty and foot.
- **Off by default**, because a terminal that does not know OSC 9 may print the sequence as visible junk, and yoyo cannot tell which terminal it is in. Turn it on when you know yours handles it.
- Same switches and thresholds as the desktop notification: `--no-notify` / `YOYO_NO_NOTIFY` turn it off too, it fires after 10 seconds, and only when stdin and stderr are both terminals. It also needs stdout to be a terminal that is not carrying a `yoyo -p` / `--output-format json` reply; when any of these is not so, yoyo uses the spawned notifier instead, as if `notify_osc` were off. The sequence is written to stderr, never stdout, so a piped reply never carries it.
- The message is cleaned first: control characters are removed, whitespace collapses, it is cut to 200 bytes, and a message that starts with `<digits>;` gets a `yoyo: ` prefix so ConEmu and Windows Terminal do not read it as a progress command (`OSC 9;4`).
- **tmux and screen:** yoyo does not wrap the sequence for passthrough, so inside tmux it does not reach the outer terminal (that needs tmux's `allow-passthrough` plus DCS wrapping, which yoyo does not do).
- There is no command-line flag; set it in the config file or with `/config set notify_osc true`, which also takes effect in the running session from the next notification on (`/config set notify_osc false` or `off` turns it off the same way). A project's `.yoyo.toml` sets it only after you trust the folder; a value you type with `/config set` applies to the running session either way, since you typed it.

## Inline @file mentions

You can reference files directly in your prompts using `@path` syntax. The file content is automatically read and injected into the conversation — no need for a separate `/add` command.

```
> explain @src/main.rs
  ✓ added src/main.rs (250 lines)
  (1 file inlined from @mentions)

> refactor @src/cli.rs:50-100
  ✓ added src/cli.rs (lines 50-100) (51 lines)
  (1 file inlined from @mentions)

> compare @Cargo.toml and @README.md
  ✓ added Cargo.toml (35 lines)
  ✓ added README.md (120 lines)
  (2 files inlined from @mentions)
```

**How it works:**
- `@path` — injects the entire file
- `@path:start-end` — injects a specific line range
- If the path doesn't exist, the `@mention` is left as-is (it might be a username)
- Email-like patterns (`user@example.com`) are not treated as file mentions
- Images work too: `@screenshot.png` inlines the image into the conversation. Images over 3.75 MB are refused before reading (the same cap applies to `/add` and `--image`, and to the agent's own `read_file`)
