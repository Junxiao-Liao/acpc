const { randomUUID } = require('node:crypto')
const { BrowserWindow, session } = require('electron')
const { syncFromRemoteSession } = require('./cloud_cache.cjs')

function createRemoteWindow(origin) {
  const remoteSession = session.fromPartition(`acpc-remote-${randomUUID()}`, { cache: false })
  remoteSession.setPermissionCheckHandler(() => false)
  remoteSession.setPermissionRequestHandler((_contents, _permission, reply) => reply(false))
  remoteSession.on('will-download', (event) => event.preventDefault())
  let lastSync = 0
  remoteSession.webRequest.onCompleted({ urls: [`${origin}/api/cloud/*`] }, (details) => {
    const now = Date.now()
    if (details.statusCode >= 200 && details.statusCode < 300 && now - lastSync > 3000) {
      lastSync = now
      void syncFromRemoteSession(remoteSession, origin)
    }
  })
  const window = new BrowserWindow({
    width: 1200,
    height: 820,
    show: false,
    autoHideMenuBar: true,
    webPreferences: {
      session: remoteSession,
      sandbox: true,
      contextIsolation: true,
      nodeIntegration: false,
      webSecurity: true,
      webviewTag: false,
    },
  })
  const contents = window.webContents
  const guard = (event) => {
    const target = URL.parse(event.url)
    if (target?.protocol !== 'https:' || target.origin !== origin || target.username || target.password) event.preventDefault()
  }
  contents.setWindowOpenHandler(() => ({ action: 'deny' }))
  contents.on('will-navigate', guard)
  contents.on('will-redirect', (event) => { if (event.isMainFrame) guard(event) })
  contents.on('will-attach-webview', (event) => event.preventDefault())
  window.once('closed', () => {
    void remoteSession.clearStorageData().catch(() => {})
  })
  return window
}

module.exports = { createRemoteWindow }
