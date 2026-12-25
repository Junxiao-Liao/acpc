import type { ToolCall } from './toolCall'
import type { WorkerStatus } from './workerStatus'

export type PlanEntry = { text: string; status: 'open' | 'working' | 'done' }
export type Decision = 'approve' | 'deny' | 'always_this_session' | 'cancel'
export type Answer = { question: string; answer: string }

export type RowBody =
  | { kind: 'prompt'; text: string; turnId?: string; at?: number }
  | { kind: 'message'; text: string; at?: number }
  | { kind: 'thought'; text: string; startedAt?: number; endedAt?: number; ended: boolean }
  | { kind: 'tool'; call: ToolCall }
  | { kind: 'plan'; entries: readonly PlanEntry[]; text: string }
  | { kind: 'worker'; workerId: string; title: string; status: WorkerStatus }
  | { kind: 'notice'; text: string }
  | { kind: 'harness'; harness: string }
  | { kind: 'decision'; decision: Decision; subject: string; origin?: string }
  | { kind: 'answers'; outcome: string; question: string; answers: readonly Answer[] }
  | { kind: 'stopped' }
  | { kind: 'failed'; reason?: string; turnId?: string }

export type Row = RowBody & { key: string; seq: number }
export type RowOf<Kind extends RowBody['kind']> = Extract<Row, { kind: Kind }>
