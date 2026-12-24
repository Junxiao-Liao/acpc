import { useCallback } from 'react'
import { STRINGS } from '../../../../strings'
import { useHosted } from '../../../auth/store'
import {
  cancelSecretTurn,
  cancelWorkTurn,
  closeSecret,
  closeWork,
  HostedError,
} from '../../../catalog/api'
import type { ConversationActionContext } from '../conversationActionTypes'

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
  setNotice(fallbackMessage)
}

function canRunLifecycleAction(
  signal: AbortSignal | undefined,
  kind: ConversationActionContext['kind'],
): signal is AbortSignal {
  return signal !== undefined && !signal.aborted && (kind === 'secret' || kind === 'work')
}

export function useConversationLifecycleActions(context: ConversationActionContext) {
  const { kind, id, closed, closing, lifetimeRef, setIdentity, setClosing, setNotice, onClosed } =
    context

  const closeChat = useCallback(async () => {
    const signal = lifetimeRef.current?.signal
    if (!canRunLifecycleAction(signal, kind) || closing) return
    setClosing(true)
    try {
      const close = kind === 'work' ? closeWork : closeSecret
      await close(id, signal)
      if (!signal.aborted) notifyClosedIfActive(id, onClosed)
    } catch (error) {
      if (!signal.aborted)
        handleLifecycleError(
          error,
          id,
          setIdentity,
          onClosed,
          setNotice,
          STRINGS.errors.hosted.closeFailed,
        )
    } finally {
      if (!signal.aborted) setClosing(false)
    }
  }, [closing, id, kind, lifetimeRef, onClosed, setClosing, setIdentity, setNotice])

  const stopTurn = useCallback(
    async (turnId: string): Promise<boolean> => {
      const signal = lifetimeRef.current?.signal
      if (
        signal === undefined ||
        signal.aborted ||
        closed ||
        (kind !== 'secret' && kind !== 'work')
      )
        return false
      try {
        const cancel = kind === 'work' ? cancelWorkTurn : cancelSecretTurn
        const { requested } = await cancel(id, turnId, signal)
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

  return { closeChat, stopTurn }
}
