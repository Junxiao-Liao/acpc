# Update and remove

## Terminal app

```sh
acpc update
```

| Option | Meaning |
|---|---|
| `--check` | Only say whether there is a newer release |
| `--version <tag>` | Install this release instead of the latest |
| `--force` | Install again even if it is up to date |

`acpc` compares the download with the published checksum before it replaces the program.

To remove it:

```sh
acpc uninstall
```

It lists what it will delete and asks. Your sessions and settings stay unless you add `--purge`. In a script, `--yes` answers the question.

## Desktop app

Download the new installer and run it. Remove the app the way you remove other apps on your system. The data folder stays, because the terminal app uses it too.
