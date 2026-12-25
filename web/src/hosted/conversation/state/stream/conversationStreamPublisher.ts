import type { ConversationState } from '../useConversationState'

type StreamPublisherOptions = {
  alive: () => boolean
  state: Pick<ConversationState, 'timeline' | 'setSnapshot'>
}

export function createConversationStreamPublisher({ alive, state }: StreamPublisherOptions) {
  const { timeline, setSnapshot } = state
  let frame: number | null = null

  const flush = () => {
    frame = null
    if (alive()) setSnapshot(timeline.snapshot())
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
