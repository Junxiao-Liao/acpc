# Hosting your own server

The server provides the web app, which you can also install on a phone. It stores chats and projects and lets you control live sessions on your computers. The terminal and desktop apps do not need it.

Download `acpc-host-x86_64-unknown-linux-gnu.tar.gz` and `acpc-web-dist.tar.gz` from [the latest release](https://github.com/Junxiao-Liao/acpc/releases/latest). The templates for the steps below are in [`deploy/`](https://github.com/Junxiao-Liao/acpc/tree/main/deploy), and its [README](https://github.com/Junxiao-Liao/acpc/blob/main/deploy/README.md) describes every setting.

## Network setup

| | Cloudflare Tunnel | Cloudflare Pages and Caddy |
|---|---|---|
| You need | a domain at Cloudflare | a server with ports 80 and 443 open, no domain |
| Open ports | none | 80 and 443 |
| Template | `compose.tunnel.yml` | `compose.pages.yml` |
| Steps | [named tunnel](https://github.com/Junxiao-Liao/acpc/blob/main/deploy/README.md#named-cloudflare-tunnel) | [zero-domain ingress](https://github.com/Junxiao-Liao/acpc/blob/main/deploy/README.md#zero-domain-cloudflare-pages-ingress) |

```text
browser ── Cloudflare ──┬── tunnel ─────────────── acpc-host
                        └── Pages ── Caddy ─────── acpc-host
your computer ── acpc ── bridge ────────────────── acpc-host
```

## Sign-in

Users sign in with a code sent by email. `auth.json` contains the allowed addresses, the sender and the public URL. `host.env` contains the secrets:

```sh
ACPC_SIGNING_KEY=<64 lowercase hex digits>
ACPC_RESEND_API_KEY=<resend api key>
```

If you remove an address, its sign-ins stop working after a restart. A new signing key signs everyone out.

## Run it

```sh
podman compose --env-file .env -f compose.tunnel.yml config --quiet
podman compose --env-file .env -f compose.tunnel.yml up -d --build
```

The containers are read-only, have no capabilities and do not run as root. [OpenTofu or Terraform](https://github.com/Junxiao-Liao/acpc/blob/main/deploy/README.md#opentofu-or-terraform) can deploy the same setup to an existing machine.

## Connect a computer

`/bridge` in the terminal or `Remote control` in the desktop app shares a session with the server. The session keeps running on your computer. The server only relays it and does not store the conversation.

## Running agents on the server

To let the server answer chats itself, you need rootless Podman and a [runtime configuration](https://github.com/Junxiao-Liao/acpc/blob/main/deploy/README.md#optional-hosted-agent-runtime). Without it, sign-in, saved chats and live sessions still work. Allow 2 GB of memory per chat running at the same time. Check the configuration before enabling it:

```sh
acpc-host --check-hosted-runtime /path/to/runtime.json
```
