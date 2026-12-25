import { formatActor } from '../../../hosted/projection/activityProjection'
import { joinParts, STRINGS } from '../../../strings'
import { firstLine } from './text'
import type { WorkerNode, WorkerTreeRow } from './types'

export function workerTreeRows(workers: readonly WorkerNode[], rootId: string): WorkerTreeRow[] {
  const byId = new Map(workers.map((worker) => [worker.id, worker]))
  const children = new Map<string, WorkerNode[]>()
  for (const worker of workers) {
    const parent = worker.parentId
    const list = children.get(parent) ?? []
    list.push(worker)
    children.set(parent, list)
  }
  const sort = (items: WorkerNode[]) =>
    items.sort(
      (a, b) => a.spawnSeq - b.spawnSeq || a.firstSeq - b.firstSeq || a.id.localeCompare(b.id),
    )
  const rows: WorkerTreeRow[] = []
  const visited = new Set<string>()
  const visit = (worker: WorkerNode, depth: number) => {
    if (visited.has(worker.id)) return
    visited.add(worker.id)
    rows.push({ id: worker.id, worker, depth })
    for (const child of sort(children.get(worker.id) ?? [])) visit(child, depth + 1)
  }
  for (const worker of sort(children.get(rootId) ?? [])) visit(worker, 0)
  for (const worker of sort(
    workers.filter((item) => !visited.has(item.id) && !byId.has(item.parentId)),
  ))
    visit(worker, 0)
  for (const worker of sort(workers.filter((item) => !visited.has(item.id)))) visit(worker, 0)
  return rows
}

export function workerAttention(worker: WorkerNode): boolean {
  return (
    worker.status === 'failed' || worker.status === 'cancelled' || worker.approvalIds.length > 0
  )
}

export function workerActive(worker: WorkerNode): boolean {
  return ['running', 'queued', 'waiting'].includes(worker.status)
}

function latestWorkerActivity(worker: WorkerNode): string {
  if (worker.approvalIds.length > 0) return STRINGS.chat.workers.approvalRequired
  if (worker.awaitedSlot !== undefined) return worker.awaitedSlot
  if ((worker.status === 'failed' || worker.status === 'cancelled') && worker.summary !== '')
    return firstLine(worker.summary, 120)
  if (worker.currentTool !== undefined) return worker.currentTool
  for (let index = worker.activities.length - 1; index >= 0; index -= 1) {
    const text = worker.activities[index].text
    if (text !== undefined && text.trim() !== '') return firstLine(text, 120)
  }
  return worker.summary !== '' ? worker.summary : firstLine(worker.task, 120)
}

export function workerDetails(worker: WorkerNode): string {
  const actor = formatActor(worker.harness, worker.model) ?? ''
  const activity = latestWorkerActivity(worker)
  return activity.startsWith(actor) ? activity : joinParts([activity, actor])
}

export function workerElapsedLabel(worker: WorkerNode, now: number): string {
  if (worker.status === 'queued' || worker.startedAtMs === undefined) return ''
  const end = worker.endedAtMs ?? now
  const seconds = Math.max(0, Math.floor((end - worker.startedAtMs) / 1000))
  return STRINGS.common.workers.elapsedLabel(seconds)
}

export function workerUsageLabel(worker: WorkerNode): string {
  const parts: string[] = []
  if (worker.usage.used !== undefined) {
    parts.push(STRINGS.common.workers.contextUsageLabel(worker.usage.used, worker.usage.size))
  }
  if (worker.usage.costAmount !== undefined) {
    parts.push(
      STRINGS.common.workers.costUsageLabel(
        worker.usage.partialCost,
        worker.usage.costAmount.toFixed(4),
        worker.usage.costCurrency,
      ),
    )
  }
  return joinParts(parts)
}
