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

The Playwright checks cover sign-in, durable replay and prompting, mobile layout at 390px, sign-out, and artifact preview isolation. Chromium also checks the manifest and PNG icons, installs the built app into a disposable profile, and launches it in standalone mode without creating a Cache Storage cache. All checks use a local preview server with fixture responses, not a public deployment or an OS integration test. Browser binaries are never committed; CI installs them fresh.

## Availability

The app renders only what the signed-in account's hosted service provides. If the operator has not enabled the catalog, durable runtime, or Secret Chats, the affected action shows a fixed error instead of pretending to work. Secret Chats support owner approval decisions on permission requests and validated forms whose submitted values go to the agent and are not recorded with the decision; push, remote control, and other open capabilities remain absent. Secret Chats show queued prompts and let the owner stop the active reply without clearing the queue. When the host sends activity events (for example, in a Secret Chat), the transcript shows read-only tool and worker status cards and omits raw tool payloads.

Transcript fenced code blocks can be previewed as artifacts. HTML and SVG previews are restricted static markup inside an opaque sandboxed iframe with no script, form, navigation, or network access; native HTML details expand and collapse as static markup. Fenced Markdown renders headings, lists, tables, and code in the same sandbox; links have no targets, images show only alt text, and embedded HTML is escaped. Mermaid and other languages remain escaped source; binary document formats are not supported. Previews are generated entirely in the browser from canonical transcript text; nothing is published or uploaded.

## Data and storage

No browser cache, local storage, session storage, or IndexedDB is used for catalog, transcript, or credential state; the session lives only in the host's Secure, HttpOnly cookie. Reloading re-checks the session with the server. Open tabs subscribe to the owner-scoped catalog invalidation stream and refresh project and chat lists through ordinary paginated reads whenever a content-free `catalog_changed` event arrives; the Refresh catalog button remains the manual fallback. There is no offline guarantee: streams reconnect with notice, but transcripts are not persisted in the browser. Nothing here publishes to a public deployment by itself; operators deploy the static build through the zero-domain Pages ingress documented in `deploy/README.md`.
