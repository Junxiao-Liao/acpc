import type { Dispatch, SetStateAction } from 'react'
import { useCallback, useEffect, useState } from 'react'
import { draftKey, purgeDrafts } from '../../features/conversation/useDraft'
import { useHosted } from '../auth/store'
import type { Conversation, RemoteWorkSummary } from '../types'

type WorkspaceSecretLifecycleOptions = {
  email: string | undefined
  select: (active: Conversation | null) => void
  setWorks: Dispatch<SetStateAction<RemoteWorkSummary[]>>
}

export function useWorkspaceSecretLifecycle({
  email,
  select,
  setWorks,
}: WorkspaceSecretLifecycleOptions) {
  const [secret, setSecret] = useState<Conversation | null>(null)
  const conversationClosed = useCallback(
    (id: string) => {
      const current = useHosted.getState().active
      const wasSecret = secret?.id === id || (current?.id === id && current.kind === 'secret')
      if (wasSecret) purgeDrafts(draftKey(email ?? 'hosted', 'secret', id))
      setSecret((existing) => (existing?.id === id ? null : existing))
      setWorks((currentWorks) => currentWorks.filter((item) => item.id !== id))
      if (current !== null && current.id === id) select(null)
    },
    [email, secret?.id, select, setWorks],
  )

  useEffect(() => {
    if (secret?.expires_at_ms === undefined) return
    const remaining = secret.expires_at_ms - Date.now()
    const expire = () => {
      purgeDrafts(draftKey(email ?? 'hosted', 'secret', secret.id))
      conversationClosed(secret.id)
    }
    if (remaining <= 0) {
      expire()
      return
    }
    const timer = window.setTimeout(expire, remaining + 100)
    return () => window.clearTimeout(timer)
  }, [conversationClosed, email, secret])

  return { secret, setSecret, conversationClosed }
}
