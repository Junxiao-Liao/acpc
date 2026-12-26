import { useCallback } from 'react'
import { STRINGS } from '../../../../strings'
import {
  failureStatus,
  failureWithReason,
  switchCloudChat,
  switchWorkHarness,
} from '../../../catalog/api'
import type { ConversationActionContext } from '../conversationActionTypes'

export function useConversationTargetActions(context: ConversationActionContext) {
  const { kind, id, closed, lifetimeRef, setIdentity, setNotice } = context

  const switchHarness = useCallback(
    async (harness: string): Promise<boolean> => {
      const signal = lifetimeRef.current?.signal
      if (signal === undefined || signal.aborted || closed) return false
      try {
        if (kind === 'cloud') {
          setNotice(STRINGS.errors.hosted.cloudHarnessSwitchingUnavailable)
          return false
        }
        if (kind === 'work') {
          await switchWorkHarness(id, harness, signal)
          setNotice(null)
          return true
        }
        return false
      } catch (error) {
        if (!signal.aborted)
          setNotice(failureWithReason(STRINGS.errors.hosted.switchHarnessNow, error))
        return false
      }
    },
    [closed, id, kind, lifetimeRef, setNotice],
  )

  const switchCloudTarget = useCallback(
    async (harness: string, model: string): Promise<boolean> => {
      const signal = lifetimeRef.current?.signal
      if (signal === undefined || signal.aborted || closed || kind !== 'cloud') return false
      try {
        await switchCloudChat(id, harness, model, signal)
        if (!signal.aborted) setNotice(null)
        return !signal.aborted
      } catch (error) {
        if (signal.aborted) return false
        if (failureStatus(error) === 401) setIdentity(null)
        else setNotice(failureWithReason(STRINGS.errors.hosted.switchSavedChatTarget, error))
        return false
      }
    },
    [closed, id, kind, lifetimeRef, setIdentity, setNotice],
  )

  return { switchHarness, switchCloudTarget }
}
