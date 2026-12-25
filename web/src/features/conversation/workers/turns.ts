import type { WorkerNode } from './types'

const observedStarts = new Map<string, number>()
const observedEnds = new Map<string, number>()

function observeStart(id: string): number {
  const existing = observedStarts.get(id)
  if (existing !== undefined) return existing
  if (observedStarts.size > 1024) {
    const oldest = observedStarts.keys().next().value
    if (oldest !== undefined) observedStarts.delete(oldest)
  }
  const now = Date.now()
  observedStarts.set(id, now)
  return now
}

function observeEnd(id: string): number {
  const existing = observedEnds.get(id)
  if (existing !== undefined) return existing
  if (observedEnds.size > 1024) {
    const oldest = observedEnds.keys().next().value
    if (oldest !== undefined) observedEnds.delete(oldest)
  }
  const now = Date.now()
  observedEnds.set(id, now)
  return now
}

function turnKey(worker: Pick<WorkerNode, 'id' | 'turn'>): string {
  return `${worker.id}:${worker.turn}`
}

export function openTurn(worker: WorkerNode) {
  worker.turn += 1
  worker.startedAtMs = undefined
  worker.endedAtMs = undefined
}

export function startTurn(worker: WorkerNode) {
  worker.startedAtMs ??= observeStart(turnKey(worker))
}

export function endTurn(worker: WorkerNode) {
  worker.endedAtMs = observeEnd(turnKey(worker))
}
