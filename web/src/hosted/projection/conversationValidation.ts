import type { BridgeSnapshot, HistoryPage, SessionEvent } from '../types'

export function validSessionEvent(id: string, event: SessionEvent): boolean {
  return (
    typeof event === 'object' &&
    event !== null &&
    event.logical_session_id === id &&
    Number.isSafeInteger(event.seq) &&
    event.seq > 0
  )
}

export function validBridgeSnapshot(value: BridgeSnapshot, id: string): boolean {
  if (
    typeof value !== 'object' ||
    value === null ||
    value.version !== 1 ||
    value.logical_session_id !== id ||
    !Number.isSafeInteger(value.head) ||
    !Number.isSafeInteger(value.floor) ||
    value.head < 0 ||
    value.floor < 1 ||
    value.head < value.floor - 1 ||
    !Array.isArray(value.state) ||
    !Array.isArray(value.events)
  ) {
    return false
  }
  let previous = 0
  for (const event of value.state) {
    if (!validSessionEvent(id, event) || event.seq <= previous || event.seq > value.floor)
      return false
    previous = event.seq
  }
  if (value.events.length !== value.head - value.floor + 1) return false
  for (const [index, event] of value.events.entries()) {
    if (!validSessionEvent(id, event) || event.seq !== value.floor + index) return false
  }
  return true
}

export function validHistoryPage(page: HistoryPage, id: string): boolean {
  if (
    page.version !== 1 ||
    page.logical_session_id !== id ||
    page.floor < 1 ||
    page.head < page.floor - 1
  )
    return false
  let previous = 0
  for (const event of page.state) {
    if (!validSessionEvent(id, event) || event.seq <= previous || event.seq > page.floor)
      return false
    previous = event.seq
  }
  for (const [index, event] of page.events.entries()) {
    if (!validSessionEvent(id, event) || event.seq !== page.floor + index) return false
  }
  if (page.events.length === 0) return page.head === page.floor - 1
  return page.events[page.events.length - 1].seq === page.head
}

export function urgentEvent(event: SessionEvent): boolean {
  return event.kind === 'permission_requested' || event.kind === 'elicitation_requested'
}
