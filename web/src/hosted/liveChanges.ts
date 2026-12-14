type LiveListener = (event: 'changed' | 'open' | 'error') => void

let source: EventSource | null = null
let references = 0
const listeners = new Set<LiveListener>()

function emit(event: 'changed' | 'open' | 'error') {
  for (const listener of listeners) listener(event)
}

export function subscribeLiveChanges(listener: LiveListener): () => void {
  listeners.add(listener)
  references += 1
  if (source === null) {
    source = new EventSource('/api/live/changes')
    source.addEventListener('live_changed', () => emit('changed'))
    source.onopen = () => emit('open')
    source.onerror = () => emit('error')
  }
  return () => {
    listeners.delete(listener)
    references = Math.max(0, references - 1)
    if (references === 0 && source !== null) {
      source.close()
      source = null
    }
  }
}
