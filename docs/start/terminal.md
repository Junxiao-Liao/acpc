# Terminal app

The terminal app is one program called `acpc`. It runs on Linux (x64 and ARM), macOS (Apple silicon) and Windows (x64).

On Linux it needs no other libraries and runs on any distribution, old or new; each release is started on Alpine, Debian 11, Ubuntu 20.04 and Rocky Linux 8. Root certificates come from the system, and from the program itself if the system has none; remote control always uses those of the program. Host names are looked up in `/etc/hosts` and over DNS only. Names that need a plugin of the system, such as `.local` names, are not found.

## Linux and macOS

```sh
curl -fsSL https://github.com/Junxiao-Liao/acpc/releases/latest/download/install.sh | sh
```

It installs to `~/.local/bin` and offers to add that folder to your `PATH`. To choose another folder or version:

```sh
curl -fsSL https://github.com/Junxiao-Liao/acpc/releases/latest/download/install.sh | sh -s -- --dir ~/bin --version 0.3.0
```

| Option | Environment variable | Meaning |
|---|---|---|
| `--dir <path>` | `ACPC_INSTALL_DIR` | Where the program goes |
| `--version <tag>` | `ACPC_VERSION` | Release to install; the latest if left out |
| `--modify-path`, `--no-modify-path` | | Change your shell profile, or leave it alone, without asking |
| `--yes` | `ACPC_NON_INTERACTIVE=1` | Ask nothing; the `PATH` stays as it is |

## Windows

Needs PowerShell 7 or newer.

```powershell
irm https://github.com/Junxiao-Liao/acpc/releases/latest/download/install.ps1 | iex
```

## Start it

Run `acpc` in your project folder:

```sh
cd my-project
acpc
```

<picture>
  <source media="(prefers-color-scheme: light)" srcset="../images/terminal-light.webp">
  <img src="../images/terminal-dark.webp" alt="A session in the terminal app">
</picture>

If your terminal does not suit a full-screen app, `acpc --plain` prints line by line instead.
