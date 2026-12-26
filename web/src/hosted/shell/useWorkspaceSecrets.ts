import type { Dispatch, RefObject, SetStateAction } from 'react'
import { useCallback, useEffect, useRef, useState } from 'react'
import { draftKey, purgeDrafts } from '../../features/conversation/useDraft'
import { parseRoute } from '../../features/navigation/routes'
import { goTo } from '../../features/navigation/useRoute'
import { HostedError, listSecrets } from '../catalog/api'
import type { RemoteWorkSummary, SecretSummary } from '../types'

type WorkspaceSecretsOptions = {
  email: string | undefined
  lifetime: RefObject<AbortController | null>
  setWorks: Dispatch<SetStateAction<RemoteWorkSummary[] | null>>
}

const without = (secrets: SecretSummary[] | null, id: string) =>
  secrets?.filter((secret) => secret.id !== id) ?? null

export function useWorkspaceSecrets({ email, lifetime, setWorks }: WorkspaceSecretsOptions) {
  const [secrets, setSecrets] = useState<SecretSummary[] | null>(null)
  const newestRequest = useRef(0)

  const refreshSecrets = useCallback(async () => {
    const signal = lifetime.current?.signal
    newestRequest.current += 1
    const request = newestRequest.current
    try {
      const running = await listSecrets(signal)
      if (!signal?.aborted && request === newestRequest.current) setSecrets(running)
    } catch (error) {
      const notOffered = error instanceof HostedError && error.status === 404
      if (!signal?.aborted && notOffered) setSecrets((known) => known ?? [])
    }
  }, [lifetime])

  useEffect(() => {
    void refreshSecrets()
  }, [refreshSecrets])

  const addSecret = useCallback(
    (id: string) => {
      setSecrets((known) => [{ id, title: null }, ...(without(known, id) ?? [])])
      void refreshSecrets()
    },
    [refreshSecrets],
  )

  const forgetConversation = useCallback(
    (id: string) => {
      purgeDrafts(draftKey(email ?? 'hosted', 'secret', id))
      setSecrets((known) => without(known, id))
      setWorks((known) => known?.filter((item) => item.id !== id) ?? null)
    },
    [email, setWorks],
  )

  const conversationClosed = useCallback(
    (id: string) => {
      forgetConversation(id)
      const shown = parseRoute(window.location.hash)
      if ('id' in shown && shown.id === id)
        goTo({ page: shown.page === 'session' ? 'sessions' : 'new' }, { replace: true })
    },
    [forgetConversation],
  )

  return { secrets, addSecret, refreshSecrets, forgetConversation, conversationClosed }
}
