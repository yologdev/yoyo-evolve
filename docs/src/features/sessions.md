# Session Persistence

yoyo can save and load conversations, letting you resume where you left off.

## Auto-save on exit

yoyo **automatically saves your conversation** to `.yoyo/last-session.json` every time you exit the REPL — whether via `/quit`, `/exit`, `Ctrl-D`, or even unexpected termination. No flags needed.

Each auto-save is also kept as its own file in `.yoyo/sessions/`, named for the UTC time and process id it was saved at (for example `.yoyo/sessions/20261209T220005-4242.json`). The newest 20 are kept per directory; older ones, and their `.todos.json` files, are deleted on the next auto-save. `.yoyo/last-session.json` is always a copy of the newest one, and it is what `--continue` loads. Every auto-save file is written to a temporary file first and renamed into place, so an interrupted save never leaves a half-written session, and two yoyos exiting in the same directory each keep their own file.

## Picking an earlier session with /resume

With two or more readable sessions, `/resume` lists this directory's kept sessions, newest first, with how long ago each was saved, its message count and its first user line:

```
/resume
  Saved sessions in .yoyo/sessions/, newest first:
    1. 3h ago · 24 messages · fix the failing parser test
    2. 1d ago · 6 messages · explain the build script
  /resume <n> restores one (the current conversation is kept here first).
```

`/resume <n>` restores session `n` from that list (or `/resume <file name>`, with or without `.json`, picks it by name), together with its `/todo` list, through the same code `/load` uses. If the current conversation has any messages it is first kept as a new file in `.yoyo/sessions/` (yoyo prints its name), so a resume never loses work; if that save fails, nothing is restored. When exactly one kept session is readable, a bare `/resume` restores it directly, the same way `/resume 1` would (the current conversation is kept first), and prints one line naming it (`Restoring the only saved session in .yoyo/sessions/: 3h ago · 24 messages · …`); any unreadable files are still named beneath it as `also there: … (unreadable — skipped)`. With none, it says there are no saved sessions; with two or more, it only lists them. A file that can't be parsed is listed as `(unreadable — skipped)` and can't be picked, and a number that isn't on the list changes nothing. `/resume` does not write `.yoyo/last-session.json`; that stays the newest exit save, which `--continue` reads. To restore a session file kept elsewhere, use `/load <path>`.

If a previous session is detected on startup, yoyo prints a hint:

```
  💡 Previous session found. Use --continue or /load .yoyo/last-session.json to resume.
```

## Resuming with --continue

The `--continue` (or `-c`) flag restores the last auto-saved session:

```bash
yoyo --continue
yoyo -c
```

`--continue-strict` behaves like `--continue`, but if the session file is missing or can't be parsed it prints `error: --continue-strict: could not restore <path>: <reason>` and exits 1 **before any model call**. Plain `--continue` only warns and starts a fresh conversation (exit 0), so scripts that need to know a run really continued should use the strict flag. With `--output-format stream-json`, a successful restore also emits `{"type":"sessionRestored","messages":N}` as the line right after the first `agentStart`. It is absent when nothing was restored (see [piped mode](../usage/piped-mode.md)).

`--save-session <path>` makes a non-interactive run (`-p` or piped stdin) write its session to `<path>` when it finishes — even if the turn failed — in the same format `/save` uses, so `/load <path>` resumes it. The parent directory must already exist; if the write fails yoyo prints `error: --save-session: could not write <path>: <reason>` and exits non-zero.

When `--continue` is used:
1. **On startup**, yoyo loads from `.yoyo/last-session.json` (preferred) or `yoyo-session.json` (legacy fallback)
2. **On exit**, the conversation is auto-saved as usual

```bash
$ yoyo -c
  📋 resumed session (8 messages, 5 tool calls)
  last prompt: "Can you fix the test failures in commands_map.rs?"
  last reply:  "I found 3 failing tests. The issue was..."

main > what were we working on?
```

## Manual save/load

**Save the current conversation:**
```
/save
```
This writes to `yoyo-session.json` in the current directory.

**Save to a custom path:**
```
/save my-session.json
```

**Replacing an existing file:** `/save` replaces a file silently only if this yoyo process wrote it with `/save` or read it with `/load` or `--continue`, so saving again as you go just works. Any other existing file (a `README.md`, another session's `yoyo-session.json`) is left untouched, and yoyo prints `<path> already exists. Nothing was written. To replace it: /save <path> --force (or choose another file name)`. A directory is always refused.
```
/save notes.json --force
```

**Load a conversation:**
```
/load
/load my-session.json
/load .yoyo/last-session.json
```

## Session format

Sessions are stored as JSON files containing the conversation message history. The format is determined by the yoagent library.

### The `/todo` list travels with the session

The `/todo` list is session state, so it is saved and restored with the conversation. Every save path (`/save`, auto-save on exit, `--save-session`) writes the list to a sibling file named after the session with a `.todos.json` extension: `.yoyo/last-session.json` gets `.yoyo/last-session.todos.json`, and `yoyo-session.json` gets `yoyo-session.todos.json`. Every resume path (`/load`, `/resume <n>`, `--continue`) reads it back, with the same IDs, descriptions and statuses.

- Loading a session **replaces** the current list. A session saved before this existed, or saved with an empty list, has no sibling file and resumes with an empty list.
- Saving with an empty list writes no sibling file and removes a stale one left at the same path, so old items can't come back.
- If the sibling file can't be read or parsed, the resume still succeeds: yoyo prints one warning on stderr and starts with an empty list.
- `/todo board` tasks are files under `session_plan/` and are not part of this; only the session list is.

## Error handling

- If no previous session exists when using `--continue`, yoyo prints a message and starts fresh
- If a session file is corrupt or can't be parsed, yoyo warns you and starts fresh
- Empty conversations (no messages exchanged) are not auto-saved
- Save errors are reported but don't crash yoyo
