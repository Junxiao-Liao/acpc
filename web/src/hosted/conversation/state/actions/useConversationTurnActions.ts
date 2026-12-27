import { useCallback } from 'react'
import type { ResearchRequest } from '../../../../features/conversation/research/researchTypes'
import { STRINGS } from '../../../../strings'
import { failureStatus, submitSecret, submitWork } from '../../../catalog/api'
import { sendCloudMessage, sendFailure } from '../cloudMessages'
import type { ConversationActionContext } from '../conversationActionTypes'
import { useConversationLifecycleActions } from './useConversationLifecycleActions'
import { useConversationTargetActions } from './useConversationTargetActions'

const UNEXPLAINED: Record<number, string> = {
  409: STRINGS.errors.hosted.turnRunningOrChanged,
  503: STRINGS.errors.hosted.runtimeUnavailable,
}

function applyTurnSendErrorNotice(
  error: unknown,
  kind: ConversationActionContext['kind'],
  setIdentity: ConversationActionContext['setIdentity'],
  setNotice: ConversationActionContext['setNotice'],
) {
  const status = failureStatus(error)
  if (status === 401) setIdentity(null)
  else if (kind === 'cloud') setNotice(sendFailure(error))
  else if (status === 413) setNotice(STRINGS.errors.hosted.messageExceedsCapacity)
  else setNotice(sendFailure(error, UNEXPLAINED[status ?? 0]))
}

export function useConversationTurnActions(context: ConversationActionContext) {
  const {
    kind,
    id,
    closed,
    canResearch,
    lifetimeRef,
    readyRef,
    sendingRef,
    cursorRef,
    promptRequestRef,
    messageSentRef,
    setIdentity,
    setSending,
    setNotice,
  } = context

  const submitMessage = useCallback(
    async (
      text: string,
      research: ResearchRequest | undefined,
      signal: AbortSignal,
    ): Promise<boolean> => {
      if (kind === 'cloud') {
        const pending = promptRequestRef.current
        const isSame = pending?.text === text && pending.research === research
        const requestId = isSame ? pending.id : crypto.randomUUID()
        promptRequestRef.current = { text, research, id: requestId }
        const message = { text, afterSeq: cursorRef.current, requestId, research }
        const attempt = await sendCloudMessage(id, message, signal)
        if (signal.aborted) return false
        promptRequestRef.current = null
        messageSentRef.current({ attempt, text, research })
        return true
      }
      if (kind === 'work') await submitWork(id, text, research, signal)
      else await submitSecret(id, text, research, signal)
      return !signal.aborted
    },
    [cursorRef, id, kind, messageSentRef, promptRequestRef],
  )

  const maySend = useCallback(
    (signal: AbortSignal, research: ResearchRequest | undefined): boolean => {
      if (signal.aborted || !readyRef.current || sendingRef.current || closed) return false
      if (research === undefined || canResearch) return true
      setNotice(STRINGS.research.updateComputer)
      return false
    },
    [canResearch, closed, readyRef, sendingRef, setNotice],
  )

  const send = useCallback(
    async (text: string, research?: ResearchRequest): Promise<boolean> => {
      const signal = lifetimeRef.current?.signal
      if (signal === undefined || !maySend(signal, research)) return false
      sendingRef.current = true
      setSending(true)
      try {
        if (!(await submitMessage(text, research, signal))) return false
        setNotice(null)
        return true
      } catch (error) {
        if (!signal.aborted) applyTurnSendErrorNotice(error, kind, setIdentity, setNotice)
        return false
      } finally {
        sendingRef.current = false
        if (!signal.aborted) setSending(false)
      }
    },
    [kind, lifetimeRef, maySend, sendingRef, setIdentity, setNotice, setSending, submitMessage],
  )

  const { stopTurn, withdrawMessage } = useConversationLifecycleActions(context)
  const { switchHarness, switchCloudTarget } = useConversationTargetActions(context)

  return { send, stopTurn, withdrawMessage, switchHarness, switchCloudTarget }
}
