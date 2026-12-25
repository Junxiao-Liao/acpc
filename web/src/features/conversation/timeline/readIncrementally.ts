import type { SessionEvent } from '../types'

type Reading<Result> = { apply: (event: SessionEvent) => void; result: () => Result }

export function readIncrementally<Result>(
  start: () => Reading<Result>,
): (events: readonly SessionEvent[]) => Result {
  let reading = start()
  let read: { count: number; last: SessionEvent | undefined } = { count: 0, last: undefined }
  return (events) => {
    if (read.count > events.length || (read.count > 0 && events[read.count - 1] !== read.last)) {
      reading = start()
      read = { count: 0, last: undefined }
    }
    for (const event of events.slice(read.count)) reading.apply(event)
    read = { count: events.length, last: events[events.length - 1] }
    return reading.result()
  }
}
