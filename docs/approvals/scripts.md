# Runs without a person

A run with a prompt answers once and ends. Nobody can approve anything in it, so you say beforehand what is allowed.

```sh
acpc "explain this repository"
git diff | acpc -p "review this change"
acpc -p "fix the failing test" --allow-write --allow-exec cargo:test
```

Without an option, the agent can only read. The run prints what is allowed when it starts, and each denied request.

## Options

| Option | Allows |
|---|---|
| `--allow-write` | Editing files in the folder of the session |
| `--allow-web` | Searching the web and reading public pages |
| `--allow-exec <program>` | Running this program; repeat it for several |
| `--dangerously-allow-all` | Everything |

## --allow-exec

`--allow-exec git` allows every `git` command. `--allow-exec git:status,diff` allows only `git status` and `git diff`.

A command with operators (`&&`, `;`, `|`, `>`, `<`, `$(…)`, backticks) is never allowed, and neither is one inside `sh -c`.

## --allow-web

Local and private addresses stay blocked, also by name, such as `nas.local`. A public name that leads to a private address is not recognised.

## What does not count

Your saved approval mode and `Always` answers have no effect here.

## When a run stops

After 20 denied requests the run ends with an error, so that the agent does not go on trying. Questions of the agent are cancelled.
