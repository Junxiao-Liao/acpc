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

## Keys and the internet

An agent never sees a key. `access` of a target names the variables that hold keys; the container gets placeholders, and the server puts the real key into requests to the addresses you list:

```json
"access": {
  "secrets": [
    {
      "variable": "OPENROUTER_API_KEY",
      "value_env": "ACPC_OPENROUTER_KEY",
      "origins": ["https://openrouter.ai"]
    }
  ],
  "may_send_to": ["https://search.example.com"]
}
```

`variable` is the name inside the container and `value_env` the variable of `acpc-host` with the key.

| An agent may | Where |
|---|---|
| Read pages | Every public address |
| Send data | The addresses of its keys and those in `may_send_to` |
| Reach private addresses | Only those in `trusted_origins`, such as a model server of your own |

The address of a page that an agent reads can itself carry some text of the chat.

## Check and start

```sh
acpc-host --check-hosted-runtime /path/to/runtime.json
acpc-host --auth-config auth.json --secret-chat-runtime /path/to/runtime.json
```

## What an agent can do there

Each chat runs in its own container with a read-only system, two processors, 2 GB of memory and at most 1024 processes. The container ends with the answer.
