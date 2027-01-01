# The server

The server is a program called `acpc-host`. It serves the web app, answers chats there with agents, and connects the web app with your computers. The terminal and the desktop app work without it.

```text
browser ── Cloudflare ── tunnel ── acpc-host ── agents in containers
your computer ── acpc ── remote control ── acpc-host
```

## What you need

- A Linux machine with x86-64 or ARM and Debian 13, Ubuntu 24.04 or newer, and an ordinary user on it who may use `sudo`
- 2 GB of memory for all three harnesses, or 1 GB for `lh` alone, and 20 GB of disk
- A domain at Cloudflare and a [tunnel](network.md)

On a machine with two processors and 2 GB, two chats with each harness were started at once: all six were answered within 45 seconds and more than 1 GB stayed free. The server itself needs about 65 MB. More memory lets more chats run at the same time instead of waiting in line.

The systems named above are for the agents and their Podman. The program `acpc-host` itself needs no other libraries and runs on any Linux, for example for [your own computers only](#only-for-your-own-computers).

## Set up

```sh
curl -fsSL "https://github.com/Junxiao-Liao/acpc/releases/latest/download/acpc-host-$(uname -m)-unknown-linux-gnu.tar.gz" | tar -xz
./acpc-host --setup
```

The setup first names what the machine still needs, such as Podman, with the commands for it. Then it asks for the address, a name and a password for you as the admin, the token of the tunnel and the [harnesses](agents.md) to have. It creates the rest and starts the server. Passwords and keys do not appear on the screen.

Open the address and sign in. Add people under **Settings → People** and keys or subscriptions under **Settings → Shared models**.

To change an answer later, run `~/acpc-server/programs/acpc-host --setup` again. Enter keeps what is there.

## What is where

Everything is in `~/acpc-server`, and only your user can read it.

| Name | Content |
|---|---|
| `auth.json`, `agents.json`, `server.json` | [Accounts](sign-in.md#authjson), [agents](agents.md) and the port |
| `secrets.env`, `tunnel-token` | The keys |
| `data` | Chats, projects and the settings made in the web app |
| `agents` | Harnesses and the files of the chats |
| `backups` | The [backups](operate.md#backups) |
| `programs` | The server, the web app and the tunnel |

Two services of your user, `acpc-server` and `acpc-tunnel`, start with the machine and again after a crash.

## Only for your own computers

To use the web app only for [remote control](../remote/remote-control.md), without agents on the server, there are also [templates for containers](https://github.com/Junxiao-Liao/acpc/blob/main/deploy/README.md).
