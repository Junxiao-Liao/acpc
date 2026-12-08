# acpc

`acpc` is a local ACP harness client with a canonical SQLite event ledger, native-session import, bounded handoff switching, and explicit terminal approvals.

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

Useful commands in the interactive terminal are `/switch <harness>`, `/cancel-turn`, `/cancel`, `/approve`, `/deny`, `/always-this-session`, `/answer <JSON object>`, `/decline`, and `/quit`. Plain input submitted while a turn is active is queued. `/cancel-turn` cooperatively cancels the active turn. `/switch` and `/quit` are deferred until active and queued turns drain; once input is deferred or closed, pending approvals and input forms are cancelled because they can no longer be answered. Switching reloads the registry at that launch boundary; malformed replacements do not replace the last valid registry snapshot or interrupt the active harness.

Interactive ACP v2 sessions can present session-scoped, non-secret form requests. `/answer` submits a JSON object for the displayed form, while `/decline` and `/cancel` dismiss it. Do not enter credentials or other secrets in these forms. Only the sanitized request message is written to the local event ledger; submitted answers and requested schemas are not canonical events. URL-mode, request-scoped, and authentication elicitation are not yet supported; one-shot and automated sessions do not advertise form handling.

## Local host server

`acpc-host` exposes a narrow loopback HTTP API for sessions launched and owned by that host process. It is a single-operator local mode, not a sandbox, deployment server, cloud chat service, or public API boundary. Bindings are restricted to IPv4 loopback, requests require the per-launch bearer token supplied on the first stdin line, and workspace selection is confined to the configured workspace root. Agents launched through the host retain the access of the local operator.

```sh
token="$(python -c 'import os; print(os.urandom(32).hex())')"
printf '%s\n' "$token" | acpc-host --registry registry.json --data-dir /path/to/acpc-data --workspace-root /path/to/workspaces --port 0
```

The local launching process passes the token on stdin, never as a command-line argument, and the caller must retain it securely for authenticated requests. The process prints only `Listening: http://127.0.0.1:<port>` after binding. Clients send `Authorization: Bearer <token>` and the exact loopback Host value. New sessions are created with `POST /api/sessions` using `{"harness":"name","workspace":"relative/path"}`. Host-owned sessions accept `POST /api/sessions/{id}/prompts`, `POST /api/sessions/{id}/turns/{turn_id}/cancel`, decision enumeration at `GET /api/sessions/{id}/decisions`, and matching permission or form decision posts. `DELETE /api/sessions/{id}` closes the host-owned live handle without deleting transcripts. Canonical history is available through `GET /api/sessions/{id}/events?after_seq=0`, server-sent events at `GET /api/sessions/{id}/stream?after_seq=0`, or a read-only authenticated WebSocket at `GET /api/sessions/{id}/ws?after_seq=0` that sends one canonical session event JSON per message. The WebSocket accepts no RPC or write methods and never carries the bearer token in its URL or subprotocol; browser use in this slice remains bearer-authenticated SSE through `fetch`, with browser WebSocket credential policy deferred. This slice controls only sessions created by the host; existing local transcripts remain replayable.

### Hosted auth and catalog

`acpc-host --auth-config auth.json --port 0` starts the email-OTP API and optionally the cloud catalog. It binds only IPv4 loopback and never opens the local event store, launches harnesses, or exposes local session control routes. TLS termination, public ingress and trusted client-IP forwarding are not included. OTP challenges and authentication sessions disappear on restart.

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

Build catalog support with `cargo build -p acpc-host-server --features cloud-catalog` and set `cloud_database` to an absolute path in an operator-private persistent directory. `GET` and `POST` at `/api/cloud/projects` and `/api/cloud/chats` list and create metadata for the signed-in account. Conversation events, live agents, and sync are not part of this catalog.

The referenced environment variables supply secrets without placing them in the configuration file. `delivery.kind` can also be `resend` or `brevo` with an `api_key_env` field. The browser flow uses a Secure, HttpOnly, SameSite=Lax session cookie; native clients without an Origin header can explicitly request the JWT value after OTP verification.

## Automated one-shot delegation

A one-shot prompt can delegate through explicitly configured harnesses only when the operator opts in to automated downstream credentials:

```sh
acpc --registry registry.json --harness lead-agent --cwd /path/to/project --prompt "Review the notes" --worker worker-agent --allow-automated-workers
```

A configured middle tier can be added with `--middle middle-agent`; it requires `--worker`. Worker mode is currently one-shot only, requires `--prompt`, and does not imply interactive orchestration support. Downstream agents always use separate ACP sessions and connections even when levels share the same registry key; stdio entries use distinct processes, while remote entries can share a server.
