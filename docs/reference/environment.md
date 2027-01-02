# Environment variables

| Variable | Meaning | Default |
|---|---|---|
| `ACPC_WORKER_SILENCE_SECS` | Seconds without progress after which a worker is ended, also while a tool runs | `600`, or `1800` while a tool runs |
| `ACPC_CONTEXT_STALL_SECS` | The same for a worker whose context is at least 95% full | `120` |
| `ACPC_REMOTE_CONTROL_TOKEN` | Token for [`--remote-control`](../remote/remote-control.md) | |
| `ACPC_LOG` | Level of the [detailed log](logs.md) | off |
| `ACPC_LOG_WAIT_SECS` | Most seconds that `acpc` waits at its end for a slow or busy [log database](logs.md) | `1` |
| `ACPC_LOG_ACP` | `1` logs all ACP messages | off |

For example, for workers that run long tests without output:

```sh
ACPC_WORKER_SILENCE_SECS=3600 acpc
```

The variables of the installer are on the page of the [terminal app](../start/terminal.md).
