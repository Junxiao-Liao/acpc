import { type Fields, firstText, record } from './values'

export type WorkerStatus = 'running' | 'queued' | 'waiting' | 'done' | 'failed' | 'cancelled'

const GOOD_ENDS = new Set(['end_turn', 'completed', 'done'])

function statusFrom(state: string | undefined, stopReason: string | undefined): WorkerStatus {
  if (state === 'running' || state === 'queued') return state
  if (state === 'waiting' || state === 'pending') return 'waiting'
  if (stopReason === 'cancelled') return 'cancelled'
  if (stopReason !== undefined) return GOOD_ENDS.has(stopReason) ? 'done' : 'failed'
  return state === 'idle' ? 'done' : 'waiting'
}

export function workerStatusIn(update: Fields): { status: WorkerStatus; stopReason?: string } {
  const state = record(update.state)
  const stopReason = firstText(state?.stopReason, update.stopReason)
  return { status: statusFrom(firstText(state?.state, update.status), stopReason), stopReason }
}
