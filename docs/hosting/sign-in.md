# Sign-in settings

People sign in with a code sent by email. Two files in `deploy` control this.

## auth.json

Copy `auth.example.json` and change it:

| Field | Meaning |
|---|---|
| `public_origin` | The exact public address, for example `https://acpc.example.com` |
| `admin` | The email address of the admin, who adds and removes people under Settings > People |
| `allowlist` | Without an admin, the email addresses that may sign in; with one, it is taken over once and then ignored |
| `sender` | The address the codes come from |
| `delivery` | The [mail service](#mail-service) |
| `signing_key_env` | The name of the variable with the signing key |
| `cloud_database` | Where chats and projects are stored; leave it as it is |
| `vapid` | Optional keys for [notifications](#notifications) |

With Pages, `public_origin` is the address of the Pages project. The file holds no secrets, but the server in the container must be able to read it: `chmod 644 auth.json`.

## host.env

This file holds the secrets. Create it so that only you can read it, with a new signing key:

```sh
(umask 077; sed "s/^ACPC_SIGNING_KEY=.*/ACPC_SIGNING_KEY=$(openssl rand -hex 32)/" host.env.example > host.env)
```

Then add the key or the password of the mail service.

## Mail service

`delivery` in `auth.json` names the service and the variables in `host.env`. Most services send only from an address or a domain that you have confirmed with them.

[Resend](https://resend.com/):

```json
{ "kind": "resend", "api_key_env": "ACPC_RESEND_API_KEY" }
```

[Brevo](https://www.brevo.com/):

```json
{ "kind": "brevo", "api_key_env": "ACPC_BREVO_API_KEY" }
```

Any other mail account over SMTP:

```json
{
  "kind": "smtp",
  "hostname": "smtp.example.com",
  "port": 465,
  "username_env": "ACPC_SMTP_USER",
  "password_env": "ACPC_SMTP_PASSWORD"
}
```

SMTP needs a port that is encrypted from the start, usually 465. Port 587, which starts without encryption, does not work. For a mail server with a certificate of its own, `ca_certificate` names the certificate file.

## Check the mail

```sh
podman compose --env-file .env -f compose.tunnel.yml run --rm host \
  --auth-config /etc/acpc/auth.json --send-test-mail you@example.com
```

This checks both files, sends one mail and says at once why the mail service refused it, for example because of a wrong key or a sender it does not know. It works before the server is started.

The sign-in page never says that a mail failed, because that would tell strangers which addresses are on the list. If a code does not arrive, see [Look after the server](operate.md#a-code-does-not-arrive).

## Notifications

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
  "subject": "mailto:you@example.com"
}
```

Delete `vapid.pem` afterwards. With new keys, or after a restart of the server, notifications start again when the web app is opened.

## Take access away

The admin removes people under Settings > People. They are signed out at once, their running answers stop, and their chats stay on the server. Without an admin, remove the address from `allowlist` and restart the server. A new signing key signs everyone out.
