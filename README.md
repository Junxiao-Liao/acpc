# acpc

Generic, config-only multi-harness [ACP](https://agentclientprotocol.com/) client and pure-ACP message-passing meta-harness built on one Rust core (`acpc-core`).

## Core features

- **Zero-config local ACP client** — run `acpc` directly for a full-screen 3-step Setup Hub (`1 Harnesses -> 2 Tiers -> 3 Models`; zero hardcoded harnesses; explicit non-blocking sync from the official ACP Registry with local-`PATH`-first resolution and explicit `npx`/`uvx` consent, simplified custom harness form with auto-derived ID & per-harness default model, and live ACP handshake + model discovery probing) backed by one shared local Turso database (`acpc.db`) across TUI and Electron Desktop, with ACP v2 preferred and v1 fallback
- **Pure-ACP 1/2/3-tier Fusion orchestration** — interactive `/model` & `/fusion` configurator for Lead/Middle/Worker harnesses, per-harness default models & per-tier overrides, saved profiles, live worker cards, and usage rollups with zero MCP injection
- **Modern harness TUI & Electron desktop** — frameless `ratatui` TUI (markdown with drag-to-copy selection & code-block copy buttons, native Copy Mode via `Ctrl+S`, full mouse click/hover, draggable scrollbars & split-pane dividers, updating tool rows, multiline cursor editor, slash autocomplete, inline approvals, structured ACP v2 forms, `/resume`, `/switch`, `--plain` fallback) plus Electron Desktop sharing the exact same local Turso DB with real-time SSE streaming and 3-step Harnesses/Tiers/Models UI
- **Canonical history and mid-session switching** — local event store, `-c`/`--continue`, `-r`/`--resume`, native `session/list` import, and semantic handoff across harnesses
- **Hosted Web PWA and live remote control** — optional cloud Chats/Projects (Turso, email OTP + JWT, sandboxed HTML/SVG/Markdown/Mermaid/CSV/JSON previews, Web Push), ephemeral Secret Chats, and live bridged Agentic Works excluded from cloud persistence

## Quick start

```sh
acpc
```

On first run, `acpc` opens a full-screen 3-step Setup Hub (`1 Harnesses -> 2 Tiers -> 3 Models`) with zero built-in harnesses: explicitly sync the official ACP Registry in the background (resolved against your local `PATH` first, with explicit consent required for `npx`/`uvx` package runners) or add any custom local ACP command (auto-deriving the harness ID), test & discover its ACP models, and configure tiers and default models. Inside a session, use `/model` to pick from available models with live fuzzy search, `/fusion` to configure 1/2/3-tier orchestration, `/harnesses` to manage harnesses, `/resume` to switch sessions, `Ctrl+S` to toggle native terminal Copy Mode, and `/help` for all commands and keybindings.

You can also manage harnesses or Fusion settings non-interactively:

```sh
acpc harness sync
acpc harness install <agent-id>
acpc harness test <agent-id>
acpc harness list
acpc fusion set --mode 2-tier --lead claude --worker codex --allow-automated-workers true
```

## Install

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

Download `acpc-host-x86_64-unknown-linux-gnu.tar.gz` and `acpc-web-dist.tar.gz` from [GitHub Releases](https://github.com/Junxiao-Liao/acpc/releases/latest), and follow [deploy/README.md](deploy/README.md).
