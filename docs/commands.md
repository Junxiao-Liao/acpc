# Commands and approvals

## Commands

| Command | Description |
|---|---|
| `/connect` (`/harnesses`, `/login`) | Add, edit, log in to and choose harnesses, and load their models. Choosing one hands off a live session, after the running turn if there is one, and makes it the default lead once the switch has worked. Changes to a harness are saved when you leave its form, and a renamed harness keeps its place in the tiers |
| `/tiers` (`/tier`, `/fusion`, `/model`, `/effort`) | Choose 1, 2 or 3 tiers, how freely the lead delegates, the [agents of each tier](tiers.md#setup), and the default model, effort and limit of each harness; edits are saved and applied together when you leave. While the agent works, the header names the model of the next turn |
| `/mode` | Choose what agents may do [without asking](#permissions); `Shift+Tab` takes the next mode |
| `/theme [name]` | Change the colors |
| `/resume` (`/sessions`) | List the sessions by their last use, with harness, folder and age, and open one; the open session stays until the other one is ready. While a turn runs, `/resume`, `/new` and `/fork` ask for a second `Enter`, which stops the turn. Messages that were waiting then, or when acpc crashed, come back into the input line |
| `/new` (`/clear`) | Start a new session; a session that is still starting is stopped and what you typed for it comes back into the input line |
| `/bridge` | Control the session from the web: host and token are saved, and the bridge connects with every session. The status bar names its state: connecting, connected, reconnecting, cannot connect, token refused or closed by host |
| `/copy [last\|code\|all]` | Copy the last answer, the last code block or the whole conversation |
| `/fork` | Continue in a new session that starts with a copy of this conversation; the lists of sessions name it `Fork at turn 3 · …` |
| `/export [path]` | Save the whole conversation as a Markdown file, with the reports of the workers; a relative path starts at the folder of the session. A file that is not an earlier export of the same session stays, and the export gets the next free name |
| `/tree` (`/rewind`) | Go back to an earlier turn: after a question, the conversation up to that turn continues in a new session. The old session and the files stay as they are |
| `/deep-research <question>` | Research a question on the web, see [Deep research](deep-research.md) |
| `/help` | Commands and keys |

The `/` menu in the TUI, Web, and Desktop composers merges built-in commands with the commands the active lead harness exposes. The TUI labels those with the name of the harness and also offers the values of `/theme` and `/copy`; Web and Desktop list them below the built-in ones. An unknown command is not sent to the agent. Matching is fuzzy, so `/mod` finds `/mode`, and also `/tiers` through its `/model` alias. When a harness command has the same name as a built-in, type `/<harness>:<command>` to reach it.

The full-screen TUI has no `/setup`, `/switch`, or standalone `/login` command. `/login` is an alias of `/connect`, while `/model` and `/effort` are pure aliases of `/tiers` with no quick-argument forms. In `--plain` mode, compatibility commands remain available for harness switching, model/effort selection, detail control, and login, which `Ctrl+C` ends. Changes typed while the agent works take effect when its turn ends, before the next waiting message, and a failed turn leaves the session open.

## Pictures

When an agent reads an image or a tool returns one, Web and Desktop show a preview next to that step. Click it for the full size; `←` and `→` go through the images and `Esc` closes the view. The terminal shows the type, size and file path so you can open it in your own viewer. An image without a local file is saved to a temporary folder first.

<picture>
  <source media="(prefers-color-scheme: light)" srcset="images/picture-light.webp">
  <img src="images/picture-dark.webp" alt="A picture opened in full size">
</picture>

## Quoting

In Web and Desktop, select text anywhere in the conversation, including diffs, tool output and reports, and choose `Reply` to quote it. You can quote several passages and answer each one. The agent receives everything as one message with Markdown quotes, and quotes from a diff include the file name.

## Remote control

`Remote control` in the header of a desktop session shares it with a hosted server, shows whether the connection is up, and stops it. The first time you sign in to the server with an email code or an access token; after that one click is enough. A sign-in lasts 30 days, or until you sign out. `Settings` lists the server and signs out. The desktop app remembers the address, and the sign-in only where the operating system can encrypt it. The hosted sessions page lists each session with its computer, folder, harness and state.

A session shared from the desktop app is shared again whenever you continue it there, until you stop the sharing, sign out or the server closes it.

Very large output is shortened for the remote view and marked as such. The full text stays on the computer that runs the session.

## Permissions

In a run with a prompt (`acpc "<prompt>"` or `-p`) nobody can answer a request, so these flags decide every one of them, and the run says at its start what is allowed. Saved interactive approval modes and "always" grants never apply to these runs. Harnesses are driven in their manual callback mode so the broker sees every request; enforcement is cooperative (a granted shell command can itself perform further actions, so grant commands narrowly).

| Flag | Effect |
|---|---|
| *(none)* | Only reading: every write, command and tool request is denied with a reason the agent can adapt to |
| `--allow-write` | Auto-approve edit/write tools whose target paths stay inside the workspace |
| `--allow-web` | Auto-approve web searches and reading `http` and `https` pages. Requests that name a local or private address stay denied, also by a name such as `nas.local`, `wiki.corp` or `vault.internal`; a public name that leads to such an address, or redirects there, is not recognised |
| `--allow-exec <exe[:sub1,sub2]>` | Auto-approve matching shell commands (repeatable). Commands containing shell operators (`&&`, `;`, `\|`, `>`, `<`, `$(...)`, backticks) never match, and neither do commands routed through a shell wrapper such as `sh -c` |
| `--dangerously-allow-all` | Approve every request without scoping; prints a warning and cannot be saved in configuration |

Denials are printed to stderr as they happen. After 20 denials the run stops with a non-zero exit code, so an agent cannot burn tokens on what it is not allowed to do. Forms and free-form questions still require a human and are always cancelled.

In interactive sessions you answer: the TUI and plain terminal keep the approval policy ladder (Manual, Allow Edits, Auto, Bypass; cycled with `Shift+Tab` or the status-bar mode badge) with per-session "always" grants. `Auto` is offered only when the active harness has a native auto approval mode; with other harnesses it is skipped, and a saved `Auto` falls back to Manual and is shown as Manual. When a harness has no mode that matches the chosen policy, `acpc` applies the policy itself to every request the harness sends, and moves the harness out of a planning or looser mode when it offers a better one. If every mode of the harness is looser than the chosen policy, `acpc` selects the strictest one that can do work, shows the harness's own name for it and says once in the conversation that the harness may act without asking; a worker in this position says it too, and `-p/--prompt` runs, which always ask for Manual, print it as a warning. Modes that change what the agent does, such as Plan or Ask, are never chosen in place of an approval mode; you can still pick them by name. A mode picked while a turn runs is shown as `mode:Manual → Plan` until the turn ends. When the harness changes its mode by itself, the TUI and the desktop app show the new mode, and `acpc` approves no more than both that mode and your last choice allow. Commands with shell operators never match an "always" grant in any mode, since the visible prefix no longer describes what runs.

An approval shows what will run or change: the command, the changed lines, the arguments of the tool or the paths. `←`/`→` choose an answer, `Enter` gives it, and `↑`/`↓` scroll a long request. Letters always go to your message and never answer; while a message is being written, `Esc` returns to the approval and keeps the message. Your answers stay in the conversation as one line each.

Questions of an agent open in the same place. `↑`/`↓` move, `Enter` chooses, a number marks its answer without sending it, `Tab` and `Shift+Tab` change the question, and `n` adds a note. `Ctrl+F` hides the questions and brings them back with everything entered so far. When a message is being written, they wait behind `Ctrl+F` instead of taking the keyboard.
