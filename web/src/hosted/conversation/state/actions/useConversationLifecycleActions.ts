import { useCallback } from 'react'
import { STRINGS } from '../../../../strings'
import { useHosted } from '../../../auth/store'
import {
  cancelCloudAttempt,
  cancelSecretTurn,
  cancelWorkTurn,
  failureWithReason,
  HostedError,
} from '../../../catalog/api'
import type { ConversationActionContext } from '../conversationActionTypes'

const CANCEL = { cloud: cancelCloudAttempt, secret: cancelSecretTurn, work: cancelWorkTurn }

function notifyClosedIfActive(id: string, onClosed: (id: string) => void) {
  if (useHosted.getState().active?.id === id) onClosed(id)
}

function handleLifecycleError(
  error: unknown,
  id: string,
  setIdentity: (identity: null) => void,
  onClosed: (id: string) => void,
  setNotice: (message: string | null) => void,
  fallbackMessage: string,
) {
  if (error instanceof HostedError && error.status === 404) {
    notifyClosedIfActive(id, onClosed)
    return
  }
  if (error instanceof HostedError && error.status === 401) {
    setIdentity(null)
    return
  }
  setNotice(failureWithReason(fallbackMessage, error))
}

export function useConversationLifecycleActions(context: ConversationActionContext) {
  const { kind, id, closed, lifetimeRef, setIdentity, setNotice, onClosed } = context

  const stopTurn = useCallback(
    async (turnId: string): Promise<boolean> => {
      const signal = lifetimeRef.current?.signal
      if (signal === undefined || signal.aborted || closed) return false
      try {
        const { requested } = await CANCEL[kind](id, turnId, signal)
        if (signal.aborted) return false
        if (requested === true) return true
        setNotice(STRINGS.errors.hosted.noStopRecorded)
      } catch (error) {
        if (!signal.aborted)
          handleLifecycleError(
            error,
            id,
            setIdentity,
            onClosed,
            setNotice,
            STRINGS.errors.hosted.stopReply,
          )
      }
      return false
    },
    [closed, id, kind, lifetimeRef, onClosed, setIdentity, setNotice],
  )

  const withdrawMessage = useCallback(
    async (turnId: string): Promise<boolean> => {
      const signal = lifetimeRef.current?.signal
      if (signal === undefined || kind === 'cloud') return false
      return await CANCEL[kind](id, turnId, signal).then(
        ({ requested }) => requested === true,
        () => false,
      )
    },
    [id, kind, lifetimeRef],
  )

  return { stopTurn, withdrawMessage }
}
