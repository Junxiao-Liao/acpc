import { type BrowserWindow, dialog, shell } from 'electron'

import { STRINGS } from '../strings'

const TEXT = STRINGS.outsideLinks

const OPEN = 0
const CANCEL = 1

function webAddress(address: string): string | null {
  if (!URL.canParse(address)) return null
  const target = new URL(address)
  const isWeb = target.protocol === 'https:' || target.protocol === 'http:'
  return isWeb && target.username === '' && target.password === '' ? target.href : null
}

async function agrees(window: BrowserWindow, address: string): Promise<boolean> {
  const { response } = await dialog.showMessageBox(window, {
    type: 'question',
    message: TEXT.question,
    detail: address,
    buttons: [TEXT.open, TEXT.cancel],
    defaultId: OPEN,
    cancelId: CANCEL,
  })
  return response === OPEN
}

export function openLinksInBrowser(window: BrowserWindow, { askFirst }: { askFirst: boolean }) {
  let asking = false
  const open = async (address: string) => {
    if (asking) return
    asking = true
    try {
      if (!askFirst || (await agrees(window, address))) await shell.openExternal(address)
    } finally {
      asking = false
    }
  }
  window.webContents.setWindowOpenHandler(({ url }) => {
    const address = webAddress(url)
    if (address !== null) void open(address).catch(() => {})
    return { action: 'deny' }
  })
}
