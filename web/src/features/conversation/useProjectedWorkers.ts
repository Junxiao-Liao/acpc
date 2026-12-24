import { useMemo, useRef } from 'react'

import type { SessionEvent } from './types'
import type { WorkerNode, WorkerTreeRow } from './workers'
import { createWorkerProjector, workerTreeRows } from './workers'

export function useProjectedWorkers(events: readonly SessionEvent[]) {
  const projectorRef = useRef<ReturnType<typeof createWorkerProjector> | null>(null)
  if (projectorRef.current === null) projectorRef.current = createWorkerProjector()
  const projector = projectorRef.current
  return useMemo(() => projector(events), [events, projector])
}

export function useWorkerTreeRows(workers: readonly WorkerNode[], rootId: string): WorkerTreeRow[] {
  const cacheRef = useRef<{
    rootId: string
    rows: WorkerTreeRow[]
    shape: Map<string, { parentId: string; spawnSeq: number }>
  } | null>(null)
  return useMemo(() => {
    const cached = cacheRef.current
    const byId = new Map(workers.map((worker) => [worker.id, worker]))
    const reusable =
      cached !== null &&
      cached.rootId === rootId &&
      cached.rows.length === workers.length &&
      cached.rows.every((row) => {
        const worker = byId.get(row.id)
        const shape = cached.shape.get(row.id)
        return (
          worker !== undefined &&
          shape !== undefined &&
          worker.parentId === shape.parentId &&
          worker.spawnSeq === shape.spawnSeq
        )
      })
    if (reusable && cached !== null) {
      const rows: WorkerTreeRow[] = []
      for (const row of cached.rows) {
        const worker = byId.get(row.id)
        if (worker === undefined) continue
        rows.push(worker === row.worker ? row : { ...row, worker })
      }
      cacheRef.current = { ...cached, rows }
      return rows
    }
    const rows = workerTreeRows(workers, rootId)
    cacheRef.current = {
      rootId,
      rows,
      shape: new Map(
        workers.map((worker) => [
          worker.id,
          { parentId: worker.parentId, spawnSeq: worker.spawnSeq },
        ]),
      ),
    }
    return rows
  }, [workers, rootId])
}
