import type { BrowserWindow } from 'electron'

import { firstOf, remember, remembered } from '../remembered'
import { remoteOrigin } from '../remote_origin'
import { STRINGS } from '../strings'
import { createServerWindow, serverSession } from './server_window'

const TEXT = STRINGS.serverWindow

const forgetPages = (origin: string): Promise<void> => serverSession(origin).clearStorageData()

type OpenServer = { window: BrowserWindow; opened: Promise<string | null>; shown: boolean }

export function createServerWindows(onClosed: () => void) {
  const servers = new Map<string, OpenServer>()

  const load = async (window: BrowserWindow, origin: string): Promise<string | null> => {
    try {
      await window.loadURL(origin)
      remember({ servers: firstOf(origin, remembered().servers) })
      return null
    } catch {
      if (window.isDestroyed()) return null
      window.destroy()
      return TEXT.openFailed
    }
  }

  const start = (origin: string): OpenServer => {
    const window = createServerWindow(origin, [...servers.values()].at(-1)?.window)
    const server = { window, opened: load(window, origin), shown: false }
    servers.set(origin, server)
    window.on('closed', () => {
      servers.delete(origin)
      if (!remembered().servers.includes(origin)) void forgetPages(origin).catch(() => {})
      onClosed()
    })
    return server
  }

  return {
    connect: async (address: unknown): Promise<string | null> => {
      const origin = remoteOrigin(address)
      if (origin === null) return TEXT.invalidAddress
      const server = servers.get(origin) ?? start(origin)
      const problem = await server.opened
      if (problem === null && !server.window.isDestroyed()) {
        server.shown = true
        server.window.show()
      }
      return problem
    },
    forget: async (origin: string): Promise<void> => {
      if (!servers.has(origin)) await forgetPages(origin)
    },
    cancel: () => {
      for (const { window, shown } of [...servers.values()]) if (!shown) window.destroy()
    },
    windows: () =>
      [...servers.values()].flatMap(({ window, shown }) =>
        shown && !window.isDestroyed() ? [window] : [],
      ),
  }
}
