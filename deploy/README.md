# Hosted ingress

The templates in this directory expose the acpc sign-in, cloud catalog, and cursor streams. They serve only people who control their own computers from the web app: the containers run no agents, so chats on the server get no answer. For those, [set up the server](../docs/hosting/server.md) directly on the machine instead.

Two ingress modes are available:

- `compose.tunnel.yml`: named Cloudflare Tunnel, documented first below.
- `compose.pages.yml`: zero-domain ingress using Cloudflare Pages in front of a Caddy origin, documented second.

## The image

Every release publishes `ghcr.io/junxiao-liao/acpc-host` for amd64 and arm64, with the server and the web app inside. `ACPC_HOST_IMAGE` in `.env` or `.env.pages` names the one to run; the examples name the release they belong to.

### Build it yourself

The image packages a prebuilt Linux binary and the built web app; no compilation happens inside the container build. The published image holds the static binary of the release. Your own build uses the glibc of your system, which must be no newer than 2.41 (the `debian:trixie-slim` runtime). Build on Linux for the target architecture:

```sh
cargo build --release --locked -p acpc-host-server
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

`host.env` holds the secrets that `auth.json` refers to; set its mode to `0600`. Create it so that only you can read it, with a new signing key:

```sh
(umask 077; sed "s/^ACPC_SIGNING_KEY=.*/ACPC_SIGNING_KEY=$(openssl rand -hex 32)/" host.env.example > host.env)
```

Choose a password for the admin. This asks for it twice and prints the hash for `admin` in `auth.json`:

```sh
podman compose --env-file .env -f compose.tunnel.yml run --rm --no-deps host --hash-password
```

In `auth.json` set `public_origin` to the exact public HTTPS origin you will serve and in `admin` the name and the `password_hash`. The admin adds and removes people in the settings of the web app. People stay signed in when the server restarts; a new signing key signs everyone out. `cloud_database` stays at `/var/lib/acpc/cloud.sqlite3` inside the named volume.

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

- The host counts sign-in tries per visitor and takes the visitor's address from `CF-Connecting-IP`, but only on connections from its own machine. Cloudflare sets that header itself; if you put another proxy in front of the host, let it set the header and never pass on the one a client sent.
- There is no live public reference deployment.

### Notifications

The web app can notify a phone when an agent needs an answer. For that the server needs a pair of keys:

```sh
openssl ecparam -name prime256v1 -genkey -noout -out vapid.pem
openssl ec -in vapid.pem -pubout -outform DER | tail -c 65 | basenc --base64url -w 0 | tr -d =
openssl ec -in vapid.pem -outform DER | tail -c +8 | head -c 32 | basenc --base16 -w 0
```

The second command prints the public key for `auth.json`, the third the private key for `ACPC_VAPID_PRIVATE_KEY` in `host.env`:

```json
"vapid": {
  "public_key": "<public key>",
  "private_key_env": "ACPC_VAPID_PRIVATE_KEY",
  "subject": "https://acpc.example.com"
}
```

Delete `vapid.pem` afterwards. With new keys, or after a restart of the server, notifications start again when the web app is opened.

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

- The middleware strips client-supplied forwarding headers, hands the visitor's address to the host as `X-Acpc-Visitor-Address` so that sign-in limits count per visitor, never follows redirects, and fails closed on any redirect, invalid configuration, or origin error. Never bypass this by pointing clients at the raw origin: the sign-in, Origin checks, and cookie security depend on the Pages origin.
- The pages follow a conversation as server-sent events. A computer that shares a session keeps one WebSocket open, at `/api/remote-works/connect` or `/ws`. Both pass through without buffering.
- The placeholder remains API-only; the optional Web build adds the client. These Compose templates still do not launch agents, bypass the sign-in, or provide a live deployment, and there is no live Cloudflare verification in this repository yet.
- Caddy terminates TLS with automatic certificates; do not disable TLS verification or expose additional ports.


## Look after the containers

The commands run in the folder `deploy`. With Pages, use `.env.pages` and `compose.pages.yml`. `podman compose --env-file .env -f compose.tunnel.yml logs host` shows the log.

### Start after a reboot

Containers of an ordinary user end when that user logs out, and do not come back after a reboot by themselves. Allow them to stay, and let systemd start them:

```sh
sudo loginctl enable-linger "$USER"
mkdir -p ~/.config/systemd/user
cat > ~/.config/systemd/user/acpc.service <<EOF
[Unit]
Description=acpc server

[Service]
Type=oneshot
RemainAfterExit=yes
WorkingDirectory=$PWD
ExecStart=podman compose --env-file .env -f compose.tunnel.yml up -d
ExecStop=podman compose --env-file .env -f compose.tunnel.yml stop

[Install]
WantedBy=default.target
EOF
systemctl --user enable --now acpc.service
```

### Back up

The chats, the projects and the list of ended sign-ins are in the volume `deploy_catalog`. Its name starts with the name of the folder. Stop the server first, so that the copy is complete:

```sh
podman compose --env-file .env -f compose.tunnel.yml stop
podman volume export deploy_catalog --output catalog.tar
podman compose --env-file .env -f compose.tunnel.yml start
```

Keep `auth.json`, `host.env`, `.env` and the tunnel token as well, in a safe place: they contain the secrets. To restore, put the files back and fill the volume before the first start:

```sh
podman volume create deploy_catalog
podman volume import deploy_catalog catalog.tar
```

### Update

1. Back up.
2. Set `ACPC_HOST_IMAGE` in `.env` to the new release.
3. Start it: `podman compose --env-file .env -f compose.tunnel.yml up -d`

People stay signed in. Update `cloudflared` or Caddy in the same way with `CLOUDFLARED_IMAGE` or `CADDY_IMAGE`. Name a fixed version for each, not `latest`, so that a restart never changes them.

### Go back

An older server may not understand the data of a newer one. Stop the containers, set `ACPC_HOST_IMAGE` to the release you had, and restore the backup from before the update:

```sh
podman compose --env-file .env -f compose.tunnel.yml down
podman volume rm deploy_catalog
podman volume create deploy_catalog
podman volume import deploy_catalog catalog.tar
podman compose --env-file .env -f compose.tunnel.yml up -d
```

Chats written since that backup are lost.

## Agents

These templates leave the agents out, because their containers need rootless Podman on the machine itself. Never give the host a socket of a rootful Docker or Podman instead. For chats that answer, [set up the server](../docs/hosting/server.md) without the templates.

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
