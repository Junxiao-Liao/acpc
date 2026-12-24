import { useEffect } from 'react'

import { startConversationStreamRuntime } from './conversationStreamRuntime'
import type { ConversationState } from '../useConversationState'
import type { Conversation } from '../../../types'

type ConversationStreamOptions = {
  kind: Conversation['kind']
  id: string
  state: ConversationState
  setIdentity: (identity: null) => void
}

export function useConversationStream({ kind, id, state, setIdentity }: ConversationStreamOptions) {
  const { streamState } = state
  useEffect(() => {
    const controller = new AbortController()
    return startConversationStreamRuntime({ kind, id, state: streamState, setIdentity, controller })
  }, [kind, id, setIdentity, streamState])
}
