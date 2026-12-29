# Switch harness

You can change the harness in the middle of a session. The new one continues the same conversation.

## How

In the terminal, open `/connect` and press `Enter` on the other harness. In the desktop app, choose another harness in the model menu below the message box. If a turn is running, the switch happens after it. Once it has worked, the new harness is also the default lead.

When you continue a session from the command line, name the other harness:

```sh
acpc -c --harness claude
```

## What the new harness gets

A harness cannot read the memory of another one. `acpc` therefore writes a handoff: what you asked for, your decisions, the open plan, the changed files and the checks that ran. It goes out together with your next message. If that message fails, the one after it carries the handoff again. A command such as `/compact` goes alone.

For long sessions, a harness can write a summary for it:

```sh
acpc config handoff --summarize-with claude --minimum-events 200
```

`--minimum-events` leaves short sessions without a summary, and `--clear` turns summaries off.

The switch does not wait for the summary. It goes along if it is ready when you send your next message, and the conversation says so: `The summary of the conversation was handed over too` or `Handed over without a summary`.
