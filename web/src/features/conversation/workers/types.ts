export type WorkerStatus = 'running' | 'queued' | 'waiting' | 'done' | 'failed' | 'cancelled'
export type WorkerMessage = { direction: 'dispatch' | 'report'; text: string }
export type WorkerActivity = {
  id: string
  kind: 'tool' | 'output' | 'thought' | 'plan'
  title: string
  status?: string
  text?: string
}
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
  awaitedSlot?: string
  turn: number
  task: string
  report: string
  summary: string
  cwd?: string
  harness?: string
  model?: string
  effort?: string
  usage: WorkerUsage
  messages: WorkerMessage[]
  activities: WorkerActivity[]
  currentTool?: string
  currentToolId?: string
  approvalIds: string[]
  toolCount: number
  firstSeq: number
  lastSeq: number
  startedAtMs?: number
  endedAtMs?: number
}
export type WorkerTreeRow = { id: string; worker: WorkerNode; depth: number }
