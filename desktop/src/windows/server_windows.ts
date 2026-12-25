import type { BrowserWindow } from 'electron'

import { firstOf, remember, remembered } from '../remembered'
import { remoteOrigin } from '../remote_origin'
import { STRINGS } from '../strings'
import { createServerWindow } from './server_window'

const TEXT = STRINGS.serverWindow

type ServerWindows = {
  connect: (address: unknown) => Promise<string | null>
  window: () => BrowserWindow | null
}

export function createServerWindows(onClosed: () => void): ServerWindows {
  let open: { window: BrowserWindow; origin: string } | null = null

  const connect = async (address: unknown): Promise<string | null> => {
    const origin = remoteOrigin(address)
    if (origin === null) return TEXT.invalidAddress
    if (open?.origin === origin) {
      open.window.show()
      return null
    }
    const window = createServerWindow(origin)
    const previous = open?.window
    open = { window, origin }
    window.on('closed', () => {
      if (open?.window === window) open = null
      onClosed()
    })
    try {
      await window.loadURL(origin)
      window.show()
      previous?.close()
      remember({ servers: firstOf(origin, remembered().servers) })
      return null
    } catch {
      if (!window.isDestroyed()) window.destroy()
      return TEXT.openFailed
    }
  }

  return { connect, window: () => open?.window ?? null }
}
