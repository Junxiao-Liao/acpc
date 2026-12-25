import type { WorkerNode } from '../workers'
import { researchKey } from './researchState'

export function researchWorker(
  workers: ReadonlyMap<string, WorkerNode>,
  turnId: string,
  name: string,
): WorkerNode | undefined {
  const belongs = (worker: WorkerNode | undefined): boolean =>
    worker !== undefined &&
    (worker.parentId === researchKey(turnId) || belongs(workers.get(worker.parentId)))
  return [...workers.values()].find((worker) => worker.name === name && belongs(worker))
}
