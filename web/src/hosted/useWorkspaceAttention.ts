import { useCallback, useEffect, useState } from 'react'
import { STRINGS } from '../strings'
import type { useAttention } from './conversation/useAttention'
import type {
  AttentionItem,
  Chat,
  Conversation as ConversationSelection,
  RemoteWorkSummary,
} from './types'

type WorkspaceAttentionOptions = {
  lifetime: { current: AbortController | null }
  attentionApi: ReturnType<typeof useAttention>
  chats: Chat[] | null
  works: RemoteWorkSummary[]
  secret: ConversationSelection | null
  refreshWorks: () => Promise<RemoteWorkSummary[]>
  select: (conversation: ConversationSelection | null) => void
  setSecret: (secret: ConversationSelection | null) => void
  setCatalogNotice: (updater: string | null | ((current: string | null) => string | null)) => void
}

async function resolveAttentionConversation(
  item: AttentionItem,
  works: RemoteWorkSummary[],
  chats: Chat[] | null,
  signal: AbortSignal | undefined,
  refreshWorks: () => Promise<RemoteWorkSummary[]>,
  setSecret: (secret: ConversationSelection | null) => void,
): Promise<ConversationSelection | null> {
  if (item.kind === 'work') {
    const currentWorks = works.some((work) => work.id === item.id) ? works : await refreshWorks()
    if (signal?.aborted) return null
    const work = currentWorks.find((entry) => entry.id === item.id)
    if (work === undefined) return null
    return {
      kind: 'work',
      id: work.id,
      title: work.title,
      origin: work.origin,
      harness: work.harness,
      cwd: work.cwd,
      controls: work.controls,
      bridge_capabilities: work.bridge_capabilities,
    }
  }
  if (item.kind === 'secret') {
    const conversation: ConversationSelection = {
      kind: 'secret',
      id: item.id,
      title: STRINGS.works.hostedWorkspace.secretChat,
    }
    setSecret(conversation)
    return conversation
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
  secret,
  refreshWorks,
  select,
  setSecret,
  setCatalogNotice,
}: WorkspaceAttentionOptions) {
  const [attentionFocus, setAttentionFocus] = useState<{
    conversationId: string
    decisionId: string
  } | null>(null)
  const [attentionChooserOpen, setAttentionChooserOpen] = useState(false)

  const attentionLabel = useCallback(
    (item: AttentionItem): string => {
      let sessionTitle = item.id.slice(0, 8)
      if (item.kind === 'cloud')
        sessionTitle =
          chats?.find((chat) => chat.id === item.id)?.title ??
          STRINGS.works.hostedWorkspace.savedChatFallback(sessionTitle)
      else if (item.kind === 'work')
        sessionTitle =
          works.find((work) => work.id === item.id)?.title ??
          STRINGS.works.hostedWorkspace.workFallback(sessionTitle)
      else if (item.kind === 'secret')
        sessionTitle =
          secret?.id === item.id ? secret.title : STRINGS.works.hostedWorkspace.secretChat
      return STRINGS.works.hostedWorkspace.attentionLabel(sessionTitle, item.kind, item.type)
    },
    [chats, secret, works],
  )

  const openAttention = useCallback(
    async (decisionId?: string) => {
      const signal = lifetime.current?.signal
      const valid = await attentionApi.refresh()
      if (signal?.aborted) return
      const item =
        decisionId === undefined
          ? valid[0]
          : valid.find((entry) => entry.decision_id === decisionId)
      if (item === undefined) {
        setCatalogNotice(STRINGS.works.hostedWorkspace.requestNoLongerPending)
        return
      }
      if (typeof item.expires_at_ms === 'number' && item.expires_at_ms <= Date.now()) {
        setCatalogNotice(STRINGS.works.hostedWorkspace.secretRequestExpired)
        return
      }
      const conversation = await resolveAttentionConversation(
        item,
        works,
        chats,
        signal,
        refreshWorks,
        setSecret,
      )
      if (signal?.aborted) return
      if (conversation === null) {
        setCatalogNotice(STRINGS.works.hostedWorkspace.sessionUnreachable)
        return
      }
      setAttentionFocus({ conversationId: conversation.id, decisionId: item.decision_id })
      setAttentionChooserOpen(false)
      select(conversation)
    },
    [attentionApi, chats, lifetime, refreshWorks, select, setCatalogNotice, setSecret, works],
  )

  const openAttentionList = useCallback(async () => {
    const signal = lifetime.current?.signal
    const valid = await attentionApi.refresh()
    if (signal?.aborted) return
    if (valid.length === 0) {
      setCatalogNotice(STRINGS.works.hostedWorkspace.noPendingRequests)
      return
    }
    if (valid.length === 1) {
      void openAttention(valid[0].decision_id)
      return
    }
    setAttentionChooserOpen(true)
  }, [attentionApi, lifetime, openAttention, setCatalogNotice])

  useEffect(() => {
    if (attentionApi.notificationDecision !== null) {
      void openAttention(attentionApi.notificationDecision)
      attentionApi.clearNotificationDecision()
    }
  }, [attentionApi, openAttention])

  return {
    attentionFocus,
    clearAttentionFocus: () => setAttentionFocus(null),
    attentionChooserOpen,
    setAttentionChooserOpen,
    attentionLabel,
    openAttention,
    openAttentionList,
  }
}
