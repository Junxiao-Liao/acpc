import type { HistoryPage, SessionEvent } from '../types'
import { mergedEvents, validEvent, validPage } from './historyPages'
import { createRowProjection } from './rowProjection'
import type { Row } from './rows'

const MAX_OLDER_PAGES = 4

export type TimelineSnapshot = {
  floor: number
  liveEvents: readonly SessionEvent[]
  everyEvent: readonly SessionEvent[]
  rows: readonly Row[]
  atLatest: boolean
}

export type Timeline = ReturnType<typeof createTimeline>

export function createTimeline(id: string) {
  let latest: SessionEvent[] = []
  let older: SessionEvent[][] = []
  let controls: readonly SessionEvent[] = []
  let cursor = 0
  let floor = 1
  let liveFloor = 1
  let projection = createRowProjection(id)
  let cached: TimelineSnapshot | null = null
  const listeners = new Set<() => void>()

  const showsLatest = () => older.length < MAX_OLDER_PAGES

  const changed = () => {
    cached = null
    for (const listener of listeners) listener()
  }

  const rebuild = () => {
    projection = createRowProjection(id)
    const shown = showsLatest() ? [...older, latest] : older
    for (const event of controls) if (event.kind === 'harness_bound') projection.apply(event)
    for (const event of shown.flat()) projection.apply(event)
    changed()
  }

  const nextEvents = (batch: readonly SessionEvent[]): SessionEvent[] | null => {
    const fresh = batch.filter((event) => validEvent(id, event) && event.seq > cursor)
    return fresh.every((event, index) => event.seq === cursor + 1 + index) ? fresh : null
  }

  const snapshot = (): TimelineSnapshot => {
    if (cached !== null) return cached
    const liveEvents = [...controls, ...latest]
    cached = {
      floor,
      liveEvents,
      everyEvent:
        older.length === 0 ? liveEvents : mergedEvents(controls, [...older.flat(), ...latest]),
      rows: projection.rows(),
      atLatest: showsLatest(),
    }
    return cached
  }

  const restart = (page: Pick<HistoryPage, 'head' | 'floor' | 'state' | 'events'>) => {
    const canonical = new Set(page.events.map(({ seq }) => seq))
    controls = page.state.filter(({ seq }) => seq <= page.floor && !canonical.has(seq))
    latest = [...page.events]
    older = []
    cursor = page.head
    floor = page.floor
    liveFloor = page.floor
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
    open: (page: HistoryPage): boolean => {
      if (!validPage(page, id)) return false
      restart(page)
      return true
    },
    clear: () => restart({ head: 0, floor: 1, state: [], events: [] }),
    prepend: (page: HistoryPage): boolean => {
      if (!validPage(page, id) || page.head !== floor - 1) return false
      older = [[...page.events], ...older].slice(0, MAX_OLDER_PAGES)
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
        if (showsLatest()) projection.apply(event)
      }
      changed()
      return true
    },
    showLatest: () => {
      if (older.length === 0) return
      older = []
      floor = liveFloor
      rebuild()
    },
  }
}
