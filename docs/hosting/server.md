# The server

The server is a program called `acpc-host`. It serves the web app and connects it with your computers. You need it only for the web app and for [remote control](../remote/remote-control.md). The terminal and the desktop app work without it.

```text
browser ── Cloudflare ──┬── tunnel ─────────────── acpc-host
                        └── Pages ── Caddy ─────── acpc-host
your computer ── acpc ── bridge ────────────────── acpc-host
```

## What you need

- A Linux machine with Podman and Podman Compose
- An account at Cloudflare, for one of two [ways to the internet](network.md)
- An account at [Resend](https://resend.com/), which sends the sign-in codes

## Steps

1. Download `acpc-host-x86_64-unknown-linux-gnu.tar.gz` and `acpc-web-dist.tar.gz` from the [latest release](https://github.com/Junxiao-Liao/acpc/releases/latest).
2. Get the templates in [`deploy/`](https://github.com/Junxiao-Liao/acpc/tree/main/deploy), and put the program and the web app where its [guide](https://github.com/Junxiao-Liao/acpc/blob/main/deploy/README.md#build-the-server-and-the-web-app) says.
3. Write the [sign-in settings](sign-in.md).
4. Choose a [network setup](network.md) and start it.
5. Optionally let the server [run agents](agents.md).

## Containers

The containers are read-only, have no special rights and do not run as root. The chats and projects are in a volume that stays when you update.

## With OpenTofu or Terraform

[`deploy/tofu`](https://github.com/Junxiao-Liao/acpc/blob/main/deploy/README.md#opentofu-or-terraform) sets up the same on an existing machine. It does not create the machine, the firewall or anything at Cloudflare.
