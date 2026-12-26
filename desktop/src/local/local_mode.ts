import type { BaseWindow, IpcMainInvokeEvent } from 'electron'
import { ipcMain, Menu, Notification } from 'electron'

import { themeChoice } from '../remembered'
import { installBridgeRequests } from '../remote_control/bridge_requests'
import { createLocalBridges } from '../remote_control/bridges'
import { createRemoteAccount } from '../remote_control/remote_account'
import { STRINGS } from '../strings'
import { changeTheme } from '../windows/window_frame'
import { localRequest } from './local_requests'
import { installLocalStreams } from './local_streams'
import { createOpenFolders, type LocalEntry } from './open_folders'

const TEXT = STRINGS.localMode

export type LocalCommand = 'new-session' | 'search' | 'settings' | 'sidebar'

const refused = (status: number, error: string) => ({ status, data: null, error })

function installWindowRequests(
  entryFor: (event: IpcMainInvokeEvent) => LocalEntry | null,
  chooseFolder: (owner: BaseWindow) => void,
): void {
  ipcMain.handle('local-acpc-folder', async (event) => entryFor(event)?.paths.workspace ?? null)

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
}

export function installLocalMode({
  chooseFolder,
  onClosed,
}: {
  chooseFolder: (owner: BaseWindow) => void
  onClosed: () => void
}) {
  const account = createRemoteAccount()
  const folders = createOpenFolders({
    bridgesOf: (window) =>
      createLocalBridges(account, (sessionId, status) => {
        if (!window.isDestroyed())
          window.webContents.send('local-acpc-bridge-change', { sessionId, status })
      }),
    onClosed,
  })
  const { entryFor } = folders

  installLocalStreams(entryFor)
  installBridgeRequests(entryFor, account)
  installWindowRequests(entryFor, chooseFolder)

  ipcMain.handle('local-acpc-request', async (event, action: unknown, args: unknown) => {
    const entry = entryFor(event)
    if (entry === null) return refused(403, TEXT.forbidden)
    const built = localRequest(action, args)
    if (built === null) return refused(400, TEXT.invalidRequest)
    try {
      return await entry.sidecar.request(...built)
    } catch (error) {
      return refused(503, error instanceof Error ? error.message : TEXT.localHostUnreachable)
    }
  })

  return {
    open: folders.open,
    cancel: folders.cancel,
    windows: folders.windows,
    close: folders.close,
    command: (command: LocalCommand, window: BaseWindow | undefined) =>
      folders.entryOf(window)?.window.webContents.send('local-acpc-command', command),
  }
}
