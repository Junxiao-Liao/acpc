# Hosted ingress

The templates in this directory expose the acpc hosted OTP sign-in, cloud catalog, and cursor streams. Both are smoke-scope templates: the container launches no agent runtime (no Podman or runtime sockets are mounted), so temporary chats and durable hosted turns stay disabled even though the catalog, replay, and stream endpoints work.

Two ingress modes are available:

- `compose.tunnel.yml`: named Cloudflare Tunnel, documented first below.
- `compose.pages.yml`: zero-domain ingress using Cloudflare Pages in front of a Caddy origin, documented second.

## The image

Every release publishes `ghcr.io/junxiao-liao/acpc-host` for amd64 and arm64, with the server and the web app inside. `ACPC_HOST_IMAGE` in `.env` or `.env.pages` names the one to run; the examples name the release they belong to.

### Build it yourself

The image packages a prebuilt Linux glibc binary and the built web app; no compilation happens inside the container build. Build on Linux for the target architecture, with glibc no newer than 2.41 (the `debian:trixie-slim` runtime):

```sh
cargo build --release --locked -p acpc-host-server --features cloud-catalog
npm --prefix web ci && npm --prefix web run build
```

Then add `-f compose.build.yml` after the template and `--build` after `up` in the commands below. It replaces the published image with `acpc-host:local`. The container build context includes only `target/release/acpc-host`, `target/debug/acpc-host` and `web/dist`. If you use a different Cargo target directory, put the Linux binary at one of these paths. Set `ACPC_HOST_BINARY=target/debug/acpc-host` in `.env` to package the debug build.

## Named Cloudflare Tunnel

### Configure

From this directory copy the examples and edit them:

```sh
cp .env.example .env
cp auth.example.json auth.json
cp host.env.example host.env
```

In `.env`:

- `CLOUDFLARED_IMAGE`: the version the tests use. If you change it, keep a pinned tag or digest, `2025.4.0` or later for `--token-file`.
- `ACPC_TUNNEL_TOKEN_FILE`: path to a file containing only the tunnel token (default `./tunnel-token`).

Create the tunnel token file with the token issued for your named tunnel. It must be readable by UID 65532 inside the container: with rootless Podman `chmod 400 tunnel-token && podman unshare chown 65532 tunnel-token`, never world-readable. `auth.json` embeds no secrets and may be world-readable.

`host.env` holds the secrets that `auth.json` refers to; set its mode to `0600`. [Sign-in settings](../docs/hosting/sign-in.md) describes the signing key, the three mail services, the test mail and the keys for notifications, and [Look after the server](../docs/hosting/operate.md) covers reboots, backups, updates and mails that do not arrive.

In `auth.json` set `public_origin` to the exact public HTTPS origin you will serve and edit the allowlist, sender, and delivery provider. People stay signed in when the server restarts; taking an address off the allowlist ends its sign-ins with the next start, and a new signing key ends all of them. `cloud_database` stays at `/var/lib/acpc/cloud.sqlite3` inside the named volume.

### Tunnel route

In the Cloudflare dashboard, create or edit the named tunnel and add a public hostname identical to the `public_origin` authority, with service `http://127.0.0.1:8080` and the `HTTP Host Header` set to the exact configured public authority. The dashboard step is an operator action; nothing here automates Cloudflare API or DNS changes. The host serves the web app and the API at this one address, with the response headers of `web/public/_headers`. No host ports are published, there is no CORS bypass, and the existing Host/Origin (CSRF) checks are unchanged.

### Run

```sh
podman compose --env-file .env -f compose.tunnel.yml config --quiet
podman compose --env-file .env -f compose.tunnel.yml up -d
```

`podman ps` shows the server as healthy once it answers. The check runs `acpc-host --check-health 8080` inside the container, which asks `/healthz`. That path needs no sign-in, says only that the server is up and accepts any host name; with Pages, Caddy does not pass it on.

Both containers run read-only as UID 65532 with all capabilities dropped and no new privileges. The tunnel shares the host container's network namespace, so nothing else is exposed.

### Caveats

- No agent sandbox is present in the host container: there is no runtime socket, so `--secret-chat-runtime` must not be configured here.
- The host counts sign-in requests per visitor and takes the visitor's address from `CF-Connecting-IP`, but only on connections from its own machine. Cloudflare sets that header itself; if you put another proxy in front of the host, let it set the header and never pass on the one a client sent.
- There is no live public reference deployment.

## Zero-domain Cloudflare Pages ingress

`compose.pages.yml` fronts the same host container with a Caddy reverse proxy on the operator's own VPS, and a Cloudflare Pages project proxies API requests to it. The Pages hostname is the public origin; the VPS hostname is only a private origin that requires a shared secret.

### Operator setup

1. Point a TLS-capable hostname at your VPS, for example an sslip.io or DuckDNS name. Caddy obtains and renews certificates automatically and needs inbound ports 80 and 443 only. Rootless Podman may open them once `net.ipv4.ip_unprivileged_port_start` is 80 or lower.
2. Copy `.env.pages.example` to `.env.pages` and fill it in:
   - `CADDY_IMAGE`: the version the tests use; keep a pinned tag or digest if you change it.
   - `ACPC_ORIGIN_HOST`: the VPS hostname, for example `example.203.0.113.10.sslip.io`.
   - `ACPC_PUBLIC_HOST`: the Pages hostname, for example `example.pages.dev`.
   - `ACPC_ORIGIN_SECRET`: generate with `openssl rand -hex 32` (64 lowercase hex). Do not log, commit, or expose it — note that `podman compose config` prints expanded secrets, so avoid running it where output is captured. Set the `.env.pages` file mode to `0600`.
   Set the same value as a secret in the Pages project so the two ends match.
3. Keep `auth.json` and `host.env` exactly as in the tunnel template, except that `public_origin` in `auth.json` must be the Pages origin, for example `https://example.pages.dev` — not the VPS origin hostname.
4. In the already-created operator Pages project, configure the variable `ACPC_ORIGIN` as `https://<ACPC_ORIGIN_HOST>` and the secret `ACPC_ORIGIN_SECRET` identical to the private Caddy env value. The middleware validates both before proxying.
5. Deploy either the API-only placeholder or the web app build using the Wrangler CLI with your operator authentication.

   API-only placeholder:

   ```sh
   cd deploy/pages
   wrangler pages deploy public --project-name <project>
   ```

   Web app, from the same release as the image:

   ```sh
   mkdir -p web/dist && tar -xzf acpc-web-dist.tar.gz -C web/dist
   cd deploy/pages
   wrangler pages deploy ../../web/dist --project-name <project>
   ```

   If you build the web app yourself, copy `deploy/pages/public/_routes.json` into `web/dist` first; the archive of the release has it.

   The Pages project root must include `functions/`; `_routes.json` limits middleware execution to `/api/*` and `/ws`. The deployed static copy is served same-origin behind the existing proxy middleware; no cross-origin configuration is added.
6. Validate the Compose file and start the stack from `deploy`:

   ```sh
   podman compose --env-file .env.pages -f compose.pages.yml config --quiet
   podman compose --env-file .env.pages -f compose.pages.yml up -d
   ```

### Zero-domain caveats

- The middleware strips client-supplied forwarding headers, hands the visitor's address to the host as `X-Acpc-Visitor-Address` so that sign-in limits count per visitor, never follows redirects, and fails closed on any redirect, invalid configuration, or origin error. Never bypass this by pointing clients at the raw origin: the OTP flow, Origin checks, and cookie security depend on the Pages origin.
- The pages follow a conversation as server-sent events. A computer that shares a session keeps one WebSocket open, at `/api/remote-works/connect` or `/ws`. Both pass through without buffering.
- The placeholder remains API-only; the optional Web build adds the client. These Compose templates still do not launch agents, bypass OTP, or provide a live deployment, and there is no live Cloudflare verification in this repository yet.
- Caddy terminates TLS with automatic certificates; do not disable TLS verification or expose additional ports.


## Optional hosted agent runtime

The Compose templates intentionally omit agent execution. Durable hosted chat turns, temporary chats, target validation, context budgeting, and hosted compaction require a separate rootless-Podman runtime configuration passed with `--secret-chat-runtime`; without it those routes fail closed with `404 hosted runtime unavailable` while sign-in, catalog, replay, and live bridge control remain available.

Copy `runtime.example.json` privately, replace the image digest, command, model IDs, and token budgets, then validate it on the host before enabling it:

```sh
acpc-host --check-hosted-runtime /path/to/runtime.json
```

The top-level `image`, `command`, and `args` remain required compatibility launch fields and must use the same digest-pinned image and absolute in-container entrypoint shape even when all durable turns use named targets. Each target declares its exact digest-pinned image, entrypoint, default model, and per-model `tokenizer`, `context_tokens`, and `reserve_tokens`. Supported tokenizers are `cl100k_base` and `o200k_base`; `reserve_tokens` must leave room for the response. `default_target` must name a configured target. `workspace_root` is optional, but when present hosted durable turns mount one per-chat workspace. Runtime containers have no network of their own: all traffic goes through `acpc-host`, which [adds the keys and limits where an agent may send data](../docs/hosting/agents.md#keys-and-the-internet). They are launched with a read-only root, all capabilities dropped, a 1 GB tmpfs workspace unless a lease is mounted, 1 GB of temporary files, two CPUs, 2 GB memory (the temporary files count toward it), and a 1024-process limit; plan 2 GB for every chat that answers at the same time. A container runs until its answer is ready, its chat is closed or the host ends; the host removes what an earlier host left behind when it starts and every ten minutes.

Rootless Podman must be available to the host-server process as the same user that runs it. The provided read-only Compose image does not bundle or mount a working rootless Podman environment; run the host binary natively for hosted turns or deliberately extend the deployment image and user namespace setup. Do not expose a rootful Docker or Podman socket as a substitute.

## OpenTofu or Terraform

The `deploy/tofu` configuration can drive either ingress template on an existing Linux machine with local Podman Compose (`podman` + `podman-compose`; set `PODMAN_COMPOSE_PROVIDER=podman-compose` if `docker-compose` is also installed without a running Podman socket) installed. It runs the published image of the env file; with `build_profile` set to `release` or `debug` it builds the image from the local binary instead. Copy the example variables and edit them:

```sh
cp deploy/tofu/example.tfvars.example deploy/tofu/local.tfvars
```

Set `ingress_mode` to `tunnel` or `pages` in `local.tfvars`, then run from the repository root:

```sh
tofu -chdir=deploy/tofu init
tofu -chdir=deploy/tofu plan -var-file=local.tfvars
tofu -chdir=deploy/tofu apply -var-file=local.tfvars
```

OpenTofu 1.6+ is expected; Terraform CLI 1.6+ can substitute for `tofu` with the same commands.

Keep credentials in `host.env`, the tunnel token file, or `.env.pages` as described for each ingress mode. Do not use `TF_VAR_*` for secrets; the plan and state store nonsecret names, the revision marker, and hashes of the build artifacts and public templates only.

Apply invokes Compose config and up, recreating the containers, and rebuilding the image if `build_profile` is set, under the same project while retaining the named volumes. A second unchanged plan is a no-op. Increment `deployment_revision` privately when the env file, auth config, or token file changes, or when you need to retry or reconcile drift.

Use separate state, directories, and Compose project names for different installations; do not change a project name in place because the volumes belong to the project. Switching ingress mode under the same project retains the catalog volume but removes the old ingress container, so expect a momentary interruption. `tofu destroy` removes only the deployment marker; it deletes no Compose resources or data. To stop a deployment, use the Compose command for the selected template with the same `--project-name`, `--env-file`, and `-f` values plus `stop`.

The configuration does not provision the machine, firewall, DNS, or Cloudflare resources, and it does not install or start any runtime socket.
