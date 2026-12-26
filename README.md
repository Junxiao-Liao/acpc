# acpc

`acpc` means ACP-Chat/Composer — a generic, config-only multi-harness [ACP](https://agentclientprotocol.com/) client and 1/2/3-tier orchestrator built on one [Rust](https://www.rust-lang.org/) core.

This is a monorepo of:

- **[`tui/`](tui/)** (`acpc`) — frameless [Ratatui](https://ratatui.rs/) terminal client with inline approvals, structured ACP forms, and `--plain` fallback
- **[`desktop/`](desktop/)** (`acpc-desktop`) — [Electron](https://www.electronjs.org/) desktop app sharing the same local [Turso](https://turso.tech/) database (`acpc.db`) via a local `acpc-host` sidecar
- **[`web/`](web/)** (`acpc-web`) — [React](https://react.dev/) + [Vite](https://vite.dev/) PWA for hosted chats and projects, temporary chats that are never saved, and live sessions of your computers
- **[`host-server/`](host-server/)** (`acpc-host`) — [Axum](https://github.com/tokio-rs/axum) server powering local desktop SSE/RPC, hosted cloud catalog, remote control, and Linux rootless-Podman runtimes
- **[`core/`](core/) & [`protocol/`](protocol/)** (`acpc-core`, `acpc-protocol`) — shared Rust ACP client, orchestration engine, event store, and wire types, alongside [`deploy/`](deploy/) templates and bundled [`skills/`](skills/)

## Architecture conventions

- User-facing UI, CLI, and error text lives outside inline code: Rust crates use `rust-i18n` domain files under `locales/en/` (`<domain>.en.toml`) with per-module string-key constants; the Web and Desktop apps use typed catalogs under `web/src/strings/` and `desktop/src/strings.ts`.
- Model-facing prompts and delegation tool descriptions live in readable embedded files under `core/prompts/` and `host-server/prompts/`, keeping prompt prose reviewable and cache-stable.
- Local and hosted SQLite storage uses Toasty models over Turso with forward-only `PRAGMA user_version` migrations in immediate transactions. Raw SQL is limited to the database modules (`core/src/db/`, `core/src/local_events/`, `host-server/src/cloud_catalog/`); older and pre-versioned databases upgrade in place without data loss, while newer schema versions are refused.

## Core features

- **Zero-config, config-only ACP client**: no hardcoded harnesses; sync the official ACP Registry (local `PATH` first, explicit consent for `npx`/`uvx`) or add any custom local ACP command with ACP v2 preferred and v1 fallback
- **Pure-ACP 1/2/3-tier orchestration**: compose Lead, optional Middle, and Worker harnesses with per-harness defaults, per-tier model/effort preferences, and live worker inspection. A parent delegates one bounded assignment or a parallel batch, keeps working, and receives each result or question once it is ready; delegation uses ACP MCP servers, shell IPC, or a bounded text fallback, depending on what the harness supports. With `Optional` delegation the lead also works directly; with `Required` it cannot edit the workspace and must delegate
- **One place that delegates**: `acpc` always keeps a harness from starting its own subagents, swarms or workflows, in every tier and also with a single harness, so that work, limits and approvals stay visible. See [Harness subagents](#harness-subagents)
- **Recoverable assignments**: each assignment is stored in `acpc.db`. It has no time limit unless you or the lead set one, and it ends when neither the worker nor its own workers made any progress for 10 minutes. When a worker fails, times out, is cancelled, or is lost with `acpc` itself, the parent is told and can resume the assignment in a new worker that starts from the stored trace and the workspace diff. The harness's own session resume is used only when the parent asks for it and the worker neither crashed nor filled its context, and otherwise the handoff applies
- **Shared local history & mid-session switching**: one embedded [Turso](https://turso.tech/) store (`acpc.db`) across TUI and Electron Desktop, native `session/list` resume, and semantic handoff when activating another harness in `/connect` (or `/switch` in `--plain` mode)
- **Live remote control & hosted Web PWA**: optional cloud chats and projects with sandboxed previews and Web Push, temporary chats that are never saved, and live sessions of your computers that the cloud never stores. A text too large for the bridge arrives shortened and says so; the computer that runs the session keeps all of it
- **Single [Rust](https://www.rust-lang.org/) core**: [Ratatui](https://ratatui.rs/), [Turso](https://turso.tech/), [Axum](https://github.com/tokio-rs/axum), [React](https://react.dev/), and [Electron](https://www.electronjs.org/)

## Harness subagents

How `acpc` switches them off depends on what the harness offers. The launch command is recognised by its executable or package name in [`core/src/native_delegation/switches.toml`](core/src/native_delegation/switches.toml), and values you configured yourself are kept and extended.

| Harness | Switch | Confirmed by |
| --- | --- | --- |
| `lh` 0.7 and any harness that advertises `_meta["acpc/nativeDelegation"]` | `_meta: {"acpc/nativeDelegation": false}` on every new, loaded or resumed session | automated tests |
| Devin | a private copy of your `config.json` with `subagents_enabled: false`, removed when the harness stops | live session |
| Claude | session `_meta` with disallowed tools, and an environment variable for workflows | the CLI's own switches; the adapter only by its source |
| Codex, Gemini, OpenCode, Copilot, Qwen Code, Kimi Code, Grok Build | environment variable, argument or policy file | vendor documentation or source |

Every other harness, for example Cursor, Amp, Antigravity, Goose, Cline or Factory Droid, has no confirmed switch and is only told not to use such tools. The same request is added where a switch may leave a gap, as with Claude skills that run in a subagent. It goes into the system prompt when the harness supports one and otherwise along with the first prompt, and it never appears in your history. A harness that ends at once when started with the switch is started again without it.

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

The app starts with the choice between a folder of this computer and a server, below it the recent ones. Several folders and servers can be open at the same time, each in its own window. A server stays signed in as in a browser, until you sign out or remove it from the list. A new folder needs one harness: the app offers those it finds installed and helps with the sign-in. Sessions, harnesses and tiers are the same as in the terminal, unless you choose another data folder at the bottom of the start page.

### Host server & Web PWA

Download `acpc-host-x86_64-unknown-linux-gnu.tar.gz` and `acpc-web-dist.tar.gz` from [GitHub Releases](https://github.com/Junxiao-Liao/acpc/releases/latest), and follow [deploy/README.md](deploy/README.md).

## Slash commands (`/`)

| Command | Description |
|---|---|
| `/connect` (`/harnesses`, `/login`) | Add, edit, log in to and choose harnesses, and load their models. Choosing one hands off a live session, after the running turn if there is one, and makes it the default lead once the switch has worked. Changes to a harness are saved when you leave its form, and a renamed harness keeps its place in the tiers |
| `/tiers` (`/tier`, `/fusion`, `/model`, `/effort`) | Choose 1, 2 or 3 tiers, how freely the lead delegates, the [agents of each tier](#tiers), and the default model, effort and limit of each harness; edits are saved and applied together when you leave. While the agent works, the header names the model of the next turn |
| `/mode` | Choose what agents may do [without asking](#permissions); `Shift+Tab` takes the next mode |
| `/theme [name]` | Change the colors |
| `/resume` (`/sessions`) | List the sessions by their last use, with harness, folder and age, and open one; the open session stays until the other one is ready. While a turn runs, `/resume`, `/new` and `/fork` ask for a second `Enter`, which stops the turn. Messages that were waiting then, or when acpc crashed, come back into the input line |
| `/new` (`/clear`) | Start a new session; a session that is still starting is stopped and what you typed for it comes back into the input line |
| `/bridge` | Control the session from the web: host and token are saved, and the bridge connects with every session. The status bar names its state: connecting, connected, reconnecting, cannot connect, token refused or closed by host |
| `/copy [last\|code\|all]` | Copy the last answer, the last code block or the whole conversation |
| `/fork` | Continue in a new session that starts with a copy of this conversation; the lists of sessions name it `Fork at turn 3 · …` |
| `/export [path]` | Save the whole conversation as a Markdown file, with the reports of the workers; a relative path starts at the folder of the session. A file that is not an earlier export of the same session stays, and the export gets the next free name |
| `/tree` (`/rewind`) | Go back to an earlier turn: after a question, the conversation up to that turn continues in a new session. The old session and the files stay as they are |
| `/help` | Commands and keys |

The full-screen TUI has no `/setup`, `/switch`, or standalone `/login` command. `/login` is an alias of `/connect`, while `/model` and `/effort` are pure aliases of `/tiers` with no quick-argument forms. In `--plain` mode, compatibility commands remain available for harness switching, model/effort selection, detail control, and login, which `Ctrl+C` ends. Changes typed while the agent works take effect when its turn ends, before the next waiting message, and a failed turn leaves the session open.

The `/` menu in the TUI, Web, and Desktop composers merges built-in commands with the commands the active lead harness exposes. The TUI labels those with the name of the harness and also offers the values of `/theme` and `/copy`; Web and Desktop list them below the built-in ones. An unknown command is not sent to the agent. Matching is fuzzy, so `/mod` finds `/mode`, and also `/tiers` through its `/model` alias. When a harness command has the same name as a built-in, type `/<harness>:<command>` to reach it.

In the composer, typing `@` at the start or after whitespace completes workspace file paths in the TUI, the Desktop app, and local works bridged to the Web. Hidden and gitignored files are found too but rank lower, and accepting a match inserts an `@path` citation without expanding file content. In Desktop, the list of a large folder fills while the folder is still being read. Large bracketed pastes collapse into `[Pasted #N · X lines]` chips that expand verbatim on submit, and `Up` recalls the earlier prompts of the workspace across restarts; `Down` comes back to the text you had begun.

In Web and Desktop, the message box says what sending does while an answer runs: the message is added to it, or with a harness that takes nothing in between, the answer is stopped and the message is sent next. Until the harness has it, the message stands above the box, where it can be edited or removed.

In Web and Desktop, deep research starts from the `+` menu or with `/deep-research` and is offered for sessions on a computer: local ones in the desktop app, and shared ones whose computer can do it. The report opens as a page of its own with its contents and sources, and can be copied, downloaded as Markdown and printed. A citation mark shows the saved passage and whether a second agent compared the statement with it. Such a comparison says what the passage says, not that it is true.

`Remote control` in the header of a desktop session shares it with a hosted server, shows whether the connection is up, and stops it. The first time you sign in to the server with an email code or an access token; after that one click is enough. A sign-in lasts 30 days, or until you sign out. `Settings` lists the server and signs out. The desktop app remembers the address, and the sign-in only where the operating system can encrypt it. The hosted sessions page lists each session with its computer, folder, harness and state.

To answer one passage in Web and Desktop, select it and choose `Reply`. This works anywhere in the conversation, in changes, outputs, previews and reports, and as far back as the conversation goes: scrolling up reads earlier messages. The passage stands above your words as a quote, and further passages can follow, each with its own answer. The agent receives all of it as one message with Markdown quotes; a passage of a change names its file.

A session shared from the desktop app is shared again whenever you continue it there, until you stop the sharing, sign out or the server closes it.

While an answer runs in the TUI, the input line says what `Enter` does. With harnesses that take a message into the running turn the message is added to it, with the others the answer is stopped and the message is sent next. Messages that still wait stand below the answer. What you write while a session starts is sent as one message when it is ready.

The workers pane appears with the first worker and stays when the tiers or the harness change. Workers that need an approval come first, then running, queued and finished ones. `Down` from the last composer line moves to the Workers badge and then into the list, `Alt+W` jumps straight to the list, `Enter` opens the selected worker, and `Esc` returns to the composer. While the list has the focus, no key answers a waiting approval.

## CLI commands

| Command | Purpose |
|---|---|
| `acpc [<prompt>]` | Start the interactive TUI (opening `/connect` on first run), or run a one-shot prompt (`-p`/`--prompt`, `--harness`, `-m`/`--model`, `-C`/`--cwd`, `--plain`). Piped input is added to the prompt: `git diff \| acpc -p "review this"` |
| `acpc -c` / `acpc -r [session]` | Open the latest session of this folder, or a session by the start of its ID or from a list. `-C <folder>` continues it in another folder and `--harness <id>` with another harness. When its harness no longer has the conversation or was removed, or the folder is another one, it goes on from the history that acpc saved |
| `acpc --worker <id> [--middle <id>]` | Run one session with [2 or 3 tiers](#tiers) (`--delegation-policy`); repeat `--worker-candidate` or `--middle-candidate` to offer several agents |
| `acpc -p "/deep-research [--deep] <question>" --allow-web` | Research a question on the web and print a [cited report](#deep-research) |
| `acpc --list-native` | Print the sessions the harness keeps itself, one JSON object per line |
| `acpc --replay <session> [--after-seq <n>]` | Print the stored events of a session, one JSON object per line |
| `acpc --bridge-host <url>` / `--remote-host <url>` | Bridge a live local session to a hosted server, or open hosted cloud Projects/Chats (`--bridge-token`) |
| `acpc harness <sync\|catalog\|install\|add\|test\|list\|remove>` | Add, test and remove harnesses, from the ACP Registry or your own |
| `acpc tiers <show\|set>` (`fusion`) | Show or change the saved [tiers](#tiers), including `--limit`, `--delegation-timeout-secs` and `--include-session-brief` (whether workers receive a short read-only brief of the session) |
| `acpc config <handoff\|add-dir\|clear-dirs\|storage>` | Configure mid-session handoff summarization, folders that every session may use besides its own, and [local history limits](#local-history-retention) |
| `acpc sessions` | List the sessions, the last used first: ID, folder, last use, harness and title, separated by tabs in a pipe |
| `acpc update [--version <tag>] [--check] [--force]` | Update `acpc` in place from GitHub Releases |
| `acpc uninstall [--purge] [-y]` | Remove the installed `acpc` binary (`--purge` also deletes local data) |

Install, update, and uninstall operations render concise stage and byte-progress status bars in interactive non-TUI terminals while remaining machine-readable when output is piped.

## Tiers

With 1 tier the lead harness works alone. With 2 tiers the lead hands tasks to workers, and with 3 tiers middle agents plan and review the work of the workers. `/tiers`, the desktop app and `acpc tiers set` change the same saved setup, and an open session follows it from its next message on; the options `--worker` and `--worker-candidate` choose the workers of a single session. Each lead harness keeps its own model when you change the lead.

A middle or worker tier can hold several candidates. A candidate is a harness, optionally with a model and an effort, and an intelligence from 1 to 10, where 10 is the smartest and several candidates may share a value. The agent above sees the candidates with their intelligence and names one for every task; if it names none, `acpc` refuses the task and lists them with their free places. A tier with one candidate needs no choice. A worker that is resumed keeps its candidate unless the agent above names another one, which it must do when that candidate was removed.

```sh
acpc tiers set --mode 2-tier --lead lh \
  --worker-candidate harness=codex,model=gpt-5,effort=high,intelligence=9 \
  --worker-candidate harness=devin,intelligence=6 \
  --limit harness=codex,max=2
```

A limit says how many middle agents and workers of one harness, or of one model of a harness, work at the same time in one session. A task over the limit is queued, the agent above is told so together with the candidates that are free, and neither the time in the queue nor the time an agent waits for an answer of yours counts toward a task timeout. An agent that waits for its own workers or for an answer gives its place to others meanwhile. The lead does not count. A changed limit reaches running sessions within a few seconds, also when another window or `acpc tiers set` saved it.

Agents delegate only through `acpc`. In every mode, including 1 tier, `acpc` switches off the subagent and workflow tools of the harnesses that have a switch for it: Claude, Codex, Copilot, Devin, Gemini, Grok, Kimi, `lh`, OpenCode and Qwen. A harness without a switch, or whose switch leaves a way around, is told not to use them.

## Deep research

`/deep-research [--deep] <question>` starts a separate session of the lead harness that plans questions, sends workers to search the web, and writes one Markdown report. With 1 tier the workers use the lead harness, otherwise the worker candidates of the session. The harnesses read the web with their own tools, and neither the lead nor its workers may edit files.

In an interactive session the research is one turn of the conversation. Text you send while it researches is added to it, and `Esc` or `Ctrl+C` stops it; a report that was already written stays. A `/deep-research` sent while the agent is answering waits for its turn. `/deep-research --continue [instruction]` goes on from the plan and the sources of the last research, also after a stop, a crash or the time limit. In the modes that ask, the first web request shows one more choice, "Allow web reading for this research": it covers public pages for the lead and the workers of this one run.

A research can also be asked for in a remote session. It then runs on the computer of that session, whose `acpc` has to be new enough. Cloud Chats, temporary chats and works that run on the server refuse it, because their containers have no web access.

`Enter` with an empty prompt opens the research on the screen: its report, its sources with every quotation and what the second agent said about it, and its searches and pages. `acpc --plain` prints the progress and the report as text; there `/cancel` stops the research and `/allow-web-for-this-research` gives the choice above.

Every finding is saved with its page and a quotation, and `acpc` itself writes the citation numbers and the list of sources from these passages. It sends a draft back when it names an unknown passage, quotes words that no cited passage has, or contains links of its own. Then a second agent, from another harness or model if the session has one, reads each statement together with its passages. What it does not find supported goes back to the lead once.

| Mark | Meaning |
|---|---|
| `[1]` | The second agent found the statement in the saved passage |
| `[1?]` | Not checked: no clear answer, the time was over, or no tool of the harness had opened the page |
| `[1!]` | The passage does not say it, or not in the quoted words |

When nothing could be checked, the marks carry no sign and one line at the top says so instead. A check covers "the passage says this", not "this is true". `acpc` does not load pages itself. When a harness shows the text of a page, `acpc` finds the passage in it, otherwise it only knows that the page was opened. A harness that hides both, such as Antigravity, therefore gets a report without checked citations.

| | Questions | Workers at once | Workers in total | Passages | Checking agents | No new workers after | Run ends after |
|---|---|---|---|---|---|---|---|
| default | 12 | 3 | 8 | 60 | 2, after a correction up to 4 | 12 min | 1 h |
| `--deep` | 24 | 6 | 24 | 120 | 4, after a correction up to 8 | 40 min | 3 h |

`acpc -p "/deep-research <question>" --allow-web` prints the report to stdout and the progress to stderr. The exit code is 0 when there is a report and nobody stopped the run. `Ctrl+C` stops the run, and a second one quits at once. `--continue` works there together with `-c` or `-r`.

The report stays in the session: `acpc -c` shows it again, and `/copy` and `/export` contain it. The agent of the session receives it together with your next prompt, so you can ask about it.

## Permissions

In a run with a prompt (`acpc "<prompt>"` or `-p`) nobody can answer a request, so these flags decide every one of them, and the run says at its start what is allowed. Saved interactive approval modes and "always" grants never apply to these runs. Harnesses are driven in their manual callback mode so the broker sees every request; enforcement is cooperative (a granted shell command can itself perform further actions, so grant commands narrowly).

| Flag | Effect |
|---|---|
| *(none)* | Only reading: every write, command and tool request is denied with a reason the agent can adapt to |
| `--allow-write` | Auto-approve edit/write tools whose target paths stay inside the workspace |
| `--allow-web` | Auto-approve web searches and reading `http` and `https` pages. Requests that name a local or private address stay denied, also by a name such as `nas.local`, `wiki.corp` or `vault.internal`; a public name that leads to such an address, or redirects there, is not recognised |
| `--allow-exec <exe[:sub1,sub2]>` | Auto-approve matching shell commands (repeatable). Commands containing shell operators (`&&`, `;`, `\|`, `>`, `<`, `$(...)`, backticks) never match, and neither do commands routed through a shell wrapper such as `sh -c` |
| `--dangerously-allow-all` | Approve every request without scoping; prints a warning and cannot be saved in configuration |

Denials are printed to stderr as they happen. After 20 denials the run stops with a non-zero exit code, so an agent cannot burn tokens on what it is not allowed to do. Forms and free-form questions still require a human and are always cancelled.

In interactive sessions you answer: the TUI and plain terminal keep the approval policy ladder (Manual, Allow Edits, Auto, Bypass; cycled with `Shift+Tab` or the status-bar mode badge) with per-session "always" grants. `Auto` is offered only when the active harness has a native auto approval mode; with other harnesses it is skipped, and a saved `Auto` falls back to Manual and is shown as Manual. When a harness has no mode that matches the chosen policy, `acpc` applies the policy itself to every request the harness sends, and moves the harness out of a planning or looser mode when it offers a better one. If every mode of the harness is looser than the chosen policy, `acpc` selects the strictest one that can do work, shows the harness's own name for it and says once in the conversation that the harness may act without asking; a worker in this position says it too, and `-p/--prompt` runs, which always ask for Manual, print it as a warning. Modes that change what the agent does, such as Plan or Ask, are never chosen in place of an approval mode; you can still pick them by name. A mode picked while a turn runs is shown as `mode:Manual → Plan` until the turn ends. When the harness changes its mode by itself, the TUI and the desktop app show the new mode, and `acpc` approves no more than both that mode and your last choice allow. Commands with shell operators never match an "always" grant in any mode, since the visible prefix no longer describes what runs.

An approval shows what will run or change: the command, the changed lines, the arguments of the tool or the paths. `←`/`→` choose an answer, `Enter` gives it, and `↑`/`↓` scroll a long request. Letters always go to your message and never answer; while a message is being written, `Esc` returns to the approval and keeps the message. Your answers stay in the conversation as one line each.

Questions of an agent open in the same place. `↑`/`↓` move, `Enter` chooses, a number marks its answer without sending it, `Tab` and `Shift+Tab` change the question, and `n` adds a note. `Ctrl+F` hides the questions and brings them back with everything entered so far. When a message is being written, they wait behind `Ctrl+F` instead of taking the keyboard.

## Local history retention

`acpc` keeps all local history unless you set a limit. `acpc config storage` prints the three limits, and `--max-sessions <count>`, `--max-age-days <days>` and `--max-db-mib <mib>` set them for the terminal and desktop apps that share the data directory; `0` takes a limit away. While it runs, `acpc` checks them at most once a day and deletes the sessions beyond the most recently used ones, those not used for longer, and then the least recently used ones while the data stored in `acpc.db` is larger. Sessions that are open anywhere are kept. Deleting history frees space inside `acpc.db` for new sessions; the file itself does not shrink. New limits apply from the next daily check. While the disk is full or the database is locked, the conversation goes on, the app says that it cannot be saved and tries again every second. A message or an answer you send in that time is refused and stays with you. If acpc ends before the disk works again, it waits up to 10 seconds and then says which conversations are not saved to the end.

Do not open `acpc.db` with another SQLite program while `acpc` runs. Such a program can remove the log file `acpc.db-wal` when it closes; the running `acpc` keeps working and saves everything when it ends, but no other `acpc` starts until then.

## Diagnostics

Healthy runs write no log files. Genuine failures (harness crashes with their captured `stderr` tail, ACP JSON-RPC errors, MCP/IPC rejections, approval auto-cancellations, store write errors) are appended to `<data-dir>/logs/errors.jsonl` (`0o700` directory, `0o600` files, rotated at 2 MB with two backups).

Opt-in verbose diagnostics:

- `--log-file <path>` or `ACPC_LOG=error|warn|info|debug|trace` — full structured lifecycle logs (orchestration, approvals, MCP bridge) as JSONL; with `ACPC_LOG` alone the file is `<data-dir>/logs/acpc.jsonl`
- `--trace-acp` or `ACPC_LOG_ACP=1` — redacted ACP frames per connection in `<data-dir>/logs/acp-wire-<connection-id>.jsonl`; rows include the native session ID once known. Files are keyed by connection because harnesses can share a native session ID. A long trace continues in `acp-wire-<connection-id>.2.jsonl` and so on after 32 MiB, and the oldest files are deleted when all of them together reach 512 MiB

All diagnostic output is secret-redacted (bearer tokens, bridge tokens, credential fields) before it reaches any file or failure report, and never writes to the terminal.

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
