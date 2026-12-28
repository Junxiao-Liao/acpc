# Look after the server

**Settings → Server** shows the admin the version, the last backup, the memory, the disk and who uses how much.

## Is it up?

```sh
systemctl --user status acpc-server acpc-tunnel
journalctl --user -u acpc-server
```

The first line of the log is `Listening: http://127.0.0.1:8080`; after that it has only what went wrong. The system limits the size of the log by itself.

## Update

```sh
~/acpc-server/programs/acpc-host --update
```

It downloads the newest version, makes a backup and starts the new version. If that does not start, the version before it runs again with the data it had. People stay signed in; answers that are being written stop. Harnesses are updated under **Settings → Shared models**.

## Backups

The server makes a backup every day and keeps the last five in `~/acpc-server/backups`. A backup has the chats, the projects and all settings with their keys, so keep it private. The files that agents made in chats are not in it.

They are on the same disk. Copy them somewhere else now and then, for example from your computer:

```sh
scp -r you@server:acpc-server/backups .
```

To go back to one:

```sh
~/acpc-server/programs/acpc-host --restore ~/acpc-server/backups/2026-12-28T03-00-00Z.tar.gz
```

What was there before is first saved as a backup of its own, so this can be undone. On a new machine, use the same user name, run the setup first and then restore.

## A code does not arrive

The sign-in page shows the same for every address. The server tries three times and then writes the reason in its log, 35 seconds or more after the request:

```text
sign-in mail to you@example.com not sent: the mail service answered 403 Forbidden: …
```

If the log says nothing, the address is not among the people, or the mail is in the spam folder. Run the setup again and let it send a test mail; that gives the reason at once.
