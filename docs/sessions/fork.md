# Fork

A fork is a copy of the whole conversation. Use it to try something without touching the first session.

## How

Type `/fork`; the command exists in the terminal app. You are in the copy at once. The lists name it after the turn where it began, for example `Fork at turn 3 · Fix the parser`.

If a turn is running, a second `Enter` stops it first.

The harness starts at once, but no model gets anything until you send a message. That message carries the conversation so far: what you and the lead wrote, the tools that ran and the workers that finished. For a long conversation, the oldest turns are left out.

## Fork or tree

| Command | Copies |
|---|---|
| `/fork` | The whole conversation |
| [`/tree`](tree.md) | The conversation up to the turn you choose |

Both sessions work on the same files.
