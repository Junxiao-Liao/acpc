# Sign-in settings

People sign in with a code sent by email. The setup writes `~/acpc-server/auth.json`; change it only for another mail service.

## auth.json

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

The values of the secrets are in `secrets.env`.

## Mail service

`delivery` in `auth.json` names the service and the variables in `secrets.env`. Most services send only from an address or a domain that you have confirmed with them.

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

Run the setup again afterwards; it checks the files, starts the server and sends a test mail.

## Notifications

The web app can notify a phone when an agent needs an answer. The setup makes the keys for it, `vapid` in `auth.json`.

## Take access away

The admin removes people under Settings > People. They are signed out at once, their running answers stop, and their chats stay on the server. Without an admin, remove the address from `allowlist` and restart the server. A new signing key signs everyone out.
