import { STRINGS } from '../../../../strings'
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
  const {
    eventsRef,
    cursorRef,
    readyRef,
    closedRef,
    streamRef,
    probeRef,
    timeline,
    setSnapshot,
    setReady,
    setNotice,
    setClosed,
  } = state

  const markClosed = () => {
    if (!alive()) return
    clearTimers()
    streamRef.current?.close()
    streamRef.current = null
    eventsRef.current = []
    timeline.clear()
    setSnapshot(timeline.snapshot())
    closedRef.current = true
    setClosed(true)
    setReady(false)
    readyRef.current = false
    setNotice(
      kind === 'work'
        ? STRINGS.errors.hosted.remoteWorkDisconnected
        : STRINGS.chat.conversation.secretChatClosed,
    )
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
