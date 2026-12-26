import { createHash } from 'node:crypto'
import { BrowserWindow, type Session, session } from 'electron'
import { openLinksInBrowser } from './outside_links'
import { allowCopyAndSave } from './page_permissions'
import { rememberPlace, windowPlace } from './window_place'

type NavigationEvent = {
  url: string
  isMainFrame?: boolean
  preventDefault: () => void
}

const partitionOf = (origin: string): string =>
  `persist:acpc-remote-${createHash('sha256').update(origin).digest('hex')}`

const prepared = new Map<string, Session>()

export function serverSession(origin: string): Session {
  const known = prepared.get(origin)
  if (known !== undefined) return known
  const pages = session.fromPartition(partitionOf(origin), { cache: false })
  allowCopyAndSave(pages, origin)
  prepared.set(origin, pages)
  return pages
}

function staysOn(origin: string, address: string): boolean {
  if (!URL.canParse(address)) return false
  const target = new URL(address)
  return target.origin === origin && target.username === '' && target.password === ''
}

export function createServerWindow(origin: string, beside?: BrowserWindow): BrowserWindow {
  const window = new BrowserWindow({
    ...windowPlace('server', beside),
    show: false,
    autoHideMenuBar: true,
    webPreferences: {
      session: serverSession(origin),
      sandbox: true,
      contextIsolation: true,
      nodeIntegration: false,
      webSecurity: true,
      webviewTag: false,
    },
  })
  const contents = window.webContents
  const guard = (event: NavigationEvent) => {
    if (!staysOn(origin, event.url)) event.preventDefault()
  }
  rememberPlace(window, 'server')
  openLinksInBrowser(window)
  contents.on('will-navigate', (event) => guard(event as unknown as NavigationEvent))
  contents.on('will-redirect', (event) => {
    const navigation = event as unknown as NavigationEvent
    if (navigation.isMainFrame === true) guard(navigation)
  })
  contents.on('will-attach-webview', (event) => event.preventDefault())
  return window
}
