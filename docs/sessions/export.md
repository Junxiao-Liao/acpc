# Copy and export

## Copy

| Command | Copies |
|---|---|
| `/copy` or `/copy last` | The last answer |
| `/copy code` | The last code block |
| `/copy all` | The whole conversation |

In the desktop and web app, the copy button below an answer or in a code block does the same.

## Export

```text
/export notes/parser.md
```

This saves the conversation with the reports of the workers as Markdown. A path that does not start at the root begins in the folder of the session. Without a path, the file is called `acpc-session-` and the start of the session ID. The command exists in the terminal app.

An earlier export of the same session is replaced. Any other file with that name stays, and the export gets the next free name.
