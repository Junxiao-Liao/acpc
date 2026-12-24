import { useEffect, useState } from 'react'
import { draftKey, purgeDrafts } from '../../features/conversation/useDraft'
import { fetchSecretStatus } from '../catalog/api'
import type { Conversation as Selection } from '../types'

type HostedSecretExpiryOptions = {
  selection: Selection
  identityEmail: string | undefined
  onClosed: (id: string) => void
}

export function useHostedSecretExpiry({
  selection,
  identityEmail,
  onClosed,
}: HostedSecretExpiryOptions) {
  const [expiresAt, setExpiresAt] = useState<number | null>(selection.expires_at_ms ?? null)

  useEffect(() => {
    if (selection.kind !== 'secret') return
    const controller = new AbortController()
    void fetchSecretStatus(selection.id, controller.signal)
      .then((status) => {
        if (!controller.signal.aborted) setExpiresAt(status.expires_at_ms)
      })
      .catch(() => {})
    return () => controller.abort()
  }, [selection.id, selection.kind])

  useEffect(() => {
    if (selection.kind !== 'secret' || expiresAt === null) return
    const remaining = expiresAt - Date.now()
    if (remaining <= 0) {
      purgeDrafts(draftKey(identityEmail ?? 'hosted', selection.kind, selection.id))
      onClosed(selection.id)
      return
    }
    const timer = window.setTimeout(() => {
      purgeDrafts(draftKey(identityEmail ?? 'hosted', selection.kind, selection.id))
      onClosed(selection.id)
    }, remaining + 100)
    return () => window.clearTimeout(timer)
  }, [expiresAt, identityEmail, onClosed, selection.id, selection.kind])

  return expiresAt
}
