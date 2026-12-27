# Command line, history and logs

## Commands

| Command | Purpose |
|---|---|
| `acpc [<prompt>]` | Start the interactive TUI (opening `/connect` on first run), or run a one-shot prompt (`-p`/`--prompt`, `--harness`, `-m`/`--model`, `-C`/`--cwd`, `--plain`). Piped input is added to the prompt: `git diff \| acpc -p "review this"` |
| `acpc -c` / `acpc -r [session]` | Open the latest session of this folder, or a session by the start of its ID or from a list. `-C <folder>` continues it in another folder and `--harness <id>` with another harness. When its harness no longer has the conversation or was removed, or the folder is another one, it goes on from the history that acpc saved |
| `acpc --worker <id> [--middle <id>]` | Run one session with [2 or 3 tiers](tiers.md#setup) (`--delegation-policy`); repeat `--worker-candidate` or `--middle-candidate` to offer several agents |
| `acpc -p "/deep-research [--deep] <question>" --allow-web` | Research a question on the web and print a [cited report](deep-research.md) |
| `acpc --list-native` | Print the sessions the harness keeps itself, one JSON object per line |
| `acpc --replay <session> [--after-seq <n>]` | Print the stored events of a session, one JSON object per line |
| `acpc --bridge-host <url>` / `--remote-host <url>` | Bridge a live local session to a hosted server, or open hosted cloud Projects/Chats (`--bridge-token`) |
| `acpc harness <sync\|catalog\|install\|add\|test\|list\|remove>` | Add, test and remove harnesses, from the ACP Registry or your own |
| `acpc tiers <show\|set>` (`fusion`) | Show or change the saved [tiers](tiers.md#setup), including `--limit`, `--delegation-timeout-secs` and `--include-session-brief` (whether workers receive a short read-only brief of the session) |
| `acpc config <handoff\|add-dir\|clear-dirs\|storage>` | Configure mid-session handoff summarization, folders that every session may use besides its own, and [local history limits](#local-history-retention) |
| `acpc sessions` | List the sessions, the last used first: ID, folder, last use, harness and title, separated by tabs in a pipe |
| `acpc update [--version <tag>] [--check] [--force]` | Update `acpc` in place from GitHub Releases |
| `acpc uninstall [--purge] [-y]` | Remove the installed `acpc` binary (`--purge` also deletes local data) |

Install, update, and uninstall operations render concise stage and byte-progress status bars in interactive non-TUI terminals while remaining machine-readable when output is piped.

## Local history retention

`acpc` keeps all local history unless you set a limit. `acpc config storage` prints the three limits, and `--max-sessions <count>`, `--max-age-days <days>` and `--max-db-mib <mib>` set them for the terminal and desktop apps that share the data directory; `0` takes a limit away. While it runs, `acpc` checks them at most once a day and deletes the sessions beyond the most recently used ones, those not used for longer, and then the least recently used ones while the data stored in `acpc.db` is larger. Sessions that are open anywhere are kept. Deleting history frees space inside `acpc.db` for new sessions; the file itself does not shrink. New limits apply from the next daily check. While the disk is full or the database is locked, the conversation goes on, the app says that it cannot be saved and tries again every second. A message or an answer you send in that time is refused and stays with you. If acpc ends before the disk works again, it waits up to 10 seconds and then says which conversations are not saved to the end.

Do not open `acpc.db` with another SQLite program while `acpc` runs. Such a program can remove the log file `acpc.db-wal` when it closes; the running `acpc` keeps working and saves everything when it ends, but no other `acpc` starts until then.

## Diagnostics

Healthy runs write no log files. Genuine failures (harness crashes with their captured `stderr` tail, ACP JSON-RPC errors, MCP/IPC rejections, approval auto-cancellations, store write errors) are appended to `<data-dir>/logs/errors.jsonl` (`0o700` directory, `0o600` files, rotated at 2 MB with two backups).

Opt-in verbose diagnostics:

- `--log-file <path>` or `ACPC_LOG=error|warn|info|debug|trace` — full structured lifecycle logs (orchestration, approvals, MCP bridge) as JSONL; with `ACPC_LOG` alone the file is `<data-dir>/logs/acpc.jsonl`
- `--trace-acp` or `ACPC_LOG_ACP=1` — redacted ACP frames per connection in `<data-dir>/logs/acp-wire-<connection-id>.jsonl`; rows include the native session ID once known. Files are keyed by connection because harnesses can share a native session ID. A long trace continues in `acp-wire-<connection-id>.2.jsonl` and so on after 32 MiB, and the oldest files are deleted when all of them together reach 512 MiB

All diagnostic output is secret-redacted (bearer tokens, bridge tokens, credential fields) before it reaches any file or failure report, and never writes to the terminal.

## Time limits of workers

| Variable | Meaning | Default |
|---|---|---|
| `ACPC_WORKER_SILENCE_SECS` | A worker without progress for this long is ended | `600` |
| `ACPC_CONTEXT_STALL_SECS` | The same for a worker whose context is at least 95% full | `120` |

Text, thoughts, tool calls, terminal output and plans count as progress. Raise the first value if your workers run long commands that print nothing.
