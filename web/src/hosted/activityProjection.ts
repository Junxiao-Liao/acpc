export type Activity = {
  id: number
  kind: 'tool' | 'worker'
  title: string | null
  name: string | null
  status: string
  tone: 'neutral' | 'active' | 'failed' | 'cancelled'
  workerId?: string
}

export function record(input: unknown): Record<string, unknown> | null {
  return typeof input === 'object' && input !== null && !Array.isArray(input)
    ? (input as Record<string, unknown>)
    : null
}

export function identifier(value: unknown): string | null {
  return typeof value === 'string' && value !== '' ? value : null
}

function label(value: unknown, previous: string | null): string | null {
  if (value === null) return null
  return typeof value === 'string' ? value.trim().slice(0, 160) || null : previous
}

export function rootOrchestrationUpdate(event: { kind: string; logical_session_id: string; session_id?: unknown }): boolean {
  return event.kind === 'orchestration_update' && event.session_id === event.logical_session_id
}

export function activityKey(update: Record<string, unknown>, scope: unknown): string | null {
  const kind = update.sessionUpdate
  const worker = kind === 'subagent_update'
  if (!worker && kind !== 'tool_call' && kind !== 'tool_call_update') return null
  const id = identifier(worker ? update.sessionId ?? update.subagentId : update.toolCallId)
  return id === null ? null : JSON.stringify([worker, identifier(scope), id])
}

function toolStatus(value: unknown): [string, Activity['tone']] {
  switch (value) {
    case null:
    case 'pending':
      return ['Pending', 'neutral']
    case 'in_progress':
      return ['Running', 'active']
    case 'paused':
      return ['Paused', 'active']
    case 'completed':
      return ['Completed', 'neutral']
    case 'failed':
      return ['Failed', 'failed']
    case 'cancelled':
      return ['Cancelled', 'neutral']
    default:
      return ['Status unavailable', 'neutral']
  }
}

function workerStatus(update: Record<string, unknown>): [string, Activity['tone']] {
  const state = record(update.state)
  const stateName = typeof state?.state === 'string' ? state.state : typeof update.status === 'string' ? update.status : undefined
  const stopReason = typeof state?.stopReason === 'string' ? state.stopReason : typeof update.stopReason === 'string' ? update.stopReason : undefined
  if (stateName === 'running') return ['Running', 'active']
  if (stateName === 'waiting' || stateName === 'pending' || stateName === 'queued') return ['Waiting', 'active']
  switch (stopReason) {
    case 'cancelled':
      return ['Cancelled', 'cancelled']
    case 'end_turn':
    case 'completed':
    case 'done':
      return ['Done', 'neutral']
    case undefined:
      return stateName === 'idle' ? ['Done', 'neutral'] : ['Status unavailable', 'neutral']
    default:
      return ['Failed', 'failed']
  }
}

export function updateActivity(id: number, update: Record<string, unknown>, previous?: Activity): Activity {
  const worker = update.sessionUpdate === 'subagent_update'
  const state = worker ? update.state : update.status
  const [status, tone] =
    state === undefined && previous !== undefined
      ? [previous.status, previous.tone]
      : worker
        ? workerStatus(update)
        : toolStatus(state === undefined ? null : state)
  return {
    id: previous?.id ?? id,
    kind: worker ? 'worker' : 'tool',
    title: label(update.title, previous?.title ?? null),
    name: worker ? null : label(update.name, previous?.name ?? null),
    status,
    tone,
    ...(worker && identifier(update.sessionId ?? update.subagentId) !== null ? { workerId: identifier(update.sessionId ?? update.subagentId) ?? undefined } : {}),
  }
}
