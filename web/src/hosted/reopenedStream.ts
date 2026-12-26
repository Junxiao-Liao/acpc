const FIRST_PAUSE_MS = 2000
const LONGEST_PAUSE_MS = 30_000

type StreamHandlers = {
  event: string
  onEvent: () => void
  onOpen: (again: boolean) => void
  onError: () => void
}

export function openReopenedStream(
  path: string,
  { event, onEvent, onOpen, onError }: StreamHandlers,
): () => void {
  let source: EventSource | null = null
  let timer: number | undefined
  let pause = FIRST_PAUSE_MS
  let interrupted = false

  const open = () => {
    const opened = new EventSource(path)
    source = opened
    opened.addEventListener(event, onEvent)
    opened.onopen = () => {
      pause = FIRST_PAUSE_MS
      onOpen(interrupted)
      interrupted = false
    }
    opened.onerror = () => {
      interrupted = true
      if (opened.readyState === EventSource.CLOSED) {
        timer = window.setTimeout(open, pause)
        pause = Math.min(LONGEST_PAUSE_MS, pause * 2)
      }
      onError()
    }
  }

  open()
  return () => {
    window.clearTimeout(timer)
    if (source === null) return
    source.onopen = null
    source.onerror = null
    source.close()
  }
}
