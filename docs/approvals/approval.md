# Approval

Before an agent does something that needs your permission, `acpc` shows what will happen and waits: the command, the changed lines, the arguments or the paths. Requests of all agents, also of workers, arrive in the same place.

## In the terminal

<picture>
  <source media="(prefers-color-scheme: light)" srcset="../images/approval-terminal-light.webp">
  <img src="../images/approval-terminal-dark.webp" alt="A command waits for approval in the terminal">
</picture>

`←` and `→` choose an answer, `Enter` gives it, and `↑` and `↓` scroll a long request. Letters never answer; they go into your message. While you are writing, `Esc` takes you to the approval and keeps your text.

## In the desktop and web app

<picture>
  <source media="(prefers-color-scheme: light)" srcset="../images/approval-light.webp">
  <img src="../images/approval-dark.webp" alt="A command waits for approval in the desktop app">
</picture>

## Answers

| Answer | Meaning |
|---|---|
| Allow once | This action only |
| Always | This kind of action, until the session ends |
| Deny | Not this action; the agent goes on without it |
| Cancel | No answer |

`Always` says what it covers. It is offered only where that can be said clearly. A command with operators such as `&&`, `|` or `>` is never covered, because its first words do not tell what the rest does.

Your answers stay in the conversation, one line each.
