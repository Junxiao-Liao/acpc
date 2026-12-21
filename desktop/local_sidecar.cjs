const http = require('node:http')
const path = require('node:path')
const { randomBytes } = require('node:crypto')
const { spawn } = require('node:child_process')
const { app } = require('electron')
const { STRINGS } = require('./strings.cjs')

const NAME = process.platform === 'win32' ? 'acpc-host.exe' : 'acpc-host'
const MAX_ERROR_BYTES = 4096

function binaryPath() {
  return app.isPackaged
    ? path.join(process.resourcesPath, NAME)
    : path.join(__dirname, '..', 'target', 'debug', NAME)
}

function readiness(child, signal, exited) {
  return new Promise((resolve, reject) => {
    let buffer = ''
    let settled = false
    const timeout = setTimeout(() => finish(reject, new Error(STRINGS.sidecar.startupTimedOut)), 15_000)
    const onAbort = () => finish(reject, new Error(STRINGS.sidecar.startupAborted))
    const onExit = () => finish(reject, new Error(STRINGS.sidecar.exitedBeforeReadiness))
    const onData = (chunk) => {
      if (settled) return
      buffer += chunk.toString('ascii')
      if (buffer.length > 128) {
        finish(reject, new Error(STRINGS.sidecar.unexpectedStartupOutput))
        return
      }
      const newline = buffer.indexOf('\n')
      if (newline === -1) return
      const line = buffer.slice(0, newline + 1)
      const match = /^Listening: http:\/\/127\.0\.0\.1:([1-9][0-9]{0,4})\r?\n$/.exec(line)
      if (!match) {
        finish(reject, new Error(STRINGS.sidecar.unexpectedStartupOutput))
        return
      }
      const port = Number(match[1])
      if (!Number.isInteger(port) || port < 1 || port > 65535) {
        finish(reject, new Error(STRINGS.sidecar.unexpectedStartupOutput))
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

const MAX_STDERR_TAIL_BYTES = 4096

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
  const child = spawn(binaryPath(), args, { windowsHide: true, stdio: ['pipe', 'pipe', 'pipe'] })
  let stderrTail = ''
  child.stderr.on('data', (chunk) => {
    stderrTail = (stderrTail + chunk.toString('utf8')).slice(-MAX_STDERR_TAIL_BYTES)
  })
  child.stderr.on('error', () => {})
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
    const tail = stderrTail.trim()
    if (tail !== '' && !String(error && error.message).includes(tail)) {
      error.message = String(error && error.message ? error.message : error) + STRINGS.sidecar.stderrTailSeparator + tail
    }
    throw error
  }
  if (signal?.aborted) {
    await close()
    throw new Error(STRINGS.sidecar.startupAborted)
  }

  const request = (method, pathname, body, timeoutMs = 20_000) => new Promise((resolve, reject) => {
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
      signal: AbortSignal.timeout(timeoutMs),
    }, (response) => {
      const status = response.statusCode ?? 503
      if (status === 204) {
        response.resume()
        resolve({ status, data: null })
        return
      }
      const chunks = []
      let bytes = 0
      response.on('data', (chunk) => {
        if (status < 200 || status >= 300) {
          if (bytes < MAX_ERROR_BYTES) {
            chunks.push(chunk.subarray(0, MAX_ERROR_BYTES - bytes))
            bytes += chunk.length
          }
          return
        }
        chunks.push(chunk)
      })
      response.on('error', reject)
      response.on('end', () => {
        const text = Buffer.concat(chunks).toString('utf8').trim()
        if (status < 200 || status >= 300) {
          resolve({ status, data: null, error: text || null })
          return
        }
        try {
          resolve({ status, data: text === '' ? null : JSON.parse(text) })
        } catch (error) {
          reject(error)
        }
      })
    })
    call.on('error', reject)
    call.end(payload)
  })

  const streamEvents = (sessionId, afterSeq, onEvent, onEnd) => {
    let closed = false
    let buffer = ''
    const call = http.request(
      `${origin}/api/sessions/${sessionId}/stream?after_seq=${afterSeq}`,
      {
        method: 'GET',
        headers: {
          Authorization: 'Bearer ' + token,
          Accept: 'text/event-stream',
        },
        agent: false,
      },
      (response) => {
        const status = response.statusCode ?? 503
        if (status < 200 || status >= 300) {
          response.resume()
          if (!closed) onEnd(status)
          return
        }
        response.setEncoding('utf8')
        response.on('data', (chunk) => {
          if (closed) return
          buffer += chunk
          let idx = buffer.indexOf('\n\n')
          while (idx !== -1) {
            const frame = buffer.slice(0, idx)
            buffer = buffer.slice(idx + 2)
            for (const line of frame.split('\n')) {
              if (line.startsWith('data:')) {
                const payload = line.slice(5).trim()
                if (payload !== '') {
                  try {
                    onEvent(JSON.parse(payload))
                  } catch {}
                }
              }
            }
            idx = buffer.indexOf('\n\n')
          }
        })
        response.on('end', () => {
          if (!closed) onEnd(200)
        })
        response.on('error', () => {
          if (!closed) onEnd(503)
        })
      },
    )
    call.on('error', () => {
      if (!closed) onEnd(503)
    })
    call.end()
    return () => {
      closed = true
      call.destroy()
    }
  }

  return { request, streamEvents, close }
}

module.exports = { launchSidecar }
