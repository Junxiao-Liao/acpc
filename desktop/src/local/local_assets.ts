import { readFile } from 'node:fs/promises'
import path from 'node:path'
import type { Session } from 'electron'
import { app, protocol } from 'electron'

const SCHEME = 'acpc-local'
export const ORIGIN = `${SCHEME}://app`

export const LOCAL_PAGE = `${ORIGIN}/desktop-local.html`

export const LAUNCHER_PAGE = `${ORIGIN}/desktop-launcher.html`

const PAGES = ['/desktop-local.html', '/desktop-launcher.html']

const ASSET_CONTENT_TYPES: Record<string, string> = {
  js: 'text/javascript; charset=utf-8',
  css: 'text/css; charset=utf-8',
  svg: 'image/svg+xml',
  woff2: 'font/woff2',
}

const assetDirectory = () =>
  path.join(
    app.isPackaged
      ? (process as NodeJS.Process & { resourcesPath: string }).resourcesPath
      : path.join(__dirname, '..', '..', '..', 'web'),
    'local-dist',
  )

export function registerLocalScheme(): void {
  protocol.registerSchemesAsPrivileged([
    {
      scheme: SCHEME,
      privileges: { standard: true, secure: true, supportFetchAPI: true, corsEnabled: true },
    },
  ])
}

function isValidLocalAssetRequest(request: Request, url: URL): boolean {
  return (
    request.method === 'GET' &&
    url.protocol === `${SCHEME}:` &&
    url.hostname === 'app' &&
    url.port === '' &&
    url.username === '' &&
    url.password === '' &&
    url.search === ''
  )
}

function resolveLocalAsset(pathname: string): { file: string; contentType: string } | null {
  if (PAGES.includes(pathname)) {
    return {
      file: path.join(assetDirectory(), pathname.slice(1)),
      contentType: 'text/html; charset=utf-8',
    }
  }
  const asset = /^\/assets\/([A-Za-z0-9_.-]+\.(js|css|svg|woff2))$/.exec(pathname)
  if (asset === null) return null
  return {
    file: path.join(assetDirectory(), 'assets', asset[1]),
    contentType: ASSET_CONTENT_TYPES[asset[2]],
  }
}

export function serveLocalAssets(localSession: Session): () => void {
  localSession.protocol.handle(SCHEME, async (request) => {
    const url = new URL(request.url)
    if (!isValidLocalAssetRequest(request, url)) return new Response(null, { status: 404 })
    const resolved = resolveLocalAsset(url.pathname)
    if (resolved === null) return new Response(null, { status: 404 })
    try {
      return new Response(new Uint8Array(await readFile(resolved.file)), {
        headers: { 'content-type': resolved.contentType, 'x-content-type-options': 'nosniff' },
      })
    } catch {
      return new Response(null, { status: 404 })
    }
  })
  return () => localSession.protocol.unhandle(SCHEME)
}
