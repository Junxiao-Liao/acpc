import { useCallback } from 'react'
import type { ResearchRequest } from '../../../../features/conversation/research/researchTypes'
import { STRINGS } from '../../../../strings'
import { HostedError, submitSecret, submitWork } from '../../../catalog/api'
import { cloudSendFailure, sendCloudMessage } from '../cloudMessages'
import type { ConversationActionContext } from '../conversationActionTypes'
import { useConversationLifecycleActions } from './useConversationLifecycleActions'
import { useConversationTargetActions } from './useConversationTargetActions'

function applyTurnSendErrorNotice(
  error: unknown,
  kind: ConversationActionContext['kind'],
  setIdentity: ConversationActionContext['setIdentity'],
  setNotice: ConversationActionContext['setNotice'],
) {
  const status = error instanceof HostedError ? error.status : null
  if (status === 401) setIdentity(null)
  else if (kind === 'cloud') setNotice(cloudSendFailure(error))
  else if (status === 409) setNotice(STRINGS.errors.hosted.turnRunningOrChanged)
  else if (status === 413) setNotice(STRINGS.errors.hosted.messageExceedsCapacity)
  else if (status === 503) setNotice(STRINGS.errors.hosted.runtimeUnavailable)
  else setNotice(STRINGS.errors.hosted.sendFailedDraftPreserved)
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
        const requestId = pending?.text === text ? pending.id : crypto.randomUUID()
        promptRequestRef.current = { text, id: requestId }
        const message = { text, afterSeq: cursorRef.current, requestId }
        const attempt = await sendCloudMessage(id, message, signal)
        if (signal.aborted) return false
        promptRequestRef.current = null
        messageSentRef.current({ attempt, text })
        return true
      }
      if (kind === 'work') await submitWork(id, text, research, signal)
      else await submitSecret(id, text, signal)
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
