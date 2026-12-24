const path = require('node:path')
const { pathToFileURL } = require('node:url')
const { app, BrowserWindow, ipcMain } = require('electron')
const { remoteOrigin } = require('./remote_origin.cjs')
const { createRemoteWindow } = require('./remote_window.cjs')
const { sweepCloudCacheTempFiles } = require('./cloud_cache.cjs')
const { installLocalMode } = require('./local_mode.cjs')
const { registerLocalScheme } = require('./local_assets.cjs')
const { STRINGS } = require('./strings.cjs')

registerLocalScheme()

const launcherPath = path.join(__dirname, 'launcher.html')
const launcherUrl = pathToFileURL(launcherPath).href
let launcher = null
let remote = null
let quitting = false

function launcherForEvent(event) {
  if (quitting || launcher === null || launcher.isDestroyed()) return null
  if (
    event.sender !== launcher.webContents ||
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
app.on('window-all-closed', () => { app.quit() })

ipcMain.handle('launcher-strings', (event) => {
  if (launcherForEvent(event) === null) return null
  return STRINGS.launcher
})

ipcMain.handle('open-hosted-acpc', async (event, value) => {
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

app.whenReady().then(async () => {
  sweepCloudCacheTempFiles()
  launcher = new BrowserWindow({
    width: 540,
    height: 590,
    autoHideMenuBar: true,
    webPreferences: {
      preload: path.join(__dirname, 'launcher_preload.cjs'),
      sandbox: true,
      contextIsolation: true,
      nodeIntegration: false,
      webSecurity: true,
    },
  })
  launcher.webContents.setWindowOpenHandler(() => ({ action: 'deny' }))
  launcher.webContents.on('will-navigate', (event) => event.preventDefault())
  launcher.webContents.on('will-redirect', (event) => event.preventDefault())
  launcher.on('closed', () => { launcher = null; app.quit() })
  await launcher.loadFile(launcherPath)
}).catch(() => {
  process.exitCode = 1
  app.quit()
})
