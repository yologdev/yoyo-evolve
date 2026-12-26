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
| `high` | | Deep reasoning — best for complex tasks |
| `xhigh` | `x-high` | Above high, where the model accepts it |
| `max` | | The highest rung, where the model accepts it |

Levels are case-insensitive: `HIGH`, `High`, and `high` all work.

If you provide an unrecognized level, yoyo defaults to `medium` with a warning.

`xhigh` and `max` are sent as asked when the model accepts them, and otherwise as the highest level it does accept, with one `note:` line saying what was sent and why: on stderr at startup, after `/think`, and (since #1390) after a switch to a model that takes less, by `/model`, `/provider` or a `--fallback` switch, for example `note: thinking: xhigh asked; sent as high (claude-opus-4-6 accepts max but not xhigh)` (#1382). Per arm: Anthropic Claude 4.7 and later take both; Claude 4.6 and Mythos Preview take `max` but not `xhigh`; Claude ids below 4.6 use budget thinking, where `xhigh`/`max` are 16,384/30,720 budget tokens; an Anthropic-protocol id that is not a Claude id (a proxy's own name) is sent as asked. OpenRouter sends both as asked, because OpenRouter translates `xhigh`/`max` to each routed model's own supported levels (a model that rejects the level answers with the provider's error; yoyo does not retry at a lower level); the other OpenAI-compatible arms that send a reasoning field (OpenAI, xAI, Azure) send up to the model's declared reasoning ceiling, which yoyo knows only from a preset (xAI and GPT-5.5 take `xhigh`, GPT-6 takes `max`), and for a model with no entry sends at most `high`, with a note that says so (`yoyo has no entry for <model> and sends at most high`); DeepSeek takes `max` but not `xhigh`; Gemini tops out at `high`, except Gemini 4.0 Neon and Hydrogen, which take `xhigh` (so `max` goes out as `xhigh` there, with a note); Bedrock sends both as budgets. Before #1382 `max` was always sent as `high` and `xhigh` was not recognised (it ran at `medium`). The default (`off`) and `high` are unchanged. `/config set thinking max` (and `xhigh`) stores the word as written, `yoyo config get thinking` shows it, and the same clamp and note apply when the run reads it; before #1382 it stored `high`. When no level is asked (no flag, no config key), the default is unchanged.

Some arms send no reasoning field at all, so no level you ask reaches the model: `custom` (any local or unlisted OpenAI-compatible endpoint, including an unknown `--provider` name with a `--base-url`), `ollama`, `groq`, `cerebras`, `mistral`, `zai` and `minimax`. There every level other than `off` prints one `note:` line on stderr, at startup (flag or config file), after `/think` and `/config set thinking`, and after `/model`, `/provider` or a `--fallback` switch onto such an arm: `note: thinking: high asked; this provider arm (custom) sends no reasoning field, so the model's default applies` (#1398). yoyo does not start sending a field on these arms, because whether an unknown endpoint accepts one is not knowable and a rejected field would fail every call. Before #1398 the level was dropped with no note.

On OpenRouter (`--provider openrouter`), the level goes out as OpenRouter's `reasoning_effort` field (`low`, `medium`, `high`, `xhigh` or `max`, each sent as asked; OpenRouter maps `xhigh`/`max` to what the model supports. Until 2026-12-24 `xhigh`/`max` went out as `high` with a note that wrongly said the model accepted only `high`) for every routed model; `off` sends no reasoning field at all, leaving the choice to OpenRouter and the model, so a reasoning model may think anyway. yoyo says so in one `note:` line on stderr at startup (and after `/think off` mid-session), because some routed models reject an explicit `none` (#1373). Before #1369 OpenRouter received no level at all. The reasoning OpenRouter streams back (its `reasoning` field, or the text and summary entries of `reasoning_details`) is kept as a thinking block in the reply, as `--output-format stream-json` shows. Since #1415 yoyo also sends it back: on a request that carries tools, each earlier assistant turn's reasoning goes out as `reasoning_content` (OpenRouter's alias of `reasoning`), so the model starts each tool turn with what it thought on the turns before. A turn that had no reasoning sends no field, and a request without tools (`--no-tools`) sends none. Encrypted reasoning and signatures are neither kept nor sent back (yoagent drops them), so for models that sign or encrypt their reasoning (Claude and OpenAI models through OpenRouter) only the readable summary goes back; it is accepted and has no effect, so it costs some input tokens for nothing until yoagent can pass `reasoning_details` back unchanged (#1417). Since yoagent 0.28.4 the `reasoning` field is read by every OpenAI-compatible arm, so `--provider deepseek` pointed at OpenRouter's URL keeps it too (from yoagent's source, not run against OpenRouter; before, #1379, it did not).

## When to use it

- **Complex debugging** — use `high` when the bug is subtle
- **Architecture decisions** — use `medium` or `high` for design questions
- **Simple tasks** — use `off` (the default) for quick file reads, simple edits, etc.

## Output

When thinking is enabled, the model's reasoning is shown dimmed in the output so you can follow along without it cluttering the main response.

## Trade-offs

Higher thinking levels use more tokens (and thus cost more) but often produce better results for hard problems. For routine tasks, the overhead isn't worth it.
