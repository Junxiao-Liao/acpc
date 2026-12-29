# Logs

## Errors

`acpc` writes a log only when something goes wrong, for example when a harness crashes, a worker fails or a task moves to another candidate. The file is `logs/errors.jsonl` in the [data folder](settings.md#data-folder). It is replaced at 2 MB, and two older files are kept.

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

Tokens and passwords are removed before anything is written. The logs still contain your conversations, so read them before you share them.
