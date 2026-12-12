const http = require('node:http')
const path = require('node:path')
const { randomBytes } = require('node:crypto')
const { spawn } = require('node:child_process')
const { app } = require('electron')

const NAME = process.platform === 'win32' ? 'acpc-host.exe' : 'acpc-host'

function binaryPath() {
  return app.isPackaged
    ? path.join(process.resourcesPath, NAME)
    : path.join(__dirname, '..', 'target', 'debug', NAME)
}

function readiness(child, signal, exited) {
  return new Promise((resolve, reject) => {
    let buffer = ''
    let settled = false
    const timeout = setTimeout(() => finish(reject, new Error('host startup timed out')), 10_000)
    const onAbort = () => finish(reject, new Error('host startup aborted'))
    const onExit = () => finish(reject, new Error('host exited before readiness'))
    const onData = (chunk) => {
      if (settled) return
      buffer += chunk.toString('ascii')
      if (buffer.length > 128) {
        finish(reject, new Error('unexpected host startup output'))
        return
      }
      const newline = buffer.indexOf('\n')
      if (newline === -1) return
      const line = buffer.slice(0, newline + 1)
      const match = /^Listening: http:\/\/127\.0\.0\.1:([1-9][0-9]{0,4})\r?\n$/.exec(line)
      if (!match) {
        finish(reject, new Error('unexpected host startup output'))
        return
      }
      const port = Number(match[1])
      if (!Number.isInteger(port) || port < 1 || port > 65535) {
        finish(reject, new Error('unexpected host startup output'))
        return
      }
      finish(resolve, 'http://127.0.0.1:' + String(port))
    }
    const cleanup = () => {
      clearTimeout(timeout)
      child.stdout.off('data', onData)
      child.stdout.resume()
      signal?.removeEventListener('abort', onAbort)
    }
    const finish = (settle, value) => {
      if (settled) return
      settled = true
      cleanup()
      settle(value)
    }
    child.stdout.on('data', onData)
    signal?.addEventListener('abort', onAbort, { once: true })
    void exited.then(onExit)
  })
}

async function launchSidecar(paths, signal) {
  const token = randomBytes(32).toString('hex')
  const args = [
    '--workspace-root', paths.workspace,
    '--port', '0',
    '--shutdown-on-stdin-eof',
  ]
  if (paths.data) {
    args.push('--data-dir', paths.data)
  }
  const child = spawn(binaryPath(), args, { windowsHide: true, stdio: ['pipe', 'pipe', 'ignore'] })
  const exited = new Promise((resolve) => {
    child.once('error', resolve)
    child.once('close', resolve)
  })
  child.stdin.on('error', () => {})

  let closing = null
  const close = () => {
    if (closing !== null) return closing
    closing = (async () => {
      child.stdin.end()
      const fallback = setTimeout(() => child.kill(), 90_000)
      try {
        await exited
      } finally {
        clearTimeout(fallback)
      }
    })()
    return closing
  }

  let origin
  try {
    const ready = readiness(child, signal, exited)
    child.stdin.write(token + '\n')
    origin = await ready
  } catch (error) {
    await close()
    throw error
  }
  if (signal?.aborted) {
    await close()
    throw new Error('host startup aborted')
  }

  const request = (method, pathname, body) => new Promise((resolve, reject) => {
    const headers = { Authorization: 'Bearer ' + token }
    const payload = body === undefined ? undefined : JSON.stringify(body)
    if (payload !== undefined) {
      headers['Content-Type'] = 'application/json'
      headers['Content-Length'] = Buffer.byteLength(payload)
    }
    const call = http.request(origin + pathname, {
      method,
      headers,
      agent: false,
      signal: AbortSignal.timeout(10_000),
    }, (response) => {
      const status = response.statusCode ?? 503
      if (status < 200 || status >= 300 || status === 204) {
        response.resume()
        resolve({ status, data: null })
        return
      }
      const chunks = []
      response.on('data', (chunk) => chunks.push(chunk))
      response.on('error', reject)
      response.on('end', () => {
        try {
          resolve({ status, data: JSON.parse(Buffer.concat(chunks).toString('utf8')) })
        } catch (error) {
          reject(error)
        }
      })
    })
    call.on('error', reject)
    call.end(payload)
  })

  return { request, close }
}

module.exports = { launchSidecar }
