# Desktop app

## Download

Get the installer for your system from the [latest release](https://github.com/Junxiao-Liao/acpc/releases/latest).

| System | File |
|---|---|
| macOS, Apple Silicon | `acpc-desktop-macos-arm64.dmg` |
| Windows, x64 | `acpc-desktop-windows-x64-setup.exe` |
| Linux, x64 | `acpc-desktop-linux-x86_64.AppImage` or `acpc-desktop-linux-amd64.deb` |

The Linux app needs a desktop system with glibc and the libraries of a browser, because it is built with Electron. On other systems, such as Alpine, use the [terminal app](terminal.md).

## Start page

The app first asks where to work.

<picture>
  <source media="(prefers-color-scheme: light)" srcset="../images/launcher-light.webp">
  <img src="../images/launcher-dark.webp" alt="The start page of the desktop app">
</picture>

`Open folder` starts work in a folder on this computer. `Connect to a server` opens a [hosted acpc](../hosting/server.md). Folders and servers you used before are listed below. Each one opens in its own window, and several can be open at once.

## Data folder

The desktop app uses the same sessions, harnesses and tiers as the terminal app. If you want them apart, choose another data folder at the bottom of the start page.
