import { useCallback } from 'react'

import { fetchAttempt, fetchEvents, HostedError } from '../../../catalog/api'
import type { ConversationActionContext } from '../conversationActionTypes'
import { urgentEvent, validSessionEvent } from '../../../projection/conversationValidation'
import type { SessionEvent } from '../../../types'
import { STRINGS } from '../../../../strings'

export function useConversationAttemptRecovery(context: ConversationActionContext) {
  const {
    id,
    cursorRef,
    eventsRef,
    publishRef,
    timeline,
    setNotice,
    setPreview,
  } = context

  const appendBatch = useCallback(
    (batch: SessionEvent[]) => {
      const completedTurns = new Set<string>()
      const accepted: SessionEvent[] = []
      let expected = cursorRef.current + 1
      for (const event of batch) {
        if (typeof event.turn_id === 'string' && (event.kind === 'prompt_finished' || event.kind === 'prompt_failed' || event.kind === 'prompt_cancelled')) {
          completedTurns.add(event.turn_id)
        }
        if (!validSessionEvent(id, event) || event.seq <= cursorRef.current) continue
        if (event.seq !== expected) break
        accepted.push(event)
        expected += 1
      }
      if (accepted.length > 0 && timeline.apply(accepted)) {
        const snapshot = timeline.snapshot()
        eventsRef.current = snapshot.events
        cursorRef.current = timeline.cursor()
        publishRef.current(accepted.some(urgentEvent))
      }
      if (completedTurns.size > 0) {
        setPreview((current) => current !== null && typeof current.turn_id === 'string' && completedTurns.has(current.turn_id) ? null : current)
      }
    },
    [cursorRef, eventsRef, id, publishRef, setPreview, timeline],
  )

  const reconcileCloudAttempt = useCallback(
    async (requestId: string, signal: AbortSignal): Promise<boolean> => {
      for (let attempt = 0; attempt < 12 && !signal.aborted; attempt += 1) {
        try {
          const state = await fetchAttempt(id, requestId, signal)
          if (signal.aborted) return false
          if (state.status === 'saved') {
            if (typeof state.turn_id === 'string' && eventsRef.current.some((event) => event.turn_id === state.turn_id)) {
              setPreview(null)
              return true
            }
            if (typeof state.head === 'number' && state.head > cursorRef.current) {
              const batch = await fetchEvents({ kind: 'cloud', id }, cursorRef.current, signal)
              if (signal.aborted) return false
              if (Array.isArray(batch)) appendBatch(batch)
            }
            if (typeof state.turn_id === 'string' && eventsRef.current.some((event) => event.turn_id === state.turn_id)) {
              setPreview(null)
              return true
            }
            setNotice(STRINGS.errors.hosted.verifySavedReply)
            return false
          }
          if (state.status === 'failed') {
            setPreview(state)
            setNotice(STRINGS.errors.hosted.turnFailedBeforeSaved)
            return false
          }
          if (state.status === 'unknown') {
            setPreview(state)
            setNotice(STRINGS.errors.hosted.sendOutcomeUnknown)
            return false
          }
          setPreview(state)
        } catch (error) {
          if (error instanceof HostedError && error.status === 404) break
        }
        await new Promise((resolve) => window.setTimeout(resolve, 500))
      }
      setNotice(STRINGS.errors.hosted.sendOutcomeUncertain)
      return false
    },
    [appendBatch, cursorRef, eventsRef, id, setNotice, setPreview],
  )

  return { appendBatch, reconcileCloudAttempt }
}
