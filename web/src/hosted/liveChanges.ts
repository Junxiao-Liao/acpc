import { openReopenedStream } from './reopenedStream'

type LiveEvent = 'changed' | 'open' | 'error'
type LiveListener = (event: LiveEvent) => void

let close: (() => void) | null = null
const listeners = new Set<LiveListener>()

function emit(event: LiveEvent) {
  for (const listener of listeners) listener(event)
}

export function subscribeLiveChanges(listener: LiveListener): () => void {
  listeners.add(listener)
  close ??= openReopenedStream('/api/live/changes', {
    event: 'live_changed',
    onEvent: () => emit('changed'),
    onOpen: () => emit('open'),
    onError: () => emit('error'),
  })
  return () => {
    listeners.delete(listener)
    if (listeners.size > 0) return
    close?.()
    close = null
  }
}
