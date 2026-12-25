import { STRINGS } from '../../../strings'
import type { WorkerNode, WorkerStatus } from './types'

const STATUS_GLYPHS: Record<WorkerStatus, string> = {
  running: '●',
  queued: '◌',
  waiting: '◌',
  done: '✓',
  failed: '×',
  cancelled: '⊘',
}

export function workerMark(worker: WorkerNode): { glyph: string; tone: string } {
  return worker.approvalIds.length > 0
    ? { glyph: '!', tone: 'approval' }
    : { glyph: STATUS_GLYPHS[worker.status], tone: worker.status }
}

export function workerStatusLabel(worker: WorkerNode): string {
  return STRINGS.common.status[worker.status]
}
