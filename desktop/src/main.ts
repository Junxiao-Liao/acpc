import path from 'node:path'
import { pathToFileURL } from 'node:url'
import type { IpcMainInvokeEvent } from 'electron'
import { app, BrowserWindow, ipcMain } from 'electron'
import { sweepCloudCacheTempFiles } from './cloud_cache_store'
import { registerLocalScheme } from './local_assets'
import { installLocalMode } from './local_mode'
import { remoteOrigin } from './remote_origin'
import { createRemoteWindow } from './remote_window'
import { STRINGS } from './strings'

registerLocalScheme()

const launcherPath = path.join(__dirname, '..', 'assets', 'launcher.html')
const launcherUrl = pathToFileURL(launcherPath).href
let launcher: BrowserWindow | null = null
let remote: BrowserWindow | null = null
let quitting = false

function launcherForEvent(event: IpcMainInvokeEvent): BrowserWindow | null {
  if (quitting || launcher === null || launcher.isDestroyed()) return null
  if (
    event.sender !== launcher.webContents ||
    event.senderFrame === null ||
    event.senderFrame !== launcher.webContents.mainFrame ||
    event.senderFrame.url !== launcherUrl
  ) {
    return null
  }
  return launcher
}

const localMode = installLocalMode(launcherForEvent)

let readyToQuit = false
app.on('before-quit', (event) => {
  if (readyToQuit) return
  event.preventDefault()
  if (quitting) return
  quitting = true
  void localMode.close().finally(() => {
    readyToQuit = true
    app.quit()
  })
})
app.on('window-all-closed', () => {
  app.quit()
})

ipcMain.handle('launcher-strings', (event) => {
  if (launcherForEvent(event) === null) return null
  return STRINGS.launcher
})

ipcMain.handle('open-hosted-acpc', async (event, value: unknown) => {
  if (launcherForEvent(event) === null) return STRINGS.hostedWindow.windowCannotOpenServer
  if (remote !== null) return STRINGS.hostedWindow.alreadyOpen
  const origin = remoteOrigin(value)
  if (origin === null) return STRINGS.hostedWindow.invalidOrigin
  const window = createRemoteWindow(origin)
  remote = window
  window.on('closed', () => {
    remote = null
    if (!quitting && launcher !== null && !launcher.isDestroyed()) launcher.show()
  })
  try {
    await window.loadURL(origin)
    if (quitting || window.isDestroyed()) return STRINGS.hostedWindow.windowClosed
    window.show()
    if (launcher !== null && !launcher.isDestroyed()) launcher.hide()
    return null
  } catch {
    if (!window.isDestroyed()) window.destroy()
    return STRINGS.hostedWindow.openFailed
  }
})

app
  .whenReady()
  .then(async () => {
    sweepCloudCacheTempFiles()
    launcher = new BrowserWindow({
      width: 540,
      height: 590,
      autoHideMenuBar: true,
      webPreferences: {
        preload: path.join(__dirname, 'launcher_preload.js'),
        sandbox: true,
        contextIsolation: true,
        nodeIntegration: false,
        webSecurity: true,
      },
    })
    launcher.webContents.setWindowOpenHandler(() => ({ action: 'deny' }))
    launcher.webContents.on('will-navigate', (event) => event.preventDefault())
    launcher.webContents.on('will-redirect', (event) => event.preventDefault())
    launcher.on('closed', () => {
      launcher = null
      app.quit()
    })
    await launcher.loadFile(launcherPath)
  })
  .catch(() => {
    process.exitCode = 1
    app.quit()
  })
