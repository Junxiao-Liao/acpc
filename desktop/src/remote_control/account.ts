import { readFileSync, writeFileSync } from 'node:fs'
import path from 'node:path'
import { app, safeStorage } from 'electron'

export type RemoteAccount = { address: string; token: string }

type StoredAccount = { address?: unknown; token?: unknown }

const accountFile = (): string => path.join(app.getPath('userData'), 'remote-control.json')

const canKeepSecrets = (): boolean =>
  safeStorage.isEncryptionAvailable() &&
  (process.platform !== 'linux' || safeStorage.getSelectedStorageBackend() !== 'basic_text')

function storedAccount(): StoredAccount {
  try {
    const stored: unknown = JSON.parse(readFileSync(accountFile(), 'utf8'))
    return typeof stored === 'object' && stored !== null ? stored : {}
  } catch {
    return {}
  }
}

function decrypted(token: unknown): string {
  if (typeof token !== 'string' || !canKeepSecrets()) return ''
  try {
    return safeStorage.decryptString(Buffer.from(token, 'base64'))
  } catch {
    return ''
  }
}

export function createRemoteAccount(): {
  read: () => RemoteAccount
  remember: (account: RemoteAccount) => void
} {
  let known: RemoteAccount | null = null
  const read = (): RemoteAccount => {
    if (known === null) {
      const { address, token } = storedAccount()
      known = { address: typeof address === 'string' ? address : '', token: decrypted(token) }
    }
    return known
  }
  const remember = (account: RemoteAccount) => {
    known = account
    const secret = canKeepSecrets()
      ? { token: safeStorage.encryptString(account.token).toString('base64') }
      : {}
    try {
      writeFileSync(accountFile(), JSON.stringify({ address: account.address, ...secret }), {
        mode: 0o600,
      })
    } catch {}
  }
  return { read, remember }
}
