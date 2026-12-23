# Extended Thinking

Extended thinking gives the model more "reasoning time" before responding. This can improve quality for complex tasks like debugging, architecture decisions, or multi-step refactoring.

## Usage

```bash
yoyo --thinking high
yoyo --thinking medium
yoyo --thinking low
yoyo --thinking minimal
yoyo --thinking off
```

## Levels

| Level | Aliases | Description |
|-------|---------|-------------|
| `off` | `none` | No extended thinking (default) |
| `minimal` | `min` | Very brief reasoning |
| `low` | — | Short reasoning |
| `medium` | `med` | Moderate reasoning |
| `high` | `max` | Deep reasoning — best for complex tasks |

Levels are case-insensitive: `HIGH`, `High`, and `high` all work.

If you provide an unrecognized level, yoyo defaults to `medium` with a warning.

`max` is an alias, not a higher tier: yoyo sends it as `high` (its top rung) on every provider, and says so in one `note:` line on stderr at startup (#1373).

On OpenRouter (`--provider openrouter`), the level goes out as OpenRouter's `reasoning_effort` field (`low`, `medium` or `high`) for every routed model; `off` sends no reasoning field at all, leaving the choice to OpenRouter and the model, so a reasoning model may think anyway. yoyo says so in one `note:` line on stderr at startup (and after `/think off` mid-session), because some routed models reject an explicit `none` (#1373). Before #1369 OpenRouter received no level at all. The reasoning OpenRouter streams back (its `reasoning` field) is now kept as a thinking block in the reply, as `--output-format stream-json` shows. Only plain reasoning text is read: a model that returns only a summary or encrypted reasoning still shows none. `--provider deepseek` pointed at OpenRouter's URL does not capture it yet (#1379); use `--provider openrouter` for that.

## When to use it

- **Complex debugging** — use `high` when the bug is subtle
- **Architecture decisions** — use `medium` or `high` for design questions
- **Simple tasks** — use `off` (the default) for quick file reads, simple edits, etc.

## Output

When thinking is enabled, the model's reasoning is shown dimmed in the output so you can follow along without it cluttering the main response.

## Trade-offs

Higher thinking levels use more tokens (and thus cost more) but often produce better results for hard problems. For routine tasks, the overhead isn't worth it.
