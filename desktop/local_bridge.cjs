const { remoteOrigin } = require('./remote_origin.cjs')

function openLocalBridge({ sidecar, sessionId, title, harness, cwd, hostOrigin, token }) {
  const origin = remoteOrigin(hostOrigin)
  if (origin === null) throw new Error('Bridge host must be an HTTPS origin.')
  if (typeof token !== 'string' || token.trim().length < 8) throw new Error('A valid bearer token is required.')

  const wsUrl = origin.replace(/^https:/, 'wss:') + '/api/remote-works/connect'
  let closed = false
  let cursor = 0
  let pollTimer = null
  const ws = new WebSocket(wsUrl, {
    headers: { Authorization: `Bearer ${token.trim()}` },
  })

  const sendJson = (payload) => {
    if (!closed && ws.readyState === WebSocket.OPEN) {
      ws.send(JSON.stringify(payload))
    }
  }

  const pumpEvents = async () => {
    if (closed || ws.readyState !== WebSocket.OPEN) return
    try {
      const reply = await sidecar.request('GET', `/api/sessions/${sessionId}/events?after_seq=${cursor}`)
      if (reply.status === 200 && Array.isArray(reply.data)) {
        for (const event of reply.data) {
          if (typeof event.seq === 'number' && event.seq > cursor) {
            cursor = event.seq
            sendJson({ type: 'event', event })
          }
        }
      }
    } catch {}
  }

  ws.addEventListener('open', () => {
    sendJson({
      type: 'register',
      id: sessionId,
      title: title || `Desktop ${harness || 'local'}`,
      harness: harness || 'local',
      cwd: cwd || '.',
      controls: { models: [], commands: [], supports_research: false },
    })
    pollTimer = setInterval(() => {
      void pumpEvents()
    }, 250)
    void pumpEvents()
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
        } else if (message.type === 'resolve_form') {
          reply = await sidecar.request('POST', `/api/sessions/${sessionId}/forms/${message.decision_id}`, message.decision)
        } else if (message.type === 'switch_harness') {
          reply = await sidecar.request('POST', `/api/sessions/${sessionId}/switch`, { harness: message.harness })
        } else if (message.type === 'set_model') {
          reply = await sidecar.request('POST', `/api/sessions/${sessionId}/model`, { model_id: message.model_id })
        } else {
          return
        }
        sendJson({
          type: 'response',
          request_id: reqId,
          ok: reply.status >= 200 && reply.status < 300,
          payload: reply.data ?? {},
        })
      } catch {
        sendJson({ type: 'response', request_id: reqId, ok: false, payload: { error: 'sidecar request failed' } })
      }
    })()
  })

  const close = () => {
    if (closed) return
    closed = true
    if (pollTimer !== null) {
      clearInterval(pollTimer)
      pollTimer = null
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
