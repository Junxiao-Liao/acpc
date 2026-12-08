# acpc web app

A browser client for the hosted acpc API: email OTP sign-in, cloud project and chat metadata, durable Cloud Chat transcripts, and memory-only Secret Chats. It is a static single-page build that talks only to its own origin; the hosted API, cookie session, and ingress rules stay authoritative.

## Build

Requires Node 24 or newer.

```sh
npm ci
npm run build
```

Run the commands above from `web/`. The production output lands in `web/dist`. From `web/`, `npm run dev` starts a local Vite server, `npm run typecheck` runs the TypeScript compiler without emitting, and `npm run check:browser` runs the Playwright browser proof against a preview server (chromium must be installed first, for example with `npx playwright install --with-deps chromium` from `web/`).

## Browser proof scope

The Playwright check covers the sign-in flow, durable transcript replay, sending a turn, mobile layout at 390px, and sign-out clearing state. Browser binaries are never committed; CI installs them fresh.

## Availability

The app renders only what the signed-in account's hosted service provides. If the operator has not enabled the catalog, durable runtime, or Secret Chats, the affected action shows a fixed error instead of pretending to work. There is no model switching, approvals, artifacts, push, or remote control surface.

## Data and storage

No browser cache, local storage, session storage, or IndexedDB is used for catalog, transcript, or credential state; the session lives only in the host's Secure, HttpOnly cookie. Reloading re-checks the session with the server. There is no offline guarantee: streams reconnect with notice, but transcripts are not persisted in the browser. Nothing here publishes to a public deployment by itself; operators deploy the static build through the zero-domain Pages ingress documented in `deploy/README.md`.
