import type { HistoryPage, SessionEvent } from '../types'

const UNREADABLE = 'unreadable'

export function validEvent(id: string, value: unknown): value is SessionEvent {
  if (typeof value !== 'object' || value === null) return false
  const event = value as SessionEvent
  return event.logical_session_id === id && Number.isSafeInteger(event.seq) && event.seq > 0
}

export const urgentEvent = (event: SessionEvent): boolean =>
  event.kind === 'permission_requested' || event.kind === 'elicitation_requested'

export const unreadableEvent = (id: string, seq: number, follows = seq - 1): SessionEvent => ({
  logical_session_id: id,
  seq,
  kind: UNREADABLE,
  follows,
})

export const isUnreadable = ({ kind }: SessionEvent): boolean => kind === UNREADABLE

export function readEvents(
  id: string,
  after: number,
  values: readonly unknown[],
  head?: number,
  joined = false,
): SessionEvent[] {
  const events: SessionEvent[] = []
  let last = after
  let unreadable = 0
  const leaveOutUntil = (seq: number) => {
    if (seq > last && (unreadable > 0 || !joined)) events.push(unreadableEvent(id, seq, last))
  }
  for (const value of values) {
    if (!validEvent(id, value)) {
      unreadable += 1
      continue
    }
    if (value.seq <= last || (head !== undefined && value.seq > head)) continue
    leaveOutUntil(value.seq - 1)
    events.push(value)
    last = value.seq
    unreadable = 0
  }
  leaveOutUntil(head ?? last + unreadable)
  return events
}

export function readPage(id: string, page: HistoryPage): HistoryPage | null {
  if (typeof page !== 'object' || page === null) return null
  const { version, logical_session_id, floor, head, state, events, joined } = page
  const known =
    version === 1 &&
    logical_session_id === id &&
    Number.isSafeInteger(floor) &&
    Number.isSafeInteger(head) &&
    floor >= 1 &&
    head >= floor - 1 &&
    Array.isArray(state) &&
    Array.isArray(events)
  if (!known) return null
  return {
    ...page,
    state: state
      .filter((event) => validEvent(id, event) && event.seq <= floor)
      .sort((left, right) => left.seq - right.seq),
    events: readEvents(id, floor - 1, events, head, joined),
  }
}

export function mergedEvents(
  controls: readonly SessionEvent[],
  events: readonly SessionEvent[],
): SessionEvent[] {
  const replaced = new Set(controls.map(({ seq }) => seq))
  return [...controls, ...events.filter(({ seq }) => !replaced.has(seq))].sort(
    (a, b) => a.seq - b.seq,
  )
}
