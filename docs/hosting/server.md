# The server

The server is a program called `acpc-host`. It serves the web app and connects it with your computers. You need it only for the web app and for [remote control](../remote/remote-control.md). The terminal and the desktop app work without it.

```text
browser ── Cloudflare ──┬── tunnel ─────────────── acpc-host
                        └── Pages ── Caddy ─────── acpc-host
your computer ── acpc ── bridge ────────────────── acpc-host
```

## What you need

- A Linux machine, x86-64 or ARM, with Podman and Podman Compose
- An account at Cloudflare, for one of two [ways to the internet](network.md)
- A [mail service](sign-in.md#mail-service) that sends the sign-in codes: Resend, Brevo or an SMTP account

## Steps

1. Get the folder [`deploy/`](https://github.com/Junxiao-Liao/acpc/tree/main/deploy) of the [latest release](https://github.com/Junxiao-Liao/acpc/releases/latest). Its templates run the published image `ghcr.io/junxiao-liao/acpc-host`, which contains the server and the web app.
2. Write the [sign-in settings](sign-in.md).
3. Choose a [network setup](network.md) and start it.
4. Let it [start after a reboot](operate.md#start-after-a-reboot) and make backups.
5. Optionally let the server [run agents](agents.md).

## Containers

The containers are read-only, have no special rights and do not run as root. The chats and projects are in a volume that stays when you update.

## With OpenTofu or Terraform

[`deploy/tofu`](https://github.com/Junxiao-Liao/acpc/blob/main/deploy/README.md#opentofu-or-terraform) sets up the same on an existing machine. It does not create the machine, the firewall or anything at Cloudflare.
