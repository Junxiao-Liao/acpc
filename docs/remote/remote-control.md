# Remote control

With remote control you follow and steer a session of your computer from a phone or another browser. The agent and your files stay on the computer. You need an [acpc server](../hosting/server.md).

## From the desktop app

Choose `Remote control` in the header of a session.

<picture>
  <source media="(prefers-color-scheme: light)" srcset="../images/remote-control-light.webp">
  <img src="../images/remote-control-dark.webp" alt="Signing in to a server for remote control">
</picture>

The first time, enter the address of the server and sign in with an email code or an access token. After that one click is enough. The session is shared again whenever you continue it, until you stop it, sign out or the server closes it.

The sign-in is remembered only if your system can encrypt it. Settings, Remote control shows the server and signs you out.

## From the terminal

Type `/bridge`, enter the address of the server and your email, choose `Send code`, and enter the code from the email. With `Use a token` you enter an access token instead. Every session then connects by itself. For one session:

```sh
ACPC_BRIDGE_TOKEN=… acpc --bridge-host https://acpc.example.com
```

The status bar shows the state: connecting, connected, reconnecting, cannot connect, token refused or closed by host. `Disconnect` stops it, and `Forget host and token` removes both from this computer.

## In the browser

`Sessions` lists each session with its computer, folder, harness and state.

<picture>
  <source media="(prefers-color-scheme: light)" srcset="../images/sessions-light.webp">
  <img src="../images/sessions-dark.webp" alt="The sessions of two computers in the web app">
</picture>

You can write messages, answer approvals and questions, and change the model and the mode. `Disconnect` leaves the session running on its computer. `End session` stops its work.

## What the server sees

The server passes the conversation on and does not store it. Very large output is shortened on the way and marked; the computer keeps all of it.
