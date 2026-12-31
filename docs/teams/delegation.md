# Delegation

Delegation is how the lead hands out work.

## Optional or required

| In the terminal | In the desktop app | The lead |
|---|---|---|
| `Optional` | `When useful` | Works itself and hands out what it wants to |
| `Required` | `Always` | Cannot edit files and has to hand out all changes |

Set it in `/tiers` under `Delegation`, or with `--delegation-policy optional` or `required`.

## Tasks at the same time

The lead can start several tasks at once and goes on working while they run. It receives each report when it is ready. A worker can also ask the lead a question. Workers on a [board](boards.md) can write to each other.

## Time limit

Tasks have no time limit unless you or the lead set one. In `/tiers` it is called `Task timeout`:

```sh
acpc tiers set --delegation-timeout-secs 1800
```

The largest value is 86400 (one day), and `0` means no limit. Time in the queue and time spent waiting for you does not count.

## Tools a worker may use

A worker may use every tool unless its task limits them. Ask the lead for it in your own words, for example "let the worker only read and search". The lead then names the tools that are allowed or denied for that task:

| Name | Tools |
|---|---|
| `read`, `search`, `fetch` | Reading files, searching, opening web pages |
| `edit`, `delete`, `move` | Changing files |
| `execute` | Shell commands, which can change files too |
| `other` | Tools without a known kind |
| `mcp`, `mcp__<server>`, `mcp__<server>__<tool>` | All MCP tools, those of one server, or one tool |

Denying `execute` also takes away harmless commands such as `ls` and `rg`. If a worker should only look at things, "do not change files" is usually enough: the lead writes it into the task, and the worker keeps its shell.

The worker is told its limits with the task. `acpc` also enforces them: it refuses a denied tool in every approval mode, without asking you. A worker that runs a denied tool without asking first is stopped and told once to go on without it. The second time its task ends as failed. What the tool did until then stays done. The limits also hold for the workers that a limited worker starts, and they stay when the task is resumed.

`acpc` goes by the kind of tool that the harness reports.

## What a worker knows

A worker gets its task, not your conversation. You can add a short summary of the session with `Tell workers the goal of the session` in the desktop app, or `--include-session-brief true`.
