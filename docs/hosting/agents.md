# Run agents on the server

The setup asks which harnesses to have. Each answer runs in a container of its own, which rootless Podman starts for the user of the server.

## The settings file

The setup writes `~/acpc-server/agents.json`. After a change, run the setup again.

| Field | Meaning |
|---|---|
| `folder` | Folder with mode 700 for harnesses, files of the chats and temporary files |
| `harnesses` | The harnesses to have; only `lh` if left out |
| `default_harness` | The one used if nothing is chosen |
| `agents_memory_mb` | Memory for all agents together; left out, it is the memory of the machine less 512 MB for the server |
| `podman` | Path of Podman, `/usr/bin/podman` if left out |
| `base_image` | Image the harnesses run on, `docker.io/library/buildpack-deps:trixie-curl` if left out, which is Debian with `curl` |

| Harness | Name in the file | Memory | Keys it can use | Subscription |
|---|---|---|---|---|
| [lh](https://github.com/Junxiao-Liao/lh) | `lh` | 256 MB | Every provider built into `lh` | |
| [OpenCode](https://opencode.ai) | `opencode` | 768 MB | OpenRouter, Anthropic, OpenAI, Google Gemini | ChatGPT |
| Antigravity | `agy` | 512 MB | Google Gemini | Google |

The server downloads each harness from its maker, checks the checksum and keeps one version. An update in the settings page downloads the new version for new chats and deletes the old one once its last chat ends.

A harness that needs more memory than the agents have starts switched off.

## Keys and models

The admin adds keys for everybody under **Settings → Shared models**, and each person can add their own under **Settings → My models**. A person's own key comes first. Keys are stored encrypted with the signing key and are never shown again; a new signing key makes them unreadable, so they have to be entered again.

The models of a harness can be limited by rules. `*` stands for any text, so `openrouter/*:free` offers what OpenRouter gives away, and the list follows by itself. A new chat starts with the first model of the first rule, or without rules with the one the harness itself would take.

`lh` itself tells the server which providers it knows, so an update of `lh` can bring new ones.

**Add key → Another provider** adds a service that is not in the list, by its address, API format and key. One from the admin is for everybody and may be a server in the private network. One of a person is only for them and needs a public `https://` address. For a server on the same machine enter `http://127.0.0.1` with its port. `lh` uses it; OpenCode and Antigravity do not.

When a provider answers that a key is used too often, all chats with that key and model wait in one line and go on one after the other. After 45 seconds, or at once if the provider names a longer time, the refusal goes to the harness.

## Web search

`lh` searches and reads pages through Parallel, Exa and Jina without a key. They are free up to a limit.

Under **Settings → Shared models → Web search** the admin adds more for everybody: a paid service such as DeepSeek, Tavily or Brave Search with its key, or a SearXNG server of your own with its address. DeepSeek also reads pages.

The agent sees every service that is on and can use several for one question, also in deep research. OpenCode and Antigravity bring their own search.

## Subscriptions

**Sign in** on the same pages uses a subscription instead of a key. The server runs the harness's own sign-in in a container and shows its link, and the code to enter there or a field for the code you get. For the same models a subscription comes before a key, and a person's own before a shared one.

All chats of a sign-in share its tokens, and the server renews them for all of them once. Some providers do not allow sharing a subscription and may block the account.

## What an agent can reach

An agent never sees a key or a token of a subscription. Its container gets a placeholder, and the server puts the real one into requests to the address of the provider. When a harness asks its provider for a new token, the server keeps the token from the answer and passes on a placeholder.

| An agent may | Where |
|---|---|
| Read pages | Every public address |
| Send data | The addresses of its providers, of the web search services that are on, and those in `may_send_to` |
| Reach private addresses | Only those in `trusted_origins`, and the servers the admin added as a provider or web search |

The address of a page that an agent reads can itself carry some text of the chat.

## What an agent can do there

Each chat runs in its own container with a read-only system, two processors, the memory of its harness and at most 1024 processes. The container ends with the answer.

When the memory for agents is used up, messages wait in line, and the chat shows how many are before it. The person with the fewest running answers comes first. Messages in line survive a restart of the server. A temporary chat that nobody has open gives its memory to a waiting message; one that is open does so after ten quiet minutes.

## Disk space

**Settings → Server** shows the admin the memory, the disk and who uses how much. The limits for one chat, one person and everybody together are set there; until then they are 500 MB, 2000 MB and half of the disk.

At a limit nothing is deleted. The chat goes on, but its folder is read-only and the answer says why; new project files are refused. An agent that writes past the limit, or fills the disk up to its last 512 MB, is stopped with the reason.

The server removes by itself what nobody needs: temporary files, containers left behind by a crash, earlier versions of harnesses, earlier base images and old backups.

## A harness of your own

`harness_list` names a file with further harnesses and providers, in the shape of [`known_harnesses.toml`](https://github.com/Junxiao-Liao/acpc/blob/main/host-server/src/harnesses/known_harnesses.toml) but as JSON. A harness comes from an ACP registry or from the releases of a GitHub repository.

`own_harnesses` starts a container image you built. It names the exact digest, the command, the models and, under `access`, the variables with its keys:

```json
"own_harnesses": {
  "mine": {
    "image": "sha256:…",
    "command": "/usr/local/bin/my-agent",
    "args": ["acp"],
    "memory_mb": 512,
    "default_model": "my-model",
    "models": {
      "my-model": { "tokenizer": "o200k_base", "context_tokens": 32768, "reserve_tokens": 4096 }
    },
    "access": {
      "secrets": [
        { "variable": "MY_KEY", "value_env": "ACPC_MY_KEY", "origins": ["https://api.example.com"] }
      ]
    }
  }
}
```

`variable` is the name inside the container and `value_env` the variable of `acpc-host` with the key.
