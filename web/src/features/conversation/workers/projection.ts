import type { SessionEvent } from '../types'

import { applyWorkerEvent } from './events'
import type { WorkerNode } from './types'

function copyWorker(worker: WorkerNode): WorkerNode {
  return {
    ...worker,
    usage: { ...worker.usage },
    messages: [...worker.messages],
    activities: worker.activities.map((activity) => ({ ...activity })),
    approvalIds: [...worker.approvalIds],
  }
}

type WorkerProjectionCache = {
  logicalId: string
  firstEvent?: SessionEvent
  lastEvent?: SessionEvent
  count: number
  workers: Map<string, WorkerNode>
  copies: Map<string, WorkerNode>
  materialized: WorkerNode[]
  dirty: Set<string>
}

export function createWorkerProjector(): (events: ReadonlyArray<SessionEvent>) => WorkerNode[] {
  let cache: WorkerProjectionCache | undefined
  return (events) => {
    const logicalId = events[0]?.logical_session_id ?? ''
    const append =
      cache !== undefined &&
      cache.logicalId === logicalId &&
      cache.count > 0 &&
      cache.count <= events.length &&
      events[0] === cache.firstEvent &&
      events[cache.count - 1] === cache.lastEvent
    if (cache === undefined || !append) {
      cache = {
        logicalId,
        count: 0,
        workers: new Map(),
        copies: new Map(),
        materialized: [],
        dirty: new Set(),
      }
    }
    const current = cache
    for (let index = current.count; index < events.length; index += 1) {
      applyWorkerEvent(current.workers, events[index], logicalId, current.dirty)
    }
    current.count = events.length
    current.firstEvent = events[0]
    current.lastEvent = events[events.length - 1]
    if (current.dirty.size === 0) return current.materialized
    for (const id of current.dirty) {
      const worker = current.workers.get(id)
      if (worker !== undefined) current.copies.set(id, copyWorker(worker))
    }
    current.dirty.clear()
    current.materialized = [...current.workers.values()].map(
      (worker) => current.copies.get(worker.id) ?? copyWorker(worker),
    )
    return current.materialized
  }
}
