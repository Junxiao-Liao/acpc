import type { Dispatch, RefObject, SetStateAction } from 'react'
import { useState } from 'react'
import { purgeDrafts } from '../../features/conversation/useDraft'
import { useActivity } from '../../features/frame/activity'
import { goTo } from '../../features/navigation/useRoute'
import { STRINGS } from '../../strings'
import { unsubscribePush } from '../auth/push'
import { createHostedWork, createSecret, HostedError, logout } from '../catalog/api'
import type { Conversation, Identity, RemoteWorkSummary } from '../types'
import { workConversation } from './conversationRoutes'
import { useOpenConversation } from './useRoutedConversation'
import { workspaceActionFailure } from './workspaceActionFailure'

type WorkspaceConversationActionsOptions = {
  identity: Identity | null
  lifetime: RefObject<AbortController | null>
  setIdentity: (identity: Identity | null) => void
  setCatalogNotice: (problem: string | null) => void
  secret: Conversation | null
  setSecret: Dispatch<SetStateAction<Conversation | null>>
  beginPending: () => boolean
  endPending: () => void
  refreshWorks: () => Promise<RemoteWorkSummary[]>
}

export function useWorkspaceConversationActions({
  identity,
  lifetime,
  setIdentity,
  setCatalogNotice,
  secret,
  setSecret,
  beginPending,
  endPending,
  refreshWorks,
}: WorkspaceConversationActionsOptions) {
  const [signingOut, setSigningOut] = useState(false)
  const openConversation = useOpenConversation()

  const clearIdentity = () => {
    purgeDrafts(`${identity?.email ?? 'hosted'}\n`)
    useActivity.getState().clear()
    goTo({ page: 'new' }, { replace: true })
    setIdentity(null)
  }

  const handleSignOutError = (error: unknown) => {
    if (error instanceof HostedError && error.status === 401) clearIdentity()
    else setCatalogNotice(STRINGS.errors.hosted.signOut)
  }

  const signOut = async () => {
    if (signingOut) return
    setSigningOut(true)
    setCatalogNotice(null)
    const signal = lifetime.current?.signal
    try {
      await logout(signal)
      void unsubscribePush().catch(() => {})
      if (!signal?.aborted) clearIdentity()
    } catch (error) {
      if (!signal?.aborted) handleSignOutError(error)
    } finally {
      if (!signal?.aborted) setSigningOut(false)
    }
  }

  const startSecret = async () => {
    const signal = lifetime.current?.signal
    if (signal === undefined || signal.aborted || secret !== null || !beginPending()) return
    try {
      const created = await createSecret(signal)
      if (signal.aborted) return
      const conversation = {
        kind: 'secret' as const,
        id: created.id,
        title: STRINGS.frame.temporary,
        expires_at_ms: created.expires_at_ms,
      }
      setSecret(conversation)
      openConversation(conversation, { replace: true })
    } catch (error) {
      if (!signal.aborted) goTo({ page: 'new' }, { replace: true })
      workspaceActionFailure(
        error,
        STRINGS.errors.hosted.createSecretChat,
        signal,
        setIdentity,
        setCatalogNotice,
      )
    } finally {
      endPending()
    }
  }

  const startHostedWork = async () => {
    const signal = lifetime.current?.signal
    if (signal === undefined || signal.aborted || !beginPending()) return
    try {
      const created = await createHostedWork(STRINGS.frame.session, signal)
      if (signal.aborted) return
      await refreshWorks()
      openConversation(workConversation(created))
    } catch (error) {
      workspaceActionFailure(
        error,
        STRINGS.errors.hosted.startHostedWork,
        signal,
        setIdentity,
        setCatalogNotice,
      )
    } finally {
      endPending()
    }
  }

  return { signingOut, signOut, startSecret, startHostedWork }
}
