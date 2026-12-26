import { useCallback, useEffect, useState } from 'react'
import type { ShowMessage } from '../../interface/overlays/Toast'
import { STRINGS } from '../../strings'
import type { useAttention } from '../conversation/useAttention'
import type { AttentionItem, Chat, Conversation, RemoteWorkSummary, SecretSummary } from '../types'
import { secretConversation, workConversation } from './conversationRoutes'

type WorkspaceAttentionOptions = {
  lifetime: { current: AbortController | null }
  attentionApi: ReturnType<typeof useAttention>
  chats: Chat[] | null
  works: RemoteWorkSummary[] | null
  secrets: SecretSummary[] | null
  refreshWorks: () => Promise<RemoteWorkSummary[]>
  openConversation: (conversation: Conversation) => void
  toast: ShowMessage
  setCatalogNotice: (problem: string | null) => void
}

async function resolveAttentionConversation(
  item: AttentionItem,
  { works, secrets, chats }: Pick<WorkspaceAttentionOptions, 'works' | 'secrets' | 'chats'>,
  signal: AbortSignal | undefined,
  refreshWorks: () => Promise<RemoteWorkSummary[]>,
): Promise<Conversation | null> {
  if (item.kind === 'work') {
    const known = works?.find((entry) => entry.id === item.id)
    const work = known ?? (await refreshWorks()).find((entry) => entry.id === item.id)
    return signal?.aborted || work === undefined ? null : workConversation(work)
  }
  if (item.kind === 'secret') {
    const known = secrets?.find((entry) => entry.id === item.id)
    return secretConversation(known ?? { id: item.id, title: null })
  }
  const chat = chats?.find((entry) => entry.id === item.id)
  return {
    kind: 'cloud',
    id: item.id,
    title: chat?.title ?? STRINGS.works.hostedWorkspace.savedChat,
  }
}

export function useWorkspaceAttention({
  lifetime,
  attentionApi,
  chats,
  works,
  secrets,
  refreshWorks,
  openConversation,
  toast,
  setCatalogNotice,
}: WorkspaceAttentionOptions) {
  const [attentionFocus, setAttentionFocus] = useState<{
    conversationId: string
    decisionId: string
  } | null>(null)

  const openAttention = useCallback(
    async (decisionId: string) => {
      const signal = lifetime.current?.signal
      setCatalogNotice(null)
      const valid = await attentionApi.refresh()
      if (signal?.aborted) return
      const item = valid.find((entry) => entry.decision_id === decisionId)
      if (item === undefined) {
        toast(STRINGS.works.hostedWorkspace.requestNoLongerPending)
        return
      }
      const conversation = await resolveAttentionConversation(
        item,
        { works, secrets, chats },
        signal,
        refreshWorks,
      )
      if (signal?.aborted) return
      if (conversation === null) {
        setCatalogNotice(STRINGS.works.hostedWorkspace.sessionUnreachable)
        return
      }
      setAttentionFocus({ conversationId: conversation.id, decisionId: item.decision_id })
      openConversation(conversation)
    },
    [
      attentionApi,
      chats,
      lifetime,
      openConversation,
      refreshWorks,
      secrets,
      toast,
      setCatalogNotice,
      works,
    ],
  )

  useEffect(() => {
    if (attentionApi.notificationDecision !== null) {
      void openAttention(attentionApi.notificationDecision)
      attentionApi.clearNotificationDecision()
    }
  }, [attentionApi, openAttention])

  return {
    attentionFocus,
    clearAttentionFocus: () => setAttentionFocus(null),
    openAttention,
  }
}
