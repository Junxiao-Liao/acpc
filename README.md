# acpc

Generic, config-only multi-harness [ACP](https://agentclientprotocol.com/) client and pure-ACP message-passing orchestrator built on one Rust core (`acpc-core`).

## Core features

- **Zero-config local ACP client** — run `acpc` directly for 3-step Setup (`1 Harnesses -> 2 Tiers -> 3 Models`; zero hardcoded harnesses; explicit non-blocking sync from the official ACP Registry with local-`PATH`-first resolution and explicit `npx`/`uvx` consent, custom harness form where bare commands auto-probe `<cmd> acp` then `<cmd>`, and live ACP handshake + model discovery probing) backed by one shared local Turso database (`acpc.db`) across TUI and Electron Desktop, with ACP v2 preferred and v1 fallback
- **Pure-ACP 1/2/3-tier orchestration** — interactive `/model` & `/tiers` configurator (keyboard-navigable tier tabs, inline `←`/`→` cycling + `Enter`/click harness dropdown, per-harness default models & per-tier overrides, live worker cards, and usage rollups); delegation uses harness-advertised ACP MCP support when available, with a local command and fenced-text fallback otherwise
- **TUI & Electron desktop** — frameless `ratatui` TUI (markdown with drag-to-copy selection & code-block copy buttons, native Copy Mode via `Ctrl+S`, mouse click/hover, draggable scrollbars & split-pane dividers, updating tool rows with subtle harness/model attribution, multiline cursor editor with `Ctrl+Arrow` word navigation, slash autocomplete, `Shift+Tab` / `/mode` approval modes, inline approvals, auto-opening interactive question & structured ACP forms, `/resume`, `/switch`, `--plain` fallback) plus Electron Desktop sharing the exact same local Turso DB with real-time SSE streaming. The desktop local reading desk keeps saved history editable offline, resumes only on Send or explicit Connect, searches recents by title/folder/harness, separates Stop turn from Stop session/Disconnect bridge, and keeps the full Harnesses/Tiers/Models setup under Advanced
- **Canonical history and mid-session switching** — local event store, `-c`/`--continue`, `-r`/`--resume`, native `session/list` import, and semantic handoff across harnesses
- **Hosted Web PWA and live remote control** — optional cloud Chats/Projects (Turso, email OTP + JWT, sandboxed HTML/SVG/Markdown/Mermaid/CSV/JSON previews, Web Push), ephemeral Secret Chats, and live bridged Agentic Works excluded from cloud persistence. The responsive reading desk uses one aligned column, per-destination in-memory drafts, bounded tail-first history with explicit older pages, sanitized inline Markdown, a pinned typed decision dock, cross-session Needs attention over live owner-scoped invalidations, validated hosted harness/model targets, idempotent durable sends with unsaved preview reconciliation, and Secret expiry display

## Quick start

```sh
acpc
```

On first run, `acpc` opens 3-step Setup (`1 Harnesses -> 2 Tiers -> 3 Models`) with zero built-in harnesses: sync the official ACP Registry in the background (resolved against your local `PATH` first, with explicit consent required for `npx`/`uvx` package runners) or add any custom local ACP command (entering a bare command auto-probes `<cmd> acp` then `<cmd>`), probe its ACP models, and configure tiers and default models. Inside a session, use `/model` to pick from available models with live fuzzy search, `Shift+Tab` or `/mode` to switch approval/execution mode, `/tiers` (aliases `/tier`, `/fusion`) to configure 1/2/3-tier orchestration, `/harnesses` to manage harnesses, `/resume` to switch sessions, `Ctrl+S` to toggle native terminal Copy Mode, and `/help` for all commands and keybindings.

You can also manage harnesses or Fusion settings non-interactively:

```sh
acpc harness sync
acpc harness install <agent-id>
acpc harness test <agent-id>
acpc harness list
acpc fusion set --mode 2-tier --lead claude --worker codex --allow-automated-workers true
```

## Install

Published alpha releases provide the install script and packages below. Use the release installers for normal installations, or run from a source checkout with `cargo run -p acpc` and `cargo run -p acpc-host-server --features cloud-catalog` when developing or self-hosting from source.

### TUI (`acpc`)

Linux and macOS:

```sh
curl -fsSL https://github.com/Junxiao-Liao/acpc/releases/latest/download/install.sh | sh
```

Windows:

```powershell
irm https://github.com/Junxiao-Liao/acpc/releases/latest/download/install.ps1 | iex
```

To update or uninstall an installed `acpc` binary:

```sh
acpc update
acpc uninstall          # remove binary only (add --purge to also remove local data)
```

### Desktop (Electron)

Download an installer from [GitHub Releases](https://github.com/Junxiao-Liao/acpc/releases/latest):

- **macOS (Apple Silicon):** `acpc-desktop-macos-arm64.dmg`
- **Windows (x64):** `acpc-desktop-windows-x64-setup.exe`
- **Linux (x64):** `acpc-desktop-linux-x86_64.AppImage` or `acpc-desktop-linux-amd64.deb`

### Host server and Web PWA

Download `acpc-host-x86_64-unknown-linux-gnu.tar.gz` and `acpc-web-dist.tar.gz` from [GitHub Releases](https://github.com/Junxiao-Liao/acpc/releases/latest), and follow [deploy/README.md](deploy/README.md). The smoke Compose templates do not execute agents; optional durable hosted turns and Secret Chats require the rootless-Podman target/budget configuration described there and exemplified in [deploy/runtime.example.json](deploy/runtime.example.json).
