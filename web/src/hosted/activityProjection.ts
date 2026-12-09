export type Activity = {
  id: number
  kind: 'tool' | 'worker'
  title: string | null
  name: string | null
  status: string
  tone: 'neutral' | 'active' | 'failed'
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

export function activityKey(update: Record<string, unknown>, scope: unknown): string | null {
  const kind = update.sessionUpdate
  const worker = kind === 'subagent_update'
  if (!worker && kind !== 'tool_call' && kind !== 'tool_call_update') return null
  const id = identifier(worker ? update.sessionId : update.toolCallId)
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

function workerStatus(value: unknown): [string, Activity['tone']] {
  const state = record(value)
  if (state?.state === 'running') return ['Running', 'active']
  if (state?.state !== 'idle') return ['Status unavailable', 'neutral']
  switch (state.stopReason) {
    case 'end_turn':
      return ['Completed', 'neutral']
    case 'cancelled':
      return ['Cancelled', 'neutral']
    case 'error':
      return ['Failed', 'failed']
    case 'refusal':
      return ['Refused', 'failed']
    case 'max_tokens':
    case 'max_turn_requests':
      return ['Limit reached', 'neutral']
    default:
      return ['Idle', 'neutral']
  }
}

export function updateActivity(id: number, update: Record<string, unknown>, previous?: Activity): Activity {
  const worker = update.sessionUpdate === 'subagent_update'
  const state = worker ? update.state : update.status
  const [status, tone] =
    state === undefined && previous !== undefined
      ? [previous.status, previous.tone]
      : worker
        ? workerStatus(state)
        : toolStatus(state === undefined ? null : state)
  return {
    id: previous?.id ?? id,
    kind: worker ? 'worker' : 'tool',
    title: label(update.title, previous?.title ?? null),
    name: worker ? null : label(update.name, previous?.name ?? null),
    status,
    tone,
  }
}
