import { useCallback } from 'react'
import { STRINGS } from '../../../../strings'
import { HostedError, submitCloud, submitSecret, submitWork } from '../../../catalog/api'
import type { ConversationActionContext } from '../conversationActionTypes'
import { useConversationAttemptRecovery } from './useConversationAttemptRecovery'
import { useConversationLifecycleActions } from './useConversationLifecycleActions'
import { useConversationTargetActions } from './useConversationTargetActions'

function isUncertainSendError(error: unknown): boolean {
  return !(error instanceof HostedError) || error.status >= 500 || error.status === 409
}

function applyTurnSendErrorNotice(
  error: unknown,
  kind: ConversationActionContext['kind'],
  setIdentity: ConversationActionContext['setIdentity'],
  setNotice: ConversationActionContext['setNotice'],
) {
  if (!(error instanceof HostedError)) {
    if (kind !== 'cloud') setNotice(STRINGS.errors.hosted.sendFailedDraftPreserved)
    return
  }
  if (error.status === 401) setIdentity(null)
  else if (error.status === 409 && kind !== 'cloud')
    setNotice(STRINGS.errors.hosted.turnRunningOrChanged)
  else if (error.status === 409)
    setNotice((current) => current ?? STRINGS.errors.hosted.turnRunningOrChanged)
  else if (error.status === 413) setNotice(STRINGS.errors.hosted.messageExceedsCapacity)
  else if (error.status === 503) setNotice(STRINGS.errors.hosted.runtimeUnavailable)
  else if (!(error.status >= 500 && kind === 'cloud'))
    setNotice(STRINGS.errors.hosted.sendFailedDraftPreserved)
}

export function useConversationTurnActions(context: ConversationActionContext) {
  const {
    kind,
    id,
    closed,
    previewStatus,
    lifetimeRef,
    readyRef,
    sendingRef,
    cursorRef,
    promptRequestRef,
    setIdentity,
    setSending,
    setNotice,
  } = context
  const { appendBatch, reconcileCloudAttempt } = useConversationAttemptRecovery(context)

  const submitMessage = useCallback(
    async (text: string, signal: AbortSignal): Promise<boolean> => {
      if (kind === 'cloud') {
        const pending = promptRequestRef.current
        const requestId =
          pending !== null && pending.text === text && previewStatus !== 'failed'
            ? pending.id
            : crypto.randomUUID()
        promptRequestRef.current = { text, id: requestId }
        const batch = await submitCloud(id, text, cursorRef.current, requestId, signal)
        if (signal.aborted) return false
        if (Array.isArray(batch)) appendBatch(batch)
        promptRequestRef.current = null
        return true
      }
      const submit = kind === 'work' ? submitWork : submitSecret
      await submit(id, text, signal)
      return !signal.aborted
    },
    [appendBatch, cursorRef, id, kind, previewStatus, promptRequestRef],
  )

  const recoverSendError = useCallback(
    async (error: unknown, signal: AbortSignal): Promise<boolean> => {
      const pending = promptRequestRef.current
      if (
        kind === 'cloud' &&
        pending !== null &&
        isUncertainSendError(error) &&
        (await reconcileCloudAttempt(pending.id, signal))
      ) {
        promptRequestRef.current = null
        return true
      }
      applyTurnSendErrorNotice(error, kind, setIdentity, setNotice)
      return false
    },
    [kind, promptRequestRef, reconcileCloudAttempt, setIdentity, setNotice],
  )

  const send = useCallback(
    async (text: string): Promise<boolean> => {
      const signal = lifetimeRef.current?.signal
      if (
        signal === undefined ||
        signal.aborted ||
        !readyRef.current ||
        sendingRef.current ||
        closed
      )
        return false
      sendingRef.current = true
      setSending(true)
      try {
        if (!(await submitMessage(text, signal))) return false
        setNotice(null)
        return true
      } catch (error) {
        return signal.aborted ? false : await recoverSendError(error, signal)
      } finally {
        sendingRef.current = false
        if (!signal.aborted) setSending(false)
      }
    },
    [
      closed,
      lifetimeRef,
      readyRef,
      recoverSendError,
      sendingRef,
      setNotice,
      setSending,
      submitMessage,
    ],
  )

  const { stopTurn, withdrawMessage } = useConversationLifecycleActions(context)
  const { switchHarness, switchCloudTarget } = useConversationTargetActions(context)

  return { send, stopTurn, withdrawMessage, switchHarness, switchCloudTarget }
}
