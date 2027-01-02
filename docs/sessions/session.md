# Session

A session is one conversation in one folder. `acpc` saves everything in it while you work, on this computer.

## Start a new one

In the terminal, type `/new`. In the desktop app, choose `New session`. If a turn is still running, the terminal asks for a second `Enter`, which stops it.

To start in another folder, open `acpc` there or name it:

```sh
acpc -C ~/projects/website
```

## Open an earlier one

In the terminal, `/resume` lists the sessions, the last used first. Type to search by title, folder or harness. In the desktop app, they are in the sidebar.

From the command line:

```sh
acpc -c
acpc resume
acpc resume 3f2a
```

`-c` opens the latest session of this folder, `resume` lets you choose, and `resume` with the start of an ID opens that one. When you leave `acpc`, it prints this command with the ID of the session you were in. `acpc sessions` prints all of them.

To delete a session in `/resume`, press `Del` when the search field is empty, or `Ctrl+D`, then press `y` to confirm (`n` or `Esc` cancels; `Enter` does not confirm). On the command line, run `acpc sessions delete <id>`.

## If something is missing

| Case | What happens |
|---|---|
| The harness no longer has the conversation, or was removed | `acpc` continues from its own copy |
| The folder is gone | Name another one: `acpc resume 3f2a -C ~/new-place` |
| The session is open in another `acpc` | Close it there first |

## How long they are kept

Forever, unless you set a [limit](../reference/history.md).
