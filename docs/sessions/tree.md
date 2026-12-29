# Go back to an earlier turn

`/tree` lists the turns of the session. Choose one to continue from there. The command exists in the terminal app.

## How

1. Type `/tree`.
2. Choose the turn after which you want to continue and press `Enter`. If a turn is running, a second `Enter` stops it.
3. Write your next message.

The conversation up to that turn appears at once. Nothing starts and no model gets anything until you send a message. With that message, `acpc` opens a new session that begins with this part of the conversation. If you quit before that, nothing is kept.

The old session stays as it was, and you find it in `/resume`.

## Your files

Files are not changed. If the later turns edited something, those edits are still there. Use git to undo them.
