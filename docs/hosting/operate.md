# Look after the server

**Settings → Server** shows the admin the version, the last backup, the memory, the disk and who uses how much.

## Is it up?

```sh
systemctl --user status acpc-server acpc-tunnel
journalctl --user -u acpc-server
```

The first line of the log is `Listening: http://127.0.0.1:8080`; after that it has only what went wrong. The system limits the size of the log by itself.

## Log

**Settings → Log** shows the admin what happened on the server, newest first: starts and stops, sign-ins and wrong passwords, changed accounts, installed harnesses, backups, and answers that failed with the reason. **Problems** leaves out what went well. Messages, answers and keys are never in it.

If the web app does not open, read the log of the system as shown above.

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
