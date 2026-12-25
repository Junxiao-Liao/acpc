import type { IpcMainInvokeEvent } from 'electron'
import { ipcMain } from 'electron'

import type { LocalEntry } from '../local/local_mode'
import { STRINGS } from '../strings'
import { type BridgeStatus, createLocalBridges } from './bridges'
import { createRemoteAccount } from './remote_account'
import { createSignIn } from './sign_in'

type BridgeChange = { sessionId: string; status: BridgeStatus | null }

const FORBIDDEN = { ok: false, error: STRINGS.localMode.forbidden }

export function installBridgeRequests(
  entryFor: (event: IpcMainInvokeEvent) => LocalEntry | null,
  onChange: (change: BridgeChange) => void,
): () => void {
  const account = createRemoteAccount()
  const signIn = createSignIn(account)
  const bridges = createLocalBridges(account, (sessionId, status) =>
    onChange({ sessionId, status }),
  )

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
    return true
  })
  ipcMain.handle(
    'local-acpc-bridge-connect',
    async (event, sessionId: unknown, harness: unknown) => {
      const entry = entryFor(event)
      if (entry === null) return FORBIDDEN
      if (typeof sessionId !== 'string')
        return { ok: false, error: STRINGS.localMode.invalidSession }
      const { sidecar, workspace } = entry
      return bridges.connect({ sidecar, workspace, sessionId, harness })
    },
  )
  ipcMain.handle('local-acpc-bridge-status', async (event, sessionId: unknown) =>
    entryFor(event) === null || typeof sessionId !== 'string' ? null : bridges.status(sessionId),
  )
  ipcMain.handle(
    'local-acpc-bridge-disconnect',
    async (event, sessionId: unknown) =>
      entryFor(event) !== null && typeof sessionId === 'string' && bridges.disconnect(sessionId),
  )

  return bridges.closeAll
}
