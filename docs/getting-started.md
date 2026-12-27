# Getting started

## Terminal

Linux and macOS:

```sh
curl -fsSL https://github.com/Junxiao-Liao/acpc/releases/latest/download/install.sh | sh
```

Windows, with PowerShell 7 or newer:

```powershell
irm https://github.com/Junxiao-Liao/acpc/releases/latest/download/install.ps1 | iex
```

Run `acpc` in your project folder. The first time, it opens `/connect`, which lists the agents it finds and lets you sign in. Choose one, close the list and type a task.

<picture>
  <source media="(prefers-color-scheme: light)" srcset="images/terminal-light.webp">
  <img src="images/terminal-dark.webp" alt="A session in the terminal">
</picture>

To update later, run `acpc update`. To remove it, run `acpc uninstall`; add `--purge` to delete your local data too.

## Desktop

Download an installer from [GitHub Releases](https://github.com/Junxiao-Liao/acpc/releases/latest):

- **macOS (Apple Silicon)**: `acpc-desktop-macos-arm64.dmg`
- **Windows (x64)**: `acpc-desktop-windows-x64-setup.exe`
- **Linux (x64)**: `acpc-desktop-linux-x86_64.AppImage` or `acpc-desktop-linux-amd64.deb`

On start, choose a local folder or a server. Each one opens in its own window. For a new folder you also pick an agent (acpc calls it a harness); the app lists the installed ones. The desktop app shares sessions, harnesses and tiers with the terminal app unless you set another data folder at the bottom of the start page.

## Web

The web app runs on a server that [you host yourself](self-hosting.md). It has saved chats and projects, and can control live sessions on your computers.

## Writing a message

In the composer, typing `@` at the start or after whitespace completes workspace file paths in the TUI, the Desktop app, and local works bridged to the Web. Hidden and gitignored files are found too but rank lower, and accepting a match inserts an `@path` citation without expanding file content. In Desktop, the list of a large folder fills while the folder is still being read. Large bracketed pastes collapse into `[Pasted #N · X lines]` chips that expand verbatim on submit, and `Up` recalls the earlier prompts of the workspace across restarts; `Down` comes back to the text you had begun.

You can send a message while the agent is still answering. If the harness supports it, the message is added to the running turn; otherwise the turn is stopped and your message is sent next. The input shows which of the two will happen. In Web and Desktop you can edit or remove the message until the harness has received it. In the terminal, whatever you type while a session is starting is sent as one message once it is ready.
