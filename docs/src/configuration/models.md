# Models & Providers

yoyo supports **13 providers** out of the box — from Anthropic and OpenAI to local models via Ollama.

## Default model

The default model is `claude-opus-5-5` (Anthropic). You can change it at startup or mid-session.

## Changing the model

**At startup:**
```bash
yoyo --model claude-sonnet-5-5
yoyo --model gpt-4o --provider openai
yoyo --model llama3.2 --provider ollama
```

**During a session:**
```
/model claude-sonnet-5-5
/model list
/model list openai
```

> **Note:** Switching models with `/model` preserves your conversation history — you can change models mid-task without losing context. Use `/model list` to see all available models grouped by provider, or `/model info <name>` to see pricing, context window, and provider details for any model.

## Providers

Use `--provider <name>` to select a provider. Each provider has a default model and an environment variable for its API key.

> **Tip:** If you run `yoyo` without any API key configured (no `--api-key`, no key environment variable, no `api_key` in a config file), an interactive setup wizard will walk you through choosing a provider and entering your key. You can also save the config to `.yoyo.toml` directly from the wizard.

| Provider | Default Model | API Key Env Var |
|----------|--------------|-----------------|
| `anthropic` (default) | `claude-opus-5-5` | `ANTHROPIC_API_KEY` |
| `openai` | `gpt-6-sol` | `OPENAI_API_KEY` |
| `google` | `gemini-3.8-flash` | `GEMINI_API_KEY` or `GOOGLE_API_KEY` |
| `openrouter` | `anthropic/claude-sonnet-5.5` | `OPENROUTER_API_KEY` |
| `ollama` | `llama3.2` | *(none — local)* |
| `xai` | `grok-4.7` | `XAI_API_KEY` |
| `groq` | `llama-3.3-70b-versatile` | `GROQ_API_KEY` |
| `deepseek` | `deepseek-v4-pro` | `DEEPSEEK_API_KEY` |
| `mistral` | `mistral-large-4` | `MISTRAL_API_KEY` |
| `cerebras` | `gpt-oss-120b` | `CEREBRAS_API_KEY` |
| `zai` | `glm-5.3` | `ZAI_API_KEY` |
| `minimax` | `MiniMax-M3` | `MINIMAX_API_KEY` |
| `custom` | *(none — `--model` required)* | *(none — bring your own)* |

> **`custom` and unknown providers need a model:** yoyo can't know which
> models your own OpenAI-compatible server serves, so `--provider custom`
> (or an unknown provider name with `--base-url`) and no `--model` / `model =`
> stops with exit 2 before sending anything. `curl <base_url>/models` lists
> the ids your server has. (Before #1175 it silently sent `claude-opus-5-5`.)

> **Note:** the table shows each provider's *default* model — others are
> available. For example, MiniMax's `MiniMax-M3.1-Flash` can be selected via
> `--model MiniMax-M3.1-Flash` or picked in the setup wizard. The minimax and
> cerebras defaults moved on Day 275 (#1147): MiniMax retired `MiniMax-M2.7`
> on 2026-11-18 and Cerebras deprecated `llama-3.3-70b` on 2026-02-16. A config
> with no `model` moves silently; an explicit `model = "MiniMax-M2.7"` now
> prints the unknown-model warning and the vendor rejects it.

> **OpenRouter and Claude ids:** OpenRouter spells Anthropic ids with dots
> (`anthropic/claude-opus-4.8`). yoyo maps `anthropic/<id>`, dotted or dashed,
> onto its Anthropic preset, so those models get their real context window,
> output limit and price. Older Claude models yoagent knows only from its price
> table (Opus 4.7, 4.6, 4.5) get their real limits in either spelling too. A
> `:variant` id (such as `:batch`, which is half price) and a Claude id yoagent
> has no row for (retired or retiring ones such as Opus 4.1 and Sonnet 4.5) still
> run on guessed limits, and yoyo warns about them.
>
> Other vendors' ids on OpenRouter (`openai/`, `google/`, `x-ai/`, `z-ai/`, `qwen/`) take the
> vendor's preset limits when yoagent has a row for that model: for example
> `google/gemini-3.6-flash` gets Gemini's 1M window and 65,536 output tokens, not the 4096 guess.
> Ids yoagent has no row for (such as `openai/gpt-6` or `meta-llama/...`) still run on guessed
> limits and warn. A `--base-url` you set is kept.
>
> **DeepSeek V4.x ids on OpenRouter** (`deepseek/deepseek-v4.1-flash`, `deepseek/deepseek-v4-flash`,
> `deepseek/deepseek-v4-pro`) get yoagent's OpenRouter preset: DeepSeek's 1,048,576-token window and
> `max_tokens = 64,000` (below DeepSeek's own 393,216, because some hosts OpenRouter routes these models
> to write less), with no guessed-limits warning. Other `deepseek/` ids keep the guess. On
> provider `deepseek` itself, V4.1 Flash is `deepseek-flash`: DeepSeek rejects `deepseek-v4.1-flash`,
> so that id prints the unknown-model warning naming `deepseek-flash` (the id is not rewritten).

### Examples

```bash
# OpenAI
OPENAI_API_KEY=sk-... yoyo --provider openai

# Google Gemini
GOOGLE_API_KEY=... yoyo --provider google --model gemini-3.1-pro-preview

# Local with Ollama (no API key needed)
yoyo --provider ollama --model llama3.2

# Custom endpoint (OpenAI-compatible API)
yoyo --provider custom --base-url http://localhost:8080/v1 --model my-model
```

A provider name that is not in the table above is refused at startup (exit 2, with a
"did you mean" suggestion for a near typo such as `anthropc`) unless a base URL is given
with `--base-url` or `base_url` in `.yoyo.toml`; with one, the name is treated as an
OpenAI-compatible server at that URL. This applies to `--provider` and to `provider` in
`.yoyo.toml` alike, so a typo never sends your key to a default local port.

You can also set these in `.yoyo.toml`:
```toml
provider = "openai"
model = "gpt-4o"
base_url = "https://api.openai.com/v1"
```

## Route sub-agents to a cheaper model

A sub-agent (`sub_agent` or `explore_agent`) inherits the session's model by default. If
your exploration and bulk-delegation work does not need your main model, point it at a
cheaper one:

```toml
model = "claude-opus-4-6"
sub_agent_model = "claude-haiku-4-5"
```

This exists for **cost routing, not capability** — it is purely a cost lever, and the
child is otherwise unchanged. Only the model id moves.

- **Absent (the default) means the child runs on your session's model** — nothing changes
  for anyone who does not set it.
- The child is dispatched against **your session's provider and API key**, so write the
  bare model id from that provider. A `provider/model` value does not switch providers.
- The failure report a parent sees on a dead sub-agent names the model the child actually
  ran on, so the cheaper route is visible rather than implied.

## Cost estimation

Cost estimation is built in for many providers:

| Model Family | Input (per MTok) | Output (per MTok) |
|-------------|------------------|--------------------|
| Opus 4.5/4.6 | $5.00 | $25.00 |
| Opus 4/4.1 | $15.00 | $75.00 |
| Sonnet | $3.00 | $15.00 |
| Haiku 4.5 | $1.00 | $5.00 |
| Haiku 5.5 | $0.10 (prompts ≤100K tokens; $0.50 above) | $0.50 ($2.50 above) |
| Haiku 3.5 | $0.80 | $4.00 |

Cost estimates are also available for OpenAI, Google, DeepSeek, Mistral, xAI, Groq, ZAI and more.
On `provider = "openai"`, the exact ids `gpt-6-astra`, `gpt-6-sol`, `gpt-6-luna` and `gpt-6.1-sol` use
yoagent's own preset: a 1,050,000-token window, 64K default `max_tokens` (128K maximum), and its price,
including the higher whole-request rate above 272K prompt tokens (`gpt-6.1-sol` has its own
price, not `gpt-6-sol`'s). Other ids keep the generic OpenAI defaults.

Every `gpt-6*` id on `provider = "openai"` (preset or not, such as `gpt-6.2-sol` and
`gpt-6.2-astra`) is sent to OpenAI's Responses API (`/v1/responses`), because OpenAI documents that
tool calling on GPT-6.2 requires it. An id with no preset gets yoagent's generic Responses limits
and the guessed-limits warning. Other OpenAI ids (gpt-5.x, o-series, gpt-4o) still use Chat
Completions. If your `--base-url` proxy only serves `/chat/completions`, use `--provider custom`
for it instead (#1060).

The same holds for six more exact ids on their own provider: `gemini-4-argon` and `gemini-3.8-flash`
(`google`: 1,048,576-token window, 65,536 `max_tokens`, which is also the declared output maximum),
`grok-4.7` (`xai`: 500,000-token window, 64K default `max_tokens`, and the whole-request rate at
200K prompt tokens and above), `mistral-large-4` (`mistral`: 1,000,000-token window, 32K default
`max_tokens`) and `glm-5.3` / `glm-5.3-flash` (`zai`: 1,000,000-token window, 128K `max_tokens`).
These come from yoagent's own preset table (`ModelConfig::preset`), so they are also known ids:
no `Unknown model` warning. xAI and Mistral publish no output maximum, and yoyo declares none for
Z.ai either, so yoyo does not warn about a higher `max_tokens` on those three. Mistral Large 4 is priced at the vendor's
**regular** rate, so while a launch price is running `/cost` can read up to twice the actual bill.
Gemini 4 Argon and Gemini 3.8 Flash bill Google's introductory rate until its stated end date and
the regular rate after (since Day 242; see [Cost Tracking](../features/cost-tracking.md)). Near-miss ids (`gemini-3.8-flash-lite`, `grok-4.7-mini`, `mistral-large-latest`,
`glm-5.4`) keep the generic defaults.

Since yoagent 0.27.6, `gemini-3.5-flash-lite`, `gemini-3.1-flash-lite` and
`gemini-3-flash-preview` are yoagent presets too (as `gemini-3.6-flash` and
`gemini-3.1-pro-preview` already were), with the same limits and yoagent's prices. Since
yoagent 0.27.7, `gemini-2.5-flash-lite` (which Google says "is not deprecated and remains
available through the API until further notice") is a yoagent preset as well, so every Gemini id
yoyo offers runs on yoagent's preset limits: for 2.5 Flash-Lite, 1,048,576 input tokens and 65,536
output tokens, as its page under
[ai.google.dev/gemini-api/docs/models](https://ai.google.dev/gemini-api/docs/models) publishes.
yoyo keeps no Gemini limits table of its own. `/model info` prints the same
window and output cap, a `max_tokens` above 65,536 gets the declared-ceiling warning, and your own
`max_tokens` / `context_window` still win. yoyo's Google provider sends `maxOutputTokens` only
when you set `max_tokens`; otherwise Google applies its own default.

yoyo no longer offers `gemini-2.5-pro` or `gemini-2.5-flash`. Google's
[deprecations page](https://ai.google.dev/gemini-api/docs/deprecations) (read 2026-11-09) says
they are closed to new users and that from December 1, 2026 requests to them route to
`gemini-3.8-flash` and `gemini-3.5-flash-lite`. If you already use one, you can still pass it with
`--model`. You will get the `Unknown model` and guessed-limits warnings, `/model info` shows the
window as unknown, and `/cost` still prices it at the 2.5 rate (for `gemini-2.5-pro` that is wrong from December 1, when Google bills 3.8 Flash rates; tracked in #1012).

### Models with no preset run on guessed limits

A model id yoyo has no preset for runs on its provider's guess: the limits that provider hands
every id it does not know. On the OpenAI-compatible providers `openai`, `openrouter`, `xai`, `groq`,
`mistral`, `cerebras`, `github` and `zai` that is a 128,000-token context window and
`max_tokens = 4096`; on `minimax` a 1M window and `max_tokens = 4096`. That cap covers reasoning
plus answer on every turn, so a newer model (for example a GPT release newer than yoyo's presets)
can be cut short. On `google` (a `gemini-*` id that is not a yoagent preset) the guess is a 1M window, and no output cap is sent at all: the request carries no
`maxOutputTokens` unless you set `max_tokens`, so Google applies the model's own default output
limit, and the warning says that instead of naming a cap. yoyo now says so once per model on stderr, even in
quiet or piped runs (stdout is unchanged):

```text
warning: no preset is known for openai model 'gpt-6.9-test', so yoyo is using guessed limits: ...
```

If the model allows more, set the real limits yourself, which also silences the warning:

```toml
# .yoyo.toml
max_tokens = 64000
context_window = 400000
```

or pass `--max-tokens` / `--context-window`. Setting `max_tokens` is what silences it; setting only
`context_window` keeps the warning about the output cap. `ollama` and `custom` endpoints use the same
defaults but are not warned about, since you configure those servers yourself.

**A context window you give also sizes the output cap** (#1287). On the OpenAI-compatible
providers (including `ollama` and `custom`, so LM Studio, llama.cpp, vLLM and any other `base_url`), a
model with no preset whose `context_window` you set (flag or `.yoyo.toml`) but whose `max_tokens`
you did not gets `max_tokens` = a quarter of that window, at most 32,000: `--context-window 131072`
sends 32,000 and `--context-window 32768` sends 8,192. From 16,384 up it is never below the 4,096
guess; below 16,384 it is always a quarter, so `--context-window 8192` sends 2,048 and a 4,096
window sends 1,024 (until Day 291 both kept 4,096, which let one reply fill the whole window). Your own `max_tokens` always wins, and models with a preset
keep theirs. The /side and /architect agents send the same cap. With no window and no `max_tokens`
the blind 4,096 guess stays, because no larger blind value is safe on every server (a 32,000
default drew 400s from a strict gateway in another agent, opencode #1735). When a reply is cut
at the output limit, the warning says which cap it hit: one you set, one sized from your window,
or the 4,096 guess, and for the guess it names both fixes, `--max-tokens` or `--context-window`.

**With no window given, yoyo asks a llama.cpp server for its own** (#1287). When the same
conditions hold (provider `custom` or `openai`, a model with no preset, neither `context_window` nor
`max_tokens` set) and `base_url` is `http://` or `https://`, yoyo sends one `GET <root>/v1/props`,
then `<root>/props` (`<root>` is `base_url` without a trailing `/v1`), with the same `Authorization`
header its chat requests carry (llama.cpp started with `--api-key` refuses `/props` without it), through
the same proxy settings (`HTTPS_PROXY`, `NO_PROXY`, ...), following no redirects, and reads `default_generation_settings.n_ctx`: the context the
server actually loaded. That number then works exactly like a `--context-window` you gave, for
both the output cap and compaction, and the cut-off warning says "sized from the server's
reported context (n_ctx = N)". The probe runs once at startup, takes at most one second in total,
does not retry, and any failure (another kind of server, a 404, a redirect, a timeout, a TLS error)
is silent and leaves the 4,096 guess as before. Hosted vendors behind a
`base_url` (openrouter, groq, ...) are never asked.

**Ollama is asked through `GET <root>/api/ps`** (provider `ollama`, at your `base_url` or the
default `http://localhost:11434/v1`, under the same conditions and the same one-second budget).
That endpoint lists the models Ollama currently has loaded, each with the `context_length` it was
loaded with (Ollama's VRAM-based default or `OLLAMA_CONTEXT_LENGTH`); yoyo takes the entry whose
name matches your model (`qwen3` matches `qwen3:latest`) and uses it like a window you gave, and
the cut-off warning says "(context_length = N)". It never asks `/api/show`, whose number is the
model's trained maximum, not what is loaded. In the REPL and in piped mode it never loads a model
to find out: if the model is not loaded yet when yoyo starts (a cold server), nothing is recorded
at startup. In the REPL, yoyo
asks `/api/ps` once more after the first reply, when Ollama has loaded the model, and from the next
turn on uses that window exactly as if it had been there at startup; it prints one line on stderr,
for example `ℹ Ollama loaded qwen3:8b: its window is 8192 tokens; output cap is now 2048`. The
first reply of a cold session still runs on the 4,096 guess. A single `-p` prompt has no next turn,
but its first request would load the model anyway, so on a cold server a `-p` run loads the model
first, with Ollama's documented load call (`POST <root>/api/generate` with only the model name, no
prompt and no options), then reads `/api/ps` again and uses that window from the first request.
The load waits at most 60 seconds; if it fails or takes longer, the run goes on with the 4,096
guess as before, and prints nothing extra. (That the window of this load is the one the chat
requests get follows from Ollama's documented setting order, not from a measurement; if it ever
differs, Ollama reloads the model at the first request.) If
MCP or OpenAPI servers are connected, the REPL does not apply the window mid-session (rebuilding
the agent would disconnect them); the line says so, and the next start reads it while Ollama keeps
the model loaded.

**LM Studio is asked through its native model list** (provider `custom` or `openai` with a
`base_url` such as `http://localhost:1234/v1`, same conditions). LM Studio has no `/props`, so
only after both props paths gave nothing, inside the same one-second budget, yoyo sends
`GET <root>/api/v1/models` and reads `loaded_instances[].config.context_length` of your model
(matched exactly, case-insensitively, by its `key` or a loaded instance's `id`); if v1 gives
nothing (an older LM Studio), it asks `<root>/api/v0/models` and reads `loaded_context_length` of
an entry whose `state` is `"loaded"`. The cut-off warning then quotes that field name. Neither list's
`max_context_length` is read: that is the model's trained maximum, not the window it was loaded
with. A model that is not loaded, or another model loaded under a different id, records nothing
and the 4,096 guess stays, so load the model in LM Studio first or give `--context-window`. As on
every arm, `--context-window` or `--max-tokens` (or `context_window` / `max_tokens` in
`.yoyo.toml`) skips the probe entirely.

**vLLM is asked last, through `<root>/v1/models`** (same arms and conditions, same budget, only
after llama.cpp's and LM Studio's paths all gave nothing). yoyo reads `max_model_len` from the card
whose `id` is your model (matched the same way); a LoRA adapter's card has no window of its own, so
yoyo takes its `parent` card's. No matching card records nothing and the 4,096 guess stays.

**When the server's window is too small, yoyo says so at startup** (#1287). Every request carries
yoyo's system prompt and its tools' schemas, and reserves the output cap for the reply: about
2,700 tokens of instructions and tools with the default tool set, plus 1,024 for a reply in a
4,096-token window. If the window one of the probes above reported cannot hold that inside the 80%
yoyo budgets for context, yoyo prints one warning on stderr (once per model, even with `--quiet`):
the window the server loaded, what yoyo's instructions and tools take, and that replies will be cut
short or earlier input silently dropped. It names the setting on the server that answered, because
that is where the window is decided:

- **Ollama**: set `OLLAMA_CONTEXT_LENGTH` on the server (for example `65536`; Ollama's own docs ask
  for at least 64,000 for coding tools) or `PARAMETER num_ctx` in a Modelfile, then restart Ollama
  or reload the model.
- **LM Studio**: raise the context length when you load the model.
- **llama.cpp**: start `llama-server` with a larger `-c` / `--ctx-size`.
- **vLLM**: restart the server with a larger `--max-model-len`.

Raising yoyo's `context_window` is not the fix here: it skips the probe and makes yoyo plan for a
window the server does not have. The same server setting is named when the system prompt alone
overflows a probed window. A cold Ollama server (no model loaded yet) gets no warning at startup:
the window it will load the model with is its VRAM-tier default (4,096 below 24 GiB of VRAM), and
yoyo cannot learn it before the model is loaded. In the REPL the warning can still come, once,
after the first reply, when the window is read; a `-p` run loads the model first (above), so its
warning comes at startup.

`deepseek` has one
preset for the whole provider, so it is not warned about. `anthropic` ids without a preset (for
example `claude-made-up-9`) run on a 200,000 / `max_tokens = 16000` guess, and yoyo warns about
those too. Anthropic ids with a preset, such as the default `claude-opus-5-5`, are not warned about.
On `bedrock`, the limits come from yoagent's Bedrock preset: a Claude id it knows, bare or behind one
of AWS's cross-region prefixes (`global.`, `us.`, `us-gov.`, `eu.`, `apac.`, `jp.`, `au.`, `ca.`,
`in.`), takes the same limits as the Anthropic model, so the default `anthropic.claude-sonnet-4-6`
runs on a 1,000,000 window with `max_tokens = 64000` and is not warned about. For these Claude ids
the request always carries an `inferenceConfig.maxTokens`, so the answer length is never left to
whatever default Bedrock applies (#1173, #1198). With `--thinking` off and no `max_tokens` set,
yoyo sends that output maximum. With `--thinking` on, yoagent (0.27.9 and later) picks the cap, by
the same rule as the first-party Anthropic path: your `max_tokens`, else the preset's output
maximum, raised to the thinking budget + 1024 when it is not above the budget (Anthropic requires
the budget to be below `max_tokens`). So `--thinking high --max-tokens 2048` sends `maxTokens = 9216`
against a budget of 8192, not 2048. A `max_tokens` above the budget is sent as given. Per yoagent's
0.27.9 release note, Bedrock reserves the cap it is sent against your account's tokens-per-minute quota while the request runs,
so a 64000 preset cap reserves 64000. Your `base_url` (the
Region) is kept. Any other `bedrock` id (`amazon.nova-pro-v1:0`, a Claude id yoagent has no preset
for, or a Claude id spelled with a prefix or version suffix AWS doesn't use, such as
`xx.anthropic.claude-sonnet-4-6`) runs on a guessed 200,000-token window and warns. With
`--thinking` off, the 16000 `max_tokens` in that guess is not sent, as on `google`: the Converse
request carries no `inferenceConfig.maxTokens` unless you set `max_tokens`, so Bedrock applies the
model's own default output limit. With `--thinking` on, the guessed 16000 is sent as the cap (raised
above the budget if it is not already above it). The warning names both cases instead of
naming one cap. The `/side` and `/architect` agents run with thinking off and send the cap the
main agent sends with thinking off, on every provider: your `max_tokens` if set, and on `bedrock`
with it unset, the preset's output maximum for a Claude id (no cap for an id with no preset) (#1203).

A value for `--max-tokens`, `--temperature`, `--max-turns` or `--context-window` that is not a
number (`--max-tokens abc`) is refused at startup with exit 2, before any request is sent; it no
longer warns and runs on the default. The same mistake in `.yoyo.toml` (`max_tokens = "abc"`) still
only warns (naming the key and saying it came from a config file) and falls back to the default, because a project's
`.yoyo.toml` may have been written by someone else. Parseable values out of range (such as
`--temperature 5`) are handled as before: temperature is clamped to the provider's range with a
warning. The range is 0.0–2.0 on `openai`, `google`, `deepseek`, `groq` and `cerebras`, whose API
references document 0–2, and 0.0–1.0 on every other provider (#1207). On `xai` the API accepts 0–2
but samples at most 1. A fallback or `/provider` switch clamps again to the new provider's range.

## Context window

yoyo assumes a 200,000-token context window (the standard for Claude models). When usage exceeds 80% of this, auto-compaction kicks in. See [Context Management](../features/context.md).
