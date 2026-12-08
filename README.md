<p align="center">
  <img src="./pontoon.webp" alt="pontoon" width="1200">
</p>

A terminal UI and local OpenAI-compatible endpoint in front of the AI coding
CLIs already installed on your machine. Pontoon finds their providers and
models, namespaces every model id under `pontoon/`, and lets you chat with any
of them from the terminal or through any OpenAI client.

The data direction is the opposite of a gateway: **Pontoon calls the CLIs; the
CLIs never call Pontoon.** Pontoon does not read OAuth tokens or keychains and
does not call provider APIs directly. It runs each request through the CLI you
already logged in to.

```
pontoon TUI ──┐
              ├──▶ http://127.0.0.1:8790/v1 ──▶ pontoon daemon ──▶ installed CLIs
OpenAI client ┘
```

## Install

Requires Rust 1.85 or newer.

```sh
git clone https://github.com/daudonhere/pontoon.git
cd pontoon
./scripts/install.sh
```

The script builds the release binary, installs it to `~/.local/bin/pontoon`,
and prints an installation summary. If `~/.local/bin` is not in your `PATH`,
add it to your shell profile.

Manual equivalent:

```sh
cargo build --release
install -m 755 target/release/pontoon ~/.local/bin/pontoon
```

## First run

```sh
pontoon
```

That is the whole command. On first run Pontoon:

1. creates a local API key,
2. starts the daemon in the background on `127.0.0.1:8790`,
3. discovers every installed CLI and its models,
4. opens the chat UI.

The UI is split into three parts:

- **header** — endpoint, masked key, total models, daemon status
- **left** — a live token-usage bar chart per model and a breakdown with total
  requests, tokens, average latency, today's usage, and per-model percentages
- **right** — bubble chat transcript, a multi-line message box, and a command
  palette that appears as soon as you type `/`

```
╭────────────────────────────────────────────────────────────────────╮
│endpoint : http://127.0.0.1:8790/v1                                   │
│key : sk-pontoon-example-key-shown-in-full                            │
│total models : 130    daemon : up                                     │
╰────────────────────────────────────────────────────────────────────╯
╭ usage · tokens by model · 48.2k tok ─────╮╭ chat ──────────────────╮
│    ███   ██                             ││· system                │
│    ███   ██                             ││  connected …            │
│    ███   ██                             ││                        │
│    ███   ██                             ││                     you│
│ oc/deep  kil/auto                       ││   explain this error   │
╰──────────────────────────────────────────╯│ pontoon                │
╭ breakdown ───────────────────────────────╮│ The trace shows …      │
│total 12 req   tokens 48.2k   avg 820ms   │╰────────────────────────╯
│● oc/deepseek-v4   58.0%   7 req · 31k tok│╭ commands ──────────────╮
│● kilo/auto        42.0%   5 req · 17k tok││/model  pick a model    │
│2026-12-08 12 req · 48.2k tok  uptime 92s ││/status daemon and key  │
╰──────────────────────────────────────────╯╰────────────────────────╯
╭ message ───────────────────────────────────────────────────────────╮
│› ▌  type a message or /help                                        │
╰────────────────────────────────────────────────────────────────────╯
enter send   ctrl+j newline   /help commands   ctrl+c quit
```

Keys: `Enter` send, `Ctrl+J` newline, `Up`/`Down` history, `PgUp`/`PgDn` scroll,
`Ctrl+O` opens the copy menu, `Ctrl+Y` copies the last response, `Ctrl+C` quits.
Typing `/` opens the command palette; `Tab` completes it.

Copying uses `wl-copy`, `xclip`, `xsel`, `pbcopy`, or `clip` when available, and
falls back to the terminal's OSC 52 clipboard sequence. `/copy` opens a menu for
the response, URL, API key, and model; `/copy url|key|model` copies directly.
The API key is shown in full in the header, so select it with the mouse or copy
it from the menu, and keep the terminal private.

## Slash commands

| Command        | What it does                                               |
| -------------- | ---------------------------------------------------------- |
| `/help`        | List every command and key binding                         |
| `/status`      | Daemon pid, uptime, models, traffic, masked key            |
| `/model`       | Open the model picker (type to filter, arrows, Enter)      |
| `/model <id>`  | Switch directly to a model id                              |
| `/models`      | List the discovered models                                 |
| `/key`         | Show the full local API key                                |
| `/copy [what]` | Open the copy menu, or copy `response`/`url`/`key`/`model` |
| `/config`      | Endpoint, current model, daemon state, masked key          |
| `/detect`      | Re-detect drivers and models                               |
| `/background`  | Keep the HTTP server running in the background             |
| `/start`       | Start the background daemon                                |
| `/stop`        | Stop the background daemon                                 |
| `/restart`     | Restart the daemon                                         |
| `/refresh`     | Rotate the API key                                         |
| `/clear`       | Clear the conversation                                     |
| `/quit`        | Leave the TUI                                              |

The daemon keeps running after the TUI exits so other clients stay connected.
Use `pontoon stop` or `/stop` when you want it gone.

## Model ids

A model id is `pontoon/<driver>/<model-leaf>`. When two providers inside one
driver expose the same leaf, the provider is kept:
`pontoon/<driver>/<provider>/<model>`.

```
pontoon/oc/deepseek-v4-flash:free
pontoon/oc/big-pickle
pontoon/kilo/kilo-auto/free
pontoon/claude/sonnet
```

The resolver also accepts `oc/big-pickle` without the prefix, and the old
`oc:` / `kilo:` spellings. Models from tools that are installed but not logged
in are still listed, with `needs_login` as their status.

Discovery lists what a tool advertises, not a health check. A listed model can
still reject a request because of quota, rate limits, or a provider outage.
Failed models are marked `error` after the request, and a model that produces no
output for `first_token_timeout_secs` (default 120) is stopped with a clear
error instead of waiting for the full request timeout.

## Use it from any OpenAI client

```sh
pontoon status --show-key
```

```
Base URL: http://127.0.0.1:8790/v1
API key:  sk-pontoon-...
```

```sh
KEY=$(pontoon status --show-key --json | python3 -c 'import json,sys;print(json.load(sys.stdin)["api_key"])')

curl http://127.0.0.1:8790/v1/chat/completions \
  -H "Authorization: Bearer $KEY" \
  -H 'Content-Type: application/json' \
  -d '{
    "model": "pontoon/kilo/kilo-auto/free",
    "messages": [{"role": "user", "content": "hello"}]
  }'
```

Streaming works with `"stream": true` (server-sent events).

## Supported tools

Drivers are data, not code. The catalog lives in
[`src/catalog/tools.toml`](src/catalog/tools.toml), and a user copy at
`~/.config/pontoon/tools.toml` can add or override entries without touching
Rust.

| Tool                                                                                             | Status in this version | How it is called                                       |
| ------------------------------------------------------------------------------------------------ | ---------------------- | ------------------------------------------------------ |
| OpenCode                                                                                         | verified               | local server at `~/.local/state/opencode/service.json` |
| Kilo Code                                                                                        | verified               | `kilocode run --format json`                           |
| Claude Code                                                                                      | cataloged              | `claude -p --output-format stream-json`                |
| Codex CLI                                                                                        | cataloged              | `codex exec --json`                                    |
| Gemini CLI                                                                                       | cataloged              | `gemini -p --output-format stream-json`                |
| Qwen Code                                                                                        | cataloged              | `qwen -p --output-format stream-json`                  |
| Crush, Aider                                                                                     | detected               | headless invocation not verified yet                   |
| Factory Droid, Amp, Pi, Oh My Pi, OpenClaw, jcode, Devin, Grok Build, ForgeCode, Copilot, Cursor | detected               | detection only                                         |

"Cataloged" means the flags come from the vendor's documented headless mode and
the driver is ready to use; the CLI still has to be installed and logged in.
"Detected" tools appear in `pontoon detect` but are not exposed as chat models
until a verified read-only invocation is added to the catalog.

Adding a tool should not require Rust changes: add a `[[tool]]` block with its
binaries, config paths, a model strategy, and a chat argument template.

## Command-line interface

The TUI is the default, but every operation is also scriptable:

| Command           | Purpose                                           |
| ----------------- | ------------------------------------------------- |
| `pontoon`         | Open the chat TUI (starts the daemon if needed)   |
| `pontoon start`   | Start the daemon in the background                |
| `pontoon serve`   | Run the server in the foreground                  |
| `pontoon stop`    | Stop the daemon                                   |
| `pontoon restart` | Stop and start                                    |
| `pontoon status`  | Endpoint, masked key, driver count                |
| `pontoon list`    | Discovered models (`--json`, `--all`)             |
| `pontoon detect`  | Installed CLIs, versions, auth hints              |
| `pontoon doctor`  | Check paths, key, daemon, and credentials         |
| `pontoon refresh` | Rotate the API key                                |
| `pontoon logs`    | Daemon log (`--follow` to stream)                 |
| `pontoon top`     | Read-only monitor (drivers, requests, throughput) |

## Safety model

- Binds to loopback only (`127.0.0.1`) by default.
- One local key (`sk-pontoon-...`), checked in constant time. Rotate with
  `/refresh`, `pontoon refresh`, or from the monitor.
- Chat only. File editing and shell tools are denied for OpenCode; command
  drivers pass read-only / plan flags where the CLI supports them.
- Working directories live under `~/.local/share/pontoon/workspace/`.
- Credentials are never copied out of the CLIs.

## HTTP API

| Method | Path                   | Notes                                  |
| ------ | ---------------------- | -------------------------------------- |
| GET    | `/v1/models`           | OpenAI model list, with Pontoon status |
| GET    | `/v1/models/{id}`      | Single model                           |
| POST   | `/v1/chat/completions` | Streaming and non-streaming            |
| GET    | `/health`              | Unauthenticated health check           |
| GET    | `/api/status`          | Snapshot used by the TUI               |
| GET    | `/api/metrics`         | Live usage metrics for the charts      |
| POST   | `/api/detect`          | Re-detect drivers and models           |
| POST   | `/api/key/rotate`      | Rotate the key                         |

Authentication accepts `Authorization: Bearer <key>` and `x-api-key: <key>`.

## Configuration

Optional `~/.config/pontoon/pontoon.toml`:

```toml
host = "127.0.0.1"
port = 8790
models_ttl_secs = 60
request_timeout_secs = 300
first_token_timeout_secs = 120
include_paid = false

[opencode]
deny_tools = true
exclude_providers = ["ollama"]
free_only_providers = ["tokenharbor"]

[tools.kilo]
timeout_secs = 300
```

Environment overrides use the `PONTOON_` prefix: `PONTOON_HOST`,
`PONTOON_PORT`, `PONTOON_API_KEY`, `PONTOON_INCLUDE_PAID`,
`PONTOON_FIRST_TOKEN_TIMEOUT_SECS`, `PONTOON_OPENCODE_URL`,
`PONTOON_OPENCODE_PASSWORD`, and so on.

Kilo models are limited to those Kilo marks free unless `include_paid = true`
(or `PONTOON_INCLUDE_PAID=1`).

## Files

| Path                                 | Contents                     |
| ------------------------------------ | ---------------------------- |
| `~/.config/pontoon/pontoon.toml`     | Configuration                |
| `~/.config/pontoon/tools.toml`       | User catalog overrides       |
| `~/.local/state/pontoon/api_key`     | API key (mode 0600)          |
| `~/.local/state/pontoon/pontoon.pid` | Daemon pid                   |
| `~/.local/state/pontoon/pontoon.log` | Background daemon log        |
| `~/.local/share/pontoon/workspace/`  | Per-tool working directories |
| `~/.cache/pontoon/`                  | Cache                        |

## Development

```sh
cargo test
cargo run -- detect
cargo run -- list
./scripts/check-size.sh     # every source file stays under 350 lines
```

The code is organized around a `Driver` trait with two implementations: an
OpenCode HTTP client and a generic subprocess driver driven entirely by the
catalog. Named parsers (`claude_stream`, `gemini_stream`, `codex_jsonl`,
`kilo_jsonl`, ...) translate each CLI's structured output into text deltas and
usage.

## License

Apache-2.0. See [LICENSE](LICENSE).
