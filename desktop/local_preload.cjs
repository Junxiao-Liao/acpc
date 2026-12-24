const { contextBridge, ipcRenderer } = require('electron')

contextBridge.exposeInMainWorld('acpcLocal', {
  harnesses: () => ipcRenderer.invoke('local-acpc-request', 'harnesses', []),
  registryCatalog: () => ipcRenderer.invoke('local-acpc-request', 'registryCatalog', []),
  syncRegistry: () => ipcRenderer.invoke('local-acpc-request', 'syncRegistry', []),
  probeHarness: (harness, harnessId) =>
    ipcRenderer.invoke(
      'local-acpc-request',
      'probeHarness',
      harnessId ? [harness, harnessId] : [harness],
    ),
  saveHarness: (id, harness) => ipcRenderer.invoke('local-acpc-request', 'saveHarness', [id, harness]),
  deleteHarness: (id) => ipcRenderer.invoke('local-acpc-request', 'deleteHarness', [id]),
  settings: () => ipcRenderer.invoke('local-acpc-request', 'settings', []),
  saveSettings: (settings) => ipcRenderer.invoke('local-acpc-request', 'saveSettings', [settings]),
  tierTargets: () => ipcRenderer.invoke('local-acpc-request', 'tierTargets', []),
  setTierPreferences: (body) => ipcRenderer.invoke('local-acpc-request', 'setTierPreferences', [body]),
  profiles: () => ipcRenderer.invoke('local-acpc-request', 'profiles', []),
  saveProfile: (name, profile) => ipcRenderer.invoke('local-acpc-request', 'saveProfile', [name, profile]),
  deleteProfile: (name) => ipcRenderer.invoke('local-acpc-request', 'deleteProfile', [name]),
  sessions: () => ipcRenderer.invoke('local-acpc-request', 'sessions', []),
  skills: () => ipcRenderer.invoke('local-acpc-request', 'skills', []),
  create: (harness) => ipcRenderer.invoke('local-acpc-request', 'create', [harness]),
  resume: (id) => ipcRenderer.invoke('local-acpc-request', 'resume', [id]),
  release: (id) => ipcRenderer.invoke('local-acpc-request', 'release', [id]),
  history: (id, before) =>
    ipcRenderer.invoke('local-acpc-request', 'history', before === undefined ? [id] : [id, before]),
  events: (id, afterSeq) => ipcRenderer.invoke('local-acpc-request', 'events', [id, afterSeq]),
  subscribeSession: (id, afterSeq, onEvent, onEnd) => {
    let streamId = null
    let cancelled = false
    const earlyEvents = new Map()
    const earlyEnds = new Map()
    const handleEvent = (_event, msg) => {
      if (!msg || typeof msg.streamId !== 'string') return
      if (streamId === null) {
        const queued = earlyEvents.get(msg.streamId) || []
        queued.push(msg.event)
        earlyEvents.set(msg.streamId, queued)
      } else if (msg.streamId === streamId) {
        onEvent(msg.event)
      }
    }
    const handleEnd = (_event, msg) => {
      if (!msg || typeof msg.streamId !== 'string') return
      if (streamId === null) {
        earlyEnds.set(msg.streamId, msg.status)
      } else if (msg.streamId === streamId && onEnd) {
        onEnd(msg.status)
      }
    }
    ipcRenderer.on('local-acpc-stream-event', handleEvent)
    ipcRenderer.on('local-acpc-stream-end', handleEnd)
    void ipcRenderer.invoke('local-acpc-stream-open', id, afterSeq).then((opened) => {
      if (cancelled) {
        earlyEvents.clear()
        earlyEnds.clear()
        if (typeof opened === 'string') void ipcRenderer.invoke('local-acpc-stream-close', opened)
        return
      }
      streamId = opened
      if (typeof opened !== 'string') {
        earlyEvents.clear()
        earlyEnds.clear()
        if (onEnd) onEnd(503)
        return
      }
      for (const event of earlyEvents.get(opened) || []) onEvent(event)
      const earlyEnd = earlyEnds.has(opened) ? earlyEnds.get(opened) : undefined
      earlyEvents.clear()
      earlyEnds.clear()
      if (earlyEnd !== undefined && onEnd) onEnd(earlyEnd)
    }).catch(() => {
      earlyEvents.clear()
      earlyEnds.clear()
      if (!cancelled && onEnd) onEnd(503)
    })
    return () => {
      cancelled = true
      ipcRenderer.off('local-acpc-stream-event', handleEvent)
      ipcRenderer.off('local-acpc-stream-end', handleEnd)
      if (streamId) {
        const closingId = streamId
        streamId = null
        void ipcRenderer.invoke('local-acpc-stream-close', closingId)
      }
    }
  },
  attention: () => ipcRenderer.invoke('local-acpc-request', 'attention', []),
  form: (id, decisionId) => ipcRenderer.invoke('local-acpc-request', 'form', [id, decisionId]),
  decisions: (id) => ipcRenderer.invoke('local-acpc-request', 'decisions', [id]),
  prompt: (id, text) => ipcRenderer.invoke('local-acpc-request', 'prompt', [id, text]),
  cancelTurn: (id, turnId) => ipcRenderer.invoke('local-acpc-request', 'cancelTurn', [id, turnId]),
  resolvePermission: (id, decisionId, decision) =>
    ipcRenderer.invoke('local-acpc-request', 'resolvePermission', [id, decisionId, decision]),
  resolveForm: (id, decisionId, decision) =>
    ipcRenderer.invoke('local-acpc-request', 'resolveForm', [id, decisionId, decision]),
  switchHarness: (id, harness) => ipcRenderer.invoke('local-acpc-request', 'switchHarness', [id, harness]),
  controls: (id) => ipcRenderer.invoke('local-acpc-request', 'controls', [id]),
  searchModels: (id, query) => ipcRenderer.invoke('local-acpc-request', 'searchModels', [id, query]),
  searchFiles: (id, query) => ipcRenderer.invoke('local-acpc-request', 'files', [id, query]),
  setModel: (id, modelId) => ipcRenderer.invoke('local-acpc-request', 'setModel', [id, modelId]),
  setEffort: (id, thoughtLevel) => ipcRenderer.invoke('local-acpc-request', 'setEffort', [id, thoughtLevel]),
  setMode: (id, modeId) => ipcRenderer.invoke('local-acpc-request', 'setMode', [id, modeId]),
  startLogin: (harness) => ipcRenderer.invoke('local-acpc-request', 'startLogin', [harness]),
  pollLogin: (harness, attemptId) => ipcRenderer.invoke('local-acpc-request', 'pollLogin', [harness, attemptId]),
  notify: (title, body) => ipcRenderer.invoke('local-acpc-notify', title, body),
  bridgeConnect: (sessionId, harness, hostOrigin, token) =>
    ipcRenderer.invoke('local-acpc-bridge-connect', { sessionId, harness, hostOrigin, token }),
  bridgeDisconnect: (sessionId) => ipcRenderer.invoke('local-acpc-bridge-disconnect', sessionId),
  bridgeStatus: (sessionId) => ipcRenderer.invoke('local-acpc-bridge-status', sessionId),
})
