import { contextBridge, ipcRenderer } from 'electron'

type StreamMessage = {
  streamId?: unknown
  event?: unknown
  status?: unknown
}

function request(action: string, args: unknown[]) {
  return ipcRenderer.invoke('local-acpc-request', action, args)
}

contextBridge.exposeInMainWorld('acpcLocal', {
  harnesses: () => request('harnesses', []),
  registryCatalog: () => request('registryCatalog', []),
  syncRegistry: () => request('syncRegistry', []),
  probeHarness: (harness: unknown, harnessId?: string) =>
    request(
      'probeHarness',
      harnessId !== undefined && harnessId !== '' ? [harness, harnessId] : [harness],
    ),
  saveHarness: (id: string, harness: unknown) => request('saveHarness', [id, harness]),
  renameHarness: (previousId: string, id: string, harness: unknown) =>
    request('renameHarness', [previousId, id, harness]),
  deleteHarness: (id: string) => request('deleteHarness', [id]),
  settings: () => request('settings', []),
  saveSettings: (settings: unknown) => request('saveSettings', [settings]),
  tierSetup: () => request('tierSetup', []),
  saveTierSetup: (setup: unknown, expectedRevision: string) =>
    request('saveTierSetup', [setup, expectedRevision]),
  sessions: () => request('sessions', []),
  skills: () => request('skills', []),
  create: (harness: string) => request('create', [harness]),
  resume: (id: string) => request('resume', [id]),
  release: (id: string) => request('release', [id]),
  boards: (id: string) => request('boards', [id]),
  readBoard: (id: string, board: string, after: number) => request('readBoard', [id, board, after]),
  postToBoard: (id: string, board: string, text: string, to: readonly string[]) =>
    request('postToBoard', [id, board, text, to]),
  history: (id: string, before?: number) =>
    request('history', before === undefined ? [id] : [id, before]),
  events: (id: string, afterSeq: number) => request('events', [id, afterSeq]),
  subscribeSession: (
    id: string,
    afterSeq: number,
    onEvent: (event: unknown) => void,
    onEnd?: (status: number) => void,
  ) => {
    let streamId: string | null = null
    let cancelled = false
    const earlyEvents = new Map<string, unknown[]>()
    const earlyEnds = new Map<string, number>()
    const handleEvent = (_event: unknown, value: unknown) => {
      const msg = value as StreamMessage | null
      if (msg === null || typeof msg !== 'object' || typeof msg.streamId !== 'string') return
      if (streamId === null) {
        const queued = earlyEvents.get(msg.streamId) ?? []
        queued.push(msg.event)
        earlyEvents.set(msg.streamId, queued)
      } else if (msg.streamId === streamId) {
        onEvent(msg.event)
      }
    }
    const handleEnd = (_event: unknown, value: unknown) => {
      const msg = value as StreamMessage | null
      if (msg === null || typeof msg !== 'object' || typeof msg.streamId !== 'string') return
      if (streamId === null) {
        if (typeof msg.status === 'number') earlyEnds.set(msg.streamId, msg.status)
      } else if (
        msg.streamId === streamId &&
        onEnd !== undefined &&
        typeof msg.status === 'number'
      ) {
        onEnd(msg.status)
      }
    }
    const clearBuffered = () => {
      earlyEvents.clear()
      earlyEnds.clear()
    }
    const flushBufferedStream = (opened: string) => {
      streamId = opened
      for (const event of earlyEvents.get(opened) ?? []) onEvent(event)
      const earlyEnd = earlyEnds.get(opened)
      clearBuffered()
      if (earlyEnd !== undefined && onEnd !== undefined) onEnd(earlyEnd)
    }
    const handleStreamOpened = (opened: unknown) => {
      if (cancelled) {
        clearBuffered()
        if (typeof opened === 'string') void ipcRenderer.invoke('local-acpc-stream-close', opened)
        return
      }
      if (typeof opened !== 'string') {
        clearBuffered()
        onEnd?.(503)
        return
      }
      flushBufferedStream(opened)
    }
    ipcRenderer.on('local-acpc-stream-event', handleEvent)
    ipcRenderer.on('local-acpc-stream-end', handleEnd)
    void ipcRenderer
      .invoke('local-acpc-stream-open', id, afterSeq)
      .then(handleStreamOpened)
      .catch(() => {
        clearBuffered()
        if (!cancelled) onEnd?.(503)
      })
    return () => {
      cancelled = true
      ipcRenderer.off('local-acpc-stream-event', handleEvent)
      ipcRenderer.off('local-acpc-stream-end', handleEnd)
      if (streamId !== null) {
        const closingId = streamId
        streamId = null
        void ipcRenderer.invoke('local-acpc-stream-close', closingId)
      }
    }
  },
  attention: () => request('attention', []),
  form: (id: string, decisionId: string) => request('form', [id, decisionId]),
  decisions: (id: string) => request('decisions', [id]),
  prompt: (id: string, text: string, research?: unknown) =>
    request('prompt', research === undefined ? [id, text] : [id, text, research]),
  cancelTurn: (id: string, turnId: string) => request('cancelTurn', [id, turnId]),
  resolvePermission: (id: string, decisionId: string, decision: unknown) =>
    request('resolvePermission', [id, decisionId, decision]),
  resolveForm: (id: string, decisionId: string, decision: unknown) =>
    request('resolveForm', [id, decisionId, decision]),
  switchHarness: (id: string, harness: string) => request('switchHarness', [id, harness]),
  controls: (id: string) => request('controls', [id]),
  searchModels: (id: string, query: string) => request('searchModels', [id, query]),
  searchFiles: (id: string, query: string) => request('files', [id, query]),
  setModel: (id: string, modelId: string) => request('setModel', [id, modelId]),
  setEffort: (id: string, thoughtLevel: string) => request('setEffort', [id, thoughtLevel]),
  setMode: (id: string, modeId: string) => request('setMode', [id, modeId]),
  startLogin: (harness: string) => request('startLogin', [harness]),
  pollLogin: (harness: string, attemptId: string) => request('pollLogin', [harness, attemptId]),
  cancelLogin: (harness: string, attemptId: string) => request('cancelLogin', [harness, attemptId]),
  notify: (title: string, body: string) => ipcRenderer.invoke('local-acpc-notify', title, body),
  workspaceFolder: () => ipcRenderer.invoke('local-acpc-folder'),
  openOtherFolder: () => ipcRenderer.invoke('local-acpc-open-folder'),
  openSessionFolder: (id: string) => ipcRenderer.invoke('local-acpc-open-session-folder', id),
  hasOwnMenu: () => process.platform === 'darwin',
  openMenu: (x: number, y: number) => ipcRenderer.invoke('local-acpc-menu', x, y),
  showTheme: (theme: string) => ipcRenderer.invoke('local-acpc-theme', theme),
  watchCommands: (onCommand: (command: unknown) => void) => {
    const handle = (_event: unknown, command: unknown) => onCommand(command)
    ipcRenderer.on('local-acpc-command', handle)
    return () => {
      ipcRenderer.off('local-acpc-command', handle)
    }
  },
  remoteAccount: () => ipcRenderer.invoke('local-acpc-bridge-account'),
  signInRemote: (address: string, name: string, password: string) =>
    ipcRenderer.invoke('local-acpc-bridge-sign-in', address, name, password),
  signInRemoteByToken: (address: string, token: string) =>
    ipcRenderer.invoke('local-acpc-bridge-use-token', address, token),
  signOutRemote: () => ipcRenderer.invoke('local-acpc-bridge-sign-out'),
  bridgeConnect: (sessionId: string, harness: string) =>
    ipcRenderer.invoke('local-acpc-bridge-connect', sessionId, harness),
  bridgeDisconnect: (sessionId: string) =>
    ipcRenderer.invoke('local-acpc-bridge-disconnect', sessionId),
  bridgeStatus: (sessionId: string) => ipcRenderer.invoke('local-acpc-bridge-status', sessionId),
  watchBridge: (sessionId: string, onChange: (status: unknown) => void) => {
    const handle = (_event: unknown, value: unknown) => {
      const message = value as { sessionId?: unknown; status?: unknown } | null
      if (message?.sessionId === sessionId) onChange(message.status)
    }
    ipcRenderer.on('local-acpc-bridge-change', handle)
    return () => {
      ipcRenderer.off('local-acpc-bridge-change', handle)
    }
  },
})
