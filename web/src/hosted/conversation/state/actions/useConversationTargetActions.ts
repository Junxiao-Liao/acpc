import { useCallback } from 'react'

import { switchCloudChat, switchWorkHarness, HostedError } from '../../../catalog/api'
import type { ConversationActionContext } from '../conversationActionTypes'
import { STRINGS } from '../../../../strings'

export function useConversationTargetActions(context: ConversationActionContext) {
  const {
    kind,
    id,
    closed,
    previewStatus,
    lifetimeRef,
    sendingRef,
    setIdentity,
    setNotice,
  } = context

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
          setNotice(STRINGS.chat.conversation.switchedHarness(harness))
          return true
        }
        return false
      } catch {
        if (!signal.aborted) setNotice(STRINGS.errors.hosted.switchHarnessNow)
        return false
      }
    },
    [closed, id, kind, lifetimeRef, setNotice],
  )

  const switchCloudTarget = useCallback(
    async (harness: string, model: string): Promise<boolean> => {
      const signal = lifetimeRef.current?.signal
      if (signal === undefined || signal.aborted || closed || kind !== 'cloud' || sendingRef.current || previewStatus === 'starting' || previewStatus === 'compacting' || previewStatus === 'generating' || previewStatus === 'saving') return false
      try {
        await switchCloudChat(id, harness, model, signal)
        if (!signal.aborted) setNotice(STRINGS.chat.conversation.savedTargetSwitched(harness, model))
        return !signal.aborted
      } catch (error) {
        if (signal.aborted) return false
        if (error instanceof HostedError && error.status === 401) setIdentity(null)
        else if (error instanceof HostedError && error.status === 409) setNotice(STRINGS.errors.hosted.switchHarnessTurnOrTarget)
        else if (error instanceof HostedError && error.status === 413) setNotice(STRINGS.errors.hosted.switchTargetCapacity)
        else setNotice(STRINGS.errors.hosted.switchSavedChatTarget)
        return false
      }
    },
    [closed, id, kind, lifetimeRef, previewStatus, sendingRef, setIdentity, setNotice],
  )

  return { switchHarness, switchCloudTarget }
}
