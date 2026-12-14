const { execFileSync } = require('node:child_process')
const { mkdtempSync, readFileSync, rmSync, existsSync, statSync, createReadStream } = require('node:fs')
const https = require('node:https')
const { tmpdir } = require('node:os')
const path = require('node:path')
const { X509Certificate } = require('node:crypto')

const MIME = {
  '.html': 'text/html; charset=utf-8',
  '.js': 'text/javascript; charset=utf-8',
  '.css': 'text/css; charset=utf-8',
  '.svg': 'image/svg+xml',
  '.png': 'image/png',
  '.webmanifest': 'application/manifest+json',
  '.json': 'application/json',
}

const EMAIL = 'reader@example.test'
const ALT_EMAIL = 'second@example.test'
const CODE = '123456'
const ACCOUNTS = {
  [EMAIL]: {
    cookie: 'desktop-fixture-reader',
    project: { id: '6cf13a75-b566-4af7-9e79-4ab6147fc6ca', title: 'Desktop fixture project', instructions: '', created_at_ms: 1 },
  },
  [ALT_EMAIL]: {
    cookie: 'desktop-fixture-second',
    project: { id: '7cf13a75-b566-4af7-9e79-4ab6147fc6cb', title: 'Second fixture project', instructions: '', created_at_ms: 2 },
  },
}

function readBody(request) {
  return new Promise((resolve, reject) => {
    const chunks = []
    request.on('data', (chunk) => chunks.push(chunk))
    request.on('end', () => resolve(Buffer.concat(chunks).toString('utf8')))
    request.on('error', reject)
  })
}

async function openFixture() {
  const directory = mkdtempSync(path.join(tmpdir(), 'acpc-desktop-'))
  const keyPath = path.join(directory, 'key.pem')
  const certPath = path.join(directory, 'cert.pem')
  execFileSync('openssl', ['req', '-x509', '-newkey', 'rsa:2048', '-nodes', '-keyout', keyPath, '-out', certPath, '-subj', '/CN=127.0.0.1', '-addext', 'subjectAltName=IP:127.0.0.1', '-days', '1'], { stdio: 'pipe' })
  const key = readFileSync(keyPath)
  const cert = readFileSync(certPath)
  const fingerprint = new X509Certificate(cert).fingerprint256
  const dist = path.join(__dirname, '..', '..', 'web', 'dist')
  const counters = { redirectRequests: 0, blockedConnections: 0, logoutStarted: false, cacheTransients: 0 }
  const pendingOtps = new Set()

  const blocked = https.createServer({ key, cert }, (_request, response) => {
    response.writeHead(200, { 'cache-control': 'no-store', 'content-type': 'text/plain' })
    response.end('blocked fixture target')
  })
  blocked.on('connection', () => {
    counters.blockedConnections += 1
  })

  const server = https.createServer({ key, cert }, (request, response) => {
    void (async () => {
      const url = new URL(request.url, 'https://127.0.0.1')
      const fail = (status, text) => {
        response.writeHead(status, { 'cache-control': 'no-store', 'content-type': 'text/plain' })
        response.end(text)
      }
      const json = (status, value, headers = {}) => {
        response.writeHead(status, { 'cache-control': 'no-store', 'content-type': 'application/json', ...headers })
        response.end(JSON.stringify(value))
      }
      if (url.pathname === '/cross-origin-redirect') {
        counters.redirectRequests += 1
        response.writeHead(302, { location: blockedUrl + '/not-allowed', 'cache-control': 'no-store' })
        response.end()
        return
      }
      if (url.pathname.startsWith('/api/')) {
        const cookies = request.headers.cookie ?? ''
        const email = Object.keys(ACCOUNTS).find((candidate) => cookies.includes(`__Host-acpc=${ACCOUNTS[candidate].cookie}`))
        const authed = email !== undefined
        if (url.pathname === '/api/auth/otp/request' && request.method === 'POST') {
          const body = JSON.parse(await readBody(request))
          if (ACCOUNTS[body.email] === undefined) return fail(400, 'unexpected fixture email')
          pendingOtps.add(body.email)
          return json(202, { status: 'accepted' })
        }
        if (url.pathname === '/api/auth/otp/verify' && request.method === 'POST') {
          const body = JSON.parse(await readBody(request))
          if (!pendingOtps.has(body.email) || ACCOUNTS[body.email] === undefined || body.code !== CODE) return fail(400, 'unexpected fixture verify')
          pendingOtps.delete(body.email)
          return json(200, { email: body.email }, { 'set-cookie': `__Host-acpc=${ACCOUNTS[body.email].cookie}; Path=/; Secure; HttpOnly; SameSite=Lax` })
        }
        if (!authed) return fail(401, 'unauthorized')
        if (url.pathname === '/api/auth/session' && request.method === 'GET') return json(200, { email })
        if (url.pathname === '/api/auth/logout' && request.method === 'POST') {
          counters.logoutStarted = true
          setTimeout(() => {
            response.writeHead(204, { 'cache-control': 'no-store', 'set-cookie': '__Host-acpc=; Path=/; Secure; HttpOnly; SameSite=Lax; Max-Age=0' })
            response.end()
          }, 700)
          return
        }
        if ((url.pathname === '/api/cloud/projects' || url.pathname === '/api/cloud/chats') && request.method === 'GET' && url.searchParams.has('desktop_cache') && counters.cacheTransients === 0) {
          counters.cacheTransients += 1
          return fail(503, 'transient fixture cache failure')
        }
        if (url.pathname === '/api/cloud/projects' && request.method === 'GET') return json(200, url.searchParams.has('before') ? [] : [ACCOUNTS[email].project])
        if (url.pathname === '/api/cloud/chats' && request.method === 'GET') return json(200, [])
        if (url.pathname === '/api/cloud/catalog/changes' && request.method === 'GET') {
          response.writeHead(204, { 'cache-control': 'no-store' })
          response.end()
          return
        }
        return fail(404, 'unexpected fixture route ' + url.pathname)
      }
      if (request.method !== 'GET') return fail(405, 'unexpected fixture method')
      const relative = url.pathname === '/' ? 'index.html' : decodeURIComponent(url.pathname).replace(/^\/+/, '')
      const file = path.resolve(dist, relative)
      if (!file.startsWith(path.resolve(dist) + path.sep) || !existsSync(file) || !statSync(file).isFile()) {
        return fail(404, 'unknown fixture asset ' + url.pathname)
      }
      response.writeHead(200, { 'cache-control': 'no-store', 'content-type': MIME[path.extname(file)] ?? 'application/octet-stream' })
      createReadStream(file).pipe(response)
    })().catch((error) => {
      response.writeHead(500, { 'content-type': 'text/plain' })
      response.end(String(error))
    })
  })

  await new Promise((resolve, reject) => {
    blocked.once('error', reject)
    blocked.listen(0, '127.0.0.1', resolve)
  })
  await new Promise((resolve, reject) => {
    server.once('error', reject)
    server.listen(0, '127.0.0.1', resolve)
  })
  const origin = `https://127.0.0.1:${server.address().port}`
  const blockedUrl = `https://127.0.0.1:${blocked.address().port}`
  return {
    origin,
    blockedUrl,
    fingerprint,
    counters,
    close: async () => {
      server.closeAllConnections()
      blocked.closeAllConnections()
      await new Promise((resolve) => server.close(resolve))
      await new Promise((resolve) => blocked.close(resolve))
      rmSync(directory, { recursive: true, force: true })
    },
  }
}

module.exports = { openFixture, EMAIL, ALT_EMAIL, CODE }
