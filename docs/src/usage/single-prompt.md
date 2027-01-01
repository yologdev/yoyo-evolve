# Single-Prompt Mode

Run a single prompt without entering the REPL. yoyo will process the prompt, print the response, and exit.

## Usage

The simplest way is a bare positional prompt — just put your prompt in quotes:

```bash
yoyo "explain this codebase"
yoyo "find all TODO comments"
```

You can also use `--prompt` or `-p` explicitly:

```bash
yoyo --prompt "explain this codebase"
yoyo -p "find all TODO comments"
```

Both forms are equivalent. The bare prompt form is shorter and matches how most CLI tools work.
`-p` takes exactly one word, so quote a prompt with spaces: `yoyo -p hi there` is refused
(exit 2, nothing sent) and names `there`, instead of silently sending only `hi`. Quote it
(`yoyo -p "hi there"`) or put the rest after `--` (`yoyo -p hi -- there`).

## Tool approval

A single-prompt run approves tool calls without asking: there is no one to answer a `[y/N]`
prompt, so bash commands and file writes the model asks for run. This holds for `-p`, `--prompt`,
a bare `yoyo "..."` and `--print`. The one difference `-y`/`--yes` makes: a bash command the
safety check would have asked about in the REPL (`rm -rf /home`, `git push --force`,
`chmod -R 777`, ...) is **refused** without `--yes` and runs with it. The refusal names the
warning and tells the model, and you, to rerun with `--yes`. See
[the per-mode table](../troubleshooting/safety.md#warned-commands-when-nobody-can-answer). What still applies
is your deny list (`--deny`, or `[permissions] deny` in `.yoyo.toml`), the built-in refusals no
approval can override (such as `rm -rf /`), and `--allow-dir`/`--deny-dir` on the file tools.
Before running it on a repository you don't trust, set a deny list or run it in a sandbox. See
[Permissions & Safety](../configuration/permissions.md).

`--` ends option parsing; everything after it is prompt text, sent verbatim even when it starts
with a dash: `yoyo -- --explain this` and `yoyo -p -- --explain this` both send `--explain this`,
and `yoyo -p hi -- --x` sends `hi --x`. Unknown flags *before* `--` are still refused.
No flag after `--` is applied either, including the ones read at startup: `yoyo -- --no-color hi`
sends `--no-color hi` and leaves colour, bell, notifications, `--quiet` and `--print` as they were.
The same holds for the word right after a flag that takes a value: `yoyo -p --help` sends
`--help` (with a warning that the value looks like a flag) instead of printing the help page.
On/off flags are not applied from that slot either: `yoyo -p --print-system-prompt` sends the
text, and `yoyo --system --yes hi` uses `--yes` as the system prompt without turning on
auto-approve. Flags that take a value are still read from it (`yoyo --system --model x` picks
model `x`); that is tracked in #1114.

## The prompt is hidden from the process list (Linux)

On Linux, once yoyo has read its arguments it overwrites the prompt in its own command line
with `[hidden]***…` (same length), so `ps`, `pgrep -f` and `pkill -f` no longer see it. Without
this, `yoyo -p "fix server.py and restart it"` could be killed by the model's own
`pkill -f server.py`, which matches every process whose command line holds that word, yoyo's
included (#1420). The `-p`/`--prompt` value, bare prompt words, words after `--`, and the values
of `--system` and `--append-system-prompt` are hidden; flags and other values stay readable.
On macOS and other systems the command line is left as it is; there, piping the prompt on stdin
(`echo "..." | yoyo`) keeps it off the command line. A model that kills processes by the name
`yoyo`, or by a word in another argument, can still stop it.

## When to use it

Single-prompt mode is useful for:

- **Quick questions** — get an answer without starting a session
- **Scripting** — run yoyo as part of a larger workflow
- **CI/CD pipelines** — automate code review or analysis

## Example

```bash
$ yoyo "count the lines of Rust code in this project"
  ▶ $ find . -name '*.rs' | xargs wc -l ✓ (0.1s)

There are 1,475 lines of Rust code across 1 file (src/main.rs).
```

## Capturing the output in a script

Plain `-p` writes the response to stdout as the model streams it. Leading blank lines
(the model's own, plus yoyo's framing newline) are dropped, so stdout starts with the
first real line of the answer, with its indentation kept. Trailing blank lines are
dropped too: the answer ends with exactly one newline, so `yoyo -p "Reply with exactly: PONG"`
prints `PONG\n` (blank lines *inside* the answer are kept). Tool progress may also
appear on stdout, because `-p` is the interactive-looking path.

If you are capturing the answer (`$(...)`, a pipe, a file), use `--print`: its stdout
carries only the answer text, with no spinners, tool output or color, and with leading
blank lines dropped. For structured output use `--output-format json` instead.

```bash
answer=$(yoyo --print -p "Reply with exactly: PONG")
yoyo -p "summarize this repo" --output-format json | jq -r .response
```

`response` is the run's final answer. If the run gave an earlier one too (see
[the final check](#a-final-check-before-done)), it is in `earlier_responses`. A final
check that changed nothing is not an answer: its text is in `final_check` instead.

If the run is interrupted with Ctrl+C (SIGINT), yoyo exits with code **130**, writes
`(interrupted)` to stderr, and leaves whatever text was already streamed on stdout
unchanged. A script can tell a cut-off answer from a complete one, which exits 0.
With `--output-format json`, an interrupted run (SIGINT, SIGTERM, SIGHUP or SIGQUIT)
still prints the envelope, with `"is_error": true` and the partial reply in `response`.
With `--output-format stream-json`, the same signals end the event stream on yoagent's
`agentEnd` (last assistant message `"stopReason": "aborted"`) and print `(interrupted)` on stderr.

SIGTERM (what `timeout` and a bare `pkill` send), SIGHUP and SIGQUIT are caught in every `-p`
run, `--print` and a terminal stdout included: the turn stops, any running tool call is
cancelled, stderr says `(interrupted)` and then one line naming the signal and the tool,
e.g. `yoyo: stopped by SIGTERM during a bash tool call`, and yoyo exits **143** (129 for
SIGHUP, 131 for SIGQUIT). Nothing is added to stdout. In a `-p` run SIGQUIT therefore does
not dump core. SIGKILL cannot be caught: it still ends the run at once, with no word.

## Exit codes

| Code | Meaning |
|------|---------|
| 0 | The answer is complete. Also a reply cut off at a `max_tokens` **you** set (`--max-tokens` or `max_tokens` in `.yoyo.toml`): stderr carries `warning: reply stopped at the output limit (max_tokens = N)`, and you asked for that limit. Likewise a run stopped at a turn limit **you** set (`--max-turns` or `max_turns`): stderr carries `stopped: reached the turn limit (max_turns = N, set by you); the reply is unfinished`. |
| 1 | No complete answer: the run failed (an API error, a dead turn, a failed `--output` write), **or** the reply was cut off at an output limit you never set (a model preset or the request default; stderr names "the model's default max_tokens", or for a model with no preset the guessed or window-sized number), **or** the model refused the request (stderr says `refused this request`), **or** the run was stopped at the default turn limit of 200 that you never set (stderr says `stopped: reached the turn limit (max_turns = 200, the default)`). Whatever text was streamed stays on stdout. |
| 2 | A `--context-strategy checkpoint` stop: the run asks to be resumed. A refused slash-command prompt (below) also exits 2. |
| 124 | `--time-budget` was nearly spent and yoyo ended the run itself (below). Every output format, `stream-json` included, exits 124 here. |
| 130 / 143 | Interrupted by SIGINT / SIGTERM. |

A script that reads only stdout cannot see where a reply ended, which is why a cut at a
limit nobody chose is a failure: the partial text would otherwise pass for the whole answer.
The same codes apply to piped mode and to `--output-format json`; `--output-format stream-json`
exits 0 or 1 by the same rules (it has no checkpoint code).

If stdout itself cannot be written (for example `yoyo -p ... > out.txt` on a full disk), the
answer is lost, so the run fails in every output format: stderr gets one
`error writing to stdout: <os error>` line and the exit code is 1 (an already non-zero code is
kept). A closed pipe is not such a failure: `yoyo -p ... | head -1` still ends quietly by
SIGPIPE, like `cat`.

With `--output-format json`, the result object says how the final reply ended in an
`incomplete` field, so `jq .response` is not the only thing a script can read:

| `incomplete` | Meaning | `is_error` | Exit |
|--------------|---------|------------|------|
| `null` | The reply ended normally (a failed run is reported by `is_error`). | as the run | as the run |
| `{"reason": "output_limit", "limit_set_by": "default"}` | Cut at a limit you never set. | `true` | 1 |
| `{"reason": "output_limit", "limit_set_by": "user"}` | Cut at your own `max_tokens`. | `false` | 0 |
| `{"reason": "refusal"}` | The model refused. | `true` | 1 |
| `{"reason": "turn_limit", "limit_set_by": "default", "limit": 200}` | Stopped at the default turn limit; the reply is unfinished. | `true` | 1 |
| `{"reason": "turn_limit", "limit_set_by": "user", "limit": N}` | Stopped at your own `max_turns`; the reply is unfinished. | `false` | 0 |

`is_error` always agrees with the exit code for these endings. With
`--output-format stream-json`, the same stderr line the text modes print (the output-limit
warning, the turn-limit line, or the refusal notice) is printed to **stderr** when the final reply was cut or
refused; stdout stays pure JSON lines, and the final `agentEnd` message still carries the
raw `stopReason`.

## Telling the run how long it has: `--time-budget`

If whatever runs yoyo has a time limit (a CI job timeout, a cron slot, a
benchmark's per-task limit), pass it with `--time-budget`:

```bash
yoyo --time-budget 10m -p "fix the failing test"
```

The value is plain seconds (`600`) or a whole number with `s`, `m` or `h`
(`90s`, `10m`, `2h`). Zero, negatives, fractions and anything else are refused
with exit code **2** before any request is made. The clock starts when yoyo
starts, and the budget covers the whole process (in the REPL, the whole session).

What it does:

- **States the budget to the model at the start**, in the system prompt, with the
  advice to put a valid deliverable in place early and improve it in place.
- **Reminds it as time passes**: when 50%, 75%, 90% and 100% of the budget have
  elapsed, one short line (`[time budget] …`) is appended to the next tool result.
  Each threshold is sent once; at 90% the line says to finish now.
- **Caps `YOYO_SESSION_BUDGET_SECS`**: retry loops already bail when that budget is
  nearly spent; with both set, the smaller remaining time wins.

- **Ends the run itself shortly before the limit** (`-p` and piped runs; not the
  REPL): at the budget minus 5% of it, at most 30 seconds (so `10m` stops at 9m30s,
  `2h` at 1h59m30s), always after the 90% reminder. The current turn is aborted, a
  running command is killed with its whole process group, text already received is
  printed, stderr gets one line, `stopped: time budget of 10m nearly spent; yoyo
  ended the run itself (exit 124)`, followed by the usual `(interrupted)` note, and
  the run exits **124** (the code coreutils `timeout` uses). `--output-format json`
  still writes its envelope, with `"is_error": true`; `stream-json` still ends on
  `agentEnd`; `-o` leaves an existing file as it was, as for an interrupted run.

What it does **not** do: the model gets no last turn after the stop (its last word
on the clock is the 90% reminder, so the deliverable should already be in place),
and in the REPL the budget only informs and reminds; nothing is stopped.

`YOYO_SESSION_BUDGET_SECS` on its own keeps its narrower meaning: retry loops bail
near it, and it is **not** shown to the model.

### Without `--time-budget`: the session clock

With no budget set, there is no clock unless you ask for one.
`YOYO_SESSION_CLOCK_SECS=on` turns on a sparse clock: when a run (one `-p`
prompt, or one REPL turn) has been going 5, 10, 20, 40 and 80 minutes, one line is
appended to the next tool result, once per threshold, for example
`[session clock] This run has been going 10m, 8m 40s of it inside tool calls. When
everything the request asked for is already in place, the work is done.` It only
informs; nothing is stopped. Comma-separated seconds (e.g. `300,900`) set other
thresholds; unset, `off` or `0` means no clock. With `--time-budget` set, only the
budget's reminders are shown. (It was on by default for one day; a live measurement
showed no effect on when the model stopped, so it became opt-in.)

## A final check before "done"

When a `-p` or piped run has written or edited a file or run a shell command
that is not read-only, and the model then says it is finished, yoyo sends it back **once** with a short,
generic instruction: re-read the original request itself (not its own notes or
plan), list each checkable requirement it states, check each one against what is
on disk now using the request's own method, tool or reference where it names
one, fix what fails, and end with a mark per requirement: *checked against the
request*, *cross-checked its own way*, or *not checked* (with the reason). When
the request was to run, port, wrap or convert something you gave it, the given
material counts as the specification: any step it added that neither your
request nor your files contain is removed from the work (naming it is not
enough; being usual or "for robustness" is not a reason to keep it). An
addition stays only if your request asks for it, and is then listed as "added
by me". A choice the material can't settle goes to the option that adds
nothing, and the final message says what was left out and why. It is also told not to rerun a slow
command whose result it already has, and to size any new check from how long
the command took. If it
had already checked everything that way, it says so in one line and stops. The
second "done" is always accepted, so the check costs at most one extra model
turn, plus whatever fixing it decides to do.

It is skipped when:

- the session is interactive (the REPL never gets it: you are the reviewer there);
- `YOYO_NO_FINAL_CHECK` is set to any non-empty value (`YOYO_NO_FINAL_CHECK=1 yoyo -p …`);
- the request only read: a plain answer, or only reads, searches and read-only
  shell commands (work done in an earlier, `--continue`d request does not count);
- the reply was cut off at the output limit (that has its own warning, above);
- `--time-budget` is set and 10% or less of it is left.

A command run through `bash` counts as reading when [`/read` mode](commands.md)
would allow it (`git status`, `ls`, `cat`, `grep`, and commands with no effect:
`sleep`, `true`, `:`); anything the read guard would refuse counts as work (a
redirect such as `echo x > f`, `rm`, `cargo build`, `sleep 2; rm f`, and any
program not on its read-only list). A `bash` call whose
command can't be read from its arguments counts as work, so the check runs.
The trade: if a read-only command was the whole point ("check the tests pass",
answered by reading a log), that answer gets no final check.

### Where the second answer goes

A run that gets the check can end with two answers: the one before it and the one
after. What happens to the second depends on whether the check changed anything.

**The check changed nothing** (its turn wrote and edited no file and ran no
shell command the read guard would refuse; reading, searching and `cat` are
fine). The usual case: the model re-reads and says "everything was already
checked". That reply is not a second answer, so it stays off stdout:

- plain `-p` and `--print` print only the first answer on stdout; the check's
  text goes to **stderr**, after a dim `final check: ` prefix, together with
  the check's own tool lines. `-o <file>` gets the first answer;
- `--output-format json` keeps the first answer in `response`, has no
  `earlier_responses`, and puts the check's text in a `final_check` key. That
  key is present only when this happened.

The price: a check that finds a problem and only *says* so, without fixing
it, is on stderr (or in `final_check`), not on stdout.

**The check changed something** (it edited a file or ran a command that
writes, including re-running a program such as `python3 hello.py`, which the
read guard counts as able to write). Then its text is real work and both
answers are kept, never run together:

- plain `-p` and `--print` print both, in order, with a blank line between them;
  `-o <file>` gets the same text;
- `--output-format json` puts **only the last answer** in `response` and the
  earlier ones, oldest first, in `earlier_responses`. That key is present only
  when there was an earlier answer, so a run with one answer has the same keys
  as before. To read every answer in order:

```bash
yoyo -p "fix the failing test" --output-format json | jq -r '.earlier_responses[]?, .response'
```

The same applies to any later prompt that enters the run, such as the
auto-continue re-prompt (on by default; `auto_continue = false` turns it off):
`response` is the last answer and the rest are in `earlier_responses`. This is the shape of Claude Code's headless
`result` / `earlier_results`.

`--output-format stream-json` is an event transcript, not an answer: the
check's events are on it like every other event, unchanged.

## An independent review before "done" (opt-in)

**Off unless you ask for it.** Any one of three switches turns it on:

- `--review` on the command line: `yoyo --review -p …`;
- `review = true` in `.yoyo.toml` (or `yoyo config set review true`). A
  project's own `.yoyo.toml` is not read for this key until you trust the
  directory (`--trust-project`), because it spends your tokens;
- the environment variable `YOYO_REVIEW=1` (or `true`/`yes`): `YOYO_REVIEW=1 yoyo -p …`.

`YOYO_NO_REVIEW=1` (any non-empty value) forces it off and wins over all three. The final check above is separate: it stays on by default and
costs at most one extra turn.

**What it costs.** The review is a second, read-only agent run on top of yours. On
a one-file task it was measured at about the task's own cost or more ($0.0218 for
the review against $0.0179 for the task). It is bounded by 40 turns, 1M tokens and
a time bound (5 minutes, or half of what is left of `--time-budget`). Its tokens and
cost are in your totals (below), including when it is cut short by that bound.

With the review on, the same `-p` or piped run gets one review after the final
check, by a second reader that did not do the work. yoyo starts a fresh read-only sub-agent (the
`explore_agent` kind: it can run commands and read files, but has no
write, edit or rename tool) and gives it **only**:

- the request, as you wrote it;
- the working directory, and the paths the run wrote or edited with its file tools;
- a note that, in a git repository, it can run `git status` and `git diff` itself.

It never sees the model's plan, notes, thinking, commands, tool output or final
answer. It lists the request's requirements, checks each one by running its own
commands, and ends with `VERDICT: PASS` or `VERDICT: FAIL`. On `FAIL` its findings
go back to the model **once**, which either fixes them or says in its final
message what was found and why it left it; the next "done" is accepted without
another review. On `PASS` the answer stands. A reply with no verdict line is
treated as no review, and stderr says `review gave no verdict`, followed by why
the reviewer stopped (its `[Agent stopped: …]` line, or `ended normally`), how
many turns it took, and its last five lines. The reviewer may take up to 40
turns (other sub-agents get 25); one still checking at 40, or at its time bound
(`Max duration reached`), is stopped there and gives no verdict.

When it runs: at the first "done" the final check lets through, so after the
final-check round, or at the first "done" when the final check is off or did not
apply. It is skipped in the same cases as the final check (interactive session,
no writing, editing or running, a reply cut at the output limit), and also when:

- none of `--review`, `review = true` or `YOYO_REVIEW=1`/`true`/`yes` asked for
  it, or `YOYO_NO_REVIEW` is set to any non-empty value; all are independent of
  `YOYO_NO_FINAL_CHECK`;
- `--time-budget` is set and 25% or less of it is left (stderr:
  `review skipped: N% of the time budget left`). Otherwise the reviewer gets at
  most half of the time left (5 minutes without `--time-budget`). yoyo stops it
  between turns when that runs out, so the answer stands unreviewed and its spend
  is still counted. Only a turn still streaming a minute past the bound is cut
  off without its numbers, and stderr then says the spend is **not** in the totals.

The reviewer runs on `sub_agent_model` when you set one, else on the main model.
Its tokens and cost are counted as delegated spend: under `--output-format json`
they are in the `sub_agents` object, not in
`usage`/`cost_usd`, which stay the main model's own. It can still write through its shell; if a git repository's
`git status` differs after it ran, stderr says the reviewer changed files.

## Slash commands are not expanded here

A prompt whose first non-space character is `/` is treated as a REPL command, not as
text. Single-prompt mode cannot dispatch REPL commands, so it refuses: the message goes
to **stderr**, the exit code is **2**, and **no API call is made** — you are not charged
for a turn that could only have puzzled over the literal string. Piped mode
(`echo "/risk" | yoyo`) refuses the same inputs the same way and with the same exit code,
so a wrapper can rely on one contract across both doors.

The check only looks at the first character, so a prompt that merely *begins* with `/`
is refused even when you meant the text literally (`yoyo -p "/tmp is full"`). Rephrase it
— for example, drop the leading slash or start with a word — and it is sent through as an
ordinary prompt.

## Combining with other flags

You can combine prompts with other flags:

```bash
yoyo "review this diff" --model claude-sonnet-5-5
yoyo "explain the architecture" --thinking high
yoyo -p "analyze the code" --system "You are a security auditor."
```
