# Add a harness

## From the registry

In the terminal, open `/connect`, press `s` to load the registry, move to it with `→` and press `Enter` on an agent. In the desktop app, choose `Add harness`.

<picture>
  <source media="(prefers-color-scheme: light)" srcset="../images/harness-add-light.webp">
  <img src="../images/harness-add-dark.webp" alt="Adding a harness from the registry">
</picture>

From the command line:

```sh
acpc harness sync
acpc harness catalog
acpc harness install codex-acp --default
```

`sync` loads the registry, `catalog` lists the agents with their names, and `install` adds one. `--default` makes it the lead.

`install` only adds an agent to `acpc`. If its program is not on this computer, there are two cases:

- The agent is a package. `npx` or `uvx` can download and run it. `acpc` shows the command and asks first; on the command line you allow it with `--consent-runner`.
- The agent is a program of its own. Install it from its website, which `acpc` names.

## Your own command

Choose `+ Add custom harness` in `/connect`, or `Use your own command` in the desktop app. In the terminal, confirm the new harness with `Add harness`.

| Field | Example |
|---|---|
| Command | `lh` or `codex-acp` |
| Name | `codex` |
| Default model | Left empty, the harness decides |
| Sign-in command | `claude login` |
| Environment | `API_KEY=…` |
| Account | API key, or a consumer subscription |

The same on the command line:

```sh
acpc harness add my-agent my-agent-acp --arg --verbose --env LOG=off --login-command my-agent --login-arg login
```

If you give only the name of a program, `acpc` tries it with `acp` as the argument and then alone, and keeps what works.

A name may contain letters, digits, `.`, `_` and `-`. Mark a consumer subscription as such: `acpc` then warns you before many agents use it at once.

## Change a harness

Press `e` in `/connect`. The changes are saved when you leave the form. A renamed harness keeps its tier candidates, limits, cached models, effort options and profiles, in both the terminal and the desktop and web app. On the command line, `acpc harness add` with an existing name changes it.
