const path = require('node:path')
const { randomUUID } = require('node:crypto')
const { BrowserWindow, Notification, dialog, ipcMain, session } = require('electron')
const { PAGE, serveLocalAssets } = require('./local_assets.cjs')
const { launchSidecar } = require('./local_sidecar.cjs')
const { localRequest } = require('./local_requests.cjs')
const { readCloudCache } = require('./cloud_cache.cjs')
const { openLocalBridge } = require('./local_bridge.cjs')

const FAILURE = 'Could not open local mode. Check the registry, workspace, and desktop build.'
const TITLES = {
  registry: 'Choose registry JSON',
  data: 'Choose TUI data folder',
  workspace: 'Choose workspace folder',
}

function installLocalMode(launcherForEvent) {
  const selected = { registry: null, data: null, workspace: null }
  const bridges = new Map()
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
  }

  ipcMain.handle('choose-local-path', async (event, key) => {
    const owner = launcherForEvent(event)
    if (!owner || !(key === 'registry' || key === 'data' || key === 'workspace')) return null
    const result = await dialog.showOpenDialog(owner, {
      title: TITLES[key],
      properties: [key === 'registry' ? 'openFile' : 'openDirectory'],
      ...(key === 'registry' ? { filters: [{ name: 'Registry JSON', extensions: ['json'] }] } : {}),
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
      return FAILURE
    }
    let window = null
    let releaseAssets = null
    try {
      if (signal.aborted) throw new Error('local startup aborted')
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
      if (signal.aborted || closing || window.isDestroyed()) throw new Error('local startup aborted')
      window.show()
      return null
    } catch {
      if (window !== null && !window.isDestroyed()) window.destroy()
      if (releaseAssets !== null) {
        releaseAssets()
        releaseAssets = null
      }
      await sidecar.close()
      return FAILURE
    }
  }

  ipcMain.handle('open-local-acpc', async (event) => {
    if (!launcherForEvent(event)) return 'This window cannot open local mode.'
    if (closing || pending !== null || local !== null) return 'Local mode is already open or opening.'
    if (!selected.registry || !selected.data || !selected.workspace) return 'Choose the registry, data folder, and workspace folder first.'
    const paths = { registry: selected.registry, data: selected.data, workspace: selected.workspace }
    const controller = new AbortController()
    startup = controller
    pending = open(paths, controller.signal).finally(() => {
      pending = null
      startup = null
    })
    return pending
  })

  ipcMain.handle('local-acpc-request', async (event, action, args) => {
    if (!isLocalWindowEvent(event)) return { status: 403, data: null }
    const entry = local
    const built = localRequest(action, args)
    if (built === null) return { status: 400, data: null }
    try {
      return await entry.sidecar.request(built[0], built[1], built[2])
    } catch {
      return { status: 503, data: null }
    }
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

  ipcMain.handle('local-acpc-cloud-cache', async (event) => {
    if (!isLocalWindowEvent(event)) return null
    return readCloudCache()
  })

  ipcMain.handle('local-acpc-bridge-connect', async (event, payload) => {
    if (!isLocalWindowEvent(event)) return { ok: false, error: 'Forbidden.' }
    if (!payload || typeof payload !== 'object') return { ok: false, error: 'Invalid bridge request.' }
    const { sessionId, harness, hostOrigin, token } = payload
    if (typeof sessionId !== 'string') return { ok: false, error: 'Invalid session.' }
    if (bridges.has(sessionId)) {
      bridges.get(sessionId).close()
      bridges.delete(sessionId)
    }
    try {
      const bridge = openLocalBridge({
        sidecar: local.sidecar,
        sessionId,
        title: `Desktop ${harness || sessionId.slice(0, 8)}`,
        harness,
        cwd: local.workspace,
        hostOrigin,
        token,
      })
      bridges.set(sessionId, bridge)
      return { ok: true, error: null }
    } catch (error) {
      return { ok: false, error: error instanceof Error ? error.message : 'Could not open remote bridge.' }
    }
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
