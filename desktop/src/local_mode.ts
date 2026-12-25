import { randomUUID } from 'node:crypto'
import path from 'node:path'
import type { BrowserWindow as BrowserWindowType, IpcMainInvokeEvent, Session } from 'electron'
import { app, BrowserWindow, dialog, ipcMain, Notification, session } from 'electron'

import { PAGE, serveLocalAssets } from './local_assets'
import { openLocalBridge } from './local_bridge'
import { localRequest } from './local_requests'
import type { Sidecar, SidecarPaths } from './local_sidecar'
import { launchSidecar } from './local_sidecar'
import { openLinksInBrowser } from './outside_links'
import { STRINGS } from './strings'

type LauncherForEvent = (event: IpcMainInvokeEvent) => BrowserWindowType | null

type LocalEntry = {
  window: BrowserWindowType
  sidecar: Sidecar
  workspace: string
  stopping: Promise<void> | null
}

type BridgeHandle = {
  close: () => void
}

function record(value: unknown): Record<string, unknown> | null {
  return typeof value === 'object' && value !== null ? (value as Record<string, unknown>) : null
}

function configureLocalSession(localSession: Session): () => void {
  const releaseAssets = serveLocalAssets(localSession)
  localSession.setPermissionCheckHandler(() => false)
  localSession.setPermissionRequestHandler((_contents, _permission, reply) => reply(false))
  localSession.on('will-download', (event) => event.preventDefault())
  return releaseAssets
}

function createLocalWindow(localSession: Session): BrowserWindowType {
  const window = new BrowserWindow({
    width: 1200,
    height: 820,
    show: false,
    autoHideMenuBar: true,
    webPreferences: {
      session: localSession,
      preload: path.join(__dirname, 'local_preload.js'),
      sandbox: true,
      contextIsolation: true,
      nodeIntegration: false,
      webSecurity: true,
      webviewTag: false,
    },
  })
  openLinksInBrowser(window, { askFirst: false })
  window.webContents.on('will-navigate', (event) => event.preventDefault())
  window.webContents.on('will-redirect', (event) => event.preventDefault())
  window.webContents.on('will-attach-webview', (event) => event.preventDefault())
  return window
}

const withoutHash = (address: string): string => address.split('#', 1)[0]

function resolveBridgeTitle(harness: unknown, sessionId: string): string {
  const label = typeof harness === 'string' && harness !== '' ? harness : sessionId.slice(0, 8)
  return STRINGS.localMode.bridgeTitle(label)
}

export function installLocalMode(launcherForEvent: LauncherForEvent): {
  close: () => Promise<void>
} {
  const selected: { data: string | null; workspace: string } = {
    data: null,
    workspace: app.getPath('home'),
  }
  const bridges = new Map<string, BridgeHandle>()
  const streams = new Map<string, () => void>()
  let closing = false
  let startup: AbortController | null = null
  let pending: Promise<string | null> | null = null
  let local: LocalEntry | null = null

  function isLocalWindowEvent(event: IpcMainInvokeEvent): boolean {
    const entry = local
    if (entry === null || closing || entry.window.isDestroyed() || entry.stopping !== null)
      return false
    return (
      event.sender === entry.window.webContents &&
      event.senderFrame !== null &&
      event.senderFrame === entry.window.webContents.mainFrame &&
      withoutHash(event.senderFrame.url) === PAGE
    )
  }

  function closeAllBridges() {
    for (const bridge of bridges.values()) bridge.close()
    bridges.clear()
    for (const stop of streams.values()) stop()
    streams.clear()
  }

  ipcMain.handle('choose-local-path', async (event, key: unknown) => {
    const owner = launcherForEvent(event)
    const selectedKey = key === 'data' ? 'data' : key === 'workspace' ? 'workspace' : null
    if (owner === null || selectedKey === null) return null
    const result = await dialog.showOpenDialog(owner, {
      title: STRINGS.localMode.chooserTitles[selectedKey],
      properties: ['openDirectory'],
    })
    if (result.canceled || launcherForEvent(event) === null) return null
    selected[selectedKey] = result.filePaths[0]
    return selected[selectedKey]
  })

  async function open(paths: SidecarPaths, signal: AbortSignal): Promise<string | null> {
    let sidecar: Sidecar
    try {
      sidecar = await launchSidecar(paths, signal)
    } catch {
      return STRINGS.localMode.openFailed
    }
    let window: BrowserWindowType | null = null
    let releaseAssets: (() => void) | null = null
    const cleanupAssets = () => {
      if (releaseAssets !== null) {
        releaseAssets()
        releaseAssets = null
      }
    }
    try {
      if (signal.aborted) throw new Error(STRINGS.localMode.startupAborted)
      const localSession = session.fromPartition(`acpc-local-${randomUUID()}`, { cache: false })
      releaseAssets = configureLocalSession(localSession)
      window = createLocalWindow(localSession)
      const entry: LocalEntry = { window, sidecar, workspace: paths.workspace, stopping: null }
      local = entry
      window.once('closed', () => {
        closeAllBridges()
        cleanupAssets()
        entry.stopping = sidecar.close()
        void entry.stopping.then(
          () => {
            if (local === entry) local = null
          },
          () => {
            if (local === entry) local = null
          },
        )
      })
      await window.loadURL(PAGE)
      if (signal.aborted || closing || window.isDestroyed())
        throw new Error(STRINGS.localMode.startupAborted)
      window.show()
      return null
    } catch {
      if (window !== null && !window.isDestroyed()) window.destroy()
      cleanupAssets()
      await sidecar.close()
      return STRINGS.localMode.openFailed
    }
  }

  async function openSelected(): Promise<string | null> {
    if (closing || pending !== null || local !== null) return STRINGS.localMode.alreadyOpen
    if (selected.workspace === '') return STRINGS.localMode.chooseWorkspaceFirst
    const paths = { data: selected.data, workspace: selected.workspace }
    const controller = new AbortController()
    startup = controller
    pending = open(paths, controller.signal).finally(() => {
      pending = null
      startup = null
    })
    return pending
  }

  ipcMain.handle('open-local-acpc', async (event) => {
    if (launcherForEvent(event) === null) return STRINGS.localMode.windowCannotOpen
    return openSelected()
  })

  ipcMain.handle('local-acpc-folder', async (event) =>
    isLocalWindowEvent(event) && local !== null ? local.workspace : null,
  )

  ipcMain.handle('local-acpc-open-folder', async (event) => {
    const entry = local
    if (!isLocalWindowEvent(event) || entry === null) return false
    const result = await dialog.showOpenDialog(entry.window, {
      title: STRINGS.localMode.chooserTitles.workspace,
      defaultPath: entry.workspace,
      properties: ['openDirectory'],
    })
    if (result.canceled || !isLocalWindowEvent(event)) return false
    selected.workspace = result.filePaths[0]
    const closed = new Promise<void>((resolve) => entry.window.once('closed', () => resolve()))
    entry.window.close()
    await closed
    await entry.stopping?.catch(() => {})
    return (await openSelected()) === null
  })

  ipcMain.handle('local-acpc-request', async (event, action: unknown, args: unknown) => {
    if (!isLocalWindowEvent(event))
      return { status: 403, data: null, error: STRINGS.localMode.forbidden }
    const entry = local
    if (entry === null) return { status: 403, data: null, error: STRINGS.localMode.forbidden }
    const built = localRequest(action, args)
    if (built === null) return { status: 400, data: null, error: STRINGS.localMode.invalidRequest }
    try {
      return await entry.sidecar.request(built[0], built[1], built[2], built[3])
    } catch (error) {
      const detail = error instanceof Error ? error.message : STRINGS.localMode.localHostUnreachable
      return { status: 503, data: null, error: detail }
    }
  })

  ipcMain.handle('local-acpc-stream-open', async (event, sessionId: unknown, afterSeq: unknown) => {
    if (!isLocalWindowEvent(event)) return null
    if (
      typeof sessionId !== 'string' ||
      typeof afterSeq !== 'number' ||
      !Number.isSafeInteger(afterSeq) ||
      afterSeq < 0
    )
      return null
    const entry = local
    if (entry === null) return null
    const streamId = randomUUID()
    const stop = entry.sidecar.streamEvents(
      sessionId,
      afterSeq,
      (payload) => {
        if (!entry.window.isDestroyed()) {
          entry.window.webContents.send('local-acpc-stream-event', {
            streamId,
            sessionId,
            event: payload,
          })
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

  ipcMain.handle('local-acpc-stream-close', async (event, streamId: unknown) => {
    if (!isLocalWindowEvent(event) || typeof streamId !== 'string') return false
    const stop = streams.get(streamId)
    if (stop !== undefined) {
      streams.delete(streamId)
      stop()
      return true
    }
    return false
  })

  ipcMain.handle('local-acpc-notify', async (event, title: unknown, body: unknown) => {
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

  function disconnectBridge(sessionId: string): boolean {
    const existing = bridges.get(sessionId)
    if (existing === undefined) return false
    existing.close()
    bridges.delete(sessionId)
    return true
  }

  ipcMain.handle('local-acpc-bridge-connect', async (event, value: unknown) => {
    if (!isLocalWindowEvent(event)) return { ok: false, error: STRINGS.localMode.forbidden }
    const payload = record(value)
    if (payload === null) return { ok: false, error: STRINGS.localMode.invalidBridgeRequest }
    const { sessionId, harness, hostOrigin, token } = payload
    if (typeof sessionId !== 'string') return { ok: false, error: STRINGS.localMode.invalidSession }
    disconnectBridge(sessionId)
    const entry = local
    if (entry === null) return { ok: false, error: STRINGS.localMode.forbidden }
    try {
      const bridge = openLocalBridge({
        sidecar: entry.sidecar,
        sessionId,
        title: resolveBridgeTitle(harness, sessionId),
        harness,
        cwd: entry.workspace,
        hostOrigin,
        token,
        onClose: () => {
          if (bridges.get(sessionId) === bridge) bridges.delete(sessionId)
        },
      })
      bridges.set(sessionId, bridge)
      return { ok: true, error: null }
    } catch (error) {
      const detail =
        error instanceof Error ? error.message : STRINGS.localMode.openRemoteBridgeFailed
      return { ok: false, error: detail }
    }
  })

  ipcMain.handle('local-acpc-bridge-status', async (event, sessionId: unknown) => {
    if (!isLocalWindowEvent(event) || typeof sessionId !== 'string') return false
    return bridges.has(sessionId)
  })

  ipcMain.handle('local-acpc-bridge-disconnect', async (event, sessionId: unknown) => {
    if (!isLocalWindowEvent(event) || typeof sessionId !== 'string') return false
    return disconnectBridge(sessionId)
  })

  async function close() {
    closing = true
    closeAllBridges()
    if (startup !== null) startup.abort()
    if (pending !== null) await pending.catch(() => {})
    const entry = local
    if (entry !== null) {
      if (!entry.window.isDestroyed()) entry.window.destroy()
      const stopping = entry.stopping ?? entry.sidecar.close()
      await stopping.catch(() => {})
    }
  }

  return { close }
}
