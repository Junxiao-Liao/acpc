# History

`acpc` keeps all sessions in the file `acpc.db` in the [data folder](settings.md#data-folder), unless you set a limit. Errors and timings are in [another file](logs.md).

## Set a limit

```sh
acpc config storage --max-sessions 200 --max-age-days 90 --max-db-mib 500
```

| Option | Keeps |
|---|---|
| `--max-sessions` | This many sessions, the last used ones |
| `--max-age-days` | Sessions used within this many days |
| `--max-db-mib` | This much data; the least recently used sessions go first |

`0` removes a limit, and `acpc config storage` alone shows all three. They count for the terminal and the desktop app together.

`acpc` checks them at most once a day while it runs. Open sessions are never deleted. The file itself does not get smaller; the free space is used for new sessions.

## If saving fails

When the disk is full or the file is locked, the conversation goes on. `acpc` says so and tries again every second. A message you send in that time is refused and stays in the message box.

## Do not open the file with other programs

Another SQLite program can remove a file that a running `acpc` needs. The running one saves everything when it ends, but no other `acpc` can start until then.
