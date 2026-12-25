import { createWorkerConversation } from '../timeline/workerConversation'
import type { SessionEvent } from '../types'
import { applyWorkerEvent } from './events'
import type { WorkerNode } from './types'
import { workerFailure } from './workerFailure'

const copyOf = (worker: WorkerNode): WorkerNode => ({
  ...worker,
  usage: { ...worker.usage },
  approvalIds: [...worker.approvalIds],
})

export function createWorkerProjector(): (events: readonly SessionEvent[]) => WorkerNode[] {
  let rootId = ''
  let count = 0
  let first: SessionEvent | undefined
  let last: SessionEvent | undefined
  let workers = new Map<string, WorkerNode>()
  let copies = new Map<string, WorkerNode>()
  let shown: WorkerNode[] = []

  const failureOf = ({ id, status, stopReason }: WorkerNode, events: readonly SessionEvent[]) =>
    status === 'failed'
      ? workerFailure(createWorkerConversation(rootId, id)(events), stopReason)
      : undefined

  const continues = (events: readonly SessionEvent[]): boolean =>
    count > 0 && count <= events.length && events[0] === first && events[count - 1] === last

  return (events) => {
    if (!continues(events)) {
      rootId = events[0]?.logical_session_id ?? ''
      count = 0
      workers = new Map()
      copies = new Map()
      shown = []
    }
    const changed = new Set<string>()
    for (const event of events.slice(count)) applyWorkerEvent(workers, event, rootId, changed)
    count = events.length
    first = events[0]
    last = events[events.length - 1]
    if (changed.size === 0) return shown
    for (const id of changed) {
      const worker = workers.get(id)
      if (worker !== undefined)
        copies.set(id, { ...copyOf(worker), failure: failureOf(worker, events) })
    }
    shown = [...workers.keys()].flatMap((id) => copies.get(id) ?? [])
    return shown
  }
}
