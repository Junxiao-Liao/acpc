import { randomUUID } from 'node:crypto'
import { BrowserWindow, session } from 'electron'
import { createCloudCache } from '../cloud_cache_sync'
import { openLinksInBrowser } from './outside_links'
import { allowCopyAndSave } from './page_permissions'
import { rememberPlace, windowPlace } from './window_place'

type NavigationEvent = {
  url: string
  isMainFrame?: boolean
  preventDefault: () => void
}

export function createServerWindow(origin: string, beside?: BrowserWindow): BrowserWindow {
  const remoteSession = session.fromPartition(`acpc-remote-${randomUUID()}`, { cache: false })
  allowCopyAndSave(remoteSession, origin)
  const cache = createCloudCache(remoteSession, origin)
  const window = new BrowserWindow({
    ...windowPlace('server', beside),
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
  const guard = (event: NavigationEvent) => {
    let target: URL | null = null
    try {
      target = new URL(event.url)
    } catch {}
    if (
      target?.protocol !== 'https:' ||
      target.origin !== origin ||
      target.username !== '' ||
      target.password !== ''
    )
      event.preventDefault()
  }
  rememberPlace(window, 'server')
  openLinksInBrowser(window, { askFirst: true })
  contents.on('will-navigate', (event) => guard(event as unknown as NavigationEvent))
  contents.on('will-redirect', (event) => {
    const navigation = event as unknown as NavigationEvent
    if (navigation.isMainFrame === true) guard(navigation)
  })
  contents.on('will-attach-webview', (event) => event.preventDefault())
  window.once('closed', () => {
    cache.invalidate()
    void remoteSession.clearStorageData().catch(() => {})
  })
  return window
}
