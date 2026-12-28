# Projects and chats on the server

If the server can [run agents](../hosting/agents.md), you can chat in the browser without a computer of your own.

## Chat

`New chat` starts one. It is saved on the server until you delete it. These chats have no access to the web or to your files.

## Project

A project keeps chats, instructions and files together.

<picture>
  <source media="(prefers-color-scheme: light)" srcset="../images/project-light.webp">
  <img src="../images/project-dark.webp" alt="A project with instructions and files">
</picture>

| Part | Use | Limit |
|---|---|---|
| Instructions | What every chat in the project should know | 256 KB |
| Files | Texts the agent can use | 1 MB each |
| Model | Default for its chats | |

If the files do not fit into the model, the chat says which were shortened. Deleting a project deletes its chats and files too.

## Temporary chat

A temporary chat is never saved. It ends when you close it, when the server restarts, or after 24 hours without use.

## From the terminal

```sh
acpc --remote-host acpc.example.com
```

You sign in with your name and password. `/projects`, `/chats`, `/new-project <title>`, `/new-chat <title>` and `/open <chat-id>` do the rest.
