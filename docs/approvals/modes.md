# Approval modes

The mode decides what agents may do without asking.

| Mode | Without asking | Asks for |
|---|---|---|
| Manual | Nothing | Every action |
| Allow Edits | Editing files | Commands |
| Auto | What the harness judges as safe | The rest |
| Bypass | Everything | Nothing |

## Change it

In the terminal, `Shift+Tab` takes the next mode and `/mode` shows the list. In the desktop and web app, use the menu below the message box.

<picture>
  <source media="(prefers-color-scheme: light)" srcset="../images/modes-light.webp">
  <img src="../images/modes-dark.webp" alt="The menu of approval modes">
</picture>

The mode is saved for new sessions. If you change it during a turn, the status bar shows both until the turn ends, for example `mode:Manual → Plan`. It also shows both for as long as an agent takes to change its mode; you can go on typing, and a message you send waits for the new mode.

## Auto

`Auto` is offered only if the harness has such a mode. With another harness, a saved `Auto` becomes Manual.

## Modes of the harness

A harness has its own modes, and their names differ. `acpc` chooses the one that fits your choice. If none fits, `acpc` checks every request itself.

Some harnesses act without asking in all their modes. `acpc` then takes the strictest one and says so once in the conversation.

If a harness changes its mode by itself, `acpc` shows the new one and still allows no more than you chose.

Modes such as Plan or Ask change what the agent does, not what it may do. `acpc` never selects them for you, but you can.

## What a mode cannot do

`acpc` answers the requests that a harness sends. An allowed command can do anything your user account can. Allow commands with care.
