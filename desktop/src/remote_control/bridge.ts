import { hostname } from 'node:os'
import type { Sidecar } from '../local/local_sidecar'
import { STRINGS } from '../strings'
import type { BridgeCommand } from './bridge_commands'
import {
  CONTROLS_REFRESHING_COMMANDS,
  executeBridgeCommand,
  fetchBridgeControls,
} from './bridge_commands'
import { encodeRegistration, encodeWithin, mostBytesOf } from './bridge_messages'
import { checkToken } from './server_requests'

type BridgeWebSocket = {
  readonly readyState: number
  readonly bufferedAmount: number
  send: (data: string) => void
  close: () => void
  addEventListener: {
    (type: 'open' | 'error', listener: () => void): void
    (type: 'close', listener: (event: { reason: string }) => void): void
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
  max_message_bytes?: unknown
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
  onState: (state: BridgeState, reason: string) => void
}

const KEEPS_TRYING: readonly BridgeState[] = ['connecting', 'on', 'reconnecting']

export function openLocalBridge({
  sidecar,
  sessionId,
  harness,
  cwd,
  origin,
  token,
  onState,
}: OpenLocalBridgeOptions): { close: () => void } {
  const wsUrl = `${origin.replace(/^https:/, 'wss:')}/api/remote-works/connect`
  let closed = false
  let cursor = 0
  let streamStop: (() => void) | null = null
  let streamRetryTimer: ReturnType<typeof setTimeout> | null = null
  let reconnectTimer: ReturnType<typeof setTimeout> | null = null
  let heartbeatTimer: ReturnType<typeof setInterval> | null = null
  let ws: BridgeWebSocket | null = null
  let reconnectAttempts = 0
  let socketGeneration = 0
  let state: BridgeState = 'connecting'
  let mostBytes = mostBytesOf(undefined)
  let controlsFollow = false

  const enter = (next: BridgeState, reason = '') => {
    if (closed || next === state) return
    state = next
    onState(next, reason)
    if (!KEEPS_TRYING.includes(next)) close()
  }

  const sendText = (text: string) => {
    const socket = ws
    if (closed || socket === null || socket.readyState !== NodeWebSocket.OPEN) return
    if (socket.bufferedAmount > 4 * 1024 * 1024) {
      try {
        socket.close()
      } catch {}
      return
    }
    socket.send(text)
  }

  const publishControls = async () => {
    const controls = await fetchBridgeControls(sidecar, sessionId)
    if (controls === null) return
    const text = encodeWithin(mostBytes, { type: 'controls', controls })
    if (text !== null) sendText(text)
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

  const handleStreamEvent = (generation: number, value: unknown) => {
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
    sendText(JSON.stringify({ type: 'event', event: value }))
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
      mostBytes,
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

  const dropSocket = (socket: BridgeWebSocket, reason = '') => {
    if (closed || ws !== socket) return
    ws = null
    socketGeneration += 1
    stopStream()
    clearHeartbeat()
    try {
      socket.close()
    } catch {}
    void explainDrop(reason)
  }

  const explainDrop = async (reason: string) => {
    const answer = await checkToken(origin, token)
    const problem: BridgeProblem = answer === 'valid' ? 'not_accepted' : answer
    if (closed) return
    if (problem === 'refused' || state === 'connecting') {
      enter(problem, problem === 'not_accepted' ? reason : '')
      return
    }
    enter('reconnecting')
    scheduleReconnect()
  }

  const handleRegistered = (message: RegisteredMessage) => {
    if (message.work_id !== sessionId) return
    reconnectAttempts = 0
    mostBytes = mostBytesOf(message.max_message_bytes)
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
        sendText(JSON.stringify({ type: 'heartbeat' }))
      }, 20_000)
    }
    if (controlsFollow) void publishControls()
    startStream()
  }

  const answer = (requestId: unknown, ok: boolean, payload: unknown) => {
    const response = { type: 'response', request_id: requestId, ok, payload }
    const tooLarge = { ...response, ok: false, payload: { error: STRINGS.bridge.answerTooLarge } }
    sendText(encodeWithin(mostBytes, response) ?? JSON.stringify(tooLarge))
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
        const reason = reply.error ?? STRINGS.bridge.requestFailed
        answer(requestId, ok, ok ? (reply.data ?? {}) : { error: reason })
      } catch {
        answer(requestId, false, { error: STRINGS.bridge.requestFailed })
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
      const registration = encodeRegistration({
        type: 'register',
        id: sessionId,
        title: '',
        harness,
        computer: hostname(),
        cwd,
        controls,
        capabilities: ['set_mode', 'tiered_controls', 'file_search', 'deep_research'],
      })
      controlsFollow = registration.controlsFollow
      sendText(registration.text)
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
    socket.addEventListener('close', (event) => dropSocket(socket, event.reason))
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
