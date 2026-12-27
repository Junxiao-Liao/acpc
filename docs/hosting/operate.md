# Look after the server

The commands on this page run in the folder `deploy`. With Pages, use `.env.pages` and `compose.pages.yml`.

## Is it up?

```sh
podman ps
podman compose --env-file .env -f compose.tunnel.yml logs host
```

`podman ps` shows `healthy` for the server. The first line of its log is `Listening: http://127.0.0.1:8080`; after that it writes only what went wrong.

## A code does not arrive

The sign-in page shows the same for every address. The server tries three times and then writes the reason in its log, 35 seconds or more after the request:

```text
sign-in mail to you@example.com not sent: the mail service answered 403 Forbidden: …
```

If the log says nothing, the address is not among the people, or the mail is in the spam folder. [`--send-test-mail`](sign-in.md#check-the-mail) gives the reason at once.

## Start after a reboot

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

## Back up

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

## Update

1. Back up.
2. Set `ACPC_HOST_IMAGE` in `.env` to the new release.
3. Start it: `podman compose --env-file .env -f compose.tunnel.yml up -d`

People stay signed in. Update `cloudflared` or Caddy in the same way with `CLOUDFLARED_IMAGE` or `CADDY_IMAGE`. Name a fixed version for each, not `latest`, so that a restart never changes them.

## Go back

An older server may not understand the data of a newer one. Stop the containers, set `ACPC_HOST_IMAGE` to the release you had, and restore the backup from before the update:

```sh
podman compose --env-file .env -f compose.tunnel.yml down
podman volume rm deploy_catalog
podman volume create deploy_catalog
podman volume import deploy_catalog catalog.tar
podman compose --env-file .env -f compose.tunnel.yml up -d
```

Chats written since that backup are lost.
