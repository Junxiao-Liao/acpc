# When a worker fails

`acpc` first tries to finish the task without the lead. The lead hears about a failure only when nothing else is left, and can then resume the task.

## What happens to the task

| Failure | Next |
|---|---|
| Limit reached | The worker waits if the limit ends sooner than it has already worked. Otherwise the task moves to another candidate. |
| The harness crashed | It is started again once, then the task moves |
| Unknown model, not signed in, the harness refuses to start | The task moves |
| Out of time, no progress, full context, any other error | The lead is told |

A task moves to the candidate that is free soonest; among those, to the one with the closest intelligence. It keeps its name and its place in the list, and the new agent gets a summary of what was done and the current changes in the folder. If no other candidate can take it, a task that hit a limit waits until the limit ends.

A candidate that fails twice without finishing a single tool in between is not tried again for that task. While the task waits or moves, messages to the worker are kept and its [time limit](delegation.md) stands still.

## Candidates that take a break

After a limit, an unknown model, a missing login or a refused start, new tasks do not go to that candidate for a while; for a login or a refused start, to none of the same harness. The break lasts as long as the provider says. If it says nothing, the first break is 30 seconds, and each further failure in a row doubles it, up to 10 minutes. A harness that crashes takes a break from the third crash in a row. A success ends the count.

## A worker that does nothing

A worker ends when neither it nor its own workers make progress for 10 minutes, or for 30 minutes while a command or another tool runs. Text, thoughts, tool calls, output and plans count as progress. If your workers run longer commands that print nothing, raise the [limit](../reference/environment.md).

## A full context

When the context of a worker is 85% full, `acpc` asks it to shorten its history. If that does not help, the task continues in a new session with a handoff, at most twice.

## If acpc stops

Tasks that were running are marked as lost. When you open the session again, the lead can resume them.
