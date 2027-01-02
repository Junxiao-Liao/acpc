# Logs

## Errors and timings

`acpc` and the local `acpc-host` keep a small database, `logs/log.db` in the [data folder](settings.md#data-folder). It is a SQLite file, separate from your sessions, so you can delete it at any time. The next entry starts a new one.

| Table | One row for |
|---|---|
| `program_runs` | One run of a program: version, process, start and end. Without an end it still runs or crashed. |
| `errors` | One error, for example when a harness crashes, a worker fails or a task moves to another candidate. `times` counts repeats in the same run. |
| `hourly_timings` | How often an operation ran in one hour and how long it took |
| `slow_operations` | One operation that took unusually long, with the name of the tool, harness or request |
| `cpu_profiles` | One [CPU profile](#cpu-profiles); the last ten are kept |

`run_id` names the row of `program_runs`. Columns ending in `_ms` hold milliseconds, as a time since 1970 or a duration, and those in `_us` microseconds. `details` is JSON.

Any SQLite program can read the file, also while `acpc` runs. Open it read-only. The newest entries can still be in `log.db-wal` beside it, so copy both files if you copy the log. For example, the last ten errors:

```sh
sqlite3 -readonly log.db "SELECT datetime(last_at_ms / 1000, 'unixepoch'), event, message, times FROM errors ORDER BY last_at_ms DESC LIMIT 10"
```

These operations are timed:

| `operation` | From … to | Slow after |
|---|---|---|
| `program_start` | Start of the program to the first screen, the sent prompt or the open port | 5 s |
| `turn` | Your message to the end of the answer | 30 min |
| `harness_start` | Start of the harness to its first answer | 20 s |
| `harness_prompt` | One prompt to a harness, also of a worker | 30 min |
| `tool_call` | Start to end of a tool, with the time it waits for your approval | 5 min |
| `context_assembly` | Collecting what is sent along with your message | 2 s |
| `session_write` | One write to the session database | 500 ms |
| `draw_screen` | Drawing the terminal screen once | 250 ms |
| `http_request` | One request to the local `acpc-host` | 2 s |

Nothing of your conversations is stored: no messages, commands, or tool inputs and outputs. What a harness says when it fails can repeat a message, so the database only has the kind of failure, such as its error code or exit code. The words of the harness are in the [detailed log](#a-detailed-log). Texts of system errors can contain file names.

`acpc` writes at most once a minute, within two seconds after an error, and when it ends. Commands such as `acpc harness list` only store errors. Entries are deleted after 30 days, and the file never gets larger than 32 MiB. If it cannot be written, `acpc` goes on without it.

Earlier versions wrote errors to `logs/errors.jsonl`. Those files are deleted when they are 30 days old.

## CPU profiles

On Linux and macOS, `/profile` in the terminal app records for 30 seconds which functions use the CPU. `/profile 60` records for a minute, and 300 seconds are the most. `acpc-host --workspace-root <folder> --cpu-profile 60` does the same from its start. If the program ends earlier, the profile up to then is saved.

The result is in the table `cpu_profiles`. `stacks` has one line for each chain of functions, from the thread to the innermost function, with the number of samples:

```sh
sqlite3 -readonly log.db "SELECT stacks FROM cpu_profiles ORDER BY id DESC LIMIT 1" > profile.folded
```

Programs such as `flamegraph.pl`, `inferno-flamegraph` and [speedscope](https://www.speedscope.app) show this file as a picture. A profile only holds names of functions and threads. The time of a function that calls no other one can count for the function that called it.

## A detailed log

```sh
acpc --log-file acpc.jsonl
ACPC_LOG=debug acpc
```

`ACPC_LOG` can be `error`, `warn`, `info`, `debug` or `trace`. Without `--log-file` the log goes to `logs/acpc.jsonl`.

## The log of a server

`acpc-host --auth-config auth.json --log-file server.jsonl` writes when the server starts and stops and what went wrong, such as a harness that could not be installed. Failures also go to the standard error output, which `podman logs` shows. The admin sees the most important entries under [**Settings → Log**](../hosting/operate.md#log).

## Messages between acpc and the harness

```sh
acpc --trace-acp
```

This writes all ACP messages to `logs/acp-wire-<connection>.jsonl`, one file per connection. A long log continues in a second file after 32 MiB. When all of them reach 512 MiB, the oldest are deleted. `ACPC_LOG_ACP=1` does the same.

## Secrets

Tokens and passwords are removed before anything is written. The detailed log and the ACP messages still contain parts of your conversations, so read them before you share them.
