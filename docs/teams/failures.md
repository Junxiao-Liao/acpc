# When a worker fails

The lead is told about every failure and can resume the task. The new worker starts from the saved history of the old one and the current changes in the folder.

## Candidates that take a break

After some errors `acpc` does not use a candidate for a while. The break lasts as long as the provider says. If it says nothing, the first break is 30 seconds, and each further failure in a row doubles it, up to 10 minutes. A success ends the count.

| Error | Who takes the break |
|---|---|
| Limit reached, unknown model | The candidate |
| Not signed in, refused to start, crashed twice in a row | The whole harness |

Meanwhile its tasks go to the candidate with the closest intelligence. If there is no other one, a task whose agent reached a limit waits.

## A worker that does nothing

A worker ends when neither it nor its own workers make progress for 10 minutes. Text, thoughts, tool calls, output and plans count as progress. If your workers run long commands that print nothing, raise the [limit](../reference/environment.md).

## A full context

When the context of a worker is 85% full, `acpc` asks it to shorten its history. If that does not help, the task continues in a new session with a handoff, at most twice.

## If acpc stops

Tasks that were running are marked as lost. When you open the session again, the lead can resume them.
