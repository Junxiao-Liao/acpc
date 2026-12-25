import type { WorkerNode } from './types'

export function openTurn(worker: WorkerNode) {
  worker.turnBegan = false
  worker.startedAtMs = undefined
  worker.endedAtMs = undefined
}

export function startTurn(worker: WorkerNode, at: number | undefined) {
  if (!worker.turnBegan) worker.startedAtMs = at
  worker.turnBegan = true
}

export function endTurn(worker: WorkerNode, at: number | undefined) {
  worker.endedAtMs = at
}
