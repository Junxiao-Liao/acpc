import { projectionEvents } from '../../../../features/conversation/transcript/timeline'
import type { ConversationState } from '../useConversationState'

type StreamPublisherOptions = {
  alive: () => boolean
  state: Pick<
    ConversationState,
    | 'eventsRef'
    | 'timeline'
    | 'setEvents'
    | 'setControlEvents'
    | 'setWorkerEvents'
    | 'setRows'
    | 'setAtLatest'
  >
}

export function createConversationStreamPublisher({ alive, state }: StreamPublisherOptions) {
  const {
    eventsRef,
    timeline,
    setEvents,
    setControlEvents,
    setWorkerEvents,
    setRows,
    setAtLatest,
  } = state
  let frame: number | null = null

  const flush = () => {
    frame = null
    if (alive()) {
      const snapshot = timeline.snapshot()
      setEvents([...eventsRef.current])
      setRows(snapshot.rows)
      setControlEvents(snapshot.controlEvents)
      setWorkerEvents(projectionEvents(snapshot))
      setAtLatest(snapshot.atLatest)
    }
  }

  const publish = (urgent = false) => {
    if (!alive()) return
    if (urgent) {
      if (frame !== null) window.cancelAnimationFrame(frame)
      flush()
      return
    }
    if (frame === null) frame = window.requestAnimationFrame(flush)
  }

  const clearFrame = () => {
    if (frame !== null) window.cancelAnimationFrame(frame)
    frame = null
  }

  return { publish, clearFrame }
}
