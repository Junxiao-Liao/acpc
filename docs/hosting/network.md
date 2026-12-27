# Network

There are two ways to make the server reachable. Both use HTTPS.

| | Tunnel | Pages and Caddy |
|---|---|---|
| You need | A domain at Cloudflare | A server with ports 80 and 443 open, no domain |
| Open ports | None | 80 and 443 |
| Template | `compose.tunnel.yml` | `compose.pages.yml` |
| Settings | `.env` | `.env.pages` |

## Tunnel

1. Create a named tunnel in the Cloudflare dashboard and save its token in a file.
2. Copy `.env.example` to `.env` and set `ACPC_TUNNEL_TOKEN_FILE` to the file. The versions of the images are filled in.
3. In the dashboard, add a public hostname with the service `http://127.0.0.1:8080`, and set the HTTP Host Header to the same hostname.
4. Start it in the folder `deploy`:

```sh
podman compose --env-file .env -f compose.tunnel.yml up -d
```

The token file must be readable by user 65532 of the container and by nobody else: `chmod 400 tunnel-token && podman unshare chown 65532 tunnel-token`. Open the hostname in a browser to sign in.

## Pages and Caddy

A Cloudflare Pages project serves the web app and passes requests on to Caddy on your server.

1. Point a hostname to your server, for example one from sslip.io.
2. Copy `.env.pages.example` to `.env.pages` and fill it in:

| Setting | Value |
|---|---|
| `ACPC_ORIGIN_HOST` | The hostname of your server |
| `ACPC_PUBLIC_HOST` | The hostname of the Pages project |
| `ACPC_ORIGIN_SECRET` | The output of `openssl rand -hex 32` |

3. In the Pages project, set the variable `ACPC_ORIGIN` to `https://` and your server's hostname, and the secret `ACPC_ORIGIN_SECRET` to the same value as above.
4. Deploy the web app to Pages and start the containers. The commands are in the [deploy guide](https://github.com/Junxiao-Liao/acpc/blob/main/deploy/README.md#zero-domain-cloudflare-pages-ingress).

An ordinary user may not open ports below 1024. Allow it on the server, also after a reboot:

```sh
echo net.ipv4.ip_unprivileged_port_start=80 | sudo tee /etc/sysctl.d/90-acpc.conf
sudo sysctl --system
```

Always open the Pages address. The address of your server is only for Pages.
