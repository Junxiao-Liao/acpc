# Logs

## Errors

`acpc` writes a log only when something goes wrong, for example when a harness crashes. The file is `logs/errors.jsonl` in the [data folder](settings.md#data-folder). It is replaced at 2 MB, and two older files are kept.

## A detailed log

```sh
acpc --log-file acpc.jsonl
ACPC_LOG=debug acpc
```

`ACPC_LOG` can be `error`, `warn`, `info`, `debug` or `trace`. Without `--log-file` the log goes to `logs/acpc.jsonl`.

## Messages between acpc and the harness

```sh
acpc --trace-acp
```

This writes all ACP messages to `logs/acp-wire-<connection>.jsonl`, one file per connection. A long log continues in a second file after 32 MiB. When all of them reach 512 MiB, the oldest are deleted. `ACPC_LOG_ACP=1` does the same.

## Secrets

Tokens and passwords are removed before anything is written. The logs still contain your conversations, so read them before you share them.
