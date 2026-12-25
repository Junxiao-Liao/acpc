import { validEvent } from '../../../../features/conversation/timeline/historyPages'
import type { BridgeSnapshot } from '../../../types'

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
    if (!validEvent(id, event) || event.seq <= previous || event.seq > value.floor) return false
    previous = event.seq
  }
  if (value.events.length !== value.head - value.floor + 1) return false
  return value.events.every(
    (event, index) => validEvent(id, event) && event.seq === value.floor + index,
  )
}
