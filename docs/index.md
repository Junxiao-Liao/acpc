# acpc

`acpc` is an app for working with coding agents. It talks to them through the [Agent Client Protocol](https://agentclientprotocol.com/) (ACP), so Claude, Codex, Gemini, [lh](https://github.com/Junxiao-Liao/lh) and many others work in the same place. You can use one agent, or let one lead several others.

<picture>
  <source media="(prefers-color-scheme: light)" srcset="images/web-light.webp">
  <img src="images/web-dark.webp" alt="A conversation with two workers in the web app">
</picture>

There are three apps:

| App | Runs | Install |
|---|---|---|
| Terminal | In your terminal | [Terminal](start/terminal.md) |
| Desktop | As a window on macOS, Windows and Linux | [Desktop](start/desktop.md) |
| Web | In a browser, from a server you host | [Web](start/web.md) |

The terminal and the desktop app share their sessions, harnesses and settings.

## Words used here

| Word | Meaning |
|---|---|
| Harness | A coding agent that `acpc` can start, for example Codex |
| Session | One conversation in one folder |
| Turn | Everything an agent does after one message |
| Tier | A level in a team: lead, middle or worker |

Start with the [first session](start/first-session.md).
