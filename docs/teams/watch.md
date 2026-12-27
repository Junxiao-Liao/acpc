# Watch the workers

The conversation shows one line per worker with its name, state and time.

## In the terminal

The workers pane appears with the first worker. Those that need an approval come first, then running, queued and finished ones.

| Key | What it does |
|---|---|
| `Alt+W` | Go to the list |
| `Down` on the last line of the message box | Go to the list step by step |
| `Enter` | Open the worker: its task, activity and report |
| `Esc` | Back to the message box |

While the list has the focus, no key answers a waiting approval.

## In the desktop and web app

Click a worker in the conversation, or open the details panel.

<picture>
  <source media="(prefers-color-scheme: light)" srcset="../images/worker-light.webp">
  <img src="../images/worker-dark.webp" alt="The details of a running worker">
</picture>

You see the task, every step, the model, how full its context is and the cost, if the harness reports them.

## States

| State | Meaning |
|---|---|
| Queued | Waits for a free place, see [Limits](limits.md) |
| Running | Works |
| Waiting | Needs your approval or an answer |
| Done | Has reported back |
| Failed | Ended with an error, see [When a worker fails](failures.md) |
| Cancelled | Was stopped |
