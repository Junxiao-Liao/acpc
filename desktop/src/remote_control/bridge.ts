import { hostname } from 'node:os'
import { setTimeout as delay } from 'node:timers/promises'
import type { Sidecar } from '../local/local_sidecar'
import { STRINGS } from '../strings'
import type { BridgeCommand } from './bridge_commands'
import {
  CONTROLS_REFRESHING_COMMANDS,
  executeBridgeCommand,
  fetchBridgeControls,
} from './bridge_commands'
import { checkToken } from './server_requests'

type BridgeWebSocket = {
  readonly readyState: number
  readonly bufferedAmount: number
  send: (data: string) => void
  close: () => void
  addEventListener: {
    (type: 'open' | 'close' | 'error', listener: () => void): void
    (type: 'message', listener: (event: { data: unknown }) => void): void
  }
}

const NodeWebSocket = WebSocket as unknown as {
  new (url: string, options?: { headers?: Record<string, string> }): BridgeWebSocket
  OPEN: number
}

type BridgeProblem = 'refused' | 'not_accepted' | 'unreachable'

export type BridgeState = 'connecting' | 'on' | 'reconnecting' | 'ended' | BridgeProblem

type RegisteredMessage = {
  work_id?: unknown
  resume_seq?: unknown
}

function parseSocketMessage(rawData: unknown): (BridgeCommand & RegisteredMessage) | null {
  try {
    const parsed: unknown = JSON.parse(String(rawData))
    return parsed !== null && typeof parsed === 'object'
      ? (parsed as BridgeCommand & RegisteredMessage)
      : null
  } catch {
    return null
  }
}

function isBridgeSuccess(status: number): boolean {
  return status >= 200 && status < 300
}

type OpenLocalBridgeOptions = {
  sidecar: Sidecar
  sessionId: string
  harness: string
  cwd: string
  origin: string
  token: string
  first: 'connecting' | 'reconnecting'
  onState: (state: BridgeState) => void
}

const MOST_WAITING_BYTES = 4 * 1024 * 1024
const FEW_WAITING_BYTES = 1024 * 1024
const LOOK_AGAIN_MS = 100

const KEEPS_TRYING: readonly BridgeState[] = ['connecting', 'on', 'reconnecting']

export function openLocalBridge({
  sidecar,
  sessionId,
  harness,
  cwd,
  origin,
  token,
  first,
  onState,
}: OpenLocalBridgeOptions): { close: () => void } {
  const wsUrl = `${origin.replace(/^http/, 'ws')}/api/remote-works/connect`
  let closed = false
  let cursor = 0
  let streamStop: (() => void) | null = null
  let streamRetryTimer: ReturnType<typeof setTimeout> | null = null
  let reconnectTimer: ReturnType<typeof setTimeout> | null = null
  let heartbeatTimer: ReturnType<typeof setInterval> | null = null
  let ws: BridgeWebSocket | null = null
  let reconnectAttempts = 0
  let socketGeneration = 0
  let state: BridgeState = first

  const enter = (next: BridgeState) => {
    if (closed || next === state) return
    state = next
    onState(next)
    if (!KEEPS_TRYING.includes(next)) close()
  }

  const sendJson = (payload: unknown) => {
    const socket = ws
    if (closed || socket === null || socket.readyState !== NodeWebSocket.OPEN) return
    socket.send(JSON.stringify(payload))
  }

  const publishControls = async () => {
    const controls = await fetchBridgeControls(sidecar, sessionId)
    if (controls !== null) sendJson({ type: 'controls', controls })
  }

  const roomToSend = async () => {
    const socket = ws
    if (socket === null || socket.bufferedAmount <= MOST_WAITING_BYTES) return
    while (!closed && ws === socket && socket.bufferedAmount > FEW_WAITING_BYTES)
      await delay(LOOK_AGAIN_MS)
  }

  const stopStream = () => {
    if (streamStop !== null) {
      const stop = streamStop
      streamStop = null
      stop()
    }
  }

  const scheduleStreamRetry = () => {
    if (closed || streamRetryTimer !== null) return
    streamRetryTimer = setTimeout(() => {
      streamRetryTimer = null
      startStream()
    }, 1000)
  }

  const handleStreamEvent = async (generation: number, value: unknown) => {
    if (closed || generation !== socketGeneration || value === null || typeof value !== 'object')
      return
    const event = value as { logical_session_id?: unknown; seq?: unknown }
    if (
      event.logical_session_id !== sessionId ||
      typeof event.seq !== 'number' ||
      event.seq <= cursor
    )
      return
    if (event.seq !== cursor + 1) {
      stopStream()
      scheduleStreamRetry()
      return
    }
    cursor = event.seq
    sendJson({ type: 'event', event: value })
    await roomToSend()
  }

  const startStream = () => {
    if (closed || ws === null || ws.readyState !== NodeWebSocket.OPEN || streamStop !== null) return
    const generation = socketGeneration
    const stop = sidecar.streamEvents(
      sessionId,
      cursor,
      (value) => handleStreamEvent(generation, value),
      () => {
        if (streamStop !== stop) return
        streamStop = null
        if (closed || generation !== socketGeneration) return
        scheduleStreamRetry()
      },
      true,
    )
    streamStop = stop
  }

  const clearHeartbeat = () => {
    if (heartbeatTimer !== null) {
      clearInterval(heartbeatTimer)
      heartbeatTimer = null
    }
  }

  const scheduleReconnect = () => {
    if (closed || reconnectTimer !== null) return
    const base = Math.min(15_000, 500 * 2 ** reconnectAttempts)
    const jitter = Math.floor(Math.random() * (Math.min(1000, Math.floor(base / 2)) + 1))
    reconnectAttempts += 1
    reconnectTimer = setTimeout(() => {
      reconnectTimer = null
      connect()
    }, base + jitter)
  }

  const dropSocket = (socket: BridgeWebSocket) => {
    if (closed || ws !== socket) return
    ws = null
    socketGeneration += 1
    stopStream()
    clearHeartbeat()
    try {
      socket.close()
    } catch {}
    void explainDrop()
  }

  const explainDrop = async () => {
    const answer = await checkToken(origin, token)
    const problem: BridgeProblem = answer === 'valid' ? 'not_accepted' : answer
    if (closed) return
    if (problem === 'refused' || state === 'connecting') {
      enter(problem)
      return
    }
    enter('reconnecting')
    scheduleReconnect()
  }

  const handleRegistered = (message: RegisteredMessage) => {
    if (message.work_id !== sessionId) return
    reconnectAttempts = 0
    enter('on')
    cursor =
      typeof message.resume_seq === 'number' &&
      Number.isInteger(message.resume_seq) &&
      message.resume_seq >= 0
        ? message.resume_seq
        : 0
    stopStream()
    if (heartbeatTimer === null) {
      heartbeatTimer = setInterval(() => {
        sendJson({ type: 'heartbeat' })
      }, 20_000)
    }
    startStream()
  }

  const handleCommand = (message: BridgeCommand) => {
    void (async () => {
      const requestId = message.request_id
      try {
        const reply = await executeBridgeCommand(sidecar, sessionId, message)
        if (reply === null) return
        const ok = isBridgeSuccess(reply.status)
        if (
          ok &&
          typeof message.type === 'string' &&
          CONTROLS_REFRESHING_COMMANDS.has(message.type)
        ) {
          await publishControls()
        }
        sendJson({ type: 'response', request_id: requestId, ok, payload: reply.data ?? {} })
      } catch {
        sendJson({
          type: 'response',
          request_id: requestId,
          ok: false,
          payload: { error: STRINGS.bridge.requestFailed },
        })
      }
    })()
  }

  const handleSocketOpen = (socket: BridgeWebSocket, generation: number) => {
    void (async () => {
      const controls = (await fetchBridgeControls(sidecar, sessionId)) ?? {
        models: [],
        commands: [],
      }
      if (closed || ws !== socket || generation !== socketGeneration) return
      sendJson({
        type: 'register',
        id: sessionId,
        title: '',
        harness,
        computer: hostname(),
        cwd,
        controls,
        capabilities: ['set_mode', 'tiered_controls', 'file_search', 'deep_research'],
      })
    })()
  }

  const handleSocketMessage = (socket: BridgeWebSocket, rawData: unknown) => {
    const message = parseSocketMessage(rawData)
    if (message === null) return
    if (message.type === 'registered') {
      if (ws === socket) handleRegistered(message)
      return
    }
    if (message.type === 'close') {
      if (ws === socket) enter('ended')
      return
    }
    if (message.request_id) handleCommand(message)
  }

  const connect = () => {
    if (closed || ws !== null) return
    let socket: BridgeWebSocket
    try {
      socket = new NodeWebSocket(wsUrl, {
        headers: { Authorization: `Bearer ${token}` },
      })
    } catch {
      scheduleReconnect()
      return
    }
    ws = socket
    socketGeneration += 1
    const generation = socketGeneration

    socket.addEventListener('open', () => handleSocketOpen(socket, generation))
    socket.addEventListener('message', (event) => handleSocketMessage(socket, event.data))
    socket.addEventListener('close', () => dropSocket(socket))
    socket.addEventListener('error', () => dropSocket(socket))
  }

  const close = () => {
    if (closed) return
    closed = true
    stopStream()
    if (streamRetryTimer !== null) {
      clearTimeout(streamRetryTimer)
      streamRetryTimer = null
    }
    if (reconnectTimer !== null) {
      clearTimeout(reconnectTimer)
      reconnectTimer = null
    }
    clearHeartbeat()
    const socket = ws
    ws = null
    socketGeneration += 1
    if (socket !== null) {
      try {
        socket.close()
      } catch {}
    }
  }

  connect()

  return { close }
}
