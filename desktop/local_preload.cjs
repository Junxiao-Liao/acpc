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
  profiles: () => ipcRenderer.invoke('local-acpc-request', 'profiles', []),
  saveProfile: (name, profile) => ipcRenderer.invoke('local-acpc-request', 'saveProfile', [name, profile]),
  deleteProfile: (name) => ipcRenderer.invoke('local-acpc-request', 'deleteProfile', [name]),
  sessions: () => ipcRenderer.invoke('local-acpc-request', 'sessions', []),
  skills: () => ipcRenderer.invoke('local-acpc-request', 'skills', []),
  create: (harness) => ipcRenderer.invoke('local-acpc-request', 'create', [harness]),
  resume: (id) => ipcRenderer.invoke('local-acpc-request', 'resume', [id]),
  release: (id) => ipcRenderer.invoke('local-acpc-request', 'release', [id]),
  events: (id, afterSeq) => ipcRenderer.invoke('local-acpc-request', 'events', [id, afterSeq]),
  subscribeSession: (id, afterSeq, onEvent, onEnd) => {
    let streamId = null
    let cancelled = false
    const handleEvent = (_event, msg) => {
      if (msg && msg.streamId === streamId) onEvent(msg.event)
    }
    const handleEnd = (_event, msg) => {
      if (msg && msg.streamId === streamId && onEnd) onEnd(msg.status)
    }
    ipcRenderer.on('local-acpc-stream-event', handleEvent)
    ipcRenderer.on('local-acpc-stream-end', handleEnd)
    void ipcRenderer.invoke('local-acpc-stream-open', id, afterSeq).then((opened) => {
      if (cancelled) {
        if (opened) void ipcRenderer.invoke('local-acpc-stream-close', opened)
        return
      }
      streamId = opened
      if (!opened && onEnd) onEnd(503)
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
  prompt: (id, text) => ipcRenderer.invoke('local-acpc-request', 'prompt', [id, text]),
  cancelTurn: (id, turnId) => ipcRenderer.invoke('local-acpc-request', 'cancelTurn', [id, turnId]),
  resolvePermission: (id, decisionId, decision) =>
    ipcRenderer.invoke('local-acpc-request', 'resolvePermission', [id, decisionId, decision]),
  resolveForm: (id, decisionId, decision) =>
    ipcRenderer.invoke('local-acpc-request', 'resolveForm', [id, decisionId, decision]),
  switchHarness: (id, harness) => ipcRenderer.invoke('local-acpc-request', 'switchHarness', [id, harness]),
  controls: (id) => ipcRenderer.invoke('local-acpc-request', 'controls', [id]),
  searchModels: (id, query) => ipcRenderer.invoke('local-acpc-request', 'searchModels', [id, query]),
  setModel: (id, modelId) => ipcRenderer.invoke('local-acpc-request', 'setModel', [id, modelId]),
  startLogin: (harness) => ipcRenderer.invoke('local-acpc-request', 'startLogin', [harness]),
  pollLogin: (harness, attemptId) => ipcRenderer.invoke('local-acpc-request', 'pollLogin', [harness, attemptId]),
  notify: (title, body) => ipcRenderer.invoke('local-acpc-notify', title, body),
  cloudCache: () => ipcRenderer.invoke('local-acpc-cloud-cache'),
  bridgeConnect: (sessionId, harness, hostOrigin, token) =>
    ipcRenderer.invoke('local-acpc-bridge-connect', { sessionId, harness, hostOrigin, token }),
  bridgeDisconnect: (sessionId) => ipcRenderer.invoke('local-acpc-bridge-disconnect', sessionId),
})
