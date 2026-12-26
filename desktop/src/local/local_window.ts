import path from 'node:path'
import type { Session } from 'electron'
import { BrowserWindow } from 'electron'

import { openLinksInBrowser } from '../windows/outside_links'
import { followTheme, pageAsFrame } from '../windows/window_frame'
import { rememberPlace, windowPlace } from '../windows/window_place'

export function createLocalWindow(localSession: Session, beside?: BrowserWindow): BrowserWindow {
  const window = new BrowserWindow({
    ...windowPlace('local', beside),
    ...pageAsFrame(),
    show: false,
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
  followTheme(window)
  rememberPlace(window, 'local')
  openLinksInBrowser(window, { askFirst: false })
  window.webContents.on('will-navigate', (event) => event.preventDefault())
  window.webContents.on('will-redirect', (event) => event.preventDefault())
  window.webContents.on('will-attach-webview', (event) => event.preventDefault())
  return window
}
