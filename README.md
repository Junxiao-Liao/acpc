# acpc

`acpc` is a generic, config-only multi-harness ACP client and pure-ACP message-passing meta-harness over one Rust core (`acpc-core`), shipping a full-screen `ratatui` TUI (with `--plain` line fallback), a Rust `host-server`, a React Web PWA, and an Electron desktop app.

## Configuration

A registry JSON file names the harnesses acpc may launch. Direct stdio entries run an already installed command without a shell:

```json
{
  "harnesses": {
    "local-agent": {
      "transport": "stdio",
      "command": "/opt/agent/bin/acp-agent",
      "args": ["--serve"],
      "env": {}
    }
  }
}
```

Remote entries connect to an explicit endpoint and working directory:

```json
{
  "harnesses": {
    "remote-agent": {
      "transport": "remote",
      "endpoint": "https://example.invalid/acp",
      "cwd": "/work/project"
    }
  }
}
```

Registry-backed entries pin one exact agent release from a local catalog export. The operator chooses the release and distribution. acpc does not download archives in this version.

```json
{
  "catalog": "catalog.json",
  "harnesses": {
    "pinned-agent": {
      "transport": "registry",
      "agent_id": "example-agent",
      "version": "1.2.3",
      "distribution": "npx",
      "args": [],
      "env": {}
    }
  }
}
```

For `npx` and `uvx`, the catalog supplies the package launch metadata and acpc invokes the preinstalled `npx` or `uvx` runtime with exact package pins. Package pins embedded in the catalog must match the configured release.

For preinstalled binary distributions, place the verified files in an operator-controlled root and pin the executable digest in the harness entry:

```json
{
  "catalog": "catalog.json",
  "harnesses": {
    "pinned-binary": {
      "transport": "registry",
      "agent_id": "example-agent",
      "version": "1.2.3",
      "distribution": "binary",
      "binary_root": "vendor/example-agent/1.2.3",
      "sha256": "64 lowercase hex digits go here"
    }
  }
}
```

The digest is checked when configuration is loaded and again immediately before launch. This does not protect against a same-user operator racing file replacement; keep binary roots appropriately owned.

## Use

```sh
acpc --registry registry.json --harness local-agent --cwd /path/to/project
```

Useful commands in the interactive terminal are `/switch <harness>`, `/model [query|id]`, `/research [quick|standard|deep] <topic>`, `/login`, `/cancel-turn`, `/cancel`, `/approve`, `/deny`, `/always-this-session`, `/answer <JSON object>`, `/decline`, `/help`, and `/quit`. On an interactive TTY, `acpc` launches a full-screen `ratatui` terminal UI with rounded split panes (transcript with reserved scrollbar rail plus live worker/usage pane), composer history (`Up`/`Down`), and overlays (`Ctrl+K` model search, `Ctrl+S` harness switch, `Ctrl+W` workers pane, `Ctrl+H` help); pass `--plain` (or pipe stdio) for line-oriented mode. Pass `--remote-host <https-origin>` to open hosted Cloud Projects and Chats from the terminal, or `--bridge-host <https-origin>` (with `--bridge-token` or `ACPC_BRIDGE_TOKEN`) to expose a live local session as a remote-control Agentic Work. Registry edits are watched and reloaded live without interrupting running sessions; malformed replacements retain the last valid snapshot.

After the remote transport closes while the interactive terminal is idle, acpc makes up to three attempts to reattach to the same native session. It reuses affinity cookies in memory for the original endpoint, never creates a replacement session, and does not replay a prompt that was active at disconnect. If reconnect fails, use `--resume` once the harness is available again. Remote harnesses must advertise native session attachment.

Interactive ACP v2 sessions can present session-scoped, non-secret form requests. `/answer` submits a JSON object for the displayed form, while `/decline` and `/cancel` dismiss it. Do not enter credentials or other secrets in these forms. Only the sanitized request message is written to the local event ledger; submitted answers and requested schemas are not canonical events. URL-mode, request-scoped, and authentication elicitation are not yet supported; one-shot and automated sessions do not advertise form handling.

## Local host server

`acpc-host` exposes a narrow loopback HTTP API for sessions it launches or resumes. It is a single-operator local mode, not a sandbox, cloud chat service, or public API boundary. Requests require the per-launch bearer token supplied on the first stdin line, and workspace selection is confined to the configured root. Local agents retain the operator's access.

```sh
token="$(python -c 'import os; print(os.urandom(32).hex())')"
printf '%s\n' "$token" | acpc-host --registry registry.json --data-dir /path/to/acpc-data --workspace-root /path/to/workspaces --port 0
```

The process prints `Listening: http://127.0.0.1:<port>` after binding. Retain the token securely and send it as `Authorization: Bearer <token>`, with the exact loopback Host value. Do not pass the token as a command-line argument.

Desktop supervisors can add `--shutdown-on-stdin-eof` and keep stdin open after the token line. When the pipe closes, the host stops accepting connections, finishes in-flight session launches or closes, and stops live harness sessions before exiting. Session history stays on disk. Without the flag, closing stdin after the token has no effect.

`GET /api/sessions` is a read-only catalog of recent operator-owned local sessions, including sessions created outside the host server; entries can reference history outside the host workspace root without changing the resume boundary. `GET /api/harnesses` is a read-only catalog containing only sorted stdio harness identifiers as objects such as `{"id":"name"}`, never arguments, paths, environment, or tokens. `POST /api/harnesses/{id}/login` starts a configured harness login command on the host, and `GET`/`DELETE /api/harnesses/{id}/login/{attempt_id}` poll status (URL/device code without leaking env or secrets) or cancel it. `GET /api/skills` lists discovered `<name>/SKILL.md` packs (starter `visualization` and `office-docs` packs live under `skills/`). `POST /api/sessions` creates a session from `{"harness":"name","workspace":"relative/path"}`. Under `/api/sessions/{id}`, `POST /prompts` queues a turn, `POST /turns/{turn_id}/cancel` requests cancellation, `GET /decisions` lists open permission and form decisions, `GET /controls` reads advertised models/commands, `GET /models?q=...` searches models on input (returning guidance when empty), `POST /model` changes the session model, `DELETE /api/sessions/{id}` stops the host's live session without deleting its transcript, `POST /api/sessions/{id}/resume` attaches to a stored session with a resumable harness and a workspace under the configured root, and `POST /api/sessions/{id}/switch` switches an idle session to another local stdio harness.

Current TUI and host builds use advisory locks to prevent concurrent control of the same logical session on one machine. Read-only replay remains unleased. The lock requires a filesystem that supports it, and older builds do not participate.

Replay uses `?after_seq=0` on `/api/sessions/{id}/events` (JSON), `/stream` (SSE), or `/ws` (one event per WebSocket message). The WebSocket is read-only and accepts bearer credentials only in headers, not the URL or subprotocol. Browser clients can authenticate SSE through `fetch`.

### Hosted auth and catalog

`acpc-host --auth-config auth.json --port 0` starts the email-OTP API and optionally the cloud catalog. It binds only IPv4 loopback and does not open the local event store or expose local session control routes. It does not launch a harness unless the operator enables Secret Chats or durable hosted turns with `--secret-chat-runtime`. TLS termination, public ingress and trusted client-IP forwarding are not included. OTP challenges and authentication sessions disappear on restart.

```json
{
  "public_origin": "https://acpc.example.com",
  "allowlist": ["operator@example.com"],
  "signing_key_env": "ACPC_SIGNING_KEY",
  "sender": "otp@example.com",
  "delivery": {
    "kind": "smtp",
    "hostname": "smtp.example.com",
    "port": 465,
    "username_env": "ACPC_SMTP_USERNAME",
    "password_env": "ACPC_SMTP_PASSWORD",
    "ca_certificate": null
  },
  "cloud_database": null
}
```

Build catalog support with `cargo build -p acpc-host-server --features cloud-catalog` and set `cloud_database` to an absolute path in an operator-private persistent directory. `GET`, `POST`, and `PATCH` at `/api/cloud/projects` manage project metadata, instructions, and optional default harness/model; `GET`/`POST`/`DELETE` at `/api/cloud/projects/{id}/files` manage reference notes included in durable turn context. `GET` and `POST` at `/api/cloud/chats` list and create chats; `POST /api/cloud/chats/{id}/switch` records mid-session harness switches and `GET`/`POST /api/cloud/chats/{id}/research` runs `/research` with depth selection (`quick`/`standard`/`deep`) and retains evidence summaries. List responses are capped at 100 entries in strict descending `(created_at_ms, id)` order; pass `limit` between 1 and 100 and continue with `before=<created_at_ms>:<id>` until a page comes back empty. `GET /api/cloud/chats/{id}/events?after_seq=0` replays up to 96 events per page. `GET /api/cloud/catalog/changes` is an owner-scoped SSE invalidation stream carrying no payload or replay cursor.

Hosted mode also exposes owner-scoped, memory-only **Live Agentic Works** (excluded from the cloud database): local TUI or Desktop clients connect over authenticated WebSocket to `/api/remote-works/connect` (or `/ws`) to expose live local sessions, and Linux hosts with `--secret-chat-runtime` can also start server-hosted works via `POST /api/works`. Signed-in web/mobile clients list works at `GET /api/works` and interact through `/api/works/{id}/{events,stream,ws,prompts,turns/{turn_id}/cancel,permissions/{decision_id},forms/{decision_id},switch,model,models}` and `DELETE /api/works/{id}`. When `auth.json` configures optional `vapid` keys, `GET /api/push/vapid-key` and `POST`/`DELETE /api/push/subscribe` enable RFC 8291 (`aes128gcm`) + RFC 8292 VAPID Web Push alerts whenever a permission or form opens in a Secret Chat or Agentic Work.

On Linux, `--secret-chat-runtime` also enables `POST /api/cloud/chats/{id}/prompts`. Send `{"text":"Your prompt","after_seq":0}` for an empty chat; for later turns, send the latest sequence number. A stale cursor returns `409`; replay to catch up before retrying. Only one turn per Chat runs at a time in a host process, even with a temporary workspace. A competing request returns `409` without starting a second harness. Separate host processes still rely on the durable cursor check and, for persistent files, the workspace lease. Each turn uses a fresh offline container with the project instructions and up to four past turns as context. It commits the user prompt, final text answer and completion event together. Replay works without the runtime. `GET /api/cloud/chats/{id}/stream` provides cursor SSE using the same owner rules and `Last-Event-ID`/query maximum. `GET /api/cloud/chats/{id}/ws` carries the same replay over a read-only WebSocket, one canonical event per plain JSON text message; writes remain HTTP-only, any nonempty client message closes the socket, and both stream kinds share the same cursor rules, the 32-stream host-wide limit, and the close lifecycle. Streams contain only atomically committed batches, not live native tokens or pre-commit partial turns; revoked or expired authentication closes them within one second. Tool cards, harness switching, and native-state recovery are not implemented.

With catalog support built in, the runtime JSON may add an optional `workspace_root` pointing at an operator-private directory. It must be an absolute, already-canonical path with mode `0700` and no comma, colon, or backslash characters; startup validation rejects anything else. When configured, durable Cloud Chat turns only (not Secret Chats or the probe) mount a stable chat-scoped subdirectory at `/workspace` inside the offline container, so files the agent writes persist across turns and host restarts. The host takes an exclusive lease per chat and returns `409` while another turn holds it, and the container runs under a stable chat-scoped name so a failed launch cannot evict a predecessor. Durable files are independent of the database: workspace writes can persist even when a turn transcript fails, and there is no filesystem atomicity or rollback. The operator owns the root, is responsible for quotas and cleanup, and should choose a quota-bounded filesystem. This exposes no additional tools to the agent and changes nothing for Secret Chats; without `workspace_root`, `/workspace` remains a per-container tmpfs.

The referenced environment variables supply secrets without placing them in the configuration file. `delivery.kind` can also be `resend` or `brevo` with an `api_key_env` field. The browser flow uses a Secure, HttpOnly, SameSite=Lax session cookie; native clients without an Origin header can explicitly request the JWT value after OTP verification.

See the [deployment guide](deploy/README.md) for Docker Compose templates for a named Cloudflare Tunnel or zero-domain HTTPS ingress via Cloudflare Pages and Caddy. A browser client for this API lives in [web/README.md](web/README.md).

### Hosted runtime probe

On Linux, an operator can smoke-check a rootless Podman-backed ACP runtime without starting the host service:

```sh
acpc-host --check-hosted-runtime runtime.json
```

```json
{
  "podman": "/usr/bin/podman",
  "image": "sha256:0000000000000000000000000000000000000000000000000000000000000000",
  "command": "/usr/local/bin/python",
  "args": ["-u", "-c", "...ACP fixture..."]
}
```

Replace the example image ID with the full local `sha256:` image ID reported by `podman image inspect`. The probe requires a trusted Linux Podman installation configured for rootless execution. It starts one named container without network access, user-supplied mounts, or inherited credential variables; opens an ACP session at `/workspace`; and attempts exact-name cleanup on shutdown. The runtime also imposes a hard time limit. This probe does not enable hosted sessions and is not used by the local host or TUI.

### Secret Chats

On Linux, `--auth-config auth.json --secret-chat-runtime runtime.json` adds operator-hosted secret chats using the pinned offline runtime described above. The runtime image must already be local; containers receive no network, host credential environment, TTY, or host mounts.

Signed-in users can use `POST /api/secret-chats`, `GET /api/secret-chats/{id}/events?after_seq=`, `GET /api/secret-chats/{id}/stream`, `GET /api/secret-chats/{id}/ws`, `POST /api/secret-chats/{id}/prompts`, `POST /api/secret-chats/{id}/permissions/{decision_id}`, `POST /api/secret-chats/{id}/turns/{turn_id}/cancel`, `GET`/`POST /api/secret-chats/{id}/forms/{decision_id}`, and `DELETE /api/secret-chats/{id}`. Chats are memory-only canonical event logs, are not written to the hosted cloud database or local event files, expire after 90 seconds, and are capped at eight active chats across the host. Only the owning account can read, prompt, or close a chat; closing prevents later prompts. Secret streams use the same cursor and `Last-Event-ID` maximum as Cloud Chat streams, emit canonical events immediately, close when the chat closes or expires, and close within one second after authentication is revoked or expires. Secret WebSockets share the read-only replay shape and stream limit of Cloud Chat WebSockets. The permissions endpoint records the owning account's decision (`approve`, `deny`, `always_this_session`, or `cancel`) for a pending permission card; only the first valid decision is recorded, and repeated or late submissions receive an `already_resolved` or `unknown` acknowledgment without further effect. The cancel endpoint lets the owning account stop the active reply: it records one canonical cancel request and forwards `session/cancel` to the harness, never cancels a queued or different turn (reporting `{"requested":false}` instead), and leaves queued prompts unaffected. The forms endpoints let the owning account read a pending validated form schema (GET, 404 once resolved or absent) and submit `accept`/`decline`/`cancel` decisions; acpc validates submitted values and sends them to the harness without adding them to the decision events, and unsupported URL-mode elicitation fails closed. This slice provides JSON replay, cursor SSE and WebSocket replay, prompt submission and cancellation, owner permission decisions, and owner form resolution only. It does not provide durable chats, a remote control channel, public ingress, or a live public deployment.

## Desktop remote and local mode

For development, build the host and the local UI first, then open the unsigned desktop launcher: `cargo build --locked -p acpc-host-server && (cd web && npm ci && npm run build:desktop) && (cd desktop && npm ci && npm start)`. The launcher accepts only an HTTPS origin without a path or credentials, then loads the operator's hosted web application unchanged in a sandboxed window with no Node integration, no preload, no permissions, no downloads, and a fresh in-memory session per connection; top-level navigation away from the entered origin is blocked, while the hosted application keeps control of its own subresource policy. The hosted renderer is the same remote PWA and uses the same OTP cookie flow; it stays unprivileged, and the sidecar bearer token is never exposed to any renderer.

The launcher can also open local sessions: choose the registry JSON, a workspace folder, and a TUI data folder (the same directory the `acpc` TUI uses, or another existing directory), then `Open local sessions`. The desktop starts `acpc-host` as a sidecar with `--shutdown-on-stdin-eof`; quitting the app closes the pipe, and the host stops live harnesses before exiting while session history stays on disk. Local windows support starting, resuming, and stopping sessions, prompting (Enter to send, Shift+Enter for newline), live transcript and artifact previews, approvals, ACP v2 forms, turn cancellation, mid-session harness switching, search-on-input model selection, usage rollups, harness login flows, native OS notifications when unfocused, an optional live remote-control Agentic Works bridge to a hosted server, and viewing the main-process HTTPS-synced cloud Projects/Chats cache (strictly excluding Secret Chats and Agentic Works).

`npm run package` writes one unsigned portable package for the current platform and architecture under `desktop/dist`, including the host binary and the local UI. It is not signed, notarized, or installed, and it promises no update channel. On Linux, CI additionally verifies the packaged executable end to end (`npm run check:desktop`) against a loopback HTTPS fixture and the Python harness fixture, covering origin validation, certificate rejection, sandbox isolation, redirect and popup denial, hosted sign-in and sign-out, local session creation, prompting, replay, resume, and sidecar reaping.

## Automated delegation (1/2/3-tier)

Both one-shot (`--prompt`) and interactive sessions can delegate through explicitly configured harnesses when the operator opts in to automated downstream credentials:

```sh
acpc --registry registry.json --harness lead-agent --cwd /path/to/project --worker worker-agent --allow-automated-workers
```

A configured middle tier can be added with `--middle middle-agent`; it requires `--worker`. Downstream harnesses marked `"consumer_subscription": true` print an explicit Terms of Service warning before delegation. Downstream agents always use separate ACP sessions and connections even when levels share the same registry key; stdio entries use distinct processes, while remote entries can share a server.
