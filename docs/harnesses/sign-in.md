# Sign in to a harness

Each harness has its own account. `acpc` starts the harness's own sign-in and does not see your password.

## In the terminal

Open `/connect`, select the harness and press `l`. `acpc` shows the address to open and, if there is one, the code to enter there.

## In the desktop app

Open Settings, Harnesses and choose `Sign in`. `Open sign-in page` opens the browser, and `Copy code` copies the code.

## If there is no sign-in command

Some harnesses need a command that `acpc` does not know. Edit the harness and enter it, for example `codex login`. You can also run it yourself in a terminal.

## If a session says it needs a sign-in

Sign in and send your message again. A worker whose harness is signed out is left out for 5 minutes, and its tasks go to another [candidate](../teams/candidates.md) if there is one.
