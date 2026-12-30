# Model and effort

The model does the thinking. Effort is how long it thinks before it answers. Which models and efforts exist depends on the harness.

## For the next message

In the terminal, `/model` and `/effort` open [`/tiers`](../teams/tiers.md), where the model of the lead is at the top. In the list of models, `←` and `→` change the effort when the search field is empty; while typing a search they move the cursor, and `↑` from the first model moves to the `Effort` row.

In the desktop and web app, use the menu below the message box.

If you change the model while the agent works, it counts from the next turn. The header names it, for example `(next: …)`.

## Default model of a harness

Every harness can have a default model. It is used wherever you do not choose another one. Set it in `/tiers` under `Harness defaults`, or in the desktop app under Settings, Models. `Load models` stays available under `Harness defaults` to refresh the list, and `Del` or `Backspace` on a set model clears it back to the default. Without a default, the harness decides.

## A model that is not in the list

Type its ID into the search field and choose it `as typed`.

## For one run

```sh
acpc --harness codex -m gpt-5 "explain the parser"
```
