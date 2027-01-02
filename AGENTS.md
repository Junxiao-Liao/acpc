# acpc Agent Guide

What holds only for `acpc`. The rules shared with `lh` (git, comments, tests, strings, coding style, keyboard, wording) are in `AGENTS.md` of the `lh-dev` workspace, which contains this repository.

## Documentation

- `docs/` holds the user documentation and `deploy/README.md` the guide for operators. `README.md` only introduces `acpc` and links to them; rules for contributors live in this file.
- Change the matching page of `docs/` together with the behavior it describes. Each page explains one thing completely and lies in the folder of its chapter; `docs/_config.yml` lists chapters and pages in order. GitHub Pages renders the plain Markdown with its built-in Jekyll and the layout in `docs/_layouts/`, so use no front matter, link to files outside `docs/` with full GitHub URLs, and write double braces as HTML entities.

## Parts

| Folder | What it is |
|---|---|
| `protocol/` | Types shared by all Rust programs; no I/O, database or HTTP |
| `core/` | Sessions, harnesses, orchestration, storage |
| `tui/` | The terminal app `acpc` |
| `host-server/` | `acpc-host`: the local server of the desktop app, and the hosted server |
| `web/` | The React app, used in the browser and inside the desktop app |
| `desktop/` | The Electron app, which starts `acpc-host` |
| `deploy/` | Templates for the hosted server |

## Testing

- E2E tests lie in `e2e/tests/<feature>/`, their shared harness in `e2e/src/`; browser checks in `web/checks/`, checks of the packaged desktop app in `desktop/checks/`. Build the programs first.
- Keep the `code_rules` target of `acpc-e2e` green; `e2e/tests/static_rules/` holds its rules and enforces most of those below.
- No `ACPC_TEST*`, `ACPC_E2E*` or `ACPC_BATCH_TRACE*` variables in the programs themselves.

## Strings and prompts

- User-facing text lies in `locales/en/` of each crate, in `web/src/strings/` and in `desktop/src/strings.ts`.
- Model-facing text lies in `core/prompts/`.
- Sessions and orchestration never recognize an error by its English text.

## Architecture

- **Raw SQL** only in `core/src/db/`, `core/src/local_events/` and `host-server/src/cloud_catalog/`.
- **Log database:** `logs/log.db` has the same tables and columns as in `lh`. `core/src/db/log_database/` holds its SQL and `core/src/diagnostics/log_writer/` the one task that writes it. Recording never waits and never fails. Each write leaves its rows in the write-ahead log, because moving them into the database flushes the disk and would hold up the end of the program; the next write of a running program, or the end of one that finds more than 2 MiB there, moves them. What may contain parts of a conversation, such as tool arguments or a harness's line, goes into `LogFields::contents`, which only the detailed log shows. `log_failure` does this for an error that may repeat what a harness said, and stores its kind instead.
- **CPU profiles:** `core/src/diagnostics/cpu_profile/sampler.rs` is the only place that uses `pprof`. Nothing of it is set up before the first profile. It needs the frame pointers of `.cargo/config.toml` and the function names that `strip = "debuginfo"` leaves in the releases.
- **Disk safety:** write files through the existing write boundaries, above all `core/src/private_fs.rs`; `write_boundary_allowed` in `e2e/tests/static_rules/boundaries.rs` lists them. Temporary folders go through `core/src/orchestration/lifecycle/temp_artifacts.rs` or `tempfile`.
- **Platform code:** no `nix` and no calls of system tools such as `kill`, `taskkill` or `xclip`. Unix file modes belong in `private_fs.rs`, and names of platform binaries in the desktop app's binary resolver. Put `#[cfg(...)]` only on whole items, never inside function bodies.
- **Dependencies:** what more than one crate uses is declared in `[workspace.dependencies]`. TLS uses `aws-lc-rs`, never `ring` beside it.
- **Linux releases** are static programs, built for `*-unknown-linux-musl` by every Linux job that tests or publishes them. Their files still say `linux-gnu`, because installed versions look for these names when they update. HTTP clients are made with `build_https_client`, which works without root certificates on the system.
- **Files:** production `.rs` files have at most 500 lines, E2E files 600, web and desktop files 350, and a directory at most 18 source files. No generic `util`/`utils`/`helper`/`helpers`/`common`/`misc`/`shared` modules, and no web or desktop module that nothing refers to, and no Python.
