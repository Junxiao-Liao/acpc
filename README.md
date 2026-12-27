# <img src="web/public/acpc.svg" width="36" height="36" alt=""> acpc

[![CI](https://github.com/Junxiao-Liao/acpc/actions/workflows/ci.yml/badge.svg)](https://github.com/Junxiao-Liao/acpc/actions/workflows/ci.yml)

`acpc` is a client for coding agents that speak the [Agent Client Protocol](https://agentclientprotocol.com/) (ACP), such as [lh](https://github.com/Junxiao-Liao/lh), Claude, Codex and Gemini. It has a terminal app, a desktop app and a web app that you can host yourself.

<picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/images/web-light.webp">
  <img src="docs/images/web-dark.webp" alt="A conversation with two workers in the web app">
</picture>

Features:

- Install agents from the ACP Registry or add your own command. You can switch agents in the middle of a session.
- One agent can lead and hand tasks to workers that use other agents or models. If a worker hits a rate limit or runs out of quota, the next task goes to another one.
- `/deep-research` writes a report with citations, and a second agent checks each statement against its source.
- Approvals from every agent show up in one place, with the full command or diff.
- Images that an agent reads are shown in the conversation.
- With your own server you can use saved chats and control the sessions on your computers from a browser.

<picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/images/terminal-light.webp">
  <img src="docs/images/terminal-dark.webp" alt="The terminal app with four workers">
</picture>

## Install

Terminal, on Linux and macOS:

```sh
curl -fsSL https://github.com/Junxiao-Liao/acpc/releases/latest/download/install.sh | sh
```

Terminal, on Windows with PowerShell 7 or newer:

```powershell
irm https://github.com/Junxiao-Liao/acpc/releases/latest/download/install.ps1 | iex
```

Desktop installers for macOS, Windows and Linux are on the [releases page](https://github.com/Junxiao-Liao/acpc/releases/latest).

## Documentation

- [Getting started](docs/getting-started.md)
- [Tiers and workers](docs/tiers.md)
- [Commands and approvals](docs/commands.md)
- [Deep research](docs/deep-research.md)
- [Hosting your own server](docs/self-hosting.md)
- [Command line, history and logs](docs/reference.md)

## Repository

| Folder | Contents |
|---|---|
| [`core/`](core/), [`protocol/`](protocol/) | ACP client, orchestration, local database and wire types |
| [`tui/`](tui/) | `acpc`, the terminal app |
| [`desktop/`](desktop/) | Electron app, which runs `acpc-host` locally |
| [`web/`](web/) | React app for the browser and the desktop |
| [`host-server/`](host-server/), [`deploy/`](deploy/) | `acpc-host` and templates to host it |
| [`docs/`](docs/) | User documentation |

- User-facing UI, CLI, and error text lives outside inline code: Rust crates use `rust-i18n` domain files under `locales/en/` (`<domain>.en.toml`) with per-module string-key constants; the Web and Desktop apps use typed catalogs under `web/src/strings/` and `desktop/src/strings.ts`.
- Model-facing prompts and delegation tool descriptions live in readable embedded files under `core/prompts/` and `host-server/prompts/`, keeping prompt prose reviewable and cache-stable.
- Local and hosted SQLite storage uses Toasty models over Turso with forward-only `PRAGMA user_version` migrations in immediate transactions. Raw SQL is limited to the database modules (`core/src/db/`, `core/src/local_events/`, `host-server/src/cloud_catalog/`); older and pre-versioned databases upgrade in place without data loss, while newer schema versions are refused.

## Development checks

Build the workspace (including the compiled ACP fixture) before running the Rust end-to-end suite. The gates are:

```sh
cargo fmt --all -- --check
cargo clippy --workspace --locked --all-targets -- -D warnings
cargo clippy --locked -p acpc-host-server --no-default-features --all-targets -- -D warnings
cargo clippy --locked -p acpc-host-server --features cloud-catalog --all-targets -- -D warnings
cargo build --workspace --locked
cargo nextest run --locked -p acpc-e2e --no-fail-fast
npm --prefix web run lint
npm --prefix desktop run lint
```

`e2e/src/` holds the shared harness, process, PTY and host support. `e2e/tests/` has one test target per feature (`disk`, `host`, `hosted`, `orchestration`, `session`, `tui`) and `code_rules`, which enforces architecture boundaries, disk safety, locale keys, file size and layout limits, and that no web or desktop module is left unused. CI runs the whole Rust suite on Linux, macOS, and Windows. Web and desktop linting combines Biome with `tsc --noEmit`; their Playwright checks live in `web/checks/` and `desktop/checks/`.

Checks against real harnesses are ignored by default. To check parallel workers, native resume, and remembered model effort with `lh`, point `ACPC_LH_BIN` at an absolute path to a local build or release:

```sh
ACPC_LH_BIN=/path/to/lh cargo nextest run --locked -p acpc-e2e --test host --run-ignored only -E 'test(/(^|::)lh_/)'
```

For Codex resume and delegation, set `ACPC_CODEX_BIN=/path/to/codex-acp` and select `test(/(^|::)codex_/)`. To check mixed Codex and `lh` delegation, set both variables and select `test(/(^|::)mixed_/)`. The tests install local fixture providers in temporary home directories; CI runs them on Linux against pinned releases in a loopback-only network namespace.
