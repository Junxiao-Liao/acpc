import { joinParts, STRINGS } from '../../../strings'
import { agentName } from '../../models/agentNames'
import type { WorkerNode, WorkerTreeRow } from './types'
import { firstLine } from './updates'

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

export const workerAttention = (worker: WorkerNode): boolean =>
  worker.status === 'failed' || workerAsks(worker)

export function workerActive(worker: WorkerNode): boolean {
  return ['running', 'queued', 'waiting'].includes(worker.status)
}

export const workerAsks = ({ approvalIds }: WorkerNode): boolean => approvalIds.length > 0

export const workerStateLabel = (worker: WorkerNode): string =>
  workerAsks(worker) ? STRINGS.frame.states.waiting : STRINGS.common.status[worker.status]

export const workerModel = (worker: WorkerNode): string => agentName(worker) ?? ''

export function workerActivity(worker: WorkerNode): string {
  if (worker.atOnce !== undefined) return STRINGS.chat.workers.waitsForPlace(worker.atOnce)
  const ended = worker.status === 'failed' || worker.status === 'cancelled'
  if (ended && worker.summary !== '') return worker.summary
  const tool = worker.runningTools[worker.runningTools.length - 1]?.title
  if (tool !== undefined) return tool
  const said = workerActive(worker) ? firstLine(worker.said?.text ?? '') : ''
  return said === '' ? worker.summary : said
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
