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
  let reconnectTimer = null
  let heartbeatTimer = null
  const ws = new WebSocket(wsUrl, {
    headers: { Authorization: `Bearer ${token.trim()}` },
  })

  const sendJson = (payload) => {
    if (ws.bufferedAmount > 4 * 1024 * 1024) {
      close()
      return
    }
    if (!closed && ws.readyState === WebSocket.OPEN) {
      ws.send(JSON.stringify(payload))
    }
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

  const startStream = () => {
    if (closed || ws.readyState !== WebSocket.OPEN || streamStop !== null) return
    streamStop = sidecar.streamEvents(
      sessionId,
      cursor,
      (event) => {
        if (closed || !event || event.logical_session_id !== sessionId) return
        if (typeof event.seq !== 'number' || event.seq <= cursor) return
        if (event.seq !== cursor + 1) {
          stopStream()
          startStream()
          return
        }
        cursor = event.seq
        sendJson({ type: 'event', event })
      },
      () => {
        if (streamStop !== null) streamStop = null
        if (closed) return
        if (reconnectTimer !== null) clearTimeout(reconnectTimer)
        reconnectTimer = setTimeout(() => {
          reconnectTimer = null
          startStream()
        }, 1000)
      },
    )
  }

  ws.addEventListener('open', () => {
    void (async () => {
      let controls = { models: [], commands: [] }
      try {
        const reply = await sidecar.request('GET', `/api/sessions/${sessionId}/controls`)
        if (reply.status >= 200 && reply.status < 300 && reply.data && typeof reply.data === 'object') {
          controls = reply.data
        }
      } catch {}
      if (closed) return
      sendJson({
        type: 'register',
        id: sessionId,
        title: title || STRINGS.bridge.fallbackTitle(harness),
        harness: harness || 'local',
        cwd: cwd || '.',
        controls,
        capabilities: ['set_mode', 'tiered_controls'],
      })
      heartbeatTimer = setInterval(() => {
        sendJson({ type: 'heartbeat' })
      }, 20_000)
      startStream()
    })()
  })

  ws.addEventListener('message', (event) => {
    void (async () => {
      let message
      try {
        message = JSON.parse(String(event.data))
      } catch {
        return
      }
      if (!message || typeof message !== 'object' || !message.request_id) return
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
  })

  const close = () => {
    if (closed) return
    closed = true
    if (typeof onClose === 'function') onClose()
    stopStream()
    if (reconnectTimer !== null) {
      clearTimeout(reconnectTimer)
      reconnectTimer = null
    }
    if (heartbeatTimer !== null) {
      clearInterval(heartbeatTimer)
      heartbeatTimer = null
    }
    try {
      ws.close()
    } catch {}
  }

  ws.addEventListener('close', close)
  ws.addEventListener('error', close)

  return { close }
}

module.exports = { openLocalBridge }
