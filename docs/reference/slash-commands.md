# Slash commands

Type `/` to see them.

<picture>
  <source media="(prefers-color-scheme: light)" srcset="../images/commands-light.webp">
  <img src="../images/commands-dark.webp" alt="The list of commands in the terminal">
</picture>

| Command | Other names | What it does |
|---|---|---|
| `/connect` | `/harnesses`, `/login` | Open the `Harnesses` tab to add, sign in to and choose [harnesses](../harnesses/harness.md) |
| `/tiers` | `/tier`, `/fusion`, `/model`, `/effort` | Open the `Tiers` tab to set [lead, middle and workers](../teams/tiers.md) with model and effort |
| `/mode` | | Choose the [approval mode](../approvals/modes.md) |
| `/deep-research <question>` | | [Research](../research/start.md) on the web and write a report |
| `/swarm <task>` | | Let several workers share a [board](../teams/boards.md); asking for a swarm in your own words does the same |
| `/btw <question>` | | Ask a [side question](../conversation/messages.md#ask-something-beside-the-conversation) |
| `/theme [name]` | | Change the [colors](settings.md#colors) |
| `/resume` | `/sessions` | Open an earlier [session](../sessions/session.md) |
| `/new` | `/clear` | Start a new session |
| `/remote-control` | `/rc`, `/bridge` | [Control the session from the web](../remote/remote-control.md) |
| `/copy [last\|code\|all]` | | [Copy](../sessions/export.md) an answer, code or everything |
| `/fork` | | Continue in a [copy](../sessions/fork.md) |
| `/export [path]` | | Save the conversation as [Markdown](../sessions/export.md) |
| `/tree` | `/rewind` | Go back to an [earlier point](../sessions/tree.md) or to another branch |
| `/profile [seconds]` | | Record a [CPU profile](logs.md#cpu-profiles), for 30 seconds if no number follows |
| `/help` | | Commands and keys |

The desktop and web app offer those that have no button of their own, such as `/tiers`, `/remote-control`, `/deep-research` and, where workers can run, `/swarm`.

## Commands of the harness

The commands of the harness stand below those of `acpc`. The first `/` starts the harness if it is not running yet, so they can take a few seconds to appear. If both have the same name, write the harness first: `/codex:review`.

The list holds what the harness offers to other programs. Commands that exist only in its own terminal app are not among them.

## Search

You do not have to type the whole name. `/mod` finds `/mode`, and also `/tiers` through `/model`. An unknown command is not sent to the agent.

## In plain mode

`acpc --plain` has `/switch <harness>`, `/model [name]`, `/effort [level]`, `/detail [concise|full]`, `/export [path]`, `/login`, `/deep-research` and `/swarm`.
