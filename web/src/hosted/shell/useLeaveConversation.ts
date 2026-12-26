import { type RefObject, useCallback } from 'react'

import { useToast } from '../../interface/overlays/Toast'
import { useProblem } from '../../interface/overlays/useProblem'
import { STRINGS } from '../../strings'
import { closeSecret, closeWork, deleteChat, HostedError } from '../catalog/api'
import type { Conversation } from '../types'

const LEAVE = { cloud: deleteChat, secret: closeSecret, work: closeWork }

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
  const tell = useProblem(useToast())
  return useCallback(
    async ({ kind, id }: Pick<Conversation, 'kind' | 'id'>) => {
      const signal = lifetime.current?.signal
      tell(null)
      try {
        await LEAVE[kind](id, signal)
        if (!signal?.aborted) conversationClosed(id)
      } catch (error) {
        if (signal?.aborted) return
        const status = failureStatus(error)
        if (status === 404) conversationClosed(id)
        else if (status === 401) setIdentity(null)
        else tell(LEAVE_FAILED[kind])
      }
    },
    [lifetime, setIdentity, conversationClosed, tell],
  )
}
