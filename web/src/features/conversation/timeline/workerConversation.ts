import type { SessionEvent } from '../types'
import { createRowProjection } from './rowProjection'
import type { Row } from './rows'

export function createWorkerConversation(rootId: string, workerId: string) {
  let projection = createRowProjection(rootId, workerId)
  let read: { count: number; last: SessionEvent | undefined } = { count: 0, last: undefined }
  return (events: readonly SessionEvent[]): readonly Row[] => {
    if (read.count > events.length || (read.count > 0 && events[read.count - 1] !== read.last)) {
      projection = createRowProjection(rootId, workerId)
      read = { count: 0, last: undefined }
    }
    for (const event of events.slice(read.count)) projection.apply(event)
    read = { count: events.length, last: events[events.length - 1] }
    return projection.rows()
  }
}
