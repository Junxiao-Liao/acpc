import { createReadStream, existsSync, statSync } from 'node:fs'
import http, { type IncomingMessage, type Server, type ServerResponse } from 'node:http'
import https from 'node:https'
import path from 'node:path'

import { createCertificate } from './certificate'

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

export const NAME = 'reader'
export const OTHER_NAME = 'second'
export const PASSWORD = 'fixture password'
const ACCOUNTS = {
  [NAME]: {
    cookie: 'desktop-fixture-reader',
    project: {
      id: '6cf13a75-b566-4af7-9e79-4ab6147fc6ca',
      title: 'Desktop fixture project',
      instructions: '',
      created_at_ms: 1,
    },
  },
  [OTHER_NAME]: {
    cookie: 'desktop-fixture-second',
    project: {
      id: '7cf13a75-b566-4af7-9e79-4ab6147fc6cb',
      title: 'Second fixture project',
      instructions: '',
      created_at_ms: 2,
    },
  },
}

type AccountName = keyof typeof ACCOUNTS

function isAccountName(value: unknown): value is AccountName {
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
}

type FixtureResponseHelpers = {
  fail: (status: number, text: string) => void
  json: (status: number, value: unknown, headers?: Record<string, string>) => void
}

type FixtureRequestContext = {
  dist: string
  blockedUrl: () => string
  counters: FixtureCounters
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

function authenticateCookie(cookieHeader: string | undefined): AccountName | undefined {
  const cookies = cookieHeader ?? ''
  return (Object.keys(ACCOUNTS) as AccountName[]).find((candidate) =>
    cookies.includes(`__Host-acpc=${ACCOUNTS[candidate].cookie}`),
  )
}

async function handleAuthRoute(
  request: IncomingMessage,
  url: URL,
  helpers: FixtureResponseHelpers,
): Promise<boolean> {
  if (request.method !== 'POST') return false
  if (url.pathname === '/api/auth/sign-in') {
    const { name, password } = JSON.parse(await readBody(request)) as Record<string, unknown>
    if (!isAccountName(name) || password !== PASSWORD) {
      helpers.fail(401, 'unexpected fixture account')
      return true
    }
    helpers.json(
      200,
      { name },
      {
        'set-cookie': `__Host-acpc=${ACCOUNTS[name].cookie}; Path=/; Secure; HttpOnly; SameSite=Lax; Max-Age=3600`,
      },
    )
    return true
  }
  return false
}

function handleAuthenticatedApiRoute(
  request: IncomingMessage,
  response: ServerResponse,
  url: URL,
  name: AccountName,
  helpers: FixtureResponseHelpers,
  counters: FixtureCounters,
): void {
  if (url.pathname === '/api/auth/session' && request.method === 'GET') {
    helpers.json(200, { name })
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
  if (url.pathname === '/api/cloud/projects' && request.method === 'GET') {
    helpers.json(200, url.searchParams.has('before') ? [] : [ACCOUNTS[name].project])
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
    if (await handleAuthRoute(request, url, helpers)) return
    const name = authenticateCookie(request.headers.cookie)
    if (name === undefined) {
      helpers.fail(401, 'unauthorized')
      return
    }
    handleAuthenticatedApiRoute(request, response, url, name, helpers, context.counters)
    return
  }
  if (request.method !== 'GET') {
    helpers.fail(405, 'unexpected fixture method')
    return
  }
  serveStaticAsset(response, context.dist, url.pathname, helpers)
}

function listen(server: Server): Promise<number> {
  return new Promise((resolve, reject) => {
    server.once('error', reject)
    server.listen(0, '127.0.0.1', () => {
      const address = server.address()
      if (address === null || typeof address === 'string')
        reject(new Error('fixture server did not bind a port'))
      else resolve(address.port)
    })
  })
}

export async function openFixture() {
  const { key, cert, fingerprint, remove } = createCertificate()
  const dist = path.join(__dirname, '..', '..', 'web', 'dist')
  const counters = {
    redirectRequests: 0,
    blockedConnections: 0,
    logoutStarted: false,
  }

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
  }
  const answer = (request: IncomingMessage, response: ServerResponse) => {
    void handleFixtureRequest(request, response, context).catch((error: unknown) => {
      response.writeHead(500, { 'content-type': 'text/plain' })
      response.end(String(error))
    })
  }
  const server = https.createServer({ key, cert }, answer)
  const plain = http.createServer(answer)
  const servers = [server, plain, blocked]
  const [port, plainPort, blockedPort] = await Promise.all(servers.map(listen))
  const blockedUrl = `https://127.0.0.1:${blockedPort}`
  return {
    origin: `https://127.0.0.1:${port}`,
    plainOrigin: `http://localhost:${plainPort}`,
    blockedUrl,
    fingerprint,
    counters,
    close: async () => {
      for (const each of servers) each.closeAllConnections()
      await Promise.all(servers.map((each) => new Promise((resolve) => each.close(resolve))))
      remove()
    },
  }
}
