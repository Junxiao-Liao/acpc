# Tiers

With tiers, one agent leads and gives tasks to others. You only talk to the lead.

```text
1 tier      lead

2 tiers     lead ──┬── worker
                   └── worker

3 tiers     lead ──┬── middle ──┬── worker
                   │            └── worker
                   └── middle ───── worker
```

| Tier | What it does |
|---|---|
| Lead | Talks to you, and works itself or hands out tasks |
| Middle | Takes a larger task from the lead, splits it for workers and reviews their work |
| Worker | Does one task and reports back |

Each tier can use a different harness and model.

## Set it up in the terminal

`/tiers` opens the `Tiers` tab of the setup screen. `Tab` and `Shift+Tab` switch between `Harnesses` and `Tiers`. Changes are saved and applied together when you switch to `Harnesses` or leave the screen.

<picture>
  <source media="(prefers-color-scheme: light)" srcset="../images/tiers-light.webp">
  <img src="../images/tiers-dark.webp" alt="The tiers in the terminal">
</picture>

## Set it up in the desktop app

Open Settings, Tiers.

<picture>
  <source media="(prefers-color-scheme: light)" srcset="../images/tiers-desktop-light.webp">
  <img src="../images/tiers-desktop-dark.webp" alt="Three tiers in the desktop app">
</picture>

## Set it up from the command line

```sh
acpc tiers set --mode 2-tier --lead claude --worker codex
acpc tiers show
```

All three change the same setup. A session that is open uses it from its next message.

## For one session

```sh
acpc --worker codex
acpc --middle claude --worker codex
```

This leaves the saved setup as it is.
