import type { ChildProcessWithoutNullStreams } from 'node:child_process'
import { spawn } from 'node:child_process'
import { randomBytes } from 'node:crypto'
import http from 'node:http'
import { setTimeout as delay } from 'node:timers/promises'

import { app } from 'electron'

import { resolveHostBinaryPath } from '../host_binary_resolver'
import { STRINGS } from '../strings'

const MAX_ERROR_BYTES = 4096
const MAX_STDERR_TAIL_BYTES = 4096
const EXIT_NOTICE_MS = 1_000

export type SidecarReply = {
  status: number
  data: unknown
  error?: string | null
}

export type Sidecar = {
  request: (method: string, pathname: string, body?: unknown) => Promise<SidecarReply>
  streamEvents: (
    sessionId: string,
    afterSeq: number,
    onEvent: (event: unknown) => void,
    onEnd: (status: number) => void,
    forBridge?: boolean,
  ) => () => void
  close: () => Promise<void>
}

export type SidecarPaths = {
  workspace: string
  data: string | null
}

const ERROR_START = 'Error: '

function reasonIn(output: string): string {
  const lines = output.split('\n').flatMap((line) => line.trim() || [])
  const start = lines.map((line) => line.startsWith(ERROR_START)).lastIndexOf(true)
  return start === -1
    ? (lines.at(-1) ?? '')
    : lines.slice(start).join(' ').slice(ERROR_START.length)
}

function parseReadinessLine(line: string): string | null {
  const match = /^Listening: http:\/\/127\.0\.0\.1:([1-9][0-9]{0,4})\r?\n$/.exec(line)
  if (match === null) return null
  const port = Number(match[1])
  if (!Number.isInteger(port) || port < 1 || port > 65535) return null
  return `http://127.0.0.1:${port}`
}

function settleHttpResponse(
  status: number,
  chunks: Buffer[],
  resolve: (reply: SidecarReply) => void,
  reject: (error: unknown) => void,
): void {
  const text = Buffer.concat(chunks).toString('utf8').trim()
  if (status < 200 || status >= 300) {
    resolve({ status, data: null, error: text === '' ? null : text })
    return
  }
  try {
    resolve({ status, data: text === '' ? null : JSON.parse(text) })
  } catch (error) {
    reject(error)
  }
}

function emitSseFrame(frame: string, onEvent: (event: unknown) => void): void {
  for (const line of frame.split('\n')) {
    if (!line.startsWith('data:')) continue
    const payload = line.slice(5).trim()
    if (payload === '') continue
    try {
      onEvent(JSON.parse(payload))
    } catch {}
  }
}

function consumeSseFrames(buffer: string, onEvent: (event: unknown) => void): string {
  let remaining = buffer
  let index = remaining.indexOf('\n\n')
  while (index !== -1) {
    emitSseFrame(remaining.slice(0, index), onEvent)
    remaining = remaining.slice(index + 2)
    index = remaining.indexOf('\n\n')
  }
  return remaining
}

function readiness(
  child: ChildProcessWithoutNullStreams,
  signal: AbortSignal,
  exited: Promise<string>,
): Promise<string> {
  return new Promise((resolve, reject) => {
    let buffer = ''
    let settled = false
    const onAbort = () => finish(new Error(STRINGS.sidecar.startupAborted))
    const cleanup = () => {
      child.stdout.off('data', onData)
      child.stdout.resume()
      signal.removeEventListener('abort', onAbort)
    }
    const finish = (error: Error | null, value?: string) => {
      if (settled) return
      settled = true
      cleanup()
      if (error !== null) reject(error)
      else resolve(value ?? '')
    }
    const onData = (chunk: Buffer) => {
      if (settled) return
      buffer += chunk.toString('ascii')
      if (buffer.length > 128) {
        finish(new Error(STRINGS.sidecar.unexpectedStartupOutput))
        return
      }
      const newline = buffer.indexOf('\n')
      if (newline === -1) return
      const origin = parseReadinessLine(buffer.slice(0, newline + 1))
      if (origin === null) finish(new Error(STRINGS.sidecar.unexpectedStartupOutput))
      else finish(null, origin)
    }
    child.stdout.on('data', onData)
    signal.addEventListener('abort', onAbort, { once: true })
    void exited.then((reason) => finish(new Error(reason)))
  })
}

export async function launchSidecar(paths: SidecarPaths, signal: AbortSignal): Promise<Sidecar> {
  signal.throwIfAborted()
  const token = randomBytes(32).toString('hex')
  const args = ['--workspace-root', paths.workspace, '--port', '0', '--shutdown-on-stdin-eof']
  if (paths.data !== null) {
    args.push('--data-dir', paths.data)
  }
  const child = spawn(resolveHostBinaryPath('debug', app.isPackaged), args, { windowsHide: true })
  let stderrTail = ''
  child.stderr.on('data', (chunk: Buffer) => {
    stderrTail = (stderrTail + chunk.toString('utf8')).slice(-MAX_STDERR_TAIL_BYTES)
  })
  child.stderr.on('error', () => {})
  const exited = new Promise<string>((resolve) => {
    child.once('error', ({ message }) => resolve(message))
    child.once('close', () => resolve(reasonIn(stderrTail)))
  })
  child.stdin.on('error', () => {})

  const closed = new AbortController()
  let closing: Promise<void> | null = null
  const close = (): Promise<void> => {
    if (closing !== null) return closing
    const closePromise = (async () => {
      closed.abort()
      child.stdin.end()
      const fallback = setTimeout(() => child.kill(), 90_000)
      try {
        await exited
      } finally {
        clearTimeout(fallback)
      }
    })()
    closing = closePromise
    return closePromise
  }

  let origin: string
  try {
    const ready = readiness(child, signal, exited)
    child.stdin.write(`${token}\n`)
    origin = await ready
  } catch (error) {
    await close()
    throw error
  }
  if (signal.aborted) {
    await close()
    throw new Error(STRINGS.sidecar.startupAborted)
  }

  const unanswered = async (): Promise<Error> => {
    const reason = await Promise.race([exited, delay(EXIT_NOTICE_MS, '', { ref: false })])
    return new Error(reason === '' ? STRINGS.localMode.localHostUnreachable : reason)
  }

  const request = (method: string, pathname: string, body?: unknown) =>
    new Promise<SidecarReply>((resolve, reject) => {
      const fail = () => void unanswered().then(reject)
      const headers: Record<string, string | number> = { Authorization: `Bearer ${token}` }
      const payload = body === undefined ? undefined : JSON.stringify(body)
      if (payload !== undefined) {
        headers['Content-Type'] = 'application/json'
        headers['Content-Length'] = Buffer.byteLength(payload)
      }
      const call = http.request(
        origin + pathname,
        {
          method,
          headers,
          agent: false,
          signal: closed.signal,
        },
        (response) => {
          const status = response.statusCode ?? 503
          if (status === 204) {
            response.resume()
            resolve({ status, data: null })
            return
          }
          const chunks: Buffer[] = []
          let bytes = 0
          response.on('data', (chunk: Buffer) => {
            if (status < 200 || status >= 300) {
              if (bytes < MAX_ERROR_BYTES) {
                chunks.push(chunk.subarray(0, MAX_ERROR_BYTES - bytes))
                bytes += chunk.length
              }
              return
            }
            chunks.push(chunk)
          })
          response.on('error', fail)
          response.on('end', () => settleHttpResponse(status, chunks, resolve, reject))
        },
      )
      call.on('error', fail)
      call.end(payload)
    })

  const streamEvents = (
    sessionId: string,
    afterSeq: number,
    onEvent: (event: unknown) => void,
    onEnd: (status: number) => void,
    forBridge = false,
  ) => {
    let closed = false
    let buffer = ''
    const call = http.request(
      `${origin}/api/sessions/${sessionId}/stream?after_seq=${afterSeq}&for_bridge=${forBridge}`,
      {
        method: 'GET',
        headers: {
          Authorization: `Bearer ${token}`,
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
        response.on('data', (chunk: string) => {
          if (closed) return
          buffer = consumeSseFrames(buffer + chunk, onEvent)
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
