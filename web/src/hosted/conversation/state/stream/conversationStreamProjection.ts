import { fetchEvents } from '../../../catalog/api'
import { urgentEvent, validSessionEvent } from '../../../projection/conversationValidation'
import type { AttemptPreview, Conversation, SessionEvent } from '../../../types'
import type { ConversationState } from '../useConversationState'

type StreamProjectionOptions = {
  kind: Conversation['kind']
  id: string
  signal: AbortSignal
  alive: () => boolean
  state: Pick<
    ConversationState,
    'eventsRef' | 'cursorRef' | 'previewReconcileRef' | 'timeline' | 'syncTimeline' | 'setPreview'
  >
  publish: (urgent?: boolean) => void
  catchingUp: () => boolean
}

function isTerminalEvent(event: SessionEvent): boolean {
  return (
    event.kind === 'prompt_finished' ||
    event.kind === 'prompt_failed' ||
    event.kind === 'prompt_cancelled'
  )
}

function collectTerminalTurns(batch: readonly SessionEvent[]): Set<string> {
  const turns = new Set<string>()
  for (const event of batch) {
    if (typeof event.turn_id === 'string' && isTerminalEvent(event)) turns.add(event.turn_id)
  }
  return turns
}

function asPreviewCandidate(
  value: unknown,
): { candidate: AttemptPreview; head: number | undefined } | null {
  if (typeof value !== 'object' || value === null) return null
  const candidate = value as AttemptPreview
  if (typeof candidate.status !== 'string' || candidate.status === 'idle') return null
  return { candidate, head: typeof candidate.head === 'number' ? candidate.head : undefined }
}

export function createConversationStreamProjection({
  kind,
  id,
  signal,
  alive,
  state,
  publish,
  catchingUp,
}: StreamProjectionOptions) {
  const { eventsRef, cursorRef, previewReconcileRef, timeline, syncTimeline, setPreview } = state

  const canonicalHasTurn = (turnId: string | null | undefined): boolean =>
    turnId !== null &&
    turnId !== undefined &&
    eventsRef.current.some((event) => event.turn_id === turnId && isTerminalEvent(event))

  const applyBatch = (batch: SessionEvent[]): 'applied' | 'stale' | 'gap' => {
    if (batch.some((event) => !validSessionEvent(id, event))) return 'stale'
    if (batch.every((event) => event.seq <= cursorRef.current)) return 'stale'
    const before = cursorRef.current
    if (!timeline.apply(batch)) return 'gap'
    syncTimeline()
    const terminalTurns = collectTerminalTurns(batch)
    if (terminalTurns.size > 0) {
      setPreview((current) =>
        current !== null &&
        typeof current.turn_id === 'string' &&
        terminalTurns.has(current.turn_id)
          ? null
          : current,
      )
    }
    if (!catchingUp() && cursorRef.current !== before) publish(batch.some(urgentEvent))
    return 'applied'
  }

  const reconcileSavedPreview = (candidate: AttemptPreview, head: number) => {
    const key = `${candidate.request_id ?? candidate.turn_id ?? 'saved'}:${head}`
    if (previewReconcileRef.current.has(key)) return
    previewReconcileRef.current.add(key)
    void fetchEvents({ kind, id }, cursorRef.current, signal)
      .then((batch) => {
        if (!signal.aborted && Array.isArray(batch)) applyBatch(batch)
      })
      .catch(() => {})
      .finally(() => previewReconcileRef.current.delete(key))
  }

  const acceptPreview = (value: unknown) => {
    if (!alive()) return
    const parsed = asPreviewCandidate(value)
    if (parsed === null) return
    const { candidate, head } = parsed
    const isSaved = candidate.status === 'saved'
    if (head !== undefined && head < cursorRef.current && !isSaved) return
    if (
      canonicalHasTurn(candidate.turn_id) ||
      (isSaved && head !== undefined && head <= cursorRef.current)
    ) {
      setPreview(null)
      return
    }
    if (isSaved && head !== undefined && head > cursorRef.current)
      reconcileSavedPreview(candidate, head)
    setPreview(candidate)
  }

  const apply = (event: SessionEvent): 'applied' | 'stale' | 'gap' => applyBatch([event])

  return { acceptPreview, applyBatch, apply }
}
