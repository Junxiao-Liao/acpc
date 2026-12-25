import type { Dispatch, SetStateAction } from 'react'
import { useCallback, useEffect, useState } from 'react'
import { draftKey, purgeDrafts } from '../../features/conversation/useDraft'
import { goTo } from '../../features/navigation/useRoute'
import { useHosted } from '../auth/store'
import type { Conversation, RemoteWorkSummary } from '../types'

type WorkspaceSecretLifecycleOptions = {
  email: string | undefined
  setWorks: Dispatch<SetStateAction<RemoteWorkSummary[] | null>>
}

export function useWorkspaceSecretLifecycle({ email, setWorks }: WorkspaceSecretLifecycleOptions) {
  const [secret, setSecret] = useState<Conversation | null>(null)
  const conversationClosed = useCallback(
    (id: string) => {
      const current = useHosted.getState().active
      const wasSecret = secret?.id === id || (current?.id === id && current.kind === 'secret')
      if (wasSecret) purgeDrafts(draftKey(email ?? 'hosted', 'secret', id))
      setSecret((existing) => (existing?.id === id ? null : existing))
      setWorks((currentWorks) => currentWorks?.filter((item) => item.id !== id) ?? null)
      if (current !== null && current.id === id) {
        useHosted.getState().select(null)
        goTo({ page: current.kind === 'work' ? 'sessions' : 'new' }, { replace: true })
      }
    },
    [email, secret?.id, setWorks],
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
