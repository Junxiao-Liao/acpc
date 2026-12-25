import type { RemoteAccount } from '../api'

export const NO_ACCOUNT: RemoteAccount = { address: '', email: '', hasToken: false }

export async function readAccount(): Promise<RemoteAccount> {
  try {
    return (await window.acpcLocal?.remoteAccount()) ?? NO_ACCOUNT
  } catch {
    return NO_ACCOUNT
  }
}

export const hostOf = (address: string): string => address.replace(/^https:\/\//, '')
