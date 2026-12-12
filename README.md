# acpc

Generic, config-only multi-harness [ACP](https://agentclientprotocol.com/) client and pure-ACP message-passing meta-harness built on one Rust core (`acpc-core`).

## Core features

- **Zero-config local ACP client** — run `acpc` directly for interactive first-run local harness setup (zero hardcoded harnesses; explicit sync from the official ACP Registry with local-`PATH`-first resolution and explicit `npx`/`uvx` consent, custom harness editor, and live ACP handshake testing) backed by one shared local Turso database (`acpc.db`) across TUI and Electron Desktop, with ACP v2 preferred and v1 fallback
- **Pure-ACP 1/2/3-tier Fusion orchestration** — interactive `/model` & `/fusion` configurator for Lead/Middle/Worker harnesses, optional per-tier ACP models, saved profiles, live worker cards, and usage rollups with zero MCP injection
- **Modern harness TUI & Electron desktop** — minimal-chrome `ratatui` TUI (markdown, updating tool rows, multiline cursor editor, slash autocomplete, inline approvals, structured ACP v2 forms, `/resume`, `/switch`, `--plain` fallback) plus Electron Desktop sharing the exact same local Turso DB and Harnesses/Fusion UI
- **Canonical history and mid-session switching** — local event store, `-c`/`--continue`, `-r`/`--resume`, native `session/list` import, and semantic handoff across harnesses
- **Hosted Web PWA and live remote control** — optional cloud Chats/Projects (Turso, email OTP + JWT, sandboxed HTML/SVG/Markdown/Mermaid/CSV/JSON previews, Web Push), ephemeral Secret Chats, and live bridged Agentic Works excluded from cloud persistence

## Quick start

```sh
acpc
```

On first run, `acpc` opens an interactive setup wizard with zero built-in harnesses: explicitly sync the official ACP Registry (resolved against your local `PATH` first, with explicit consent required for `npx`/`uvx` package runners) or add any custom local ACP command and test its ACP handshake. Inside a session, use `/model` or `/fusion` to configure 1/2/3-tier orchestration and models, `/harnesses` to manage harnesses, `/resume` to switch sessions, and `/help` for all commands and keybindings.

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
