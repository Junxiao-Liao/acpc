import { randomUUID } from 'node:crypto'
import type { BrowserWindow, IpcMainInvokeEvent } from 'electron'
import { ipcMain, Menu, Notification, session } from 'electron'
import { themeChoice } from '../remembered'
import { installBridgeRequests } from '../remote_control/bridge_requests'
import { STRINGS } from '../strings'
import { allowCopyAndSave } from '../windows/page_permissions'
import { changeTheme } from '../windows/window_frame'
import { LOCAL_PAGE, ORIGIN, serveLocalAssets } from './local_assets'
import { localRequest } from './local_requests'
import type { Sidecar, SidecarPaths } from './local_sidecar'
import { launchSidecar } from './local_sidecar'
import { installLocalStreams } from './local_streams'
import { createLocalWindow } from './local_window'

const TEXT = STRINGS.localMode

export type LocalEntry = {
  window: BrowserWindow
  sidecar: Sidecar
  workspace: string
  stopping: Promise<void> | null
}

export type LocalCommand = 'new-session' | 'search' | 'settings' | 'sidebar'

type LocalMode = {
  open: (paths: SidecarPaths) => Promise<string | null>
  window: () => BrowserWindow | null
  command: (command: LocalCommand) => void
  close: () => Promise<void>
}

const withoutHash = (address: string): string => address.split('#', 1)[0]

const refused = (status: number, error: string) => ({ status, data: null, error })

export function installLocalMode({
  chooseFolder,
  onClosed,
}: {
  chooseFolder: (owner: BrowserWindow) => void
  onClosed: () => void
}): LocalMode {
  let closing = false
  let startup: AbortController | null = null
  let pending: Promise<string | null> | null = null
  let local: LocalEntry | null = null

  const entryFor = (event: IpcMainInvokeEvent): LocalEntry | null => {
    const entry = local
    if (entry === null || closing || entry.window.isDestroyed() || entry.stopping !== null)
      return null
    const { webContents } = entry.window
    return event.sender === webContents &&
      event.senderFrame !== null &&
      event.senderFrame === webContents.mainFrame &&
      withoutHash(event.senderFrame.url) === LOCAL_PAGE
      ? entry
      : null
  }

  const closeStreams = installLocalStreams(entryFor)
  const closeBridges = installBridgeRequests(entryFor, (message) => {
    if (local !== null && !local.window.isDestroyed())
      local.window.webContents.send('local-acpc-bridge-change', message)
  })
  const closeConnections = () => {
    closeBridges()
    closeStreams()
  }

  function start(paths: SidecarPaths, sidecar: Sidecar, signal: AbortSignal): LocalEntry {
    if (signal.aborted) throw new Error(TEXT.startupAborted)
    const localSession = session.fromPartition(`acpc-local-${randomUUID()}`, { cache: false })
    const releaseAssets = serveLocalAssets(localSession)
    allowCopyAndSave(localSession, ORIGIN)
    const window = createLocalWindow(localSession)
    const entry: LocalEntry = { window, sidecar, workspace: paths.workspace, stopping: null }
    const forget = () => {
      if (local === entry) local = null
    }
    local = entry
    window.once('closed', () => {
      closeConnections()
      releaseAssets()
      entry.stopping = sidecar.close()
      void entry.stopping.then(forget, forget)
      onClosed()
    })
    return entry
  }

  async function launch(paths: SidecarPaths, signal: AbortSignal): Promise<string | null> {
    let sidecar: Sidecar
    try {
      sidecar = await launchSidecar(paths, signal)
    } catch {
      return TEXT.openFailed
    }
    let entry: LocalEntry | null = null
    try {
      entry = start(paths, sidecar, signal)
      await entry.window.loadURL(LOCAL_PAGE)
      if (signal.aborted || closing || entry.window.isDestroyed())
        throw new Error(TEXT.startupAborted)
      entry.window.show()
      return null
    } catch {
      if (entry !== null && !entry.window.isDestroyed()) entry.window.destroy()
      await sidecar.close()
      return TEXT.openFailed
    }
  }

  async function closeOpenWindow(entry: LocalEntry): Promise<void> {
    if (!entry.window.isDestroyed()) {
      const closed = new Promise<void>((resolve) => entry.window.once('closed', () => resolve()))
      entry.window.close()
      await closed
    }
    await entry.stopping?.catch(() => {})
  }

  async function open(paths: SidecarPaths): Promise<string | null> {
    if (closing || pending !== null) return TEXT.alreadyOpening
    const controller = new AbortController()
    startup = controller
    const previous = local
    pending = (previous === null ? Promise.resolve() : closeOpenWindow(previous))
      .then(() => launch(paths, controller.signal))
      .finally(() => {
        pending = null
        startup = null
      })
    return pending
  }

  ipcMain.handle('local-acpc-folder', async (event) => entryFor(event)?.workspace ?? null)

  ipcMain.handle('local-acpc-open-folder', (event) => {
    const entry = entryFor(event)
    if (entry !== null) chooseFolder(entry.window)
  })

  ipcMain.handle('local-acpc-menu', (event, x: unknown, y: unknown) => {
    const entry = entryFor(event)
    if (entry === null || !Number.isInteger(x) || !Number.isInteger(y)) return
    Menu.getApplicationMenu()?.popup({ window: entry.window, x: Number(x), y: Number(y) })
  })

  ipcMain.handle('local-acpc-theme', async (event, theme: unknown) => {
    if (entryFor(event) === null) return false
    changeTheme(themeChoice(theme))
    return true
  })

  ipcMain.handle('local-acpc-request', async (event, action: unknown, args: unknown) => {
    const entry = entryFor(event)
    if (entry === null) return refused(403, TEXT.forbidden)
    const built = localRequest(action, args)
    if (built === null) return refused(400, TEXT.invalidRequest)
    try {
      return await entry.sidecar.request(built[0], built[1], built[2], built[3])
    } catch (error) {
      return refused(503, error instanceof Error ? error.message : TEXT.localHostUnreachable)
    }
  })

  ipcMain.handle('local-acpc-notify', async (event, title: unknown, body: unknown) => {
    const entry = entryFor(event)
    if (entry === null || typeof title !== 'string' || typeof body !== 'string') return false
    try {
      if (!Notification.isSupported()) return false
      const notification = new Notification({
        title: title.slice(0, 120),
        body: body.slice(0, 240),
      })
      notification.on('click', () => {
        if (!entry.window.isDestroyed()) entry.window.show()
      })
      notification.show()
      return true
    } catch {
      return false
    }
  })

  return {
    open,
    window: () => (local === null || local.window.isDestroyed() ? null : local.window),
    command: (command) => {
      if (local !== null && !local.window.isDestroyed())
        local.window.webContents.send('local-acpc-command', command)
    },
    close: async () => {
      closing = true
      closeConnections()
      startup?.abort()
      if (pending !== null) await pending.catch(() => {})
      const entry = local
      if (entry === null) return
      if (!entry.window.isDestroyed()) entry.window.destroy()
      await (entry.stopping ?? entry.sidecar.close()).catch(() => {})
    },
  }
}
