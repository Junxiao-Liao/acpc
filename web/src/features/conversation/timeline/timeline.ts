import type { HistoryPage, SessionEvent } from '../types'
import { mergedEvents, readPage, validEvent } from './historyPages'
import { createRowProjection } from './rowProjection'
import type { Row } from './rows'

export type TimelineSnapshot = {
  floor: number
  liveEvents: readonly SessionEvent[]
  everyEvent: readonly SessionEvent[]
  rows: readonly Row[]
}

export type Timeline = ReturnType<typeof createTimeline>

export function createTimeline(id: string) {
  let latest: SessionEvent[] = []
  let older: readonly SessionEvent[] = []
  let controls: readonly SessionEvent[] = []
  let beforeLatest: readonly SessionEvent[] = []
  let cursor = 0
  let floor = 1
  let projection = createRowProjection(id)
  let cached: TimelineSnapshot | null = null
  const listeners = new Set<() => void>()

  const changed = () => {
    cached = null
    for (const listener of listeners) listener()
  }

  const rebuild = () => {
    beforeLatest = mergedEvents(controls, older)
    projection = createRowProjection(id)
    for (const event of controls) if (event.kind === 'harness_bound') projection.apply(event)
    for (const event of older) projection.apply(event)
    for (const event of latest) projection.apply(event)
    changed()
  }

  const nextEvents = (batch: readonly SessionEvent[]): SessionEvent[] | null => {
    const fresh = batch.filter((event) => validEvent(id, event) && event.seq > cursor)
    const follows = (event: SessionEvent, index: number) =>
      (event.follows ?? event.seq - 1) === (index === 0 ? cursor : fresh[index - 1].seq)
    return fresh.every(follows) ? fresh : null
  }

  const snapshot = (): TimelineSnapshot => {
    if (cached !== null) return cached
    const liveEvents = [...controls, ...latest]
    cached = {
      floor,
      liveEvents,
      everyEvent: older.length === 0 ? liveEvents : [...beforeLatest, ...latest],
      rows: projection.rows(),
    }
    return cached
  }

  const restart = (page: Pick<HistoryPage, 'head' | 'floor' | 'state' | 'events'>) => {
    const canonical = new Set(page.events.map(({ seq }) => seq))
    controls = page.state.filter(({ seq }) => !canonical.has(seq))
    latest = [...page.events]
    older = []
    cursor = page.head
    floor = page.floor
    rebuild()
  }

  return {
    cursor: () => cursor,
    subscribe: (listener: () => void) => {
      listeners.add(listener)
      return () => {
        listeners.delete(listener)
      }
    },
    snapshot,
    open: (answer: HistoryPage): boolean => {
      const page = readPage(id, answer)
      if (page === null) return false
      restart(page)
      return true
    },
    clear: () => restart({ head: 0, floor: 1, state: [], events: [] }),
    prepend: (answer: HistoryPage): boolean => {
      const page = readPage(id, answer)
      if (page === null || page.head !== floor - 1) return false
      older = [...page.events, ...older]
      floor = page.floor
      rebuild()
      return true
    },
    apply: (batch: readonly SessionEvent[]): boolean => {
      const fresh = nextEvents(batch)
      if (fresh === null) return false
      if (fresh.length === 0) return true
      cursor = fresh[fresh.length - 1].seq
      for (const event of fresh) {
        latest.push(event)
        projection.apply(event)
      }
      changed()
      return true
    },
  }
}
