import { useState } from 'react'
import type { Dispatch, RefObject, SetStateAction } from 'react'

import { createHostedWork, createSecret, logout, HostedError } from '../catalog/api'
import type { Conversation, Identity, RemoteWorkSummary } from '../types'
import { workspaceActionFailure } from './workspaceActionFailure'
import { purgeDrafts } from '../../features/conversation/useDraft'
import { STRINGS } from '../../strings'

type WorkspaceConversationActionsOptions = {
  identity: Identity | null
  lifetime: RefObject<AbortController | null>
  setIdentity: (identity: Identity | null) => void
  setCatalogNotice: Dispatch<SetStateAction<string | null>>
  select: (active: Conversation | null) => void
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
  select,
  secret,
  setSecret,
  beginPending,
  endPending,
  refreshWorks,
}: WorkspaceConversationActionsOptions) {
  const [signingOut, setSigningOut] = useState(false)

  const signOut = async () => {
    if (signingOut) return
    setSigningOut(true)
    const signal = lifetime.current?.signal
    try {
      await logout(signal)
      if (signal?.aborted) return
      purgeDrafts(`${identity?.email ?? 'hosted'}\n`)
      setIdentity(null)
    } catch (error) {
      if (signal?.aborted) return
      if (error instanceof HostedError && error.status === 401) {
        purgeDrafts(`${identity?.email ?? 'hosted'}\n`)
        setIdentity(null)
      } else setCatalogNotice(STRINGS.errors.hosted.signOut)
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
      const conversation = { kind: 'secret' as const, id: created.id, title: STRINGS.works.hostedWorkspace.secretChat, expires_at_ms: created.expires_at_ms }
      setSecret(conversation)
      select(conversation)
    } catch (error) {
      workspaceActionFailure(error, STRINGS.errors.hosted.createSecretChat, signal, setIdentity, setCatalogNotice)
    } finally {
      endPending()
    }
  }

  const startHostedWork = async () => {
    const signal = lifetime.current?.signal
    if (signal === undefined || signal.aborted || !beginPending()) return
    try {
      const created = await createHostedWork(STRINGS.works.hostedWorkspace.hostedAgenticWork, signal)
      if (signal.aborted) return
      await refreshWorks()
      select({
        kind: 'work',
        id: created.id,
        title: created.title,
        origin: created.origin,
        harness: created.harness,
        cwd: created.cwd,
        controls: created.controls,
        bridge_capabilities: created.bridge_capabilities,
      })
    } catch (error) {
      workspaceActionFailure(error, STRINGS.errors.hosted.startHostedWork, signal, setIdentity, setCatalogNotice)
    } finally {
      endPending()
    }
  }

  return { signingOut, signOut, startSecret, startHostedWork }
}
