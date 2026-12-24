# Installation

## Requirements

- **Rust toolchain** — install from [rustup.rs](https://rustup.rs)
- **An API key** — from any supported provider (see [Providers](#providers) below)

## Install from crates.io

```bash
cargo install yoyo-agent
```

This installs the binary as `yoyo` in your PATH.

## Install from source

```bash
git clone https://github.com/yologdev/yoyo-evolve.git
cd yoyo-evolve
cargo build --release
```

The binary will be at `target/release/yoyo`.

## Run directly with Cargo

If you just want to try it:

```bash
cd yoyo-evolve
ANTHROPIC_API_KEY=sk-ant-... cargo run
```

## Providers

yoyo supports multiple AI providers out of the box. Use the `--provider` flag to select one:

| Provider | Flag | Default Model | Env Var |
|----------|------|---------------|---------|
| Anthropic (default) | `--provider anthropic` | `claude-opus-5-5` | `ANTHROPIC_API_KEY` |
| OpenAI | `--provider openai` | `gpt-6-sol` | `OPENAI_API_KEY` |
| Google/Gemini | `--provider google` | `gemini-3.8-flash` | `GEMINI_API_KEY` or `GOOGLE_API_KEY` |
| OpenRouter | `--provider openrouter` | `anthropic/claude-sonnet-5.5` | `OPENROUTER_API_KEY` |
| xAI | `--provider xai` | `grok-4.7` | `XAI_API_KEY` |
| Groq | `--provider groq` | `llama-3.3-70b-versatile` | `GROQ_API_KEY` |
| DeepSeek | `--provider deepseek` | `deepseek-v4-pro` | `DEEPSEEK_API_KEY` |
| Mistral | `--provider mistral` | `mistral-large-4` | `MISTRAL_API_KEY` |
| Cerebras | `--provider cerebras` | `gpt-oss-120b` | `CEREBRAS_API_KEY` |
| Ollama | `--provider ollama` | `llama3.2` | *(none needed)* |
| Custom | `--provider custom` | *(none)* | *(none needed)* |

**Ollama and custom providers don't require an API key.** yoyo will automatically connect to `http://localhost:11434/v1` for Ollama or `http://localhost:8080/v1` for custom providers. Override the endpoint with `--base-url`.

Examples:

```bash
# Anthropic (default)
ANTHROPIC_API_KEY=sk-ant-... yoyo

# OpenAI
OPENAI_API_KEY=sk-... yoyo --provider openai

# Google Gemini
GOOGLE_API_KEY=... yoyo --provider google

# Local Ollama (no API key needed)
yoyo --provider ollama --model llama3.2

# Custom OpenAI-compatible endpoint
yoyo --provider custom --base-url http://localhost:8080/v1 --model my-model
```

## Set your API key

yoyo resolves your API key in this order:

1. `--api-key` CLI flag (highest priority)
2. Provider-specific environment variable (e.g., `OPENAI_API_KEY` for `--provider openai`, `ANTHROPIC_API_KEY` for `--provider anthropic`)
3. `API_KEY` environment variable (generic fallback, for any provider)
4. `api_key` in config file (see below)

`ANTHROPIC_API_KEY` is only ever sent to the `anthropic` provider. Up to yoyo 0.4.0 it was also the fallback key for every other provider, so an Anthropic key in your shell went as a bearer token to ollama, a `--provider custom` proxy, OpenAI, Bedrock and so on whenever their own variable was unset. Now a provider that needs a key and has none stops with `No API key found` naming its own variable, and `ollama` / `custom` run with no key (#1170).

Set one of them:

```bash
# Via environment variable (recommended)
export ANTHROPIC_API_KEY=sk-ant-api03-...

# Or pass directly
yoyo --api-key sk-ant-api03-...
```

If no key is found via any method (and the provider requires one), yoyo will exit with an error message explaining what to do.

## Config file

yoyo supports a TOML-style config file so you don't have to pass flags every time. Config files are checked in this order (first found wins):

1. `.yoyo.toml` in the current directory (project-level)
2. `~/.yoyo.toml` (home directory shorthand)
3. `~/.config/yoyo/config.toml` (XDG user-level)

yoyo reads exactly one of these files; they are never merged. A project `.yoyo.toml` shadowing your home config is the intended layering and is silent, but if both `~/.yoyo.toml` and `~/.config/yoyo/config.toml` exist, every run warns once on stderr that the second is ignored, and `yoyo config get <key>` names a skipped file that sets the key. A value yoyo reads as unset (an empty or blank `model = ""`, a boolean that is not `true`/`false`/`yes`/`no`/`on`/`off`/`1`/`0`, a number that does not parse) is shown as such: `yoyo config get model` prints `model is not set: .yoyo.toml has model = "", which yoyo reads as unset (using default)`, and `yoyo config show` marks the line `(read as unset; using default)`. `provider = ""` and `thinking = ""` are not unset: without a `base_url` the first is refused as an unknown provider, and the second warns and runs at medium. When the run uses a different value than the one written, `config get` and `config show` name it after the line: `thinking = ""` and `thinking = "bogus"` show `(read as medium)`, `thinking = "x-high"` shows `(read as xhigh)` (`max` and `xhigh` are read as written since #1382; the model may still clamp them, with a note at startup), `temperature = 5` shows `(read as 1.0)` (the run clamps to the provider's range: 0.0–2.0 on `openai`, `google`, `deepseek`, `groq` and `cerebras`, 0.0–1.0 elsewhere, so with `provider = "openai"` it shows `(read as 2.0)` and `temperature = 1.5` is used as written), `max_auto_continues = 50` shows `(read as 20)`, a boolean synonym such as `yes` shows `(read as true)`, and an unknown or retired `provider` says startup refuses it unless a base URL is given.
**Example `.yoyo.toml`:**

```toml
# Model and provider
model = "claude-sonnet-5-5"
provider = "anthropic"
thinking = "medium"

# API key (env vars take priority over this)
api_key = "sk-ant-api03-..."

# Generation settings
max_tokens = 8192
max_turns = 50
# temperature = 0.7  # ignored (with a stderr note) on Claude 4.7+ and GPT-6, which take none
# An unparseable max_tokens / max_turns / temperature / context_window
# (e.g. "abc", -5) prints a warning on stderr and falls back to the default.

# Display settings
no_bell = false
hints = true      # false = no contextual tips after REPL turns
quiet = false
no_color = false
compact_start = false  # true = one-line REPL start, like --compact-start

# Run a command when a long prompt finishes (opt-in; empty/absent = disabled)
# notify_command = "notify-send 'yoyo' 'done'"
# Send desktop notifications through the terminal (OSC 9) instead (opt-in)
# notify_osc = true

# Custom endpoint (for ollama, proxies, etc.)
# base_url = "http://localhost:11434/v1"

# Permission rules for bash commands
[permissions]
allow = ["git *", "cargo *", "echo *"]
deny = ["rm -rf *", "sudo *"]

# Directory restrictions for file tools
[directories]
allow = ["./src", "./tests"]
deny = ["~/.ssh", "/etc"]
```

A key yoyo does not read (a typo such as `modle = "gpt-4o"`, or a misspelled section such as `[permisions]`) is not an error: the run goes ahead without it, and yoyo prints one stderr warning per such key naming the file, the line and the closest key it does read. Hook keys are top-level dotted keys (`hooks.pre.bash = "..."`); any spelling TOML reads as the same key (`[hooks.pre]` then `bash = "..."`, or an inline table) works too.

Settings such as `model`, `provider` and `base_url` follow TOML's rule: a top-level key goes **before the first `[section]` header**. Written under a header (`[permissions]` then `provider = "openai"`), the key belongs to that table, so yoyo does not use it as the setting and warns that it has no effect. Before this was fixed, such a line silently replaced the top-level value.

CLI flags always override config file values. For example, `--model gpt-4o` overrides `model = "claude-sonnet-5-5"` from the config file.

For more details on model configuration, see [Models](../configuration/models.md). For thinking levels, see [Thinking](../configuration/thinking.md).
