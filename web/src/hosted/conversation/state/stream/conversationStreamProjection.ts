import { urgentEvent, validEvent } from '../../../../features/conversation/timeline/historyPages'
import type { SessionEvent } from '../../../types'
import type { ConversationState } from '../useConversationState'

type StreamProjectionOptions = {
  id: string
  state: Pick<ConversationState, 'cursorRef' | 'timeline' | 'syncTimeline'>
  publish: (urgent?: boolean) => void
  catchingUp: () => boolean
  eventsArrived: () => boolean
}

export function createConversationStreamProjection({
  id,
  state: { cursorRef, timeline, syncTimeline },
  publish,
  catchingUp,
  eventsArrived,
}: StreamProjectionOptions) {
  const applyBatch = (batch: SessionEvent[]): 'applied' | 'stale' | 'gap' => {
    if (batch.some((event) => !validEvent(id, event))) return 'stale'
    if (batch.every((event) => event.seq <= cursorRef.current)) return 'stale'
    if (!timeline.apply(batch)) return 'gap'
    syncTimeline()
    if (!catchingUp()) publish(eventsArrived() || batch.some(urgentEvent))
    return 'applied'
  }

  const apply = (event: SessionEvent): 'applied' | 'stale' | 'gap' => applyBatch([event])

  return { applyBatch, apply }
}
