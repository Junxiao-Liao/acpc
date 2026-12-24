import { useCallback } from 'react'

import { cancelSecretTurn, cancelWorkTurn, closeSecret, closeWork, HostedError } from '../../../catalog/api'
import type { ConversationActionContext } from '../conversationActionTypes'
import { useHosted } from '../../../auth/store'
import { STRINGS } from '../../../../strings'

export function useConversationLifecycleActions(context: ConversationActionContext) {
  const {
    kind,
    id,
    closed,
    closing,
    lifetimeRef,
    setIdentity,
    setClosing,
    setNotice,
    onClosed,
  } = context

  const closeChat = useCallback(async () => {
    const signal = lifetimeRef.current?.signal
    if (signal === undefined || signal.aborted || (kind !== 'secret' && kind !== 'work') || closing) return
    setClosing(true)
    try {
      if (kind === 'work') await closeWork(id, signal)
      else await closeSecret(id, signal)
      if (!signal.aborted && useHosted.getState().active?.id === id) onClosed(id)
    } catch (error) {
      if (signal.aborted) return
      if (error instanceof HostedError && error.status === 404) {
        if (useHosted.getState().active?.id === id) onClosed(id)
      } else if (error instanceof HostedError && error.status === 401) {
        setIdentity(null)
      } else {
        setNotice(STRINGS.errors.hosted.closeFailed)
      }
    } finally {
      if (!signal.aborted) setClosing(false)
    }
  }, [closing, id, kind, lifetimeRef, onClosed, setClosing, setIdentity, setNotice])

  const stopTurn = useCallback(
    async (turnId: string): Promise<boolean> => {
      const signal = lifetimeRef.current?.signal
      if (signal === undefined || signal.aborted || closed || (kind !== 'secret' && kind !== 'work')) return false
      try {
        const { requested } =
          kind === 'work'
            ? await cancelWorkTurn(id, turnId, signal)
            : await cancelSecretTurn(id, turnId, signal)
        if (signal.aborted) return false
        if (requested === true) return true
        setNotice(STRINGS.errors.hosted.noStopRecorded)
      } catch (error) {
        if (signal.aborted) return false
        if (error instanceof HostedError && error.status === 401) setIdentity(null)
        else if (error instanceof HostedError && error.status === 404 && useHosted.getState().active?.id === id) onClosed(id)
        else setNotice(STRINGS.errors.hosted.stopReply)
      }
      return false
    },
    [closed, id, kind, lifetimeRef, onClosed, setIdentity, setNotice],
  )

  return { closeChat, stopTurn }
}
