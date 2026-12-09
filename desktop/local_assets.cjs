const { readFile } = require('node:fs/promises')
const path = require('node:path')
const { app, protocol } = require('electron')

const SCHEME = 'acpc-local'
const ORIGIN = SCHEME + '://app'
const PAGE = ORIGIN + '/desktop-local.html'

const assetDirectory = () => path.join(
  app.isPackaged ? process.resourcesPath : path.join(__dirname, '..', 'web'),
  'local-dist',
)

function registerLocalScheme() {
  protocol.registerSchemesAsPrivileged([
    { scheme: SCHEME, privileges: { standard: true, secure: true, supportFetchAPI: true, corsEnabled: true } },
  ])
}

function serveLocalAssets(localSession) {
  localSession.protocol.handle(SCHEME, async (request) => {
    const url = new URL(request.url)
    if (request.method !== 'GET' || url.protocol !== SCHEME + ':' || url.hostname !== 'app' || url.port || url.username || url.password || url.search) {
      return new Response(null, { status: 404 })
    }
    const page = url.pathname === '/desktop-local.html'
    const asset = /^\/assets\/([A-Za-z0-9_.-]+\.(js|css))$/.exec(url.pathname)
    if (!page && !asset) return new Response(null, { status: 404 })
    const file = page
      ? path.join(assetDirectory(), 'desktop-local.html')
      : path.join(assetDirectory(), 'assets', asset[1])
    const type = page
      ? 'text/html; charset=utf-8'
      : asset[2] === 'js'
        ? 'text/javascript; charset=utf-8'
        : 'text/css; charset=utf-8'
    try {
      return new Response(await readFile(file), {
        headers: { 'content-type': type, 'x-content-type-options': 'nosniff' },
      })
    } catch {
      return new Response(null, { status: 404 })
    }
  })
  return () => localSession.protocol.unhandle(SCHEME)
}

module.exports = { PAGE, registerLocalScheme, serveLocalAssets }
