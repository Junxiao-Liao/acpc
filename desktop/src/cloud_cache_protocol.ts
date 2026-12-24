import type { Session } from 'electron'

import { STRINGS } from './strings'

type FetchReply = { status: number; data: unknown }
type SessionRead = { kind: 'unauthorized' } | { kind: 'error' } | { kind: 'ok'; email: string }

export function parseUrl(value: string): URL | null {
  try {
    return new URL(value)
  } catch {
    return null
  }
}

function redirected(response: Response): boolean {
  return response.type === 'opaqueredirect' || (response.status >= 300 && response.status < 400)
}

export function createCloudCacheClient(
  remoteSession: Session,
  origin: string,
  requestTag: string,
): {
  fetchJson: (suffix: string) => Promise<FetchReply>
  readSession: () => Promise<SessionRead>
} {
  const tagged = (suffix: string) => {
    const url = new URL(suffix, origin)
    url.searchParams.set('desktop_cache', requestTag)
    return url.href
  }
  const fetchJson = async (suffix: string): Promise<FetchReply> => {
    const response = await remoteSession.fetch(tagged(suffix), {
      cache: 'no-store',
      credentials: 'include',
      redirect: 'manual',
    })
    if (redirected(response)) throw new Error(STRINGS.cloudCache.unexpectedRedirect)
    if (!response.ok) return { status: response.status, data: null }
    return { status: response.status, data: await response.json() }
  }
  const readSession = async (): Promise<SessionRead> => {
    try {
      const reply = await fetchJson('/api/auth/session')
      if (reply.status === 401) return { kind: 'unauthorized' }
      if (reply.status !== 200 || typeof reply.data !== 'object' || reply.data === null) {
        return { kind: 'error' }
      }
      const email = (reply.data as { email?: unknown }).email
      return typeof email === 'string' && email !== '' ? { kind: 'ok', email } : { kind: 'error' }
    } catch {
      return { kind: 'error' }
    }
  }
  return { fetchJson, readSession }
}
