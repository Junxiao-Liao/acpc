import { type BrowserWindow, type InputEvent, shell } from 'electron'

const PROTOCOLS: readonly string[] = ['https:', 'http:', 'mailto:']
const ACTS: readonly InputEvent['type'][] = ['mouseUp', 'rawKeyDown', 'keyDown', 'gestureTap']
const ACT_LASTS_MS = 5_000

function outsideAddress(address: string): string | null {
  if (!URL.canParse(address)) return null
  const { protocol, username, password, href } = new URL(address)
  return PROTOCOLS.includes(protocol) && username === '' && password === '' ? href : null
}

export function openLinksInBrowser({ webContents }: BrowserWindow): void {
  let actedAt = Number.NEGATIVE_INFINITY
  webContents.on('input-event', (_event, { type }) => {
    if (ACTS.includes(type)) actedAt = performance.now()
  })
  webContents.setWindowOpenHandler(({ url }) => {
    const address = outsideAddress(url)
    if (address !== null && performance.now() - actedAt < ACT_LASTS_MS) {
      actedAt = Number.NEGATIVE_INFINITY
      void shell.openExternal(address).catch(() => {})
    }
    return { action: 'deny' }
  })
}
