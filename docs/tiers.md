# Tiers and workers

```text
1 tier      lead

2 tiers     lead ──┬── worker
                   └── worker

3 tiers     lead ──┬── middle ──┬── worker
                   │            └── worker
                   └── middle ───── worker
```

You talk to the lead. With 1 tier it works alone. With 2 tiers it can hand tasks to workers, several at once, and continues working while they run. With 3 tiers, middle agents plan and review the work of the workers.

`Delegation` decides whether the lead may also do the work itself (`Optional`) or cannot edit files and has to delegate (`Required`).

## Setup

Change the tiers with `/tiers`, in the desktop app or with `acpc tiers set`. They all edit the same saved setup, and an open session uses it from its next message. `--worker` and `--worker-candidate` set the workers for a single session. The model you chose for each lead harness is remembered when you switch leads.

The middle and worker tiers can have several candidates. A candidate is a harness, optionally with a model and an effort, plus an intelligence from 1 to 10 (10 is the smartest). The lead sees this list and has to name a candidate for each task when there is more than one. A resumed worker keeps its candidate unless the lead names another one or the candidate was removed.

```sh
acpc tiers set --mode 2-tier --lead lh \
  --worker-candidate harness=codex,model=gpt-5,effort=high,intelligence=9 \
  --worker-candidate harness=devin,intelligence=6 \
  --limit harness=codex,max=2
```

A limit sets how many middle agents and workers may run at the same time in one session, per harness or per model of a harness. The lead does not count. Tasks over the limit are queued, and the lead is told which candidates are free. An agent that waits for its own workers or for an answer does not use up a place. Time in the queue and time spent waiting for your answer do not count toward a task timeout. Changed limits reach running sessions within a few seconds.

Agents can only delegate through `acpc`. The built-in subagent and workflow tools of a harness are switched off where possible, also with 1 tier, see [Harness subagents](#harness-subagents).

<picture>
  <source media="(prefers-color-scheme: light)" srcset="images/tiers-light.webp">
  <img src="images/tiers-dark.webp" alt="The tiers page">
</picture>

## Rate limits, failures and full context

After a rate limit, a used-up quota, an unknown model or repeated crashes, a candidate is not used for a while: for the time the provider gives, or 30 seconds after a rate limit, and never longer than 10 minutes. Tasks for it go to the available candidate with the closest intelligence, and the lead is told. If no candidate is available, rate-limited tasks wait.

Tasks have no time limit unless you or the lead set one. A task ends when neither the worker nor its own workers make progress for 10 minutes. When a worker fails, times out, is cancelled or is lost because `acpc` stopped, the lead is told and can resume the task. The new worker starts from the stored history and the workspace diff; the harness's own session resume is only used if the lead asks for it and the worker neither crashed nor filled its context.

When a worker's context is 85% full, `acpc` asks it to compact. If that does not help, the task continues in a new session with a handoff, at most twice.

## Watching the workers

The conversation only shows the name, state and time of each worker. To see what a worker is doing, open it in the workers pane (terminal) or the details panel (Web and Desktop).

The workers pane appears with the first worker and stays when the tiers or the harness change. Workers that need an approval come first, then running, queued and finished ones. `Down` from the last composer line moves to the Workers badge and then into the list, `Alt+W` jumps straight to the list, `Enter` opens the selected worker, and `Esc` returns to the composer. While the list has the focus, no key answers a waiting approval.

## Harness subagents

`acpc` keeps harnesses from starting their own subagents, swarms or workflows, because their work, limits and approvals would not be visible.

How `acpc` switches them off depends on what the harness offers. The launch command is recognised by its executable or package name in [`core/src/native_delegation/switches.toml`](https://github.com/Junxiao-Liao/acpc/blob/main/core/src/native_delegation/switches.toml), and values you configured yourself are kept and extended.

| Harness | Switch | Confirmed by |
| --- | --- | --- |
| `lh` 0.7 or newer and any harness that advertises `_meta["acpc/nativeDelegation"]` | `_meta: {"acpc/nativeDelegation": false}` on every new, loaded or resumed session | automated tests |
| Devin | a private copy of your `config.json` with `subagents_enabled: false`, removed when the harness stops | live session |
| Claude | session `_meta` with disallowed tools, and an environment variable for workflows | the CLI's own switches; the adapter only by its source |
| Codex, Gemini, OpenCode, Copilot, Qwen Code, Kimi Code, Grok Build | environment variable, argument or policy file | vendor documentation or source |

Every other harness, for example Cursor, Amp, Antigravity, Goose, Cline or Factory Droid, has no confirmed switch and is only told not to use such tools. The same request is added where a switch may leave a gap, as with Claude skills that run in a subagent. It goes into the system prompt when the harness supports one and otherwise along with the first prompt, and it never appears in your history. A harness that ends at once when started with the switch is started again without it.
