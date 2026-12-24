import { useCallback } from 'react'

import { submitCloud, submitSecret, submitWork, HostedError } from '../../../catalog/api'
import type { ConversationActionContext } from '../conversationActionTypes'
import { useConversationAttemptRecovery } from './useConversationAttemptRecovery'
import { useConversationLifecycleActions } from './useConversationLifecycleActions'
import { useConversationTargetActions } from './useConversationTargetActions'
import { STRINGS } from '../../../../strings'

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

  const send = useCallback(
    async (text: string): Promise<boolean> => {
      const signal = lifetimeRef.current?.signal
      if (signal === undefined || signal.aborted || !readyRef.current || sendingRef.current || closed) return false
      sendingRef.current = true
      setSending(true)
      try {
        if (kind === 'cloud') {
          const pending = promptRequestRef.current
          const requestId = pending !== null && pending.text === text && previewStatus !== 'failed' ? pending.id : crypto.randomUUID()
          promptRequestRef.current = { text, id: requestId }
          const batch = await submitCloud(id, text, cursorRef.current, requestId, signal)
          if (signal.aborted) return false
          if (Array.isArray(batch)) appendBatch(batch)
          promptRequestRef.current = null
        } else if (kind === 'work') {
          await submitWork(id, text, signal)
        } else {
          await submitSecret(id, text, signal)
        }
        if (signal.aborted) return false
        setNotice(null)
        return true
      } catch (error) {
        if (signal.aborted) return false
        if (kind === 'cloud' && promptRequestRef.current !== null) {
          const uncertain = !(error instanceof HostedError) || error.status >= 500 || error.status === 409
          if (uncertain && await reconcileCloudAttempt(promptRequestRef.current.id, signal)) {
            promptRequestRef.current = null
            return true
          }
        }
        if (error instanceof HostedError) {
          if (error.status === 401) setIdentity(null)
          else if (error.status === 409 && kind !== 'cloud') setNotice(STRINGS.errors.hosted.turnRunningOrChanged)
          else if (error.status === 409) setNotice((current) => current ?? STRINGS.errors.hosted.turnRunningOrChanged)
          else if (error.status === 413) setNotice(STRINGS.errors.hosted.messageExceedsCapacity)
          else if (error.status === 503) setNotice(STRINGS.errors.hosted.runtimeUnavailable)
          else if (!(error.status >= 500 && kind === 'cloud')) setNotice(STRINGS.errors.hosted.sendFailedDraftPreserved)
        } else if (kind !== 'cloud') {
          setNotice(STRINGS.errors.hosted.sendFailedDraftPreserved)
        }
        return false
      } finally {
        sendingRef.current = false
        if (!signal.aborted) setSending(false)
      }
    },
    [appendBatch, closed, cursorRef, id, kind, lifetimeRef, previewStatus, promptRequestRef, readyRef, reconcileCloudAttempt, sendingRef, setIdentity, setNotice, setSending],
  )

  const { closeChat, stopTurn } = useConversationLifecycleActions(context)
  const { switchHarness, switchCloudTarget } = useConversationTargetActions(context)

  return { send, closeChat, stopTurn, switchHarness, switchCloudTarget }
}
