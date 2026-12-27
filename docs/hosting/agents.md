# Run agents on the server

Without this step, sign-in, saved chats and sessions of your computers work, but the server cannot answer a chat. The container templates leave it out; run `acpc-host` directly on the machine for it.

## What you need

- Linux with rootless Podman, for the user that runs `acpc-host`
- An image that contains a harness
- 2 GB of memory for each chat that answers at the same time

## The settings file

Copy [`runtime.example.json`](https://github.com/Junxiao-Liao/acpc/blob/main/deploy/runtime.example.json).

| Field | Meaning |
|---|---|
| `podman` | Path of Podman |
| `targets` | The harnesses you offer |
| `default_target` | The one used if nothing is chosen |
| `workspace_root` | Optional folder for the files of the chats, with mode 700 |

Each target has an `image` with its exact digest, a `command`, a `default_model` and its `models`. A model has a `tokenizer` (`cl100k_base` or `o200k_base`), its size in `context_tokens`, and `reserve_tokens`, the room kept for the answer.

## Check and start

```sh
acpc-host --check-hosted-runtime /path/to/runtime.json
acpc-host --auth-config auth.json --secret-chat-runtime /path/to/runtime.json
```

## What an agent can do there

Each chat runs in its own container without network, with a read-only system, two processors, 2 GB of memory and at most 1024 processes. The container ends with the answer.
