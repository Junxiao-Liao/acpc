import { type RefObject, useCallback } from 'react'

import { purgeDraftsOf } from '../../features/conversation/useDraft'
import { useToast } from '../../interface/overlays/Toast'
import { STRINGS } from '../../strings'
import { closeSecret, closeWork, deleteChat, HostedError } from '../catalog/api'
import type { Conversation } from '../types'

const withItsDraft =
  (leave: (id: string, signal?: AbortSignal) => Promise<unknown>) =>
  async (id: string, signal?: AbortSignal) => {
    await leave(id, signal)
    purgeDraftsOf([id])
  }

const LEAVE = {
  cloud: withItsDraft(deleteChat),
  secret: withItsDraft(closeSecret),
  work: withItsDraft(closeWork),
}

const LEAVE_FAILED = {
  cloud: STRINGS.chat.conversation.deleteChatFailed,
  secret: STRINGS.errors.hosted.closeFailed,
  work: STRINGS.errors.hosted.closeFailed,
}

const failureStatus = (error: unknown) => (error instanceof HostedError ? error.status : null)

export function useLeaveConversation({
  lifetime,
  setIdentity,
  conversationClosed,
}: {
  lifetime: RefObject<AbortController | null>
  setIdentity: (identity: null) => void
  conversationClosed: (id: string) => void
}) {
  const toast = useToast()
  return useCallback(
    async ({ kind, id }: Pick<Conversation, 'kind' | 'id'>) => {
      const signal = lifetime.current?.signal
      try {
        await LEAVE[kind](id, signal)
        if (!signal?.aborted) conversationClosed(id)
      } catch (error) {
        if (signal?.aborted) return
        const status = failureStatus(error)
        if (status === 404) conversationClosed(id)
        else if (status === 401) setIdentity(null)
        else toast(LEAVE_FAILED[kind], 'error')
      }
    },
    [lifetime, setIdentity, conversationClosed, toast],
  )
}
