const path = require('node:path')
const { randomUUID } = require('node:crypto')
const { app, BrowserWindow, Notification, dialog, ipcMain, session } = require('electron')
const { PAGE, serveLocalAssets } = require('./local_assets.cjs')
const { launchSidecar } = require('./local_sidecar.cjs')
const { localRequest } = require('./local_requests.cjs')
const { openLocalBridge } = require('./local_bridge.cjs')
const { STRINGS } = require('./strings.cjs')

function installLocalMode(launcherForEvent) {
  const selected = { data: null, workspace: app.getPath('home') }
  const bridges = new Map()
  const streams = new Map()
  let closing = false
  let startup = null
  let pending = null
  let local = null

  function isLocalWindowEvent(event) {
    const entry = local
    if (!entry || closing || entry.window.isDestroyed() || entry.stopping !== null) return false
    return (
      event.sender === entry.window.webContents &&
      event.senderFrame === entry.window.webContents.mainFrame &&
      event.senderFrame.url === PAGE
    )
  }

  function closeAllBridges() {
    for (const bridge of bridges.values()) {
      bridge.close()
    }
    bridges.clear()
    for (const stop of streams.values()) {
      stop()
    }
    streams.clear()
  }

  ipcMain.handle('choose-local-path', async (event, key) => {
    const owner = launcherForEvent(event)
    if (!owner || !(key === 'data' || key === 'workspace')) return null
    const result = await dialog.showOpenDialog(owner, {
      title: STRINGS.localMode.chooserTitles[key],
      properties: ['openDirectory'],
    })
    if (result.canceled || !launcherForEvent(event)) return null
    selected[key] = result.filePaths[0]
    return selected[key]
  })

  async function open(paths, signal) {
    let sidecar
    try {
      sidecar = await launchSidecar(paths, signal)
    } catch {
      return STRINGS.localMode.openFailed
    }
    let window = null
    let releaseAssets = null
    try {
      if (signal.aborted) throw new Error(STRINGS.localMode.startupAborted)
      const localSession = session.fromPartition(`acpc-local-${randomUUID()}`, { cache: false })
      releaseAssets = serveLocalAssets(localSession)
      localSession.setPermissionCheckHandler(() => false)
      localSession.setPermissionRequestHandler((_contents, _permission, reply) => reply(false))
      localSession.on('will-download', (event) => event.preventDefault())
      window = new BrowserWindow({
        width: 1200,
        height: 820,
        show: false,
        autoHideMenuBar: true,
        webPreferences: {
          session: localSession,
          preload: path.join(__dirname, 'local_preload.cjs'),
          sandbox: true,
          contextIsolation: true,
          nodeIntegration: false,
          webSecurity: true,
          webviewTag: false,
        },
      })
      window.webContents.setWindowOpenHandler(() => ({ action: 'deny' }))
      window.webContents.on('will-navigate', (event) => event.preventDefault())
      window.webContents.on('will-redirect', (event) => event.preventDefault())
      window.webContents.on('will-attach-webview', (event) => event.preventDefault())
      const entry = { window, sidecar, workspace: paths.workspace, stopping: null }
      local = entry
      window.once('closed', () => {
        closeAllBridges()
        if (releaseAssets !== null) {
          releaseAssets()
          releaseAssets = null
        }
        entry.stopping = sidecar.close()
        entry.stopping.then(
          () => { if (local === entry) local = null },
          () => { if (local === entry) local = null },
        )
      })
      await window.loadURL(PAGE)
      if (signal.aborted || closing || window.isDestroyed()) throw new Error(STRINGS.localMode.startupAborted)
      window.show()
      return null
    } catch {
      if (window !== null && !window.isDestroyed()) window.destroy()
      if (releaseAssets !== null) {
        releaseAssets()
        releaseAssets = null
      }
      await sidecar.close()
      return STRINGS.localMode.openFailed
    }
  }

  ipcMain.handle('open-local-acpc', async (event) => {
    if (!launcherForEvent(event)) return STRINGS.localMode.windowCannotOpen
    if (closing || pending !== null || local !== null) return STRINGS.localMode.alreadyOpen
    if (!selected.workspace) return STRINGS.localMode.chooseWorkspaceFirst
    const paths = { data: selected.data, workspace: selected.workspace }
    const controller = new AbortController()
    startup = controller
    pending = open(paths, controller.signal).finally(() => {
      pending = null
      startup = null
    })
    return pending
  })

  ipcMain.handle('local-acpc-request', async (event, action, args) => {
    if (!isLocalWindowEvent(event)) return { status: 403, data: null, error: STRINGS.localMode.forbidden }
    const entry = local
    const built = localRequest(action, args)
    if (built === null) return { status: 400, data: null, error: STRINGS.localMode.invalidRequest }
    try {
      return await entry.sidecar.request(built[0], built[1], built[2], built[3])
    } catch (error) {
      const detail = error instanceof Error ? error.message : STRINGS.localMode.localHostUnreachable
      return { status: 503, data: null, error: detail }
    }
  })

  ipcMain.handle('local-acpc-stream-open', async (event, sessionId, afterSeq) => {
    if (!isLocalWindowEvent(event)) return null
    if (typeof sessionId !== 'string' || typeof afterSeq !== 'number' || !Number.isSafeInteger(afterSeq) || afterSeq < 0) {
      return null
    }
    const entry = local
    const streamId = randomUUID()
    const stop = entry.sidecar.streamEvents(
      sessionId,
      afterSeq,
      (payload) => {
        if (!entry.window.isDestroyed()) {
          entry.window.webContents.send('local-acpc-stream-event', { streamId, sessionId, event: payload })
        }
      },
      (status) => {
        streams.delete(streamId)
        if (!entry.window.isDestroyed()) {
          entry.window.webContents.send('local-acpc-stream-end', { streamId, sessionId, status })
        }
      },
    )
    streams.set(streamId, stop)
    return streamId
  })

  ipcMain.handle('local-acpc-stream-close', async (event, streamId) => {
    if (!isLocalWindowEvent(event) || typeof streamId !== 'string') return false
    const stop = streams.get(streamId)
    if (stop) {
      streams.delete(streamId)
      stop()
      return true
    }
    return false
  })

  ipcMain.handle('local-acpc-notify', async (event, title, body) => {
    if (!isLocalWindowEvent(event)) return false
    if (typeof title !== 'string' || typeof body !== 'string') return false
    try {
      if (Notification.isSupported()) {
        new Notification({ title: title.slice(0, 120), body: body.slice(0, 240) }).show()
        return true
      }
    } catch {}
    return false
  })

  ipcMain.handle('local-acpc-bridge-connect', async (event, payload) => {
    if (!isLocalWindowEvent(event)) return { ok: false, error: STRINGS.localMode.forbidden }
    if (!payload || typeof payload !== 'object') return { ok: false, error: STRINGS.localMode.invalidBridgeRequest }
    const { sessionId, harness, hostOrigin, token } = payload
    if (typeof sessionId !== 'string') return { ok: false, error: STRINGS.localMode.invalidSession }
    if (bridges.has(sessionId)) {
      bridges.get(sessionId).close()
      bridges.delete(sessionId)
    }
    try {
      const bridge = openLocalBridge({
        sidecar: local.sidecar,
        sessionId,
        title: STRINGS.localMode.bridgeTitle(harness || sessionId.slice(0, 8)),
        harness,
        cwd: local.workspace,
        hostOrigin,
        token,
        onClose: () => {
          if (bridges.get(sessionId) === bridge) bridges.delete(sessionId)
        },
      })
      bridges.set(sessionId, bridge)
      return { ok: true, error: null }
    } catch (error) {
      return { ok: false, error: error instanceof Error ? error.message : STRINGS.localMode.openRemoteBridgeFailed }
    }
  })

  ipcMain.handle('local-acpc-bridge-status', async (event, sessionId) => {
    if (!isLocalWindowEvent(event) || typeof sessionId !== 'string') return false
    return bridges.has(sessionId)
  })

  ipcMain.handle('local-acpc-bridge-disconnect', async (event, sessionId) => {
    if (!isLocalWindowEvent(event)) return false
    const existing = bridges.get(sessionId)
    if (existing) {
      existing.close()
      bridges.delete(sessionId)
      return true
    }
    return false
  })

  async function close() {
    closing = true
    closeAllBridges()
    if (startup !== null) startup.abort()
    if (pending !== null) await pending.catch(() => {})
    const entry = local
    if (entry) {
      if (!entry.window.isDestroyed()) entry.window.destroy()
      const stopping = entry.stopping ?? entry.sidecar.close()
      await stopping.catch(() => {})
    }
  }

  return { close }
}

module.exports = { installLocalMode }
