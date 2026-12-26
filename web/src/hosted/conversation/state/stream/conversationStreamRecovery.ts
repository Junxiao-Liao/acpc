import type { Conversation } from '../../../types'
import type { ConversationState } from '../useConversationState'
import { probeConversation } from './conversationProbe'

type StreamRecoveryOptions = {
  kind: Conversation['kind']
  id: string
  state: ConversationState['streamState']
  signal: AbortSignal
  alive: () => boolean
  clearTimers: () => void
  setIdentity: (identity: null) => void
}

export function createConversationStreamRecovery({
  kind,
  id,
  state,
  signal,
  alive,
  clearTimers,
  setIdentity,
}: StreamRecoveryOptions) {
  const { cursorRef, closedRef, streamRef, probeRef, setClosed } = state

  const markClosed = () => {
    if (!alive()) return
    clearTimers()
    streamRef.current?.close()
    streamRef.current = null
    closedRef.current = true
    setClosed(true)
  }
  const probe = () =>
    probeConversation({
      kind,
      id,
      cursor: cursorRef.current,
      signal,
      alive,
      probeRef,
      setIdentity,
      markClosed,
    })

  return { markClosed, probe }
}
