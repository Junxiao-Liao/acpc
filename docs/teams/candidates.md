# Candidates

A tier can offer several agents. Each one is a candidate, and the agent above picks one for each task.

## A candidate

| Field | Meaning |
|---|---|
| Harness | The agent |
| Model | Left empty, the default of the harness |
| Effort | Left empty, the default |
| Intelligence | 1 to 10, where 10 is the smartest; 5 if you do not set it |
| Note | When to use it, for example `fast code search`; can stay empty |

The intelligence is your own judgement. It tells the lead which agent suits a hard task and which one a simple task. The note goes to the lead as you wrote it, up to 300 characters, and counts before the intelligence. It also helps when a tier has only one agent.

## Add candidates

In `/tiers`, choose `Add candidate` in the middle or worker tier. On the command line, repeat the option for each one:

```sh
acpc tiers set --mode 2-tier --lead claude \
  --worker-candidate harness=codex,model=gpt-5,effort=high,intelligence=9 \
  --worker-candidate "harness=lh,intelligence=6,note=fast code search"
```

`note=` comes last: everything behind it belongs to the note, also commas.

`--middle-candidate` does the same for the middle tier. The same harness can be listed several times with different models or efforts.

To remove a candidate when a tier has at least two, press `d` or `Del` on its row in `/tiers` (whether open or folded), or choose `Remove candidate`. Press `y` to confirm, or `n` or `Esc` to cancel (`Enter` does not confirm).

## Which one is used

With one candidate, every task goes to it. With several, the lead has to name one for each task. It sees them from the lowest to the highest intelligence, so that a simple task does not go to the most expensive one just because that is listed first. If that one is [not available](failures.md), the task goes to the candidate that is free soonest, and the lead is told. A task can also move to another candidate [while it runs](failures.md#what-happens-to-the-task).

A worker that is resumed keeps its candidate, unless the lead names another one or you have removed it.
