import { useCallback } from 'react'
import { urgentEvent, validEvent } from '../../../../features/conversation/timeline/historyPages'
import { STRINGS } from '../../../../strings'
import { fetchAttempt, fetchEvents, HostedError } from '../../../catalog/api'
import type { SessionEvent } from '../../../types'
import type { ConversationActionContext } from '../conversationActionTypes'

function isTerminalTurnEvent(event: SessionEvent): boolean {
  return (
    event.kind === 'prompt_finished' ||
    event.kind === 'prompt_failed' ||
    event.kind === 'prompt_cancelled'
  )
}

function collectBatchEvents(
  id: string,
  batch: readonly SessionEvent[],
  cursor: number,
): { accepted: SessionEvent[]; completedTurns: Set<string> } {
  const completedTurns = new Set<string>()
  const accepted: SessionEvent[] = []
  let expected = cursor + 1
  for (const event of batch) {
    if (typeof event.turn_id === 'string' && isTerminalTurnEvent(event))
      completedTurns.add(event.turn_id)
    if (!validEvent(id, event) || event.seq <= cursor) continue
    if (event.seq !== expected) break
    accepted.push(event)
    expected += 1
  }
  return { accepted, completedTurns }
}

function hasTurnEvent(events: readonly SessionEvent[], turnId: unknown): boolean {
  return typeof turnId === 'string' && events.some((event) => event.turn_id === turnId)
}

export function useConversationAttemptRecovery(context: ConversationActionContext) {
  const { id, cursorRef, eventsRef, publishRef, timeline, setNotice, setPreview } = context

  const appendBatch = useCallback(
    (batch: SessionEvent[]) => {
      const { accepted, completedTurns } = collectBatchEvents(id, batch, cursorRef.current)
      if (accepted.length > 0 && timeline.apply(accepted)) {
        eventsRef.current = timeline.snapshot().liveEvents
        cursorRef.current = timeline.cursor()
        publishRef.current(accepted.some(urgentEvent))
      }
      if (completedTurns.size > 0) {
        setPreview((current) =>
          current !== null &&
          typeof current.turn_id === 'string' &&
          completedTurns.has(current.turn_id)
            ? null
            : current,
        )
      }
    },
    [cursorRef, eventsRef, id, publishRef, setPreview, timeline],
  )

  const handleSavedAttempt = useCallback(
    async (
      state: { turn_id?: string | null; head?: number | null },
      signal: AbortSignal,
    ): Promise<boolean> => {
      if (hasTurnEvent(eventsRef.current, state.turn_id)) {
        setPreview(null)
        return true
      }
      if (typeof state.head === 'number' && state.head > cursorRef.current) {
        const batch = await fetchEvents({ kind: 'cloud', id }, cursorRef.current, signal)
        if (signal.aborted) return false
        if (Array.isArray(batch)) appendBatch(batch)
      }
      if (hasTurnEvent(eventsRef.current, state.turn_id)) {
        setPreview(null)
        return true
      }
      setNotice(STRINGS.errors.hosted.verifySavedReply)
      return false
    },
    [appendBatch, cursorRef, eventsRef, id, setNotice, setPreview],
  )

  const handleAttemptStatus = useCallback(
    async (
      state: Awaited<ReturnType<typeof fetchAttempt>>,
      signal: AbortSignal,
    ): Promise<'continue' | boolean> => {
      if (state.status === 'saved') return await handleSavedAttempt(state, signal)
      setPreview(state)
      if (state.status !== 'failed' && state.status !== 'unknown') return 'continue'
      setNotice(
        state.status === 'failed'
          ? STRINGS.errors.hosted.turnFailedBeforeSaved
          : STRINGS.errors.hosted.sendOutcomeUnknown,
      )
      return false
    },
    [handleSavedAttempt, setNotice, setPreview],
  )

  const pollAttemptOnce = useCallback(
    async (requestId: string, signal: AbortSignal): Promise<'continue' | 'break' | boolean> => {
      try {
        const state = await fetchAttempt(id, requestId, signal)
        return signal.aborted ? false : await handleAttemptStatus(state, signal)
      } catch (error) {
        return error instanceof HostedError && error.status === 404 ? 'break' : 'continue'
      }
    },
    [handleAttemptStatus, id],
  )

  const reconcileCloudAttempt = useCallback(
    async (requestId: string, signal: AbortSignal): Promise<boolean> => {
      for (let attempt = 0; attempt < 12 && !signal.aborted; attempt += 1) {
        const outcome = await pollAttemptOnce(requestId, signal)
        if (typeof outcome === 'boolean') return outcome
        if (outcome === 'break') break
        await new Promise((resolve) => window.setTimeout(resolve, 500))
      }
      setNotice(STRINGS.errors.hosted.sendOutcomeUncertain)
      return false
    },
    [pollAttemptOnce, setNotice],
  )

  return { appendBatch, reconcileCloudAttempt }
}
