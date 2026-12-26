import type { IpcMainInvokeEvent } from 'electron'
import { ipcMain } from 'electron'

import type { LocalEntry } from '../local/open_folders'
import { STRINGS } from '../strings'
import type { RemoteAccounts } from './remote_account'
import { forgetAllShared } from './shared_sessions'
import { createSignIn } from './sign_in'

const FORBIDDEN = { ok: false, error: STRINGS.localMode.forbidden }

export function installBridgeRequests(
  entryFor: (event: IpcMainInvokeEvent) => LocalEntry | null,
  account: RemoteAccounts,
): void {
  const signIn = createSignIn(account)

  ipcMain.handle('local-acpc-bridge-account', async (event) =>
    entryFor(event) === null ? null : account.shown(),
  )
  ipcMain.handle('local-acpc-bridge-send-code', async (event, address: unknown, email: unknown) =>
    entryFor(event) === null ? FORBIDDEN : signIn.sendCode(address, email),
  )
  ipcMain.handle(
    'local-acpc-bridge-sign-in',
    async (event, address: unknown, email: unknown, code: unknown) =>
      entryFor(event) === null ? FORBIDDEN : signIn.withCode(address, email, code),
  )
  ipcMain.handle('local-acpc-bridge-use-token', async (event, address: unknown, token: unknown) =>
    entryFor(event) === null ? FORBIDDEN : signIn.withToken(address, token),
  )
  ipcMain.handle('local-acpc-bridge-sign-out', async (event) => {
    if (entryFor(event) === null) return false
    account.forget()
    forgetAllShared()
    return true
  })
  ipcMain.handle(
    'local-acpc-bridge-connect',
    async (event, sessionId: unknown, harness: unknown) => {
      const entry = entryFor(event)
      if (entry === null) return FORBIDDEN
      if (typeof sessionId !== 'string')
        return { ok: false, error: STRINGS.localMode.invalidSession }
      const { sidecar, paths, bridges } = entry
      return bridges.connect({ sidecar, workspace: paths.workspace, sessionId, harness })
    },
  )
  ipcMain.handle('local-acpc-bridge-status', async (event, sessionId: unknown) =>
    typeof sessionId === 'string' ? (entryFor(event)?.bridges.status(sessionId) ?? null) : null,
  )
  ipcMain.handle(
    'local-acpc-bridge-disconnect',
    async (event, sessionId: unknown) =>
      typeof sessionId === 'string' && entryFor(event)?.bridges.stop(sessionId) === true,
  )
}
