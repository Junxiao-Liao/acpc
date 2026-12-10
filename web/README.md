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

The app renders only what the signed-in account's hosted service provides. If the operator has not enabled the catalog, durable runtime, Secret Chats, hosted works, or VAPID push, the affected action stays hidden or shows a fixed error instead of pretending to work. Cloud Projects support instructions, default harness/model settings, and reference notes; Cloud Chats support durable turns (with tool/usage activity), mid-session harness switching, and `/research` depth runs with retained evidence. Live Remote-Control and Server-Hosted Agentic Works appear in a dedicated sidebar section with live streaming, prompting, approvals, turn cancellation, harness switching, search-on-input model selection, and usage rollups. Secret Chats remain memory-only with owner approval decisions, validated ACP v2 forms, and active-turn cancellation. Optional VAPID Web Push registers a push-only service worker (`/sw.js`) for approval alerts while keeping Cache Storage empty.

Transcript fenced code blocks can be previewed as artifacts. HTML, SVG, Markdown, Mermaid diagrams (rendered to pure SVG), CSV tables, and collapsible JSON trees all render as sanitized static markup inside an opaque `sandbox=""` iframe with `default-src 'none'` CSP and zero script, form, navigation, or network access; other code languages render as escaped source. Previews are generated entirely in the browser from canonical transcript text; nothing is published or uploaded.

## Data and storage

No browser cache, local storage, session storage, or IndexedDB is used for catalog, transcript, or credential state; the session lives only in the host's Secure, HttpOnly cookie. Reloading re-checks the session with the server. Open tabs subscribe to the owner-scoped catalog invalidation stream and refresh project and chat lists through ordinary paginated reads whenever a content-free `catalog_changed` event arrives; the Refresh catalog button remains the manual fallback. There is no offline guarantee: streams reconnect with notice, but transcripts are not persisted in the browser. Nothing here publishes to a public deployment by itself; operators deploy the static build through the zero-domain Pages ingress documented in `deploy/README.md`.
