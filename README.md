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

## Automated one-shot delegation

A one-shot prompt can delegate through explicitly configured harnesses only when the operator opts in to automated downstream credentials:

```sh
acpc --registry registry.json --harness lead-agent --cwd /path/to/project --prompt "Review the notes" --worker worker-agent --allow-automated-workers
```

A configured middle tier can be added with `--middle middle-agent`; it requires `--worker`. Worker mode is currently one-shot only, requires `--prompt`, and does not imply interactive orchestration support. Downstream agents always use separate ACP sessions and connections even when levels share the same registry key; stdio entries use distinct processes, while remote entries can share a server.
