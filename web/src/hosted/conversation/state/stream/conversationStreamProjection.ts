import { fetchEvents } from '../../../catalog/api'
import type { ConversationState } from '../useConversationState'
import { urgentEvent, validSessionEvent } from '../../../projection/conversationValidation'
import type { AttemptPreview, Conversation, SessionEvent } from '../../../types'

type StreamProjectionOptions = {
  kind: Conversation['kind']
  id: string
  signal: AbortSignal
  alive: () => boolean
  state: Pick<ConversationState, 'eventsRef' | 'cursorRef' | 'previewReconcileRef' | 'timeline' | 'syncTimeline' | 'setPreview'>
  publish: (urgent?: boolean) => void
  catchingUp: () => boolean
}

export function createConversationStreamProjection({ kind, id, signal, alive, state, publish, catchingUp }: StreamProjectionOptions) {
  const { eventsRef, cursorRef, previewReconcileRef, timeline, syncTimeline, setPreview } = state

  const canonicalHasTurn = (turnId: string | null | undefined): boolean =>
    turnId !== null && turnId !== undefined && eventsRef.current.some((event) => event.turn_id === turnId && (event.kind === 'prompt_finished' || event.kind === 'prompt_failed' || event.kind === 'prompt_cancelled'))

  const applyBatch = (batch: SessionEvent[]): 'applied' | 'stale' | 'gap' => {
    if (batch.some((event) => !validSessionEvent(id, event))) return 'stale'
    if (batch.every((event) => event.seq <= cursorRef.current)) return 'stale'
    const before = cursorRef.current
    if (!timeline.apply(batch)) return 'gap'
    syncTimeline()
    const terminalTurns = new Set<string>()
    for (const event of batch) {
      if (typeof event.turn_id === 'string' && (event.kind === 'prompt_finished' || event.kind === 'prompt_failed' || event.kind === 'prompt_cancelled')) terminalTurns.add(event.turn_id)
    }
    if (terminalTurns.size > 0) {
      setPreview((current) => current !== null && typeof current.turn_id === 'string' && terminalTurns.has(current.turn_id as string) ? null : current)
    }
    if (!catchingUp() && cursorRef.current !== before) publish(batch.some(urgentEvent))
    return 'applied'
  }

  const acceptPreview = (value: unknown) => {
    if (!alive() || typeof value !== 'object' || value === null) return
    const candidate = value as AttemptPreview
    if (typeof candidate.status !== 'string' || candidate.status === 'idle') return
    if (typeof candidate.head === 'number' && candidate.head < cursorRef.current && candidate.status !== 'saved') return
    if (canonicalHasTurn(candidate.turn_id)) {
      setPreview(null)
      return
    }
    if (candidate.status === 'saved' && typeof candidate.head === 'number' && candidate.head <= cursorRef.current) {
      setPreview(null)
      return
    }
    if (candidate.status === 'saved' && typeof candidate.head === 'number' && candidate.head > cursorRef.current) {
      const key = `${candidate.request_id ?? candidate.turn_id ?? 'saved'}:${candidate.head}`
      if (!previewReconcileRef.current.has(key)) {
        previewReconcileRef.current.add(key)
        void fetchEvents({ kind, id }, cursorRef.current, signal)
          .then((batch) => {
            if (!signal.aborted && Array.isArray(batch)) applyBatch(batch)
          })
          .catch(() => {})
          .finally(() => previewReconcileRef.current.delete(key))
      }
    }
    setPreview(candidate)
  }

  const apply = (event: SessionEvent): 'applied' | 'stale' | 'gap' => applyBatch([event])

  return { acceptPreview, applyBatch, apply }
}
