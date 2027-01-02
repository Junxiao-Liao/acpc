# Command line

`acpc --help` and `acpc <command> --help` show every option.

## acpc

```sh
acpc
acpc "explain this repository"
```

Without a text, a session opens. With one, `acpc` answers it and exits, see [Runs without a person](../approvals/scripts.md). Text that is piped in is added to the prompt.

| Option | Meaning |
|---|---|
| `-p`, `--prompt <text>` | Same as the text alone |
| `--harness <name>` | Lead, instead of the saved one |
| `-m`, `--model <model>` | Model of the lead |
| `-C`, `--cwd <folder>` | Folder to work in |
| `-c`, `--continue` | Open the latest session of this folder |
| `-r`, `--resume [session]` | Same as `acpc resume` |
| `--plain` | Print line by line |

## Tiers for one session

`--worker`, `--worker-model`, `--worker-candidate`, `--middle`, `--middle-model`, `--middle-candidate` and `--delegation-policy` replace the saved [tiers](../teams/tiers.md).

## acpc resume

`acpc resume <session>` opens this session, and `acpc resume` lets you choose one. The start of the ID is enough. `--harness`, `--model`, `--cwd` and `--plain` work as above.

## acpc harness

| Command | What it does |
|---|---|
| `list` | List your harnesses |
| `sync` | Load the ACP Registry |
| `catalog` | List the agents of the registry |
| `install <agent>` | Add an agent from the registry |
| `add <name> <program>` | Add or change your own |
| `test <name>` | Start it and show what it offers |
| `remove <name>` | Remove it |

See [Add a harness](../harnesses/add.md).

## acpc tiers

`show` prints the saved tiers and `set` changes them. See [Tiers](../teams/tiers.md), [Candidates](../teams/candidates.md) and [Limits](../teams/limits.md).

`--allow-automated-workers false` keeps the lead from starting workers without changing the rest of the setup.

## acpc config

| Command | What it does |
|---|---|
| `show` | Print handoff, extra folders and history limits |
| `handoff` | [Summaries](../harnesses/switch.md) when the harness is switched |
| `add-dir`, `remove-dir`, `clear-dirs` | [More folders](../conversation/files.md#other-folders) for all sessions |
| `storage` | [Limits](history.md) of the saved history |

## acpc sessions

`acpc sessions` and `acpc sessions list` print all sessions with ID, folder, last use, harness and title. In a pipe the columns are separated by tabs.

`acpc sessions delete <session>` deletes a session by full ID or unique prefix. It refuses to delete a session that is open in another `acpc`.

## acpc update, acpc uninstall

See [Update and remove](../start/update.md).

## For scripts and debugging

| Option | What it prints |
|---|---|
| `--replay <session>` | The saved events of a session, one JSON object per line; `--after-seq <n>` skips the first ones |
| `--list-native` | The sessions the harness keeps itself |

## Server

`--remote-control <url>` shares the session with a server, and `--remote-host <url>` opens its projects and chats. See [Remote](../remote/remote-control.md).
