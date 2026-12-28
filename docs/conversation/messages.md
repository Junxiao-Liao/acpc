# Messages

## Send

Type into the message box and press `Enter`. In the terminal, `Alt+Enter` starts a new line.

`↑` brings back earlier messages of this folder, also from before the last start. `↓` returns to the text you had begun.

## While the agent works

You can send a message during a turn. What happens depends on the harness, and the message box says which it is:

| The box says | What happens |
|---|---|
| `Enter sends it into the running turn` | The agent reads it before its next step |
| `Enter stops the answer and sends this` | The turn stops and your message starts the next one |

In the desktop and web app, the same is written as `Add to the running answer` and `Sending stops the answer`. A message that is still waiting stands above the box, where you can edit or remove it.

## Ask something beside the conversation

In the terminal, `/btw <question>` asks a question without disturbing the conversation, also while the agent works:

```text
/btw which file held the port number?
```

A second session of the same harness reads the conversation so far and answers in a panel. It does not get permission for anything that needs your approval. `Esc` closes the panel and stops the answer; neither the question nor the answer becomes part of the conversation.

## Stop the agent

Press `Esc`, or the stop button in the desktop and web app.

## While a session starts

What you type is kept and sent as one message when the session is ready.

## After a crash

Messages that had not been sent come back into the message box when you open the session again.
