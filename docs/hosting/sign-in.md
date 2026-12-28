# Accounts and sign-in

Everybody has an account with a name and a password. The setup makes the account of the admin, who adds the others under **Settings → People** and gives them their name and password. Each person can change the password under **Settings → Account**.

A name has up to 64 of the characters `a-z`, `0-9`, `.`, `_`, `-` and `@`; a password has at least 10 characters. A browser or a computer stays signed in for 30 days.

## A forgotten password

The admin sets a new one under **Settings → People**. If the admin has forgotten their own, run the setup again on the server and enter a new password there:

```sh
~/acpc-server/programs/acpc-host --setup
```

A new password signs the person out everywhere.

## Take access away

Remove the person under **Settings → People**. They are signed out at once, their running answers stop, and their chats stay on the server.

## Guessing passwords

The server allows 20 tries a minute from one network and 20 in ten minutes for one name. It keeps only an Argon2id hash of each password. Wrong tries are in the [log](operate.md#log).

## auth.json

The setup writes `~/acpc-server/auth.json`. The values of the secrets are in `secrets.env`.

| Field | Meaning |
|---|---|
| `public_origin` | The exact public address, for example `https://acpc.example.com` |
| `admin` | The `name` of the admin and the `password_hash`, which `acpc-host --hash-password` prints; a changed one replaces the password of the admin at the next start |
| `signing_key_env` | The name of the variable with the signing key; a new key signs everyone out |
| `cloud_database` | Where accounts, chats and projects are stored; leave it as it is |
| `vapid` | Optional keys with which the web app can notify a phone when an agent needs an answer; the setup makes them |
