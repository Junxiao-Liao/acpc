# Settings

## Where they are

| Setting | Terminal | Desktop |
|---|---|---|
| Harnesses | `/connect` (`Harnesses` tab) | Settings, Harnesses |
| Tiers, candidates, limits | `/tiers` (`Tiers` tab) | Settings, Tiers |
| Default models | `/tiers`, Harness defaults | Settings, Models |
| Approval mode | `/mode` | Settings, General |
| Colors | `/theme` | Settings, General |
| Server | `/remote-control` | Settings, Remote control |

Settings have no save button. A change counts when you make it or when you leave the page.

## Colors

`/theme` with a name changes the colors of the terminal app:

| Name | Colors |
|---|---|
| `auto` | Those of your terminal |
| `light`, `dark` | For a light or dark background |
| `16-color` | Only the 16 basic colors |
| `high-contrast` | Strong contrast |

The desktop and web app follow your system, or stay light or dark.

## Data folder

Sessions and settings are in one folder:

| System | Folder |
|---|---|
| Linux | `~/.local/state/acpc` |
| macOS | `~/Library/Application Support/acpc` |
| Windows | `%LOCALAPPDATA%\acpc` |

`--data-dir <folder>` uses another one.
