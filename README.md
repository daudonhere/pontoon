# pontoon

```
pontoon
    ‿‿
```

One OpenAI-compatible endpoint in front of the AI coding CLIs already installed
on your machine. Pontoon finds their providers and models, namespaces every
model id under `pontoon/`, and serves a single local API that any OpenAI client
can use.

The data direction is the opposite of a gateway: **Pontoon calls the CLIs; the
CLIs never call Pontoon.** Pontoon does not read OAuth tokens or keychains and
does not call provider APIs directly. It runs each request through the CLI you
already logged in to.

```
OpenAI client ──▶ http://127.0.0.1:8790/v1 ──▶ pontoon
                                                ├─▶ OpenCode local server (HTTP)
                                                ├─▶ kilocode run --format json
                                                ├─▶ claude -p --output-format stream-json
                                                ├─▶ codex exec --json
                                                └─▶ gemini -p --output-format stream-json
```

## Install

Requires Rust 1.85 or newer.

```sh
cargo build --release
install -m 755 target/release/pontoon ~/.local/bin/pontoon
```

## Quick start

```sh
pontoon start          # detect CLIs, create an API key, run in the background
pontoon list           # every `pontoon/...` model that was discovered
pontoon status         # endpoint + masked API key
pontoon status --show-key
```

Then point your OpenAI client at:

```
Base URL: http://127.0.0.1:8790/v1
API key:  sk-pontoon-...
```

Try it with curl:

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

## Safety model

- Binds to loopback only (`127.0.0.1`) by default.
- One local key (`sk-pontoon-...`), checked in constant time. Rotate with
  `pontoon refresh` or from the TUI.
- Chat only. File editing and shell tools are denied for OpenCode; command
  drivers pass read-only / plan flags where the CLI supports them.
- Working directories live under `~/.local/share/pontoon/workspace/`.
- Credentials are never copied out of the CLIs.

## Commands

| Command           | Purpose                                         |
| ----------------- | ----------------------------------------------- |
| `pontoon start`   | Start the daemon in the background              |
| `pontoon serve`   | Run the server in the foreground                |
| `pontoon stop`    | Stop the daemon                                 |
| `pontoon restart` | Stop and start                                  |
| `pontoon status`  | Endpoint, masked key, driver count              |
| `pontoon list`    | Discovered models (`--json`, `--all`)           |
| `pontoon detect`  | Installed CLIs, versions, auth hints            |
| `pontoon doctor`  | Check paths, key, daemon, and credentials       |
| `pontoon refresh` | Rotate the API key                              |
| `pontoon logs`    | Daemon log (`--follow` to stream)               |
| `pontoon top`     | Read-only terminal monitor, `k` rotates the key |

## HTTP API

| Method | Path                   | Notes                                  |
| ------ | ---------------------- | -------------------------------------- |
| GET    | `/v1/models`           | OpenAI model list, with Pontoon status |
| GET    | `/v1/models/{id}`      | Single model                           |
| POST   | `/v1/chat/completions` | Streaming and non-streaming            |
| GET    | `/health`              | Unauthenticated health check           |
| GET    | `/api/status`          | Snapshot used by `pontoon top`         |
| POST   | `/api/key/rotate`      | Rotate the key                         |

Authentication accepts `Authorization: Bearer <key>` and `x-api-key: <key>`.

## Configuration

Optional `~/.config/pontoon/pontoon.toml`:

```toml
host = "127.0.0.1"
port = 8790
models_ttl_secs = 60
request_timeout_secs = 300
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
`PONTOON_OPENCODE_URL`, `PONTOON_OPENCODE_PASSWORD`, and so on.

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
