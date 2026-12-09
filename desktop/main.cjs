const path = require('node:path')
const { pathToFileURL } = require('node:url')
const { app, BrowserWindow, ipcMain } = require('electron')
const { remoteOrigin } = require('./remote_origin.cjs')
const { createRemoteWindow } = require('./remote_window.cjs')
const { installLocalMode } = require('./local_mode.cjs')
const { registerLocalScheme } = require('./local_assets.cjs')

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

ipcMain.handle('open-hosted-acpc', async (event, value) => {
  if (launcherForEvent(event) === null) return 'This window cannot open a server.'
  if (remote !== null) return 'A hosted window is already open.'
  const origin = remoteOrigin(value)
  if (origin === null) return 'Enter an HTTPS server origin, without a path or credentials.'
  const window = createRemoteWindow(origin)
  remote = window
  window.on('closed', () => {
    remote = null
    if (!quitting && launcher !== null && !launcher.isDestroyed()) launcher.show()
  })
  try {
    await window.loadURL(origin)
    if (quitting || window.isDestroyed()) return 'The hosted window closed.'
    window.show()
    if (launcher !== null && !launcher.isDestroyed()) launcher.hide()
    return null
  } catch {
    if (!window.isDestroyed()) window.destroy()
    return 'Could not open the server. Check its address and HTTPS certificate.'
  }
})

app.whenReady().then(async () => {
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
