# Network

The server listens only on its own machine. A Cloudflare tunnel connects it with the internet, so no port has to be open and the address of the machine stays hidden.

1. Move your domain to Cloudflare, or buy one there.
2. In the Cloudflare dashboard, create a tunnel. Copy its token; the setup asks for it.
3. Add a public hostname to the tunnel, for example `acpc.example.com`, with the service `http://127.0.0.1:8080`.

The setup shows the hostname and the service again when it is done.

## Without a tunnel

Leave the token empty and put your own proxy with HTTPS in front of port 8080. It has to pass on the `Host` header and to set `CF-Connecting-IP` to the address of the visitor itself, because the server counts sign-in requests by it.

Without a domain, a Cloudflare Pages project can stand in front of the server. The [deploy guide](https://github.com/Junxiao-Liao/acpc/blob/main/deploy/README.md#zero-domain-cloudflare-pages-ingress) describes it for the container templates.
