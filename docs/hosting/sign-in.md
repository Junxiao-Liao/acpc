# Sign-in settings

People sign in with a code sent by email. Two files in `deploy` control this.

## auth.json

Copy `auth.example.json` and change it:

| Field | Meaning |
|---|---|
| `public_origin` | The exact public address, for example `https://acpc.example.com` |
| `allowlist` | The email addresses that may sign in |
| `sender` | The address the codes come from |
| `delivery` | The mail service; `resend` with the name of its key variable |
| `signing_key_env` | The name of the variable with the signing key |
| `cloud_database` | Where chats and projects are stored; leave it as it is |

With Pages, `public_origin` is the address of the Pages project.

## host.env

This file holds the secrets:

```sh
ACPC_SIGNING_KEY=<64 lowercase hex digits>
ACPC_RESEND_API_KEY=<key from Resend>
```

`openssl rand -hex 32` makes a signing key.

## Check the mail

```sh
podman compose --env-file .env -f compose.tunnel.yml run --rm host \
  --auth-config /etc/acpc/auth.json --send-test-mail you@example.com
```

This checks both files, sends one mail and says at once why the mail service refused it, for example because of a wrong key or a sender it does not know. It works before the server is started.

## Take access away

Remove the address from `allowlist` and restart the server. Its sign-ins end. A new signing key signs everyone out.
