# openhuman-copilot

OpenAI-compatible adapter that routes [openhuman-core](https://tinyhumans.gitbook.io/openhuman)'s
chat completions through the official [GitHub Copilot SDK](https://github.com/github/copilot-sdk).

Designed to run headless on a Raspberry Pi (aarch64), bound to loopback, fronted
by the OpenHuman JSON-RPC server on Tailscale. Lets you use your existing
**GitHub Copilot Enterprise** subscription as the LLM backend without modifying
upstream OpenHuman.

> Status: **Technical Preview.** The Copilot SDK is pre-1.0 (`0.0.0-dev`). We pin to a specific commit; expect breakage on bumps.

## Architecture

```
openhuman-core (TinyHumans desktop/headless)        Raspberry Pi
  │  POST /v1/chat/completions                      ┌──────────────────┐
  │  Bearer <static>                                │ openhuman-copilot │
  │  → 127.0.0.1:9000   ───────────────────────────►│  (this crate)    │
  │                                                 │      │           │
  │  ◄─── OpenAI-shaped response / SSE              │      ▼           │
  └─────────────────────────────────────────────────│ github-copilot-  │
                                                    │       sdk        │
                                                    │      │           │
                                                    │      ▼           │
                                                    │ copilot CLI ──── │ → api.githubcopilot.com
                                                    └──────────────────┘
```

Key design choices:

- **No fork of OpenHuman.** Upstream's `inference_url` + `api_key` config is the escape hatch.
- **Loopback only.** Adapter never binds to Tailscale; OpenHuman is the front door.
- **Stateless per-request.** A fresh SDK session is spawned for every request — OpenHuman replays the full history each call anyway.
- **Prompt-guided tool calling.** v1 declares no native tool calling; OpenHuman embeds tool schemas in the prompt and parses the assistant's structured replies. Phase 7 (stretch) bridges to native tool calls.

## Build

### On the same host

```bash
cargo build --release
```

### Cross-compile for Pi (aarch64)

```bash
./scripts/build-aarch64.sh
# or, bundle the Copilot CLI into the binary:
./scripts/build-aarch64.sh --embedded-cli 0.1.5
```

## Deploy on the Pi

```bash
scp target/aarch64-unknown-linux-gnu/release/openhuman-copilot \
    deploy/openhuman-copilot.service \
    deploy/openhuman-copilot.env.example \
    deploy/install.sh \
    pi@host:/tmp/install/

ssh pi@host
cd /tmp/install && sudo bash install.sh ./openhuman-copilot

# Edit the env file and set OPENHUMAN_COPILOT_API_KEY:
sudo $EDITOR /etc/openhuman-copilot/openhuman-copilot.env

# Sign in to Copilot as the service user (one-time):
sudo -u openhuman HOME=/var/lib/openhuman-copilot copilot
# then `/login` inside the TUI

# Start:
sudo systemctl enable --now openhuman-copilot.service
sudo journalctl -u openhuman-copilot -f
```

## Configure OpenHuman to use the adapter

In `~/.openhuman/<user-id>/config.toml` on the Pi:

```toml
inference_url = "http://127.0.0.1:9000/v1"
api_key       = "<same value as OPENHUMAN_COPILOT_API_KEY>"
default_model = "gpt-4o"
```

## Endpoints

| Method | Path                    | Purpose                                                  |
| ------ | ----------------------- | -------------------------------------------------------- |
| GET    | `/health`               | Pings the Copilot SDK. 200 OK / 503 if SDK is unhealthy. |
| GET    | `/v1/models`            | Static informational list of supported Copilot models.   |
| POST   | `/v1/chat/completions`  | Bearer-auth OpenAI-shaped chat completions (stream OK).  |

## Smoke test

```bash
export OPENHUMAN_COPILOT_API_KEY=...   # same value as in the env file
./examples/probe.sh
```

## Environment variables

| Variable                                  | Required | Default                       | Notes                                          |
| ----------------------------------------- | -------- | ----------------------------- | ---------------------------------------------- |
| `OPENHUMAN_COPILOT_BIND`                  | no       | `127.0.0.1:9000`              | Never bind to a Tailscale address directly.    |
| `OPENHUMAN_COPILOT_API_KEY`               | **yes**  | —                             | Static bearer; ≥ 16 chars.                     |
| `OPENHUMAN_COPILOT_DEFAULT_MODEL`         | no       | `gpt-4o`                      | Used when request `model` is empty.            |
| `OPENHUMAN_COPILOT_MODEL_ALIASES`         | no       | OpenHuman tier defaults       | Comma-separated `alias=real` pairs.            |
| `OPENHUMAN_COPILOT_REQUEST_TIMEOUT_SECS`  | no       | `180`                         | Per-request hard limit.                        |
| `OPENHUMAN_COPILOT_LOG`                   | no       | `info` mix                    | `tracing-subscriber` EnvFilter syntax.         |
| `COPILOT_CLI_PATH`                        | no       | resolver / embedded / `$PATH` | Explicit copilot CLI binary path.              |

## License

MIT — see [LICENSE](./LICENSE).
