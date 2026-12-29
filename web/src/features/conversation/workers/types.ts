import type { WorkerStatus } from '../timeline/workerStatus'

export type WorkerUsage = {
  used?: number
  size?: number
  costAmount?: number
  costCurrency: string
  partialCost: boolean
}
export type WorkerNode = {
  id: string
  parentId: string
  spawnSeq: number
  tier: string
  name: string
  title: string
  status: WorkerStatus
  stopReason?: string
  failure?: string
  waitsFor?: string
  task: string
  summary: string
  said?: { id: string; text: string }
  runningTools: readonly { id: string; title: string }[]
  cwd?: string
  harness?: string
  model?: string
  effort?: string
  usage: WorkerUsage
  approvalIds: string[]
  firstSeq: number
  turnBegan: boolean
  startedAtMs?: number
  endedAtMs?: number
}
export type WorkerTreeRow = { id: string; worker: WorkerNode; depth: number }
