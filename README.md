# acpc

`acpc` means ACP-Chat/Composer — a generic, config-only multi-harness [ACP](https://agentclientprotocol.com/) client and 1/2/3-tier orchestrator built on one [Rust](https://www.rust-lang.org/) core.

This is a monorepo of:

- **[`tui/`](tui/)** (`acpc`) — frameless [Ratatui](https://ratatui.rs/) terminal client with inline approvals, structured ACP forms, and `--plain` fallback
- **[`desktop/`](desktop/)** (`acpc-desktop`) — [Electron](https://www.electronjs.org/) desktop app sharing the same local [Turso](https://turso.tech/) database (`acpc.db`) via a local `acpc-host` sidecar
- **[`web/`](web/)** (`acpc-web`) — [React](https://react.dev/) + [Vite](https://vite.dev/) PWA for hosted Chats/Projects, ephemeral Secret Chats, and live bridged local works
- **[`host-server/`](host-server/)** (`acpc-host`) — [Axum](https://github.com/tokio-rs/axum) server powering local desktop SSE/RPC, hosted cloud catalog, remote-control bridge, and Linux rootless-Podman runtimes
- **[`core/`](core/) & [`protocol/`](protocol/)** (`acpc-core`, `acpc-protocol`) — shared Rust ACP client, orchestration engine, event store, and wire types, alongside [`deploy/`](deploy/) templates and bundled [`skills/`](skills/)

## Core features

- **Zero-config, config-only ACP client**: no hardcoded harnesses; sync the official ACP Registry (local `PATH` first, explicit consent for `npx`/`uvx`) or add any custom local ACP command with ACP v2 preferred and v1 fallback
- **Pure-ACP 1/2/3-tier orchestration**: compose Lead, optional Middle, and Worker harnesses with per-harness defaults, per-tier model/effort preferences, live worker inspection, and hybrid delegation (native ACP MCP, shell IPC, or bounded text fallback). The four delegation operations are spawn, await, resolve review, and cancel; spawning returns a live one-shot handle, single or multi-handle await returns ready outcomes/reviews or pending handles, and parents join every child before finishing, with resources released at completion
- **Shared local history & mid-session switching**: one embedded [Turso](https://turso.tech/) store (`acpc.db`) across TUI and Electron Desktop, native `session/list` import, and semantic handoff across harnesses (`/switch`)
- **Live remote control & hosted Web PWA**: optional cloud Chats/Projects with sandboxed previews and Web Push, ephemeral Secret Chats, and live-bridged local Agentic Works excluded from cloud persistence
- **Single [Rust](https://www.rust-lang.org/) core**: [Ratatui](https://ratatui.rs/), [Turso](https://turso.tech/), [Axum](https://github.com/tokio-rs/axum), [React](https://react.dev/), and [Electron](https://www.electronjs.org/)

## Install

### TUI (`acpc`)

POSIX:

```sh
curl -fsSL https://github.com/Junxiao-Liao/acpc/releases/latest/download/install.sh | sh
```

Windows (PowerShell 7+):

```powershell
irm https://github.com/Junxiao-Liao/acpc/releases/latest/download/install.ps1 | iex
```

### Update or uninstall

```sh
acpc update
acpc uninstall          # add --purge to also remove local data
```

### Desktop (Electron)

Download an installer from [GitHub Releases](https://github.com/Junxiao-Liao/acpc/releases/latest):

- **macOS (Apple Silicon)**: `acpc-desktop-macos-arm64.dmg`
- **Windows (x64)**: `acpc-desktop-windows-x64-setup.exe`
- **Linux (x64)**: `acpc-desktop-linux-x86_64.AppImage` or `acpc-desktop-linux-amd64.deb`

### Host server & Web PWA

Download `acpc-host-x86_64-unknown-linux-gnu.tar.gz` and `acpc-web-dist.tar.gz` from [GitHub Releases](https://github.com/Junxiao-Liao/acpc/releases/latest), and follow [deploy/README.md](deploy/README.md).

## Slash commands (`/`)

| Command | Description |
|---|---|
| `/setup`, `/harnesses`, `/config` | Manage harnesses (ACP Registry sync or custom), tiers, and default models |
| `/tiers`, `/tier`, `/fusion` | Configure 1/2/3-tier orchestration harnesses and per-tier model overrides |
| `/model [tier] [query]` | Fuzzy-search and select a model; in multi-tier setups a tier chooser scopes the selection (tier preferences apply to the next assignment) |
| `/mode [id]` | Change the approval policy (Manual, Allow Edits, Auto, Bypass, or harness-native modes; `Shift+Tab` to cycle) |
| `/effort [tier] [level]` | Set model reasoning effort; tier-qualified in multi-tier setups, with Left/Right stepping inside pickers |
| `/switch [harness]` | Switch the active harness mid-session with semantic handoff |
| `/import <session>` | Import a native harness session into local `acpc` history |
| `/resume`, `/sessions` | Open the session picker and resume a previous session |
| `/new`, `/clear` | Start a new session |
| `/research [depth] [topic]` | Run a structured research pass |
| `/login` | Run the configured login command for the active harness |
| `/workers` | Toggle the live workers pane (in `--plain`, list live and finished workers) |
| `/detail` | Toggle concise/full transcript detail in `--plain` (`/detail concise|full`); in the TUI, `Ctrl+O` toggles detail |
| `/bridge` | Connect or disconnect the remote-control bridge to a hosted server |
| `/connect`, `/live` | Connect or resume the current session's live harness process |
| `/copy [last\|code\|all]` | Copy the last assistant message, last code block, or full transcript to the clipboard |
| `/tree`, `/rewind` | Browse conversation turns and branches; rewind conversation-only to an earlier turn or fork from it |
| `/fork` | Fork the conversation into a new independent session seeded with the verbatim transcript prefix |
| `/export [path]` | Write the session transcript as a Markdown file in the workspace |
| `/cancel` | Cancel the active turn |
| `/theme [name]` | Switch the terminal color theme |
| `/help` | Show commands and keybindings |
| `/quit`, `/exit` | Exit `acpc` |

## CLI commands

| Command | Purpose |
|---|---|
| `acpc [<prompt>]` | Start the interactive TUI (or first-run setup), or run a one-shot prompt (`-p`/`--prompt`, `--harness`, `-m`/`--model`, `-C`/`--cwd`, `--plain`) |
| `acpc -c` / `acpc -r [uuid]` | Continue the latest workspace session, or pick / resume a logical session by UUID |
| `acpc --worker <id> [--middle <id>]` | Run with 2-tier or 3-tier orchestration (`--allow-automated-workers`, `--layering-policy`) |
| `acpc --list-native` / `--import-native <id>` | List native harness sessions as JSONL or import one into local history |
| `acpc --replay <uuid> [--after-seq <n>]` | Print canonical stored session events as JSONL |
| `acpc --bridge-host <url>` / `--remote-host <url>` | Bridge a live local session to a hosted server, or open hosted cloud Projects/Chats (`--bridge-token`) |
| `acpc harness <sync\|catalog\|install\|add\|test\|list\|remove>` | Manage ACP Registry and custom local harnesses |
| `acpc fusion <show\|set>` | Inspect or configure saved 1/2/3-tier orchestration defaults |
| `acpc config <handoff\|add-dir\|clear-dirs>` | Configure mid-session handoff summarization and extra workspace directories |
| `acpc sessions` | List recent local sessions |
| `acpc update [--version <tag>] [--check] [--force]` | Update `acpc` in place from GitHub Releases |
| `acpc uninstall [--purge] [-y]` | Remove the installed `acpc` binary (`--purge` also deletes local data) |

## Non-interactive permission posture

One-shot runs (`-p`/`--prompt` or a positional prompt) have no terminal for a human to approve decisions, so every permission request is decided centrally against an explicit posture. Saved interactive approval modes and "always" grants never apply to these runs. Harnesses are driven in their manual callback mode so the broker sees every request; enforcement is cooperative (a granted shell command can itself perform further actions, so grant commands narrowly).

| Flag | Effect |
|---|---|
| *(none)* | Read-only: every write, command, and tool request is denied with a structured reason the agent can adapt to |
| `--allow-write` | Auto-approve edit/write tools whose target paths stay inside the workspace |
| `--allow-exec <exe[:sub1,sub2]>` | Auto-approve matching shell commands (repeatable). Commands containing shell operators (`&&`, `;`, `\|`, `>`, `<`, `$(...)`, backticks) never match, and neither do commands routed through a shell wrapper such as `sh -c` |
| `--dangerously-allow-all` | Approve every request without scoping; prints a warning and cannot be saved in configuration |

Denials are printed to stderr as they happen. After 20 denials in one run the run aborts (non-zero exit) so agents cannot burn tokens retrying a boundary the operator did not grant. Forms and free-form questions still require a human and are always cancelled.

Interactive sessions are unaffected: the TUI and plain terminal keep the `/mode` approval policy ladder (Manual, Allow Edits, Auto, Bypass) with per-session "always" grants. As a hardening measure, commands with shell operators never match an "always" grant in any mode, since the visible prefix no longer describes what runs.

## Diagnostics

Healthy runs write no log files. Genuine failures (harness crashes with their captured `stderr` tail, ACP JSON-RPC errors, MCP/IPC rejections, approval auto-cancellations, store write errors) are appended to `<data-dir>/logs/errors.jsonl` (`0o700` directory, `0o600` files, rotated at 2 MB with two backups).

Opt-in verbose diagnostics:

- `--log-file <path>` or `ACPC_LOG=error|warn|info|debug|trace` — full structured lifecycle logs (orchestration, approvals, MCP bridge) as JSONL; with `ACPC_LOG` alone the file is `<data-dir>/logs/acpc.jsonl`
- `--trace-acp` or `ACPC_LOG_ACP=1` — raw ACP wire frames per session in `<data-dir>/logs/acp-wire-<session-id>.jsonl`

All diagnostic output is secret-redacted (bearer tokens, bridge tokens, credential fields) before it reaches any file or failure report, and never writes to the terminal.
