# Harness

A harness is a coding agent that speaks ACP: a program that `acpc` starts and sends your messages to. The harness brings the model, the tools and the sign-in. `acpc` brings the conversation, the approvals and the team.

## Where they come from

| Source | What it is |
|---|---|
| ACP Registry | A public list of agents that `acpc` can load |
| Your own command | Any program that speaks ACP |

`acpc` has no fixed list of harnesses. [Add](add.md) one or as many as you want.

## The list

In the terminal, `/connect` shows them on the left and the registry on the right.

<picture>
  <source media="(prefers-color-scheme: light)" srcset="../images/connect-light.webp">
  <img src="../images/connect-dark.webp" alt="The list of harnesses in the terminal">
</picture>

In the desktop app, they are under Settings, Harnesses.

<picture>
  <source media="(prefers-color-scheme: light)" srcset="../images/harnesses-light.webp">
  <img src="../images/harnesses-dark.webp" alt="The list of harnesses in the desktop app">
</picture>

| State | Meaning |
|---|---|
| Ready | It starts and answers |
| Needs sign-in | [Sign in](sign-in.md) first |
| Not installed | The program is not on this computer |
| Does not start | The program is there but fails |

## Test a harness

```sh
acpc harness test codex
```

This starts the harness and prints its protocol version, what it can do and how many models it offers.

## Remove a harness

Press `d` in `/connect`, or run `acpc harness remove codex`. Its sessions stay readable, and the agent itself stays installed.
