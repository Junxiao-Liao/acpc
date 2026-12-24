import { readFile } from 'node:fs/promises'
import path from 'node:path'

import { app, protocol } from 'electron'
import type { Session } from 'electron'

const SCHEME = 'acpc-local'
const ORIGIN = `${SCHEME}://app`

export const PAGE = `${ORIGIN}/desktop-local.html`

const assetDirectory = () => path.join(
  app.isPackaged ? (process as NodeJS.Process & { resourcesPath: string }).resourcesPath : path.join(__dirname, '..', '..', 'web'),
  'local-dist',
)

export function registerLocalScheme(): void {
  protocol.registerSchemesAsPrivileged([
    { scheme: SCHEME, privileges: { standard: true, secure: true, supportFetchAPI: true, corsEnabled: true } },
  ])
}

export function serveLocalAssets(localSession: Session): () => void {
  localSession.protocol.handle(SCHEME, async (request) => {
    const url = new URL(request.url)
    if (request.method !== 'GET' || url.protocol !== `${SCHEME}:` || url.hostname !== 'app' || url.port !== '' || url.username !== '' || url.password !== '' || url.search !== '') {
      return new Response(null, { status: 404 })
    }
    const page = url.pathname === '/desktop-local.html'
    const asset = /^\/assets\/([A-Za-z0-9_.-]+\.(js|css))$/.exec(url.pathname)
    if (!page && asset === null) return new Response(null, { status: 404 })
    const file = page
      ? path.join(assetDirectory(), 'desktop-local.html')
      : path.join(assetDirectory(), 'assets', asset?.[1] ?? '')
    const type = page
      ? 'text/html; charset=utf-8'
      : asset?.[2] === 'js'
        ? 'text/javascript; charset=utf-8'
        : 'text/css; charset=utf-8'
    try {
      return new Response(new Uint8Array(await readFile(file)), {
        headers: { 'content-type': type, 'x-content-type-options': 'nosniff' },
      })
    } catch {
      return new Response(null, { status: 404 })
    }
  })
  return () => localSession.protocol.unhandle(SCHEME)
}
