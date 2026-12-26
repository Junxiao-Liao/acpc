import { type RefObject, useCallback } from 'react'

import { purgeDraftsOf } from '../../features/conversation/useDraft'
import { useToast } from '../../interface/overlays/Toast'
import { useProblem } from '../../interface/overlays/useProblem'
import { STRINGS } from '../../strings'
import { closeSecret, closeWork, deleteChat, failureStatus } from '../catalog/api'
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

type Left = Pick<Conversation, 'kind' | 'id'>

export function useLeaveConversation({
  lifetime,
  setIdentity,
  conversationClosed,
  hideChat,
  showChatAgain,
}: {
  lifetime: RefObject<AbortController | null>
  setIdentity: (identity: null) => void
  conversationClosed: (id: string) => void
  hideChat: (id: string) => void
  showChatAgain: (id: string) => void
}) {
  const tell = useProblem(useToast())
  const leave = useCallback(
    async ({ kind, id }: Left): Promise<boolean> => {
      const signal = lifetime.current?.signal
      tell(null)
      try {
        await LEAVE[kind](id, signal)
        return true
      } catch (error) {
        if (signal?.aborted) return false
        const status = failureStatus(error)
        if (status === 404) return true
        if (status === 401) setIdentity(null)
        else tell(LEAVE_FAILED[kind])
        return false
      }
    },
    [lifetime, setIdentity, tell],
  )
  return useCallback(
    async (left: Left) => {
      if (left.kind !== 'cloud') {
        if (await leave(left)) conversationClosed(left.id)
        return
      }
      hideChat(left.id)
      conversationClosed(left.id)
      void leave(left).then((deleted) => {
        if (!deleted) showChatAgain(left.id)
      })
    },
    [conversationClosed, hideChat, leave, showChatAgain],
  )
}
