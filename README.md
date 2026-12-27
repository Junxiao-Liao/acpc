# <img src="web/public/acpc.svg" width="36" height="36" alt=""> acpc

[![CI](https://github.com/Junxiao-Liao/acpc/actions/workflows/ci.yml/badge.svg)](https://github.com/Junxiao-Liao/acpc/actions/workflows/ci.yml)

`acpc` lets you use multiple harnesses together via ACP and message passing.

This is a monorepo of a terminal app, a desktop app and a web app (to be hosted).

<picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/images/web-light.webp">
  <img src="docs/images/web-dark.webp" alt="A conversation with two workers in the web app">
</picture>

Features:

- Tiered mode: with 1 tier you just use the harness; with 2 tiers a main agent leads the others.
- `/deep-research` with the harness's own fetch and search.
- Remote control if you deploy the web app.

<picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/images/terminal-light.webp">
  <img src="docs/images/terminal-dark.webp" alt="The terminal app with four workers">
</picture>

## Install

Terminal, POSIX:

```sh
curl -fsSL https://github.com/Junxiao-Liao/acpc/releases/latest/download/install.sh | sh
```

Terminal, PowerShell 7+:

```powershell
irm https://github.com/Junxiao-Liao/acpc/releases/latest/download/install.ps1 | iex
```

Desktop installers are on the [releases page](https://github.com/Junxiao-Liao/acpc/releases/latest).

## Documentation

https://junxiao-liao.github.io/acpc/
