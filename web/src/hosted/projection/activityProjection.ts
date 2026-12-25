import { STRINGS } from '../../strings'

export type Activity = {
  id: number
  kind: 'tool' | 'worker'
  title: string | null
  name: string | null
  status: string
  tone: 'neutral' | 'active' | 'failed' | 'cancelled'
  workerId?: string
  actor?: string
}

export function formatActor(harness?: string | null, model?: string | null): string | undefined {
  const cleanHarness =
    typeof harness === 'string' && harness.trim() !== '' ? harness.trim() : undefined
  const cleanModel = typeof model === 'string' && model.trim() !== '' ? model.trim() : undefined
  if (cleanHarness !== undefined && cleanModel !== undefined)
    return STRINGS.chat.workers.actor(cleanHarness, cleanModel)
  return cleanHarness ?? cleanModel
}

function nonEmptyString(...values: unknown[]): string | undefined {
  return values.find((value): value is string => typeof value === 'string' && value !== '')
}

function modelFromConfigOptions(update: Record<string, unknown>): string | undefined {
  const raw = Array.isArray(update.configOptions)
    ? update.configOptions
    : Array.isArray(update.config_options)
      ? update.config_options
      : [update.configOption ?? update.config_option]
  for (const item of raw) {
    const option = record(item)
    if (option?.category !== 'model') continue
    const kind = record(option.kind)
    const value = nonEmptyString(
      option.currentValue,
      option.current_value,
      kind?.current_value,
      kind?.currentValue,
    )
    if (value !== undefined) return value
  }
  return undefined
}

export function modelFromUpdate(update: Record<string, unknown>): string | undefined {
  if (update.sessionUpdate === 'current_model_update') {
    const direct = nonEmptyString(
      update.currentModelId,
      update.modelId,
      update.current_model_id,
      record(update.models)?.currentModelId,
    )
    if (direct !== undefined) return direct
  }
  if (
    update.sessionUpdate === 'config_options_update' ||
    update.sessionUpdate === 'config_option_update'
  ) {
    return modelFromConfigOptions(update)
  }
  return undefined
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

export function rootOrchestrationUpdate(event: {
  kind: string
  logical_session_id: string
  session_id?: unknown
}): boolean {
  return event.kind === 'orchestration_update' && event.session_id === event.logical_session_id
}

export function activityKey(update: Record<string, unknown>, scope: unknown): string | null {
  const kind = update.sessionUpdate
  const worker = kind === 'subagent_update'
  if (!worker && kind !== 'tool_call' && kind !== 'tool_call_update') return null
  const id = identifier(worker ? (update.sessionId ?? update.subagentId) : update.toolCallId)
  return id === null ? null : JSON.stringify([worker, identifier(scope), id])
}

export function toolStatus(value: unknown): [string, Activity['tone']] {
  switch (value) {
    case null:
    case 'pending':
      return [STRINGS.common.status.pending, 'neutral']
    case 'in_progress':
      return [STRINGS.common.status.running, 'active']
    case 'paused':
      return [STRINGS.common.status.paused, 'active']
    case 'completed':
      return [STRINGS.common.status.completed, 'neutral']
    case 'failed':
      return [STRINGS.common.status.failed, 'failed']
    case 'cancelled':
      return [STRINGS.common.status.cancelled, 'neutral']
    default:
      return [STRINGS.common.status.unavailable, 'neutral']
  }
}

function workerStatus(update: Record<string, unknown>): [string, Activity['tone']] {
  const state = record(update.state)
  const stateName =
    typeof state?.state === 'string'
      ? state.state
      : typeof update.status === 'string'
        ? update.status
        : undefined
  const stopReason =
    typeof state?.stopReason === 'string'
      ? state.stopReason
      : typeof update.stopReason === 'string'
        ? update.stopReason
        : undefined
  if (stateName === 'running') return [STRINGS.common.status.running, 'active']
  if (stateName === 'queued') return [STRINGS.common.status.queued, 'active']
  if (stateName === 'waiting' || stateName === 'pending')
    return [STRINGS.common.status.waiting, 'active']
  switch (stopReason) {
    case 'cancelled':
      return [STRINGS.common.status.cancelled, 'cancelled']
    case 'end_turn':
    case 'completed':
    case 'done':
      return [STRINGS.common.status.done, 'neutral']
    case undefined:
      return stateName === 'idle'
        ? [STRINGS.common.status.done, 'neutral']
        : [STRINGS.common.status.unavailable, 'neutral']
    default:
      return [STRINGS.common.status.failed, 'failed']
  }
}

function activityStatus(
  worker: boolean,
  update: Record<string, unknown>,
  state: unknown,
  previous: Activity | undefined,
): [string, Activity['tone']] {
  if (state === undefined && previous !== undefined) return [previous.status, previous.tone]
  return worker ? workerStatus(update) : toolStatus(state === undefined ? null : state)
}

export function updateActivity(
  id: number,
  update: Record<string, unknown>,
  previous?: Activity,
  actor?: string,
): Activity {
  const worker = update.sessionUpdate === 'subagent_update'
  const state = worker ? update.state : update.status
  const [status, tone] = activityStatus(worker, update, state, previous)
  const resolvedActor = worker ? undefined : (previous?.actor ?? actor)
  const workerId = worker ? identifier(update.sessionId ?? update.subagentId) : null
  return {
    id: previous?.id ?? id,
    kind: worker ? 'worker' : 'tool',
    title: label(update.title, previous?.title ?? null),
    name: worker ? null : label(update.name, previous?.name ?? null),
    status,
    tone,
    ...(workerId !== null ? { workerId } : {}),
    ...(resolvedActor !== undefined ? { actor: resolvedActor } : {}),
  }
}
