const { remoteOrigin } = require('./remote_origin.cjs')
const { STRINGS } = require('./strings.cjs')

function openLocalBridge({ sidecar, sessionId, title, harness, cwd, hostOrigin, token, onClose }) {
  const origin = remoteOrigin(hostOrigin)
  if (origin === null) throw new Error(STRINGS.bridge.hostMustBeHttps)
  if (typeof token !== 'string' || token.trim().length < 8) throw new Error(STRINGS.bridge.bearerTokenRequired)

  const wsUrl = origin.replace(/^https:/, 'wss:') + '/api/remote-works/connect'
  let closed = false
  let cursor = 0
  let streamStop = null
  let streamRetryTimer = null
  let reconnectTimer = null
  let heartbeatTimer = null
  let ws = null
  let reconnectAttempts = 0
  let socketGeneration = 0

  const sendJson = (payload) => {
    const socket = ws
    if (closed || socket === null || socket.readyState !== WebSocket.OPEN) return
    if (socket.bufferedAmount > 4 * 1024 * 1024) {
      try {
        socket.close()
      } catch {}
      return
    }
    socket.send(JSON.stringify(payload))
  }

  const publishControls = async () => {
    try {
      const reply = await sidecar.request('GET', `/api/sessions/${sessionId}/controls`)
      if (reply.status >= 200 && reply.status < 300 && reply.data && typeof reply.data === 'object') {
        sendJson({ type: 'controls', controls: reply.data })
      }
    } catch {}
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

  const startStream = () => {
    if (closed || ws === null || ws.readyState !== WebSocket.OPEN || streamStop !== null) return
    const generation = socketGeneration
    const stop = sidecar.streamEvents(
      sessionId,
      cursor,
      (event) => {
        if (closed || generation !== socketGeneration) return
        if (!event || event.logical_session_id !== sessionId) return
        if (typeof event.seq !== 'number' || event.seq <= cursor) return
        if (event.seq !== cursor + 1) {
          stopStream()
          scheduleStreamRetry()
          return
        }
        cursor = event.seq
        sendJson({ type: 'event', event })
      },
      () => {
        if (streamStop !== stop) return
        streamStop = null
        if (closed || generation !== socketGeneration) return
        scheduleStreamRetry()
      },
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

  const dropSocket = (socket) => {
    if (closed || ws !== socket) return
    ws = null
    socketGeneration += 1
    stopStream()
    clearHeartbeat()
    try {
      socket.close()
    } catch {}
    scheduleReconnect()
  }

  const handleRegistered = (message) => {
    if (message.work_id !== sessionId) return
    reconnectAttempts = 0
    cursor = Number.isInteger(message.resume_seq) && message.resume_seq >= 0 ? message.resume_seq : 0
    stopStream()
    if (heartbeatTimer === null) {
      heartbeatTimer = setInterval(() => {
        sendJson({ type: 'heartbeat' })
      }, 20_000)
    }
    startStream()
  }

  const handleCommand = (message) => {
    void (async () => {
      const reqId = message.request_id
      try {
        let reply
        if (message.type === 'submit_prompt') {
          reply = await sidecar.request('POST', `/api/sessions/${sessionId}/prompts`, { text: message.text })
        } else if (message.type === 'cancel_turn') {
          reply = await sidecar.request('POST', `/api/sessions/${sessionId}/turns/${message.turn_id}/cancel`)
        } else if (message.type === 'resolve_permission') {
          reply = await sidecar.request('POST', `/api/sessions/${sessionId}/permissions/${message.decision_id}`, { decision: message.decision })
        } else if (message.type === 'get_form') {
          reply = await sidecar.request('GET', `/api/sessions/${sessionId}/forms/${message.decision_id}`)
        } else if (message.type === 'resolve_form') {
          reply = await sidecar.request('POST', `/api/sessions/${sessionId}/forms/${message.decision_id}`, message.decision)
        } else if (message.type === 'switch_harness') {
          reply = await sidecar.request('POST', `/api/sessions/${sessionId}/switch`, { harness: message.harness })
        } else if (message.type === 'set_model') {
          const body = { model_id: message.model_id }
          if (typeof message.tier === 'string' && message.tier) body.tier = message.tier
          reply = await sidecar.request('POST', `/api/sessions/${sessionId}/model`, body)
        } else if (message.type === 'set_thought_level') {
          const body = { thought_level: message.thought_level }
          if (typeof message.tier === 'string' && message.tier) body.tier = message.tier
          reply = await sidecar.request('POST', `/api/sessions/${sessionId}/effort`, body)
        } else if (message.type === 'set_mode') {
          reply = await sidecar.request('POST', `/api/sessions/${sessionId}/mode`, { mode_id: message.mode_id })
        } else if (message.type === 'search_files') {
          const query = typeof message.q === 'string' ? message.q : ''
          const requestedLimit = Number.isInteger(message.limit) ? message.limit : 30
          const limit = Math.min(Math.max(requestedLimit, 1), 30)
          reply = await sidecar.request('GET', `/api/sessions/${sessionId}/files?q=${encodeURIComponent(query)}&limit=${limit}`)
        } else {
          return
        }
        if ((message.type === 'set_model' || message.type === 'set_thought_level' || message.type === 'set_mode' || message.type === 'switch_harness') && reply.status >= 200 && reply.status < 300) {
          await publishControls()
        }
        sendJson({
          type: 'response',
          request_id: reqId,
          ok: reply.status >= 200 && reply.status < 300,
          payload: reply.data ?? {},
        })
      } catch {
        sendJson({ type: 'response', request_id: reqId, ok: false, payload: { error: STRINGS.bridge.requestFailed } })
      }
    })()
  }

  const connect = () => {
    if (closed || ws !== null) return
    let socket
    try {
      socket = new WebSocket(wsUrl, {
        headers: { Authorization: `Bearer ${token.trim()}` },
      })
    } catch {
      scheduleReconnect()
      return
    }
    ws = socket
    socketGeneration += 1
    const generation = socketGeneration

    socket.addEventListener('open', () => {
      void (async () => {
        let controls = { models: [], commands: [] }
        try {
          const reply = await sidecar.request('GET', `/api/sessions/${sessionId}/controls`)
          if (reply.status >= 200 && reply.status < 300 && reply.data && typeof reply.data === 'object') {
            controls = reply.data
          }
        } catch {}
        if (closed || ws !== socket || generation !== socketGeneration) return
        sendJson({
          type: 'register',
          id: sessionId,
          title: title || STRINGS.bridge.fallbackTitle(harness),
          harness: harness || 'local',
          cwd: cwd || '.',
          controls,
          capabilities: ['set_mode', 'tiered_controls', 'file_search'],
        })
      })()
    })

    socket.addEventListener('message', (event) => {
      let message
      try {
        message = JSON.parse(String(event.data))
      } catch {
        return
      }
      if (!message || typeof message !== 'object') return
      if (message.type === 'registered') {
        if (ws === socket) handleRegistered(message)
        return
      }
      if (!message.request_id) return
      handleCommand(message)
    })

    socket.addEventListener('close', () => dropSocket(socket))
    socket.addEventListener('error', () => dropSocket(socket))
  }

  const close = () => {
    if (closed) return
    closed = true
    if (typeof onClose === 'function') onClose()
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

module.exports = { openLocalBridge }
