# Switch harness

You can change the harness in the middle of a session. The new one continues the same conversation.

## How

In the terminal, open `/connect` and press `Enter` on the other harness. In the desktop app, choose another harness in the model menu below the message box. If a turn is running, the switch happens after it. Once it has worked, the new harness is also the default lead.

When you continue a session from the command line, name the other harness:

```sh
acpc -c --harness claude
```

## What the new harness gets

A harness cannot read the memory of another one. `acpc` therefore writes a handoff: what you asked for, your decisions, the open plan, the changed files and the checks that ran.

For long sessions, a harness can write a summary for it:

```sh
acpc config handoff --summarize-with claude --minimum-events 200
```

`--minimum-events` leaves short sessions without a summary, and `--clear` turns summaries off. If the summary does not arrive within a minute of silence, the switch goes on without it.

The conversation shows which kind was used: `with a summary of the conversation` or `with an excerpt of the conversation`.
