import path from 'node:path'
import type { IpcMainInvokeEvent } from 'electron'
import { BrowserWindow, session } from 'electron'

import { LAUNCHER_PAGE, ORIGIN, serveLocalAssets } from '../local/local_assets'
import { allowCopyAndSave } from './page_permissions'
import { followTheme, pageAsFrame } from './window_frame'
import { rememberPlace, windowPlace } from './window_place'

type Launcher = {
  start: () => Promise<void>
  show: () => void
  hide: () => void
  askForServer: () => void
  windowFor: (event: IpcMainInvokeEvent) => BrowserWindow | null
}

export function createLauncher({
  mayClose,
  onHidden,
  onClosed,
}: {
  mayClose: () => boolean
  onHidden: () => void
  onClosed: () => void
}): Launcher {
  let window: BrowserWindow | null = null

  const start = async () => {
    const launcherSession = session.fromPartition('acpc-launcher', { cache: false })
    serveLocalAssets(launcherSession)
    allowCopyAndSave(launcherSession, ORIGIN)
    const launcher = new BrowserWindow({
      ...windowPlace('launcher'),
      ...pageAsFrame(),
      webPreferences: {
        session: launcherSession,
        preload: path.join(__dirname, 'launcher_preload.js'),
        sandbox: true,
        contextIsolation: true,
        nodeIntegration: false,
        webSecurity: true,
        webviewTag: false,
      },
    })
    window = launcher
    followTheme(launcher)
    rememberPlace(launcher, 'launcher')
    launcher.webContents.setWindowOpenHandler(() => ({ action: 'deny' }))
    launcher.webContents.on('will-navigate', (event) => event.preventDefault())
    launcher.webContents.on('will-redirect', (event) => event.preventDefault())
    launcher.on('close', (event) => {
      if (mayClose()) return
      event.preventDefault()
      launcher.hide()
      onHidden()
    })
    launcher.on('closed', () => {
      window = null
      onClosed()
    })
    await launcher.loadURL(LAUNCHER_PAGE)
  }

  const show = () => {
    if (window?.isVisible() === false) window.webContents.send('launcher-shown')
    window?.show()
  }

  return {
    start,
    show,
    hide: () => window?.hide(),
    askForServer: () => {
      show()
      window?.webContents.send('launcher-ask-for-server')
    },
    windowFor: (event) =>
      window !== null &&
      !window.isDestroyed() &&
      event.sender === window.webContents &&
      event.senderFrame !== null &&
      event.senderFrame === window.webContents.mainFrame &&
      event.senderFrame.url === LAUNCHER_PAGE
        ? window
        : null,
  }
}
