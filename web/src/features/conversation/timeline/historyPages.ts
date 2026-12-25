import type { HistoryPage, SessionEvent } from '../types'

export function validEvent(id: string, event: SessionEvent): boolean {
  return (
    typeof event === 'object' &&
    event !== null &&
    event.logical_session_id === id &&
    Number.isSafeInteger(event.seq) &&
    event.seq > 0
  )
}

export const urgentEvent = (event: SessionEvent): boolean =>
  event.kind === 'permission_requested' || event.kind === 'elicitation_requested'

export function validPage(page: HistoryPage, id: string): boolean {
  if (
    page.version !== 1 ||
    page.logical_session_id !== id ||
    page.floor < 1 ||
    page.head < page.floor - 1
  )
    return false
  let previous = 0
  for (const event of page.state) {
    if (!validEvent(id, event) || event.seq <= previous || event.seq > page.floor) return false
    previous = event.seq
  }
  for (const [index, event] of page.events.entries()) {
    if (!validEvent(id, event) || event.seq !== page.floor + index) return false
  }
  if (page.events.length === 0) return page.head === page.floor - 1
  return page.events[page.events.length - 1].seq === page.head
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
