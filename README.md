# acpc

`acpc` means ACP-Chat/Composer — a generic, config-only multi-harness [ACP](https://agentclientprotocol.com/) client and 1/2/3-tier orchestrator built on one [Rust](https://www.rust-lang.org/) core.

This is a monorepo of:

- **[`tui/`](tui/)** (`acpc`) — frameless [Ratatui](https://ratatui.rs/) terminal client with inline approvals, structured ACP forms, and `--plain` fallback
- **[`desktop/`](desktop/)** (`acpc-desktop`) — [Electron](https://www.electronjs.org/) desktop app sharing the same local [Turso](https://turso.tech/) database (`acpc.db`) via a local `acpc-host` sidecar
- **[`web/`](web/)** (`acpc-web`) — [React](https://react.dev/) + [Vite](https://vite.dev/) PWA for hosted Chats/Projects, ephemeral Secret Chats, and live bridged local works
- **[`host-server/`](host-server/)** (`acpc-host`) — [Axum](https://github.com/tokio-rs/axum) server powering local desktop SSE/RPC, hosted cloud catalog, remote-control bridge, and Linux rootless-Podman runtimes
- **[`core/`](core/) & [`protocol/`](protocol/)** (`acpc-core`, `acpc-protocol`) — shared Rust ACP client, orchestration engine, event store, and wire types, alongside [`deploy/`](deploy/) templates and bundled [`skills/`](skills/)

## Architecture conventions

- User-facing UI, CLI, and error text lives outside inline code: Rust crates use `rust-i18n` domain files under `locales/en/` (`<domain>.en.toml`) with per-module string-key constants; the Web and Desktop apps use typed catalogs under `web/src/strings/` and `desktop/strings.cjs`.
- Model-facing prompts and delegation tool descriptions live in readable embedded files under `core/prompts/` and `host-server/prompts/`, keeping prompt prose reviewable and cache-stable.
- Local and hosted SQLite storage uses Toasty models over Turso with forward-only `PRAGMA user_version` migrations in immediate transactions. Raw SQL is limited to the batched event writer and SQLite-specific hot paths; legacy pre-versioned databases upgrade in place without data loss, while newer schema versions are refused cleanly.

## Core features

- **Zero-config, config-only ACP client**: no hardcoded harnesses; sync the official ACP Registry (local `PATH` first, explicit consent for `npx`/`uvx`) or add any custom local ACP command with ACP v2 preferred and v1 fallback
- **Pure-ACP 1/2/3-tier orchestration**: compose Lead, optional Middle, and Worker harnesses with per-harness defaults, per-tier model/effort preferences, live worker inspection, and hybrid delegation (`Flexible` or `Coordinator` policy over native ACP MCP, shell IPC, or bounded text fallback). The three delegation operations are delegate, resolve review, and cancel: delegate starts one bounded assignment or a parallel batch and returns handles immediately, completed outcomes and pending review tickets are consumed once and automatically delivered back to the parent through the coalescing join loop, cancel is idempotent for terminal handles, and parents join every child before finishing, with resources released at completion. Assignments are persisted in `acpc.db` with bounded runtime timeouts; when a worker dies, the parent surfaces the crash and can resume the assignment through a semantic handoff built from the persisted worker trace and workspace diff, with native ACP session resume used when the harness supports it
- **Shared local history & mid-session switching**: one embedded [Turso](https://turso.tech/) store (`acpc.db`) across TUI and Electron Desktop, native `session/list` resume, and semantic handoff when activating another harness in `/connect` (or `/switch` in `--plain` mode)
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
| `/connect` (`/harnesses`, `/login`) | Connect, configure, authenticate, probe, and activate local ACP clients; activating a client persists the default lead and hands off a live session |
| `/tiers` (`/tier`, `/fusion`, `/model`, `/effort`) | Configure topology, delegation, per-tier harness/model/effort assignments, and harness defaults with single-axis vertical navigation; valid edits persist and apply together automatically on exit, and effort can be stepped without pinning an explicit model |
| `/theme [name]` | Switch the terminal color theme |
| `/resume` (`/sessions`) | Open the session picker and resume a previous session |
| `/new` (`/clear`) | Start a new session |
| `/bridge` | Configure the persistent remote-control bridge (saved host/token, auto-attach & reconnect) |
| `/copy [last\|code\|all]` | Copy the last assistant message, last code block, or full transcript to the clipboard |
| `/fork` | Fork the conversation into a new independent session seeded with the verbatim transcript prefix |
| `/export [path]` | Write the session transcript as a Markdown file in the workspace |
| `/tree` (`/rewind`) | Browse conversation turns and branches; rewind conversation-only to an earlier turn or fork from it |
| `/help` | Show commands and keybindings |

The full-screen TUI has no `/setup`, `/switch`, or standalone `/login` command. `/login` is an alias of `/connect`, while `/model` and `/effort` are pure aliases of `/tiers` with no quick-argument forms. In `--plain` mode, compatibility commands remain available for harness switching, model/effort selection, detail control, and login.

The unified `/` menu in the TUI, Web, and Desktop composers merges built-in commands with top-tier commands exposed by the active harness. Entries carry source badges, fuzzy matching connects abbreviations such as `/mod` with `/model`, inline aliases keep related commands visible together, harness collisions can be disambiguated as `/<harness>:<command>`, and descriptions remain readable through sizing or wrapping instead of meaningless clipping.

In the composer, typing `@` at the start or after whitespace starts cancellable workspace-file completion in the TUI, Web, and Desktop apps: traversal is `.gitignore`-aware and bounded, nearby subdirectory matches are boosted, fuzzy matching and mouse selection are supported, and accepting a match inserts an `@path` citation without expanding file content. Large bracketed pastes collapse into `[Pasted #N · X lines]` chips that expand verbatim on submit, and `Up` recalls prompts persisted across restarts. The workers pane follows topology: always visible in multi-tier orchestration, hidden in solo mode, and reachable from the composer keyboard flow for worker inspection and return navigation.

## CLI commands

| Command | Purpose |
|---|---|
| `acpc [<prompt>]` | Start the interactive TUI (opening `/connect` on first run), or run a one-shot prompt (`-p`/`--prompt`, `--harness`, `-m`/`--model`, `-C`/`--cwd`, `--plain`) |
| `acpc -c` / `acpc -r [uuid]` | Continue the latest workspace session, or pick / resume a logical session by UUID |
| `acpc --worker <id> [--middle <id>]` | Run with 2-tier or 3-tier orchestration (`--allow-automated-workers`, `--delegation-policy`) |
| `acpc --list-native` | List native harness sessions as JSONL |
| `acpc --replay <uuid> [--after-seq <n>]` | Print canonical stored session events as JSONL |
| `acpc --bridge-host <url>` / `--remote-host <url>` | Bridge a live local session to a hosted server, or open hosted cloud Projects/Chats (`--bridge-token`) |
| `acpc harness <sync\|catalog\|install\|add\|test\|list\|remove>` | Manage ACP Registry and custom local harnesses |
| `acpc fusion <show\|set>` | Inspect or configure saved 1/2/3-tier orchestration defaults |
| `acpc config <handoff\|add-dir\|clear-dirs>` | Configure mid-session handoff summarization and extra workspace directories |
| `acpc sessions` | List recent local sessions |
| `acpc update [--version <tag>] [--check] [--force]` | Update `acpc` in place from GitHub Releases |
| `acpc uninstall [--purge] [-y]` | Remove the installed `acpc` binary (`--purge` also deletes local data) |

Install, update, and uninstall operations render concise stage and byte-progress status bars in interactive non-TUI terminals while remaining machine-readable when output is piped.

## Non-interactive permission posture

One-shot runs (`-p`/`--prompt` or a positional prompt) have no terminal for a human to approve decisions, so every permission request is decided centrally against an explicit posture. Saved interactive approval modes and "always" grants never apply to these runs. Harnesses are driven in their manual callback mode so the broker sees every request; enforcement is cooperative (a granted shell command can itself perform further actions, so grant commands narrowly).

| Flag | Effect |
|---|---|
| *(none)* | Read-only: every write, command, and tool request is denied with a structured reason the agent can adapt to |
| `--allow-write` | Auto-approve edit/write tools whose target paths stay inside the workspace |
| `--allow-exec <exe[:sub1,sub2]>` | Auto-approve matching shell commands (repeatable). Commands containing shell operators (`&&`, `;`, `\|`, `>`, `<`, `$(...)`, backticks) never match, and neither do commands routed through a shell wrapper such as `sh -c` |
| `--dangerously-allow-all` | Approve every request without scoping; prints a warning and cannot be saved in configuration |

Denials are printed to stderr as they happen. After 20 denials in one run the run aborts (non-zero exit) so agents cannot burn tokens retrying a boundary the operator did not grant. Forms and free-form questions still require a human and are always cancelled.

Interactive sessions are unaffected: the TUI and plain terminal keep the approval policy ladder (Manual, Allow Edits, Auto, Bypass; cycled with `Shift+Tab` or the status-bar mode badge) with per-session "always" grants. `Auto` is shown and selected only when the active harness exposes a native auto approval mode; harnesses without one skip it rather than silently falling back to manual behavior while displaying Auto. As a hardening measure, commands with shell operators never match an "always" grant in any mode, since the visible prefix no longer describes what runs.

## Diagnostics

Healthy runs write no log files. Genuine failures (harness crashes with their captured `stderr` tail, ACP JSON-RPC errors, MCP/IPC rejections, approval auto-cancellations, store write errors) are appended to `<data-dir>/logs/errors.jsonl` (`0o700` directory, `0o600` files, rotated at 2 MB with two backups).

Opt-in verbose diagnostics:

- `--log-file <path>` or `ACPC_LOG=error|warn|info|debug|trace` — full structured lifecycle logs (orchestration, approvals, MCP bridge) as JSONL; with `ACPC_LOG` alone the file is `<data-dir>/logs/acpc.jsonl`
- `--trace-acp` or `ACPC_LOG_ACP=1` — redacted ACP frames per connection in `<data-dir>/logs/acp-wire-<connection-id>.jsonl`; rows include the native session ID once known.

All diagnostic output is secret-redacted (bearer tokens, bridge tokens, credential fields) before it reaches any file or failure report, and never writes to the terminal.

## Development checks

Build the workspace (including the compiled ACP fixture) before running the Rust end-to-end suite. The strict static gates are:

```sh
cargo fmt --all -- --check
cargo clippy --workspace --locked --all-targets -- -D warnings
cargo clippy --locked -p acpc-host-server --features cloud-catalog --all-targets -- -D warnings
cargo build --workspace --locked
cargo nextest run --locked -p acpc-e2e --no-fail-fast
npm --prefix web run lint
npm --prefix desktop run lint
```

The end-to-end crate is feature-mirrored: reusable harness, process, PTY, fixture, and host support lives in `e2e/src/`, integration suites live in `e2e/tests/`, and `code_rules` enforces the repository architecture, boundary, disk-safety, locale, and file-shape contracts. CI runs the Rust suite, including `code_rules`, on Linux, macOS, and Windows. Web linting combines Biome with `tsc --noEmit`; desktop linting applies the same Biome contracts plus strict checked JavaScript/TypeScript compilation. Deployment probes live under `deploy/`; the repository has no root `checks/` grab-bag or Python test harness.

On Linux, run the real `lh` checks for parallel workers, native resume, and remembered model effort with `ACPC_LH_BIN` pointing to an absolute path to a local build or release:

```sh
ACPC_LH_BIN=/path/to/lh cargo nextest run --locked -p acpc-e2e --test released_harnesses --run-ignored only -E 'test(/(^|::)lh_/)'
```

The tests install local fixture providers in temporary home directories. CI runs them against the pinned `lh` release in a loopback-only network namespace. For Codex resume and delegation, set `ACPC_CODEX_BIN=/path/to/codex-acp` and select `test(/(^|::)codex_/)`. To check mixed Codex and `lh` delegation, set both variables and select `test(/(^|::)mixed_/)`.
