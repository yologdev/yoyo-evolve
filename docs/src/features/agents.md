# Named Agents

A named agent is a helper agent you define in a file: a name, a one-line description, the tools it may use, and the instructions it follows. During a session the model can hand a task to one of them by name; it runs with a clean context, its own instructions and its own tool set, and returns its final answer.

yoyo reads the same file format as [Claude Code's subagents](https://code.claude.com/docs/en/sub-agents), so an agent file you already wrote for Claude Code in `.claude/agents/` works without changes, within the differences listed on this page.

Nothing happens unless an agent file exists: with no files, yoyo adds no tool and the model's tool list is unchanged.

## The file format

An agent file is a Markdown file that starts with a YAML frontmatter block between `---` lines. The body below the block is the agent's instructions (its system prompt).

```markdown
---
name: code-reviewer
description: Reviews a diff for bugs and missing tests
tools: Read, Grep, Glob
model: haiku
maxTurns: 10
---
You are a careful code reviewer. Read the files named in the task,
report bugs with file and line, and do not edit anything.
```

| Key | Required | What yoyo does with it |
|-----|----------|------------------------|
| `name` | yes | The agent's identity. The file name does not matter. A name containing `:` is rejected (Claude Code reserves `:` for plugin agents). |
| `description` | yes | Shown to the model so it knows when to use the agent. |
| `tools` | no | The tools the agent may use, as a comma-separated string or a YAML list. Omitted means every tool a yoyo sub-agent has. |
| `disallowedTools` | no | Tools removed from the agent. |
| `model` | no | Which model the agent runs on (see [Which model an agent runs on](#which-model-an-agent-runs-on)). |
| `maxTurns` | no | How many turns the agent may take (see [Turn limit](#turn-limit)). |
| `permissionMode` | no | Only `plan` changes anything (see [Keys that restrict an agent](#keys-that-restrict-an-agent)). |

Other keys from Claude Code's table (`color`, `effort`, `skills`, `memory`, `mcpServers`, and so on), and keys that are not Claude Code's at all, are ignored, and `yoyo agents` lists them as `ignored keys:` so you can see they had no effect.

### Tool names

Claude Code's tool names are mapped to yoyo's:

| In the file | yoyo tool |
|-------------|-----------|
| `Read` | `read_file` |
| `Write` | `write_file` |
| `Edit`, `MultiEdit` | `edit_file` |
| `Glob` | `list_files` |
| `Grep` | `search` |
| `Bash` | `bash` |
| `WebSearch` | `web_search` |
| `TodoWrite` | `todo` |

yoyo's own tool names (`read_file`, `bash`, ...) are accepted as well. Names match exactly, so `read` is not `Read`. A permission-style specifier such as `Bash(git push *)` names the whole tool: in `tools` it grants all of `bash`, and in `disallowedTools` it removes all of `bash`.

A yoyo sub-agent has `bash`, `read_file`, `write_file`, `edit_file`, `list_files`, `search` and `web_search`. An entry that maps to a tool outside that set (such as `TodoWrite` → `todo`), an entry with no yoyo equivalent, and `Task` or `Agent` (one agent calling another, which yoyo does not do) are not granted, and `yoyo agents` shows each one with its reason. If a `tools` line is given and none of its entries resolves, the agent does not run at all, rather than running with tools its file did not ask for.

## Where agent files are found

yoyo looks in these directories, closest first:

1. `.yoyo/agents/` and then `.claude/agents/` in the directory yoyo started in, then in each parent directory up to and including the repository root (the nearest directory containing `.git`). Outside a repository only the starting directory is searched, and `yoyo agents` says so.
2. `~/.yoyo/agents/` and then `~/.claude/agents/` in your home directory.

Files in the first group are **project** agents; files in the second are **user** agents. Every `*.md` file in those directories is read, including files in subfolders (such as `.claude/agents/review/`), up to 8 levels deep. A deeper folder, and a folder that is a symlink (it could loop or point outside the agents directory), is not entered and is listed under `Skipped:`. A symlinked `.md` file is read.

Your home directory's agent files are user agents even when your home directory is the repository root of the directory you started in (a dotfiles repository). The one exception: when you start yoyo *in* your home directory itself, its agent files are read once, as project agents.

### When two files use the same name

An agent's identity is its `name`, not its file name. When two files claim the same name, one wins:

- the file in the closer directory wins;
- within one directory, `.yoyo/agents/` beats `.claude/agents/`;
- any project file beats any user file;
- within one agents directory, the first file in sorted path order wins (`alpha/r.md` beats `zeta/r.md`).

The loser is listed by `yoyo agents` as `shadowed by <path>`.

### Files that cannot be used

A file that cannot be read as an agent is listed under `Skipped:` with the reason: no opening `---`, unclosed frontmatter, invalid YAML (with the parser's line and column), a missing or invalid `name`, a missing `description`, or a `maxTurns` that is not a positive whole number.

## Project agents need trust

A project agent file was written by whoever wrote the repository, and its body would become the instructions of an agent that can run shell commands. So **project agents run only in a trusted project**: yoyo started with `--trust-project` or `--trust-project-always`, a directory you told yoyo to remember as trusted, or a yes to the trust question below. User agents (`~/.yoyo/agents/`, `~/.claude/agents/`) are yours and are not gated.

**The trust question.** When an interactive session starts in a directory that has project agent files that could run, and the directory is not already trusted, yoyo asks whether you trust it. The question lists them, for example `1 agent definition in .claude/agents/ (their text becomes a helper agent's instructions)`. This happens even when the directory has no `.yoyo.toml`. `y` trusts it for this session, `a` also remembers the directory, and anything else is no. Files that would not run either way (skipped, or refused for another reason) are not counted. yoyo asks only when both stdin and stderr are a terminal; otherwise (piped input, scripts, CI) it does not ask, and project agents stay untrusted.

**What the model sees before trust.** Untrusted project agents do not run, but the model is told they exist, so it can tell you why instead of quietly doing something else. The `agent` tool's description lists them under `Not available in this session`, each with a status yoyo writes (`needs --trust-project: defined by this project`). Their description and body are never shown. A name is shown only if it is plain: letters, digits, `-` and `_`, starting with a letter or digit, at most 64 characters. Other names are only counted, because the name is text from the project's file reaching the model before you have trusted the project. Calling an untrusted agent returns a refusal that names the file and says to re-run yoyo with `--trust-project`.

**Compared with Claude Code.** In Claude Code, a project subagent from a folder you have not trusted still runs; what waits for trust is its frontmatter `hooks` and its inline `mcpServers` (the latter since Claude Code v2.1.238). yoyo gates the whole project agent instead: its body never becomes a prompt until the project is trusted. (Sources: <https://code.claude.com/docs/en/sub-agents> and <https://code.claude.com/docs/en/security>, with the per-feature table at <https://code.claude.com/docs/en/permissions>, read 2026-11-30.)

## How the model calls an agent

When at least one agent file is found, yoyo gives the model a tool named `agent`, the same shape as Claude Code's Agent tool: `subagent_type` (the agent's `name`) and `prompt` (the full task; the agent sees nothing else from your conversation). The tool's description lists `name: description` for each agent that can run this session and, separately, the agents that cannot (see above). A file's body is never in the description; it becomes the agent's system prompt only when the agent is called.

The agent runs as a sub-agent:

- with the tools its `tools` / `disallowedTools` lines resolve to (exactly what `yoyo agents` shows);
- under the same limits as the built-in `sub_agent` tool: your `permissions.deny` rules, your directory restrictions, and `--read-only-subagents` (which takes away its write tools);
- on the model described below, with the turn limit described below.

Its answer comes back to the session marked as sub-agent output, like `sub_agent`'s. An agent cannot call another named agent.

If the project is trusted only after the session's tools were built, a call to a project agent says so and asks you to restart yoyo.

### `sub_agent` or a `yoyo -p` started from the shell

The model has two ways to hand off work: the built-in `sub_agent` tool (or `explore_agent` for read-only work), or running `yoyo -p "…"` through its bash tool. The `sub_agent` tool's description tells the model which to pick. Use `sub_agent`, which fits most subtasks, because the child runs under this session's permissions and `permissions.deny` rules and shares its `shared_state` store. A shell-started `yoyo -p` fits only when the work needs a different model, a different config or a fully separate process. If your session asks before commands, that child starts with `YOYO_PARENT_CONFIRMS` set, so it refuses the risky (warned) commands your session would have asked you about, and a `yoyo --yes` command line is always put to you first. The guidance is part of the `sub_agent` tool, so a session without that tool (`--no-tools`, `--lite`, `--disallowed-tools sub_agent`) never sees it.

### Which model an agent runs on

In Claude Code's order, minus its per-call parameter:

1. the file's `model`;
2. else `sub_agent_model` from your config;
3. else the session's main model.

`model: inherit` means the main model, even when `sub_agent_model` is set.

A family alias (`haiku`, `sonnet`, `opus`, `fable`, any case) under `provider = "anthropic"` runs on your main model when that is the same family (its id contains the word, so `opus` in an Opus session keeps your exact version), otherwise on the newest model of that family that yoyo's yoagent version ships a preset for. Any other id is sent as written, so `model: llama3.1` works on ollama or a custom server.

The one exception: on a provider other than `anthropic`, a family alias or a `claude-…` id is never sent, because it would fail every call. The agent runs on `sub_agent_model`, else the main model, and its answer starts with a note such as `` [agent model: this agent file asks for model `haiku`, but it ran on `…`: `haiku` is a Claude alias and the provider is deepseek] `` so the calling model can tell you.

### Turn limit

A file's `maxTurns` is honoured: the agent stops after that many turns, and its answer ends with a notice that it was stopped, so the calling model knows the answer is partial. Without `maxTurns` an agent gets yoyo's sub-agent default of 25 turns. A `maxTurns` that is not a positive whole number (`0`, `-1`, `2.5`, `"three"`) makes the file skipped, with the reason, rather than running it with the default.

### Keys that restrict an agent

Some frontmatter keys make an agent *more* limited. yoyo never silently drops one of those, because the agent would then run looser than its file asks:

| Key | What yoyo does | Why |
|-----|----------------|-----|
| `permissionMode: plan` | Honoured: the agent is read-only, with no `write_file`, `edit_file`, `rename_symbol` or `bash`. Shown as `permission: plan (read-only)`. | yoyo can enforce it by removing tools. `bash` goes too, because a shell command can write files. |
| `permissionMode: default`, `manual`, `acceptEdits`, `auto`, `bypassPermissions` | Ignored. | A yoyo sub-agent already runs under your own permission rules, which these cannot loosen. |
| `permissionMode: dontAsk` | The agent does not run (`not usable`). | It auto-denies every call that would prompt, which yoyo's sub-agents do not implement. |
| `permissionMode` with any other value, or not a string | The agent does not run. | yoyo will not guess how much an unknown mode restricts. |
| `hooks` (non-empty) | The agent does not run. | yoyo does not run an agent file's hooks, so a validator the file defines (such as a `PreToolUse` check on `Bash`) would be dropped while the tool it guards runs. |
| `isolation` (non-empty) | The agent does not run. | It asks for a separate git worktree, which yoyo does not implement, so the agent would work in your real tree. |

A refused agent's reason names the key; remove the key from the file to run the agent without it.

## Checking your agent files

### `yoyo agents`

`yoyo agents` lists every agent file it found, the directories it searched, and every skipped or shadowed file. Each agent gets a `status:` line from the same check the `agent` tool makes:

- `runs`;
- `needs --trust-project`, or `needs --trust-project (an interactive session here asks you first)` when a session started here would ask the trust question;
- `not usable: <reason>` (a restricting key yoyo cannot honour) or `not usable: no tool resolves`.

A status other than `runs` is followed by the full refusal and its remedy. The header says how many listed agents will not run this session. Below the status are the resolved tools and model, for example:

```
  code-reviewer  [project] /work/proj/.claude/agents/reviewer.md
    Reviews a diff for bugs
    status: runs
    tools: read_file, search, list_files · model: haiku → claude-haiku-… · maxTurns: 10
```

The model is shown the way the `agent` tool would resolve it: `model: haiku → claude-…`, `model: llama3.1`, or `` model: haiku (falls back to deepseek-…: `haiku` is a Claude alias and the provider is deepseek) ``. `yoyo agents` reads `--provider`, `--model`, `--trust-project` and your config file the way a session does.

### `/agents` (inside a session)

Inside the REPL, `/agents` prints the same listing for what **this session's** `agent` tool loaded: the directory it searched from (the working directory when the session's tools were last built), the files it found, and each file's `status:` under the trust answer the session gave (after you decline the trust question, project agents say `needs --trust-project`, never "asks you first"). It reads the tool's own record rather than looking again, so after a `/cd` it still describes the directory the tool searched. A session started with `--no-tools`, `--lite` or `--disallowed-tools agent` has no `agent` tool, and `/agents` says so instead of listing files. To see what a new session started in some directory would load, run `yoyo agents` there.

### The `yoyo doctor` Agents row

`yoyo doctor` has an `Agents` row that summarises the same discovery in one line, from the same directory and with the same trust answer as `yoyo agents` (inside a session, `/doctor` uses what the session's `agent` tool loaded instead, or says the session has no `agent` tool when it was started with `--no-tools`, `--lite` or `--disallowed-tools agent`; see Known differences): how many files loaded; how many project agents need `--trust-project` (named only under the plain-name rule above, the rest counted, plus `an interactive session here asks first` when one would); how many cannot run even if trusted; each skipped file with its reason; two files in one agents directory that claim the same `name` (the ignored file and the one that kept the name); and how many were overridden by a closer directory. It never shows a description or body.

- The row **warns** (`⚠`) when a file was skipped, a name is duplicated within one directory, or an agent cannot run even if trusted.
- It **passes** when agents only need `--trust-project`, or when a file is overridden by a closer one: that is the safe default and the precedence rule working, not a problem with the files.
- With no agent files it passes with `none`.

## Known differences

These are how yoyo behaves today:

- **Which directory is read.** The `agent` tool finds agent files when the session's tools are built, from the working directory at that time, and `/cd` does not rebuild it. Inside a session, `/agents` and `/doctor`'s Agents row both describe exactly what the tool loaded (same directory, same files, and the trust answer the session gave), even after a `/cd`. `yoyo agents` and `yoyo doctor` run outside any session and read the directory they run in, which is the directory a session started there would use. A session started with `--no-tools` (or `--lite`, or `--disallowed-tools agent`) has no `agent` tool, so both `/agents` and its `/doctor` row say that and point to `yoyo agents` for what a session started in a directory would load.
- **"asks first" is only printed outside a session.** In a session, `/agents` and `/doctor` report the trust answer you gave, so after a no they say the agents need `--trust-project`; a `--no-tools` session lists no agents at all. Only `yoyo agents` and `yoyo doctor`, run from a shell, say that an interactive session there asks first, because they describe a session that has not started yet.
- **`--lite` and `--disallowed-tools agent`.** These remove the `agent` tool, so such a session has none: `/agents` and its `/doctor` row say so, exactly as under `--no-tools`, rather than listing files the model cannot call (before [#1265](https://github.com/yologdev/yoyo-evolve/issues/1265) they listed them). `yoyo doctor --lite` run from a shell builds no session, so its Agents row still describes what the directory holds.
- **No nested delegation.** A named agent cannot call another named agent; `Task` and `Agent` in a `tools` line are not granted.
- **Ignored capabilities.** `mcpServers`, `skills`, `memory`, `background`, `effort` and the other keys in the ignored list have no effect; the agent runs without them.
