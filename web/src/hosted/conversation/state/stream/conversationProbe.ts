import { fetchEvents, HostedError, session } from '../../../catalog/api'
import type { Conversation } from '../../../types'
import type { Ref } from '../conversationActionTypes'

type ProbeOptions = {
  kind: Conversation['kind']
  id: string
  cursor: number
  signal: AbortSignal
  alive: () => boolean
  probeRef: Ref<{ at: number; active: boolean }>
  setIdentity: (identity: null) => void
  markClosed: () => void
}

export function probeConversation({
  kind,
  id,
  cursor,
  signal,
  alive,
  probeRef,
  setIdentity,
  markClosed,
}: ProbeOptions) {
  const now = Date.now()
  if (probeRef.current.active || now - probeRef.current.at < 1000) return
  probeRef.current = { at: now, active: true }
  const checks: Promise<unknown>[] = [
    session(signal).catch((error: unknown) => {
      if (!alive()) return
      if (error instanceof HostedError && error.status === 401) setIdentity(null)
    }),
  ]
  if (kind === 'secret' || kind === 'work') {
    checks.push(
      fetchEvents({ kind, id }, cursor, signal).catch((error: unknown) => {
        if (!alive()) return
        if (error instanceof HostedError && (error.status === 404 || error.status === 410))
          markClosed()
      }),
    )
  }
  void Promise.allSettled(checks).finally(() => {
    if (alive()) probeRef.current.active = false
  })
}
