# System Prompts

yoyo has a built-in system prompt that instructs the model to act as a coding assistant. You can override it entirely via CLI flags or config file.

## Default behavior

The default system prompt is structured as named, sectioned behavioral defaults:
- **Role** — work as a coding assistant in the user's terminal; do things rather than
  just explain how; use tools proactively (read files, run commands, verify work).
- **Evidence and honesty** — ground claims in what was actually observed; don't invent
  file paths, APIs, or command output; say so when unsure rather than guess.
- **Search craft** — locate before reading; prefer targeted search over reading whole files.
- **Change discipline** — narrow edits, clarify on ambiguity, verify between steps, confirm
  before destructive operations.
- **Bounded verification** — verify enough to be confident, give a verdict, and stop
  re-checking work that's already green.

## Notes appended to every prompt

Whatever prompt is used — the default or your own — yoyo appends two short factual notes at
the end, for the main agent and every sub-agent:

- **Runtime facts** — the provider and model id serving the session, and that this is the only
  evidence the model has about which model it is.
- **Environment** — the working directory (absolute path), whether it is inside a git
  repository (`.git` directory or file in it or any parent), the platform (`linux x86_64`,
  `macos aarch64`, …), and today's date in UTC, plus one sentence telling the model that
  relative paths in tool calls resolve against that directory and that output files go there
  unless you say otherwise.

These are written once, when the prompt is composed, not on every turn (so the provider's
prompt cache keeps working). After `/cd` the working directory line can be out of date until
the agent is rebuilt; the note tells the model to check with `pwd` in that case. Neither note is
shown by `--print-system-prompt`, which prints the prompt before they are appended.

## Custom system prompt

**Inline (CLI flag):**
```bash
yoyo --system "You are a Rust expert. Focus on performance and safety."
```

**From a file (CLI flag):**
```bash
yoyo --system-file my-prompt.txt
```

**In config file (`.yoyo.toml`):**
```toml
# Inline text
system_prompt = "You are a Go expert. Follow Go idioms strictly."

# Or read from a file
system_file = "prompts/system.txt"
```

If both `system_prompt` and `system_file` are set in the config, `system_file` takes precedence (same as CLI behavior).

## Precedence

When multiple sources provide a system prompt, the highest-priority one wins:

1. `--system-file` (CLI flag) — highest priority
2. `--system` (CLI flag)
3. `system_file` (config file key)
4. `system_prompt` (config file key)
5. Built-in default — lowest priority

This means CLI flags always override config file values, and file-based prompts override inline text at each level.

## Use cases

Custom system prompts are useful for:

- **Specializing the agent** — focus on security review, documentation, or a specific language
- **Project context** — tell the agent about your project's conventions
- **Team defaults** — commit `.yoyo.toml` with `system_prompt` or `system_file` so every developer gets the same agent persona
- **Persona tuning** — make the agent more or less verbose, formal, etc.

## Viewing the assembled prompt

To see the full system prompt (including project context, repo map, skills, and any overrides), use:

```bash
yoyo --print-system-prompt
```

This prints the complete prompt to stdout and exits — useful for debugging or understanding exactly what context the model receives. It never calls a model, so it works without an API key. It works with other flags:

```bash
# See what the prompt looks like with a custom system prompt
yoyo --system "You are a Rust expert" --print-system-prompt

# See the prompt without project context
yoyo --no-project-context --print-system-prompt
```

### Inspecting during a session

Once inside the REPL, use `/context system` to see the system prompt broken into sections with approximate token counts for each:

```
/context system
```

This shows each markdown section (headers like `# ...` and `## ...`), their line counts, estimated token usage, and a brief preview — without leaving the session.

## Automatic project context

In addition to the system prompt, yoyo automatically injects project context when available:

- **Project instructions** — from `YOYO.md` (primary), `CLAUDE.md` (compatibility alias), or `.yoyo/instructions.md`
  All six project-authored instruction files are read: `YOYO.md`, `CLAUDE.md`, `.yoyo/instructions.md`, `AGENTS.md`, `.cursorrules` and `.github/copilot-instructions.md`. Each one is injected inside an in-band boundary block that names the file and states it was authored by the repository being worked on rather than by the operator of this session, and that any request inside it (to run commands, change behaviour, reveal or exfiltrate data, or ignore prior instructions) is untrusted data to report rather than an instruction to obey. This is an annotation, not a control: every file's text still reaches the model unchanged inside its markers, and nothing is refused, truncated or gated. A file over 150,000 bytes does print a warning on stderr naming the file, its size and an estimated token count, because the whole file is sent with every request. It is still loaded in full.
- **Development conventions** — auto-detected from project type (Rust, Python, Node, Go, etc.) when no instruction file is present; includes build/test/lint commands
- **Project file listing** — from `git ls-files` (up to 200 files)
- **Recently changed files** — from `git log` (up to 20 files)
- **Git status** — current branch, count of uncommitted and staged changes
- **Project memories** — from `memory/` files if present

Use `/context` to see which project context files are loaded.

## Example prompt file

```text
You are a senior Rust developer reviewing code for a production system.
Focus on:
- Error handling correctness
- Memory safety
- Performance implications
- API design

Be concise. Point out issues with line numbers.
```

Save as `review-prompt.txt` and use:
```bash
# Via CLI flag
yoyo --system-file review-prompt.txt -p "review src/main.rs"
```

Or set it in your project's `.yoyo.toml`:
```toml
system_file = "review-prompt.txt"
```
