import { execFileSync } from 'node:child_process'
import { X509Certificate } from 'node:crypto'
import { createReadStream, existsSync, mkdtempSync, readFileSync, rmSync, statSync } from 'node:fs'
import type { IncomingMessage, ServerResponse } from 'node:http'
import https from 'node:https'
import { tmpdir } from 'node:os'
import path from 'node:path'

const MIME: Record<string, string> = {
  '.woff2': 'font/woff2',
  '.html': 'text/html; charset=utf-8',
  '.js': 'text/javascript; charset=utf-8',
  '.css': 'text/css; charset=utf-8',
  '.svg': 'image/svg+xml',
  '.png': 'image/png',
  '.webmanifest': 'application/manifest+json',
  '.json': 'application/json',
}

export const EMAIL = 'reader@example.test'
export const ALT_EMAIL = 'second@example.test'
export const CODE = '123456'
const ACCOUNTS = {
  [EMAIL]: {
    cookie: 'desktop-fixture-reader',
    project: {
      id: '6cf13a75-b566-4af7-9e79-4ab6147fc6ca',
      title: 'Desktop fixture project',
      instructions: '',
      created_at_ms: 1,
    },
  },
  [ALT_EMAIL]: {
    cookie: 'desktop-fixture-second',
    project: {
      id: '7cf13a75-b566-4af7-9e79-4ab6147fc6cb',
      title: 'Second fixture project',
      instructions: '',
      created_at_ms: 2,
    },
  },
}

type AccountEmail = keyof typeof ACCOUNTS

function isAccountEmail(value: unknown): value is AccountEmail {
  return typeof value === 'string' && value in ACCOUNTS
}

function readBody(request: IncomingMessage): Promise<string> {
  return new Promise((resolve, reject) => {
    const chunks: Buffer[] = []
    request.on('data', (chunk: Buffer) => chunks.push(chunk))
    request.on('end', () => resolve(Buffer.concat(chunks).toString('utf8')))
    request.on('error', reject)
  })
}

type FixtureCounters = {
  redirectRequests: number
  blockedConnections: number
  logoutStarted: boolean
  cacheTransients: number
}

type FixtureResponseHelpers = {
  fail: (status: number, text: string) => void
  json: (status: number, value: unknown, headers?: Record<string, string>) => void
}

type FixtureRequestContext = {
  dist: string
  blockedUrl: () => string
  counters: FixtureCounters
  pendingOtps: Set<AccountEmail>
}

function createResponseHelpers(response: ServerResponse): FixtureResponseHelpers {
  return {
    fail: (status, text) => {
      response.writeHead(status, { 'cache-control': 'no-store', 'content-type': 'text/plain' })
      response.end(text)
    },
    json: (status, value, headers = {}) => {
      response.writeHead(status, {
        'cache-control': 'no-store',
        'content-type': 'application/json',
        ...headers,
      })
      response.end(JSON.stringify(value))
    },
  }
}

function authenticateCookie(cookieHeader: string | undefined): AccountEmail | undefined {
  const cookies = cookieHeader ?? ''
  return (Object.keys(ACCOUNTS) as AccountEmail[]).find((candidate) =>
    cookies.includes(`__Host-acpc=${ACCOUNTS[candidate].cookie}`),
  )
}

async function handleAuthRoute(
  request: IncomingMessage,
  url: URL,
  helpers: FixtureResponseHelpers,
  pendingOtps: Set<AccountEmail>,
): Promise<boolean> {
  if (request.method !== 'POST') return false
  if (url.pathname === '/api/auth/otp/request') {
    const body = JSON.parse(await readBody(request)) as { email?: unknown }
    if (!isAccountEmail(body.email)) {
      helpers.fail(400, 'unexpected fixture email')
      return true
    }
    pendingOtps.add(body.email)
    helpers.json(202, { status: 'accepted' })
    return true
  }
  if (url.pathname === '/api/auth/otp/verify') {
    const body = JSON.parse(await readBody(request)) as { email?: unknown; code?: unknown }
    if (!isAccountEmail(body.email) || !pendingOtps.has(body.email) || body.code !== CODE) {
      helpers.fail(400, 'unexpected fixture verify')
      return true
    }
    pendingOtps.delete(body.email)
    helpers.json(
      200,
      { email: body.email },
      {
        'set-cookie': `__Host-acpc=${ACCOUNTS[body.email].cookie}; Path=/; Secure; HttpOnly; SameSite=Lax`,
      },
    )
    return true
  }
  return false
}

function shouldInjectCacheTransient(
  url: URL,
  method: string | undefined,
  counters: FixtureCounters,
): boolean {
  const isCatalogPath =
    url.pathname === '/api/cloud/projects' || url.pathname === '/api/cloud/chats'
  return (
    isCatalogPath &&
    method === 'GET' &&
    url.searchParams.has('desktop_cache') &&
    counters.cacheTransients === 0
  )
}

function handleAuthenticatedApiRoute(
  request: IncomingMessage,
  response: ServerResponse,
  url: URL,
  email: AccountEmail,
  helpers: FixtureResponseHelpers,
  counters: FixtureCounters,
): void {
  if (url.pathname === '/api/auth/session' && request.method === 'GET') {
    helpers.json(200, { email })
    return
  }
  if (url.pathname === '/api/auth/logout' && request.method === 'POST') {
    counters.logoutStarted = true
    setTimeout(() => {
      response.writeHead(204, {
        'cache-control': 'no-store',
        'set-cookie': '__Host-acpc=; Path=/; Secure; HttpOnly; SameSite=Lax; Max-Age=0',
      })
      response.end()
    }, 700)
    return
  }
  if (shouldInjectCacheTransient(url, request.method, counters)) {
    counters.cacheTransients += 1
    helpers.fail(503, 'transient fixture cache failure')
    return
  }
  if (url.pathname === '/api/cloud/projects' && request.method === 'GET') {
    helpers.json(200, url.searchParams.has('before') ? [] : [ACCOUNTS[email].project])
    return
  }
  if (url.pathname === '/api/cloud/chats' && request.method === 'GET') {
    helpers.json(200, [])
    return
  }
  if (url.pathname === '/api/cloud/catalog/changes' && request.method === 'GET') {
    response.writeHead(204, { 'cache-control': 'no-store' })
    response.end()
    return
  }
  helpers.fail(404, `unexpected fixture route ${url.pathname}`)
}

function serveStaticAsset(
  response: ServerResponse,
  dist: string,
  pathname: string,
  helpers: FixtureResponseHelpers,
): void {
  const relative =
    pathname === '/' ? 'index.html' : decodeURIComponent(pathname).replace(/^\/+/, '')
  const file = path.resolve(dist, relative)
  if (
    !file.startsWith(path.resolve(dist) + path.sep) ||
    !existsSync(file) ||
    !statSync(file).isFile()
  ) {
    helpers.fail(404, `unknown fixture asset ${pathname}`)
    return
  }
  response.writeHead(200, {
    'cache-control': 'no-store',
    'content-type': MIME[path.extname(file)] ?? 'application/octet-stream',
  })
  createReadStream(file).pipe(response)
}

async function handleFixtureRequest(
  request: IncomingMessage,
  response: ServerResponse,
  context: FixtureRequestContext,
): Promise<void> {
  const url = new URL(request.url ?? '/', 'https://127.0.0.1')
  const helpers = createResponseHelpers(response)
  if (url.pathname === '/cross-origin-redirect') {
    context.counters.redirectRequests += 1
    response.writeHead(302, {
      location: `${context.blockedUrl()}/not-allowed`,
      'cache-control': 'no-store',
    })
    response.end()
    return
  }
  if (url.pathname.startsWith('/api/')) {
    if (await handleAuthRoute(request, url, helpers, context.pendingOtps)) return
    const email = authenticateCookie(request.headers.cookie)
    if (email === undefined) {
      helpers.fail(401, 'unauthorized')
      return
    }
    handleAuthenticatedApiRoute(request, response, url, email, helpers, context.counters)
    return
  }
  if (request.method !== 'GET') {
    helpers.fail(405, 'unexpected fixture method')
    return
  }
  serveStaticAsset(response, context.dist, url.pathname, helpers)
}

export async function openFixture() {
  const directory = mkdtempSync(path.join(tmpdir(), 'acpc-desktop-'))
  const keyPath = path.join(directory, 'key.pem')
  const certPath = path.join(directory, 'cert.pem')
  execFileSync(
    'openssl',
    [
      'req',
      '-x509',
      '-newkey',
      'rsa:2048',
      '-nodes',
      '-keyout',
      keyPath,
      '-out',
      certPath,
      '-subj',
      '/CN=127.0.0.1',
      '-addext',
      'subjectAltName=IP:127.0.0.1',
      '-days',
      '1',
    ],
    { stdio: 'pipe' },
  )
  const key = readFileSync(keyPath)
  const cert = readFileSync(certPath)
  const fingerprint = new X509Certificate(cert).fingerprint256
  const dist = path.join(__dirname, '..', '..', 'web', 'dist')
  const counters = {
    redirectRequests: 0,
    blockedConnections: 0,
    logoutStarted: false,
    cacheTransients: 0,
  }
  const pendingOtps = new Set<AccountEmail>()

  const blocked = https.createServer({ key, cert }, (_request, response) => {
    response.writeHead(200, { 'cache-control': 'no-store', 'content-type': 'text/plain' })
    response.end('blocked fixture target')
  })
  blocked.on('connection', () => {
    counters.blockedConnections += 1
  })

  const context: FixtureRequestContext = {
    dist,
    blockedUrl: () => blockedUrl,
    counters,
    pendingOtps,
  }
  const server = https.createServer({ key, cert }, (request, response) => {
    void handleFixtureRequest(request, response, context).catch((error: unknown) => {
      response.writeHead(500, { 'content-type': 'text/plain' })
      response.end(String(error))
    })
  })

  await new Promise<void>((resolve, reject) => {
    blocked.once('error', reject)
    blocked.listen(0, '127.0.0.1', () => resolve())
  })
  await new Promise<void>((resolve, reject) => {
    server.once('error', reject)
    server.listen(0, '127.0.0.1', () => resolve())
  })
  const serverAddress = server.address()
  const blockedAddress = blocked.address()
  if (
    serverAddress === null ||
    typeof serverAddress === 'string' ||
    blockedAddress === null ||
    typeof blockedAddress === 'string'
  ) {
    throw new Error('fixture server did not bind a port')
  }
  const origin = `https://127.0.0.1:${serverAddress.port}`
  const blockedUrl = `https://127.0.0.1:${blockedAddress.port}`
  return {
    origin,
    blockedUrl,
    fingerprint,
    counters,
    close: async () => {
      server.closeAllConnections()
      blocked.closeAllConnections()
      await new Promise<void>((resolve) => server.close(() => resolve()))
      await new Promise<void>((resolve) => blocked.close(() => resolve()))
      rmSync(directory, { recursive: true, force: true })
    },
  }
}
