# Go back to an earlier point

The tree shows the whole conversation with all its branches: your messages, the answers, the tools and the reports of workers. Go back to any of these rows, or change to another branch. The tree exists in the terminal app.

## How

1. Type `/tree`, or press `Esc` twice while the message box is empty.
2. Choose a row. The branch that is open has a bar on the left, and `here` marks where you are.
3. Press `Enter`. The line at the bottom says what it does. If a turn is running, a second `Enter` stops it.

| Row | `Enter` |
|---|---|
| One of your messages | Puts it into the message box, so that you can change it and send it again |
| An answer, a finished tool or a report of a worker | Continues after this row |
| The last row of another branch | Opens that branch |

A thought, a decision and a tool that never finished lie inside a step, so nothing can continue there.

The conversation up to that point appears at once. Nothing starts and no model gets anything until you send a message. With that message, `acpc` opens a new session that begins with this part of the conversation. If you quit before that, nothing is kept.

The old session stays as it was. You find it in the tree and in `/resume`.

## Find a row

Type to search; the search also looks into the output of tools and accepts a leading `/`. `Esc` clears it.

| Key | What it does |
|---|---|
| `↑` on the top row | Focus the filter bar; `←` and `→` switch between usual rows, only messages, only yours, or all with thoughts and decisions, and `↓`, `Enter` or `Esc` returns |
| `←` | Move the cursor while searching; otherwise fold the rows below, or go to the row above |
| `→` | Move the cursor while searching; otherwise unfold |

## Your files

Files are not changed. If the later turns edited something, those edits are still there. Use git to undo them.
