# Named Cloudflare Tunnel deployment

This directory contains a Docker Compose template that exposes the acpc hosted OTP sign-in, cloud catalog, and cursor streams through a named Cloudflare Tunnel. It is a smoke-scope template: the container launches no agent runtime (no Podman or runtime sockets are mounted), so Secret Chats and durable hosted turns stay disabled even though the catalog, replay, and stream endpoints work. Other ingress modes and the OpenTofu automation remain pending.

## Build the binary

The image packages a prebuilt Linux glibc binary; no compilation happens inside Docker. Build on Linux for the target architecture, with glibc no newer than 2.41 (the `debian:trixie-slim` runtime):

```sh
cargo build --release --locked -p acpc-host-server --features cloud-catalog
```

The Docker build context includes only `target/release/acpc-host` and `target/debug/acpc-host`. If you use a different Cargo target directory, put the Linux binary at one of these paths. Set `ACPC_HOST_BINARY=target/debug/acpc-host` in `.env` to package the debug build.

## Configure

From this directory copy the examples and edit them:

```sh
cp .env.example .env
cp auth.example.json auth.json
```

In `.env`:

- `CLOUDFLARED_IMAGE`: required. Set the full `cloudflare/cloudflared` image reference with a pinned tag or digest. Use release `2025.4.0` or later for `--token-file`.
- `ACPC_TUNNEL_TOKEN_FILE`: path to a file containing only the tunnel token (default `./tunnel-token`).

Create the tunnel token file with the token issued for your named tunnel. It must be readable by UID 65532 inside the container: set owner or group appropriately with mode `0400` or `0440`, never world-readable. The same applies to `auth.json` if you treat it as sensitive, although it embeds no secrets — secrets come from `host.env`.

`host.env` holds the environment assignments referenced by `auth.json`, for example:

```sh
ACPC_SIGNING_KEY=<64 lowercase hex digits>
ACPC_RESEND_API_KEY=<resend api key>
```

In `auth.json` set `public_origin` to the exact public HTTPS origin you will serve and edit the allowlist, sender, and delivery provider. `cloud_database` stays at `/var/lib/acpc/cloud.sqlite3` inside the named volume.

## Tunnel route

In the Cloudflare dashboard, create or edit the named tunnel and add a public hostname identical to the `public_origin` authority, with service `http://127.0.0.1:8080` and the `HTTP Host Header` set to the exact configured public authority. The dashboard step is an operator action; nothing here automates Cloudflare API or DNS changes. The deployment is API-only today: there is no web root. No host ports are published, there is no CORS bypass, and the existing Host/Origin (CSRF) checks are unchanged.

## Run

```sh
docker compose --env-file .env -f compose.tunnel.yml config --quiet
docker compose --env-file .env -f compose.tunnel.yml up -d --build
```

Both containers run read-only as UID 65532 with all capabilities dropped and no new privileges. The tunnel shares the host container's network namespace, so nothing else is exposed.

## Caveats

- No agent sandbox is present in the host container: there is no runtime socket, so `--secret-chat-runtime` must not be configured here.
- Forwarded client IPs are intentionally ignored by the host today. OTP per-IP rate-limit buckets are therefore shared across the tunnel; do not disable the built-in OTP limits.
- There is no live public reference deployment.
