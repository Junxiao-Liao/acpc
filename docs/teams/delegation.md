# Delegation

Delegation is how the lead hands out work.

## Optional or required

| In the terminal | In the desktop app | The lead |
|---|---|---|
| `Optional` | `When useful` | Works itself and hands out what it wants to |
| `Required` | `Always` | Cannot edit files and has to hand out all changes |

Set it in `/tiers` under `Delegation`, or with `--delegation-policy optional` or `required`.

## Tasks at the same time

The lead can start several tasks at once and goes on working while they run. It receives each report when it is ready. A worker can also ask the lead a question.

## Time limit

Tasks have no time limit unless you or the lead set one. In `/tiers` it is called `Task timeout`:

```sh
acpc tiers set --delegation-timeout-secs 1800
```

The largest value is 86400 (one day), and `0` means no limit. Time in the queue and time spent waiting for you does not count.

## What a worker knows

A worker gets its task, not your conversation. You can add a short summary of the session with `Tell workers the goal of the session` in the desktop app, or `--include-session-brief true`.
