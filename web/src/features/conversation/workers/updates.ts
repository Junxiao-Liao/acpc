import { record } from '../../../hosted/projection/activityProjection'
import { STRINGS } from '../../../strings'

import { bounded, firstLine, textValue } from './text'
import type { WorkerActivity, WorkerMessage, WorkerNode, WorkerStatus } from './types'

const MAX_WORKER_MESSAGES = 64
const MAX_WORKER_ACTIVITIES = 96
const MAX_WORKER_LOG_CHARS = 240 * 1024

const observedStarts = new Map<string, number>()
const observedEnds = new Map<string, number>()
export function statusFrom(state: unknown, stopReason: unknown): WorkerStatus {
  if (state === 'running') return 'running'
  if (state === 'waiting' || state === 'pending' || state === 'queued') return 'waiting'
  if (stopReason === 'cancelled') return 'cancelled'
  if (stopReason === 'end_turn' || stopReason === 'completed' || stopReason === 'done') return 'done'
  if (typeof stopReason === 'string' && stopReason !== '') return 'failed'
  return state === 'idle' ? 'done' : 'waiting'
}

function observeStart(id: string): number {
  const existing = observedStarts.get(id)
  if (existing !== undefined) return existing
  if (observedStarts.size > 1024) {
    const oldest = observedStarts.keys().next().value
    if (oldest !== undefined) observedStarts.delete(oldest)
  }
  const now = Date.now()
  observedStarts.set(id, now)
  return now
}

export function observeEnd(id: string): number {
  const existing = observedEnds.get(id)
  if (existing !== undefined) return existing
  if (observedEnds.size > 1024) {
    const oldest = observedEnds.keys().next().value
    if (oldest !== undefined) observedEnds.delete(oldest)
  }
  const now = Date.now()
  observedEnds.set(id, now)
  return now
}


export function restartObservation(id: string): number {
  observedEnds.delete(id)
  const now = Date.now()
  observedStarts.set(id, now)
  return now
}

export function emptyWorker(id: string, seq: number): WorkerNode {
  return {
    id,
    parentId: '',
    spawnSeq: 0,
    tier: 'worker',
    name: id,
    title: id,
    status: 'running',
    task: '',
    report: '',
    summary: '',
    usage: { costCurrency: STRINGS.common.workers.defaultCostCurrency, partialCost: false },
    messages: [],
    activities: [],
    approvalIds: [],
    toolCount: 0,
    firstSeq: seq,
    lastSeq: seq,
    startedAtMs: observeStart(id),
  }
}

export function metadata(worker: WorkerNode, update: Record<string, unknown>) {
  const parent = typeof update.parent_session_id === 'string' ? update.parent_session_id : undefined
  if (parent !== undefined) worker.parentId = parent
  const spawnSeq = typeof update.spawn_seq === 'number' ? update.spawn_seq : undefined
  if (spawnSeq !== undefined) worker.spawnSeq = spawnSeq
  const tier = typeof update.tier === 'string' ? update.tier : undefined
  if (tier !== undefined && tier !== '') worker.tier = tier
  const name = typeof update.worker_name === 'string' && update.worker_name !== '' ? update.worker_name : undefined
  if (name !== undefined && name !== '') {
    worker.name = name
    worker.title = name
  }
  if (typeof update.cwd === 'string') worker.cwd = update.cwd
  const harness = typeof update.harness_id === 'string' ? update.harness_id : typeof update.harness === 'string' ? update.harness : undefined
  if (harness !== undefined) worker.harness = harness
  const model = typeof update.model_id === 'string' ? update.model_id : typeof update.model === 'string' ? update.model : undefined
  if (model !== undefined) worker.model = model
  const effort = typeof update.effort === 'string' ? update.effort : typeof update.thought_level === 'string' ? update.thought_level : undefined
  if (effort !== undefined) worker.effort = effort
}

type WorkerActivityInput = Omit<WorkerActivity, 'title' | 'status' | 'text'> & {
  title?: string
  status?: string
  text?: string
}

function logChars(worker: WorkerNode): number {
  return worker.messages.reduce((total, message) => total + message.text.length, 0)
    + worker.activities.reduce((total, activity) => total + (activity.text?.length ?? 0), 0)
}

function enforceLogBudget(worker: WorkerNode) {
  while (logChars(worker) > MAX_WORKER_LOG_CHARS) {
    const activityIndex = worker.activities.findIndex((activity) => activity.text !== undefined && activity.text !== '')
    if (activityIndex !== -1) {
      const removed = worker.activities.splice(activityIndex, 1)[0]
      if (removed?.kind === 'tool') worker.toolCount = Math.max(0, worker.toolCount - 1)
      continue
    }
    if (worker.messages.length <= 1) break
    worker.messages.shift()
  }
}

function pushMessage(worker: WorkerNode, direction: WorkerMessage['direction'], text: string) {
  const clean = bounded(text)
  if (clean === '') return
  worker.messages.push({ direction, text: clean })
  if (worker.messages.length > MAX_WORKER_MESSAGES) worker.messages.splice(0, worker.messages.length - MAX_WORKER_MESSAGES)
  enforceLogBudget(worker)
}

function upsertActivity(worker: WorkerNode, activity: WorkerActivityInput, replace = false) {
  const index = worker.activities.findIndex((item) => item.id === activity.id)
  if (index === -1) {
    worker.activities.push({
      ...activity,
      title: activity.title ?? STRINGS.chat.workers.defaultActivityTitle,
    })
  } else {
    const previous = worker.activities[index]
    const text = activity.text === undefined ? undefined : replace ? activity.text : bounded(`${previous.text ?? ''}${activity.text}`)
    worker.activities[index] = {
      ...previous,
      id: activity.id,
      kind: activity.kind,
      title: activity.title ?? previous.title,
      status: activity.status ?? previous.status,
      text: text ?? previous.text,
    }
  }
  if (worker.activities.length > MAX_WORKER_ACTIVITIES) {
    const removed = worker.activities.splice(0, worker.activities.length - MAX_WORKER_ACTIVITIES)
    worker.toolCount = Math.max(0, worker.toolCount - removed.filter((activity) => activity.kind === 'tool').length)
  }
  enforceLogBudget(worker)
}


function refreshCurrentTool(worker: WorkerNode) {
  const active = [...worker.activities].reverse().find((item) => item.kind === 'tool' && (item.status === undefined || item.status === 'in_progress' || item.status === 'paused'))
  worker.currentTool = active?.title
  worker.currentToolId = active?.id.slice('tool:'.length)
}

export function applyTool(worker: WorkerNode, update: Record<string, unknown>) {
  const callId = typeof update.toolCallId === 'string' ? update.toolCallId : typeof update.id === 'string' ? update.id : undefined
  if (callId === undefined) return
  const existingActivity = worker.activities.find((item) => item.id === `tool:${callId}`)
  const title = typeof update.title === 'string' && update.title.trim() !== '' ? update.title : typeof update.name === 'string' ? update.name : undefined
  const displayTitle = title ?? existingActivity?.title ?? STRINGS.chat.workers.toolCall
  const status = typeof update.status === 'string' ? update.status : undefined
  if (status === 'deleted' || update.deleted === true) {
    if (existingActivity !== undefined) {
      worker.activities = worker.activities.filter((item) => item.id !== `tool:${callId}`)
      worker.toolCount = Math.max(0, worker.toolCount - 1)
    }
    if (worker.currentToolId === callId || (worker.currentToolId === undefined && worker.currentTool === displayTitle)) refreshCurrentTool(worker)
    return
  }
  upsertActivity(worker, {
    id: `tool:${callId}`,
    kind: 'tool',
    ...(title !== undefined ? { title } : {}),
    ...(status !== undefined ? { status } : {}),
  }, true)
  if (existingActivity === undefined) worker.toolCount += 1
  if (status === 'in_progress' || status === 'paused' || status === undefined) {
    worker.currentTool = displayTitle
    worker.currentToolId = callId
  } else if (worker.currentToolId === callId || (worker.currentToolId === undefined && worker.currentTool === displayTitle)) {
    refreshCurrentTool(worker)
  }
}

export function applyText(worker: WorkerNode, kind: 'output' | 'thought', update: Record<string, unknown>) {
  const full = update.sessionUpdate === 'agent_message' || update.sessionUpdate === 'agent_thought'
  const text = bounded(textValue(update.content))
  const messageId = typeof update.messageId === 'string' && update.messageId !== '' ? update.messageId : 'anonymous'
  if (update.content === null) {
    worker.activities = worker.activities.filter((item) => item.id !== `${kind}:${messageId}`)
    return
  }
  if (text === '') return
  upsertActivity(worker, { id: `${kind}:${messageId}`, kind, title: kind === 'thought' ? STRINGS.chat.workers.thinking : STRINGS.chat.workers.output, text }, full)
}

export function applyPlan(worker: WorkerNode, update: Record<string, unknown>) {
  const plan = record(update.plan)
  if (plan === null) return
  let text = typeof plan.content === 'string' ? plan.content : ''
  if (text === '' && Array.isArray(plan.entries)) {
    text = plan.entries.map((entry) => {
      const item = record(entry)
      const content = typeof item?.content === 'string' ? item.content : ''
      const status = typeof item?.status === 'string' ? item.status : 'pending'
      return content === '' ? '' : STRINGS.chat.workers.statusContent(status, content)
    }).filter((line) => line !== '').join('\n')
  }
  if (text !== '') upsertActivity(worker, { id: 'plan', kind: 'plan', title: STRINGS.chat.workers.plan, text: bounded(text) }, true)
}

export function applyUsage(worker: WorkerNode, update: Record<string, unknown>) {
  if (typeof update.used === 'number') worker.usage.used = update.used
  if (typeof update.size === 'number') worker.usage.size = update.size
  if (Object.prototype.hasOwnProperty.call(update, 'cost')) {
    if (update.cost === null) {
      worker.usage.costAmount = undefined
    } else {
      const cost = record(update.cost)
      if (typeof cost?.amount === 'number' && typeof cost.currency === 'string') {
        worker.usage.costAmount = cost.amount
        worker.usage.costCurrency = cost.currency
      }
    }
  }
  worker.usage.partialCost = update.partial_cost === true
}

export function applyControls(worker: WorkerNode, update: Record<string, unknown>) {
  const direct = typeof update.currentModelId === 'string'
    ? update.currentModelId
    : typeof update.current_model_id === 'string'
      ? update.current_model_id
      : typeof update.modelId === 'string'
        ? update.modelId
        : undefined
  if (direct !== undefined) worker.model = direct
  const models = record(update.models)
  if (typeof models?.currentModelId === 'string') worker.model = models.currentModelId
  const options = Array.isArray(update.configOptions)
    ? update.configOptions
    : Array.isArray(update.config_options)
      ? update.config_options
      : [update.configOption ?? update.config_option]
  for (const value of options) {
    const option = record(value)
    if (option?.category !== 'thought_level') continue
    const kind = record(option.kind)
    const current = typeof option.currentValue === 'string'
      ? option.currentValue
      : typeof option.current_value === 'string'
        ? option.current_value
        : typeof kind?.current_value === 'string'
          ? kind.current_value
          : typeof kind?.currentValue === 'string'
            ? kind.currentValue
            : undefined
    if (current !== undefined) worker.effort = current
  }
}

export function applySessionMessage(worker: WorkerNode, update: Record<string, unknown>) {
  const text = bounded(textValue(update.content))
  if (text === '') return
  const sender = typeof update.senderSessionId === 'string' ? update.senderSessionId : ''
  const recipient = typeof update.recipientSessionId === 'string' ? update.recipientSessionId : ''
  const dispatched = recipient === worker.id && (worker.parentId === '' || sender === worker.parentId)
  if (dispatched) {
    worker.task = text
    worker.report = ''
    worker.summary = firstLine(text)
    pushMessage(worker, 'dispatch', text)
    return
  }
  if (sender === worker.id) {
    worker.report = text
    worker.summary = firstLine(text)
    pushMessage(worker, 'report', text)
  }
}
