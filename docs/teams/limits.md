# Limits

A limit sets how many agents may work at the same time. It protects subscriptions with a rate limit and keeps your computer usable.

## Set a limit

In `/tiers`, each harness has a `Limit`, and each model can have a `Model limit`. On the command line:

```sh
acpc tiers set --limit harness=codex,max=2
acpc tiers set --limit harness=codex,model=gpt-5,max=1
acpc tiers set --limit harness=codex,max=none
```

`none` removes the limit. A changed limit reaches open sessions within a few seconds.

## What counts

Middle agents and workers count, for each session on its own. The lead does not count. An agent that waits for its own workers or for an answer does not take a place.

## When the limit is reached

Further tasks wait in a queue, shown as `queued`. The lead is told which candidates are free.
