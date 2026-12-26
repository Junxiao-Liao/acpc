import type { Dispatch, RefObject, SetStateAction } from 'react'
import { useCallback, useEffect, useRef, useState } from 'react'
import { draftKey, purgeDrafts } from '../../features/conversation/useDraft'
import { goTo } from '../../features/navigation/useRoute'
import { useHosted } from '../auth/store'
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

  const conversationClosed = useCallback(
    (id: string) => {
      purgeDrafts(draftKey(email ?? 'hosted', 'secret', id))
      setSecrets((known) => without(known, id))
      setWorks((known) => known?.filter((item) => item.id !== id) ?? null)
      const current = useHosted.getState().active
      if (current !== null && current.id === id) {
        useHosted.getState().select(null)
        goTo({ page: current.kind === 'work' ? 'sessions' : 'new' }, { replace: true })
      }
    },
    [email, setWorks],
  )

  return { secrets, addSecret, refreshSecrets, conversationClosed }
}
