# Piped Mode

When stdin is not a terminal (i.e., input is piped), yoyo reads all of stdin as a single prompt, processes it, and exits. This works like single-prompt mode but takes input from a pipe instead of a flag.

## Usage

```bash
echo "explain this code" | yoyo
cat prompt.txt | yoyo
git diff | yoyo
```

## When to use it

Piped mode is useful for:

- **Passing file contents** as part of the prompt
- **Chaining with other commands** in a pipeline
- **Feeding structured input** from scripts

## Examples

**Review a git diff:**
```bash
git diff HEAD~1 | yoyo --system "Review this diff for bugs."
```

**Analyze a file:**
```bash
cat src/main.rs | yoyo --system "Find all potential panics in this Rust code."
```

**Process command output:**
```bash
cargo test 2>&1 | yoyo --system "Explain these test failures and suggest fixes."
```

## Detection

yoyo detects piped mode automatically by checking if stdin is a terminal. If it is not, piped mode activates. If stdin is a terminal, interactive REPL mode starts instead.

## Tool approval

stdin is the prompt in a piped run, so there is no one to answer a `[y/N]` prompt. A bash command
the safety check would ask about in the REPL (such as `chmod -R 777` or a risky `rm -rf`) is
**refused** without `-y`/`--yes`, exactly as in a `-p` run: the refusal goes back to the model as
the tool's result and the run carries on without that command. Pass `--yes` to let such commands run
without asking (until Day 296, #1233, piped runs ran them without `--yes`). Every other tool call,
file writes included, is approved without asking, with or without `--yes`. What still applies is your deny list (`--deny`, or `[permissions] deny` in
`.yoyo.toml`), the built-in refusals no approval can override (such as `rm -rf /`), and
`--allow-dir`/`--deny-dir` on the file tools. Before piping a prompt into yoyo on a repository
you don't trust, set a deny list or run it in a sandbox. See
[Permissions & Safety](../configuration/permissions.md).

If piped input is empty, yoyo exits with an error: `No input on stdin.`

## Structured output (`--output-format`)

Piped and single-prompt modes accept `--output-format <fmt>`:

- `text` (default) — just the response text.
- `json` — a single JSON object with the final result.

In `json` mode and with `--print`, the streamed answer text is not echoed to
stdout: the final payload is written there exactly once, so `| jq` parses it.
Under `--print` and `--output-format json`, progress output (tool `▶` lines, ✓/✗ results, diffs, turn boundaries) goes to stderr, and stdout carries only the answer.

**When a turn dies mid-stream** (the provider errors after text has started arriving, and every retry dies the same way), `--print` still writes the text the last attempt produced to stdout, and yoyo exits **non-zero** with the error on stderr. So stdout carries what was produced and the exit code carries that it failed — check the exit code before trusting the answer as complete. `--output-format json` is not covered by this guarantee: what its envelope carries on a mid-stream failure is not pinned by a test.

**When a `--output-format json` run is interrupted** (Ctrl+C, SIGTERM from `timeout`, SIGHUP, SIGQUIT), yoyo still prints its one envelope on stdout, with `"is_error": true` and the text produced so far in `response`, writes `(interrupted)` to stderr (after a signal from outside, followed by the same `yoyo: stopped by ...` line as plain `-p`), and exits 130, 143, 129 or 131. So `timeout 60 yoyo --output-format json -p ... | jq` always has an object to parse, and `is_error` says the answer is not complete. SIGKILL still ends the process at once with nothing printed. **A `--output-format stream-json` run** under the same signals stops the turn and keeps streaming until the event a normal run ends on: the last NDJSON line is yoagent's `agentEnd`, whose final assistant message has `"stopReason": "aborted"` and carries the text produced so far: yoyo fills that message (and its `messageEnd`) with what the earlier `messageUpdate` deltas streamed, so a script that reads only `agentEnd` still gets the partial reply. An aborted message that already has text, and every normal end, are passed through unchanged. (yoagent itself leaves the aborted message empty; upstream ask #1237.) Every line on stdout is whole JSON, stderr says `(interrupted)` (for SIGTERM, SIGHUP or SIGQUIT followed by a line naming the signal and any tool it cut short, e.g. `yoyo: stopped by SIGTERM during a bash tool call`; Ctrl+C adds no such line), and the exit code is 130, 143, 129 or 131. **If the signal lands while a tool is running** (say `bash` is in a long `sleep`), the tool is cancelled and the stream still ends on `agentEnd`, but its shape differs: the final assistant message says `"stopReason": "toolUse"` (it is the message that asked for the tool), the matching `toolResult` reads `Cancelled` with `"isError": true`, and the last message is a user message `[Agent stopped: cancelled]`. So do not test only the assistant's `stopReason`: the exit code (130, 143, 129 or 131) is the one signal that holds on both shapes. If the run does not wind down within about 2 seconds (no route that does this has been found: a stub provider and a running `bash` tool both close in well under a second), yoyo stops waiting and exits with the same code, and that stream may then lack the `agentEnd` line (tracked in #1238).

Without `--print` (plain `-p`, or piped stdin), text streams to stdout. When stdout is **not a terminal**, each assistant message is written once it has finished, not token by token: yoyo holds every attempt until it succeeds, so when the provider library retries a rate limit or a dropped connection mid-answer, the failed attempt's text never reaches the pipe and the retried answer is printed once, exit 0. Ctrl+C (SIGINT), SIGTERM (what `timeout` sends), SIGHUP (a dropped ssh session or closed terminal) and SIGQUIT (Ctrl+\ from the terminal) all write the text produced so far, then exit 130, 143, 129 and 131 respectively. SIGQUIT does not dump core in any `-p` or piped run. Every such run, `--print` and a terminal stdout included, catches these three signals: a running tool call is cancelled and stderr names the signal and the tool after `(interrupted)`, e.g. `yoyo: stopped by SIGTERM during a bash tool call` (before Day 302, `--print` and a terminal stdout died by the signal with nothing said). A panic inside yoyo while text is held writes that text before the usual panic exit (101); a build with `panic = "abort"` does not. SIGKILL still ends the process at once, and the held text is lost. If the agent's own task dies mid-run (the event stream closes before the run's end event), the text produced so far is written once and yoyo exits **1** (`--output-format json` reports `is_error: true`). When a panic happened during that turn, stderr says `(the agent crashed before finishing the turn: a panic, printed above. ...)`: that is a bug in yoyo or its agent library, worth reporting, not a limit you hit. Otherwise it says `(reply cut off: the agent stopped before finishing the turn)`. This holds on a terminal too. A terminal is unchanged (live tokens). If a turn's last attempt also fails after producing text, that text is written once and yoyo's own retry follows the rule below. A turn that dies **after** it has started printing is **not retried**: bytes already written to a pipe cannot be taken back, so a retry would print the partial answer a second time and the reader could not tell the copies apart. yoyo exits non-zero with the error on stderr, plus a line saying the retry was skipped. Rerun the command. A turn that dies before printing anything (the usual overloaded-at-start case) is still retried, and a terminal still retries as before.

**Opt-in: `retry_after_partial = true`** in `.yoyo.toml` (default `false`). With it on, yoyo's own retry loop retries such a turn anyway, so one transient error (e.g. `Overloaded`) after streamed text no longer kills the run. The cost: the partial text already in the pipe stays there, so stdout carries it, a blank-line separator, then the retried answer (`PARTIAL…` `\n\n` `answer`). If every attempt fails, yoyo still stops at the usual retry cap and exits non-zero, with one partial per attempt on stdout. Turn it on when you'd rather have a log with a duplicate fragment than lose the turn. It is off by default because a consumer parsing stdout can't tell the copies apart. `--print` and `--output-format json` aren't affected, since they hold stdout back and already retry safely. Retries performed inside the provider library (rate limits and overloads (HTTP 429, 503, 529), a gateway's HTTP 502 or 504 before the answer starts, and dropped connections mid-answer; each retried up to 3 times, about 1, 2 and 4 s apart (or as a Retry-After header says), without restarting the turn) don't need the opt-in when stdout is a pipe: their failed attempts are never printed. They are capped separately, so with the opt-in on and every attempt failing, the run can take several times as many requests before it gives up (measured: 24 requests, about 70s, with one partial per yoyo attempt on stdout, 6 in all).

**When a reply is cut off at the output-token limit** (the model hit `max_tokens`), the text it produced is written to stdout as usual and stderr gets one line: `warning: reply stopped at the output limit (max_tokens = N); raise --max-tokens or max_tokens in .yoyo.toml`. The exit code follows who set the limit: if **you** set `max_tokens` (`--max-tokens` or `.yoyo.toml`), yoyo exits **0**, so a run that sets a low limit on purpose doesn't fail every time; if the limit was a default you never chose (a model preset or the request default, named in the note as "the model's default max_tokens"; for a model with no preset the note instead names the number and whether it was the 4,096 guess or sized from your `--context-window`, see [Models](../configuration/models.md)), yoyo exits **1**, because a script reading only stdout would otherwise take the cut answer as complete. A reply the model **refused** also exits **1** (stderr says `refused this request`). The same line appears in the REPL. `--output-format json`/`stream-json` don't print it.

**When the model refuses** (the provider's safety system ends the turn), stderr says it `refused this request`. The refused turn stays in the conversation as the text `[the model refused this request]`, without its reasoning (thinking) blocks, so the next request in the same session (auto-continue, a later prompt, a saved session) is not rejected by Anthropic for a cache marker on a thinking block (#1206).
- `stream-json` — newline-delimited JSON (NDJSON): one yoagent `AgentEvent`
  per line, emitted in real time as the agent works.

The `stream-json` stream is the raw yoagent `AgentEvent` serialization —
internally tagged on a `"type"` field, `camelCase` keys, full fidelity (no
lossy translation), with one exception: tool progress updates carry a tail
(below). The first line is always `{"type":"agentStart"}` and the
last yoagent event is `{"type":"agentEnd", ...}` (see below for the one line
that can follow it). Tool activity appears as
`toolExecutionStart` / `toolExecutionEnd`, and assistant text arrives as
`messageStart` / `messageUpdate` / `messageEnd`. Turn boundaries are
`turnStart` / `turnEnd`.

While a tool runs, `toolExecutionUpdate` lines report its progress. The
`bash` tool's progress is its output *so far*, so an update whose text is
over 8 KB carries only the **last 8 KB** (cut on a character boundary) and
says so in `partialResult.details`: `"tailOnly": true` and
`"omittedBytes": N`, the bytes dropped from the front. Updates are live
progress, not the record: the result the model saw is in the call's
`toolExecutionEnd`, which is never cut this way. (Before this, every update
repeated the whole output so far, and one noisy command wrote 417 MB.)

In both `json` and `stream-json`, characters that are invisible or reorder
text on a terminal (Unicode format characters such as the bidi override
U+202E and zero-width spaces, plus DEL, the C1 controls and U+2028/U+2029)
are written as lowercase `\uXXXX` escapes. Any JSON parser reads them back as
the identical character; only a raw-byte search for them sees a difference.

```bash
echo "list the files" | yoyo --output-format stream-json
```

```jsonl
{"type":"agentStart"}
{"type":"turnStart", ...}
{"type":"messageStart", ...}
{"type":"toolExecutionStart","toolCallId":"...","toolName":"bash","args":{...}}
{"type":"toolExecutionEnd","toolCallId":"...", ...}
{"type":"messageEnd", ...}
{"type":"agentEnd", ...}
```

**Continued runs: one `sessionRestored` line.** When `--continue` or
`--continue-strict` actually restored a saved session, the line right after
the first `agentStart` reports how many messages were restored:

```jsonl
{"type":"agentStart"}
{"type":"sessionRestored","messages":4}
```

It appears once per process. It is **absent** when no session was restored:
with no `--continue` flag, or with a lenient `--continue` whose restore failed.
A failed restore never shows up as `messages: 0`. `--continue-strict` exits 1
in that case instead. A run without `--continue` streams exactly what it did
before this line existed.

**Degraded runs: one `externalServers` line.** If an MCP server or OpenAPI
spec you configured failed to connect this session, one extra line follows
the last yoagent event (so it comes after `agentEnd`, and the first line is
still `agentStart`):

```jsonl
{"type":"externalServers","mcp_connected":1,"mcp_failed":["npx some-server"],"openapi_connected":0,"openapi_failed":[]}
```

Its fields are exactly the `external_servers` object that `--output-format json`
puts in its envelope, plus `"type"`: `*_connected` counts servers that did
connect, and `*_failed` lists the server command (MCP) or spec path/URL
(OpenAPI) of each one that did not. The line is **absent** when every
configured server connected, or when none are configured, so a healthy run's
stream is unchanged. The run itself is not marked as an error — a script that
cares must look for this line.

**Rate-limit waits: yoagent's `providerRetry` line.** When the provider
answers 429 (or 503/529) before the reply starts, the wait is made within
`YOYO_RATE_LIMIT_WINDOW_SECS` (default 300 s) by yoagent's rate-limit window,
which yoyo sets on the agent and every sub-agent (since Day 304, #1377). Each
wait is yoagent's own `providerRetry` line:

```jsonl
{"type":"providerRetry","attempt":1,"maxAttempts":2,"error":"Rate limited, retry after 2000ms","delayMs":2000}
```

Under the window there is no fixed total of attempts, so `maxAttempts` is
`attempt + 1` and can grow within one turn; read it as "at least one more",
not as a count. A wait without a `Retry-After` reads `"error":"Rate limited"`.
A human-readable line naming the variable goes to stderr. *(Until Day 304
yoyo wrote this event itself, with `maxAttempts` `0` and its own wording in
`error`; that marker is gone.)*

The exact set of fields on each event is defined by yoagent — see its
[messages & events reference](https://github.com/yologdev/yoagent/blob/main/docs/concepts/messages-events.md)
for the authoritative contract.

## Quiet mode

When both stdin and stdout are piped (fully scripted usage), yoyo automatically enables quiet mode, suppressing informational `config:` and `context:` loading messages on stderr. You can also enable this explicitly with `--quiet` or `-q`:

```bash
echo "fix the test" | yoyo -q > result.md  # explicit quiet
echo "fix the test" | yoyo > result.md     # auto-quiet (both pipes detected)
```

The `YOYO_QUIET=1` environment variable also enables quiet mode.

Quiet hides chrome, not reports of dropped settings: when an untrusted project asks for something yoyo refuses (its `.yoyo/skills/`, hooks, MCP servers, `notify_command`, `auto_watch`, `auto_edit`, `auto_commit`, `permissions.allow`, or any key it may not set), the refusal is always printed to stderr, under `--quiet`, `-p` and auto-quiet alike. stdout stays clean.

## Slash commands aren't dispatched in piped mode

Slash commands (`/doctor`, `/status`, `/help`, etc.) belong to the interactive REPL — they depend on REPL state that piped mode doesn't have. If you pipe a slash command into yoyo, it won't run it; it would only get sent to the model as a literal string and waste a turn of tokens.

Instead, yoyo detects this case, prints a one-line warning to stderr, and exits with status code `2`. Use one of these alternatives:

```bash
yoyo doctor                       # run the subcommand directly
yoyo --prompt "/doctor"           # send the literal text to the agent
yoyo                              # interactive REPL
```


## A final check before "done"

Piped runs get the same one-time final check as `-p` runs: after a run that
wrote, edited or ran something, the model is sent back once to re-check the
request requirement by requirement. See
[Single-Prompt Mode](single-prompt.md#a-final-check-before-done) for when it is
skipped; `YOYO_NO_FINAL_CHECK=1` turns it off. A check that changed nothing
(no edit, no command that writes) keeps stdout to the first answer: its text goes
to stderr after `final check: `, and under `--output-format json` into a
`final_check` key. A check that changed something prints its answer after the
first one with a blank line between; under `--output-format json`, `response`
holds only the last answer and earlier ones are in `earlier_responses` (read
both with `jq -r '.earlier_responses[]?, .response'`). See
[where the second answer goes](single-prompt.md#where-the-second-answer-goes).

An independent review is available too, **off by default**: `--review`,
`review = true` in `.yoyo.toml` (not read from an untrusted project's file) or
`YOYO_REVIEW=1` turns it on (`YOYO_NO_REVIEW=1` forces it off and wins over all three). After the final check, a
fresh read-only sub-agent that is given only the request and where the result is
(the working directory and the paths written), never the model's notes, commands
or answer, checks the result itself and, on `VERDICT: FAIL`, sends its findings
back to the model once. It is a second agent run, measured at about the task's own
cost or more on a one-file task, bounded by 40 turns and a time bound (5 minutes,
or half of what `--time-budget` has left; skipped at 25% or less left). Its spend
is in `sub_agents` under `--output-format json`, including when its
time bound cuts it short. See
[Single-Prompt Mode](single-prompt.md#an-independent-review-before-done-opt-in).

## Saving the session

Add `--save-session <path>` to write the run's session to `<path>` when it ends (even after a failed turn), in the format `/save` writes: `echo "fix the test" | yoyo --save-session run.json`. A missing parent directory or unwritable path exits non-zero with `error: --save-session: could not write <path>: <reason>`.

If `<path>` already exists, it is replaced only when it is a saved yoyo session (re-running the same command, or resuming one, should still work). Any other file, including an empty one, is refused before any request is sent: exit 2, the file left as it was, and `error: --save-session: <path>: it exists and is not a yoyo session file (...), so it was not replaced`. The same check runs again when the session is written.

`--output <file>` (`-o`) writes the final response text to `<file>` and replaces an existing file. This is deliberate: every comparable `-o` (`curl -o`, `sort -o`, `gcc -o`, shell `>`) replaces, and the file is the run's own output, rewritten on each re-run. stderr says `replaced <file>` when the file existed and `wrote response to <file>` when it didn't, so a replacement is never silent. A run that fails (no complete answer, exit 1: an API error, a turn that died, a refusal, a cut at an output limit you didn't set) leaves `<file>` untouched and does not create it, and stderr says `<file> was not written: the run failed, ...`; that is how `curl -o` behaves, so a re-run that fails keeps your last good answer. An interrupted run (Ctrl+C, SIGTERM, SIGHUP, SIGQUIT: exit 130, 143, 129, 131) is not a complete answer either, so it leaves `<file>` untouched too and stderr says `<file> was not written: the run was interrupted, ...`; the text produced so far goes to stdout only (under `--output-format json`, in the envelope's `response`, with `is_error: true`). (`/spawn -o` inside the REPL refuses instead, because there nobody is re-running a script.) These rules apply to every `--output-format`, `stream-json` included: its stdout stays the unchanged NDJSON event stream, the final answer goes to `<file>`, and the `replaced` / `was not written` lines go to stderr only. Under `stream-json` the same holds for Ctrl+C, SIGTERM, SIGHUP and SIGQUIT: `<file>` is kept and the `was not written` line is printed.
