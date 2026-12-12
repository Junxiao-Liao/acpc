# acpc

Generic, config-only multi-harness [ACP](https://agentclientprotocol.com/) client and pure-ACP message-passing meta-harness built on one Rust core (`acpc-core`).

## Core features

- **Config-only multi-harness [ACP](https://agentclientprotocol.com/)** — v2 preferred with v1 fallback, local stdio and remote HTTP/WS transports, live-reloading registry
- **Pure-ACP 1/2/3-tier orchestration** — turn-based Lead/Middle/Worker message passing, live worker cards, and usage rollups with zero MCP injection
- **Canonical history and mid-session switching** — local event store, native `session/list` import, and semantic handoff across harnesses
- **Full-screen TUI and Electron desktop** — `ratatui` TUI (`--plain` fallback) and Electron desktop app combining remote mode with a local sidecar sharing the TUI store
- **Hosted Web PWA and live remote control** — optional cloud Chats/Projects (Turso, email OTP + JWT, sandboxed HTML/SVG/Markdown/Mermaid/CSV/JSON previews, Web Push), ephemeral Secret Chats, and live bridged Agentic Works excluded from cloud persistence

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

### Desktop (Electron)

Download an installer from [GitHub Releases](https://github.com/Junxiao-Liao/acpc/releases/latest):

- **macOS (Apple Silicon):** `acpc-desktop-macos-arm64.dmg`
- **Windows (x64):** `acpc-desktop-windows-x64-setup.exe`
- **Linux (x64):** `acpc-desktop-linux-x86_64.AppImage` or `acpc-desktop-linux-amd64.deb`

### Host server and Web PWA

Download `acpc-host-x86_64-unknown-linux-gnu.tar.gz` and `acpc-web-dist.tar.gz` from [GitHub Releases](https://github.com/Junxiao-Liao/acpc/releases/latest), and follow [deploy/README.md](deploy/README.md).
