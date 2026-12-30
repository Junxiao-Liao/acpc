# Remote control

With remote control you follow and steer a session of your computer from a phone or another browser. The agent and your files stay on the computer. You need an [acpc server](../hosting/server.md).

## From the desktop app

Choose `Remote control` in the header of a session.

<picture>
  <source media="(prefers-color-scheme: light)" srcset="../images/remote-control-light.webp">
  <img src="../images/remote-control-dark.webp" alt="Signing in to a server for remote control">
</picture>

The first time, enter the web address of the server, such as `acpc.example.com`, and sign in with your name and password or with an access token. A link to any page of the web app works as well. After that one click is enough. The session is shared again whenever you continue it, until you stop it, sign out or the server closes it.

The sign-in is remembered only if your system can encrypt it. Settings, Remote control shows the server and signs you out.

## From the terminal

Type `/remote-control` or `/rc`, enter the web address of the server, your name and your password, and choose `Sign in`. With `Use a token` you enter an access token instead. The session then connects, and the screen shows its link; `Copy link` copies it. Later sessions connect by themselves.

`Disconnect` stops it, and the next `/remote-control` connects again with one `Enter`. `Sign out` asks for confirmation (`y` signs out, `n` or `Esc` cancels; `Enter` does not confirm) and then removes the address and the sign-in from this computer. From a saved sign-in, `Other account` or `Sign in again` opens the form with `Back`; `Back` and `Esc` return without discarding the saved sign-in.

For one session only:

```sh
ACPC_REMOTE_CONTROL_TOKEN=… acpc --remote-control acpc.example.com
```

The status bar shows the state: connecting, connected, reconnecting, cannot connect, signed out or stopped by server.

## In the browser

`Sessions` lists each session with its computer, folder, harness and state.

<picture>
  <source media="(prefers-color-scheme: light)" srcset="../images/sessions-light.webp">
  <img src="../images/sessions-dark.webp" alt="The sessions of two computers in the web app">
</picture>

You can write messages, answer approvals and questions, and change the model and the mode. `Disconnect` leaves the session running on its computer. `End session` stops its work.

## What the server sees

The server passes the conversation on and does not store it. Very large output is shortened on the way and marked; the computer keeps all of it.
