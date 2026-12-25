import { readFileSync, rmSync, writeFileSync } from 'node:fs'
import path from 'node:path'
import { app, safeStorage } from 'electron'

import { tokenExpired } from './token_expiry'

type RemoteAccount = { address: string; email: string; token: string }

type ShownAccount = { address: string; email: string; hasToken: boolean }

type StoredAccount = Partial<Record<keyof RemoteAccount, unknown>>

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

const text = (value: unknown): string => (typeof value === 'string' ? value : '')

function store(account: RemoteAccount): void {
  const { address, email } = account
  const secret =
    account.token !== '' && canKeepSecrets()
      ? { token: safeStorage.encryptString(account.token).toString('base64') }
      : {}
  try {
    writeFileSync(accountFile(), JSON.stringify({ address, email, ...secret }), { mode: 0o600 })
  } catch {}
}

export function createRemoteAccount() {
  let known: RemoteAccount | null = null
  const read = (): RemoteAccount => {
    if (known === null) {
      const { address, email, token } = storedAccount()
      known = { address: text(address), email: text(email), token: decrypted(token) }
    }
    return tokenExpired(known.token) ? { ...known, token: '' } : known
  }
  const remember = (account: RemoteAccount) => {
    known = account
    store(account)
  }
  return {
    read,
    remember,
    shown: (): ShownAccount => {
      const { address, email, token } = read()
      return { address, email, hasToken: token !== '' }
    },
    forgetToken: () => remember({ ...read(), token: '' }),
    forget: () => {
      known = null
      rmSync(accountFile(), { force: true })
    },
  }
}

export type RemoteAccounts = ReturnType<typeof createRemoteAccount>
