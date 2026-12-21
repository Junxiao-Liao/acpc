import { record } from '../../hosted/activityProjection'
import type { SessionEvent } from './types'
import { joinParts, STRINGS } from '../../strings'

const MAX_WORKER_MESSAGES = 64
const MAX_WORKER_ACTIVITIES = 96
const MAX_WORKER_TEXT_CHARS = 4096
const MAX_WORKER_LOG_CHARS = 240 * 1024

export type WorkerStatus = 'running' | 'waiting' | 'done' | 'failed' | 'cancelled'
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
  startedAtMs: number
  endedAtMs?: number
}
export type WorkerTreeRow = { id: string; worker: WorkerNode; depth: number }

const observedStarts = new Map<string, number>()
const observedEnds = new Map<string, number>()

function textValue(value: unknown): string {
  if (typeof value === 'string') return value
  if (Array.isArray(value)) return value.map(textValue).join('')
  const item = record(value)
  return typeof item?.text === 'string' ? item.text : ''
}

function bounded(text: string): string {
  return [...text.replace(/[\u0000-\u0008\u000b\u000c\u000e-\u001f\u007f]/g, '')]
    .slice(0, MAX_WORKER_TEXT_CHARS)
    .join('')
}

function firstLine(text: string, length = 160): string {
  const line = text.split('\n').map((part) => part.trim()).find((part) => part !== '') ?? ''
  return [...line].slice(0, length).join('')
}

function statusFrom(state: unknown, stopReason: unknown): WorkerStatus {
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

function observeEnd(id: string): number {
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


function restartObservation(id: string): number {
  observedEnds.delete(id)
  const now = Date.now()
  observedStarts.set(id, now)
  return now
}

function emptyWorker(id: string, seq: number): WorkerNode {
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

function metadata(worker: WorkerNode, update: Record<string, unknown>) {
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

function applyTool(worker: WorkerNode, update: Record<string, unknown>) {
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

function applyText(worker: WorkerNode, kind: 'output' | 'thought', update: Record<string, unknown>) {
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

function applyPlan(worker: WorkerNode, update: Record<string, unknown>) {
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

function applyUsage(worker: WorkerNode, update: Record<string, unknown>) {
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

function applyControls(worker: WorkerNode, update: Record<string, unknown>) {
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

function applySessionMessage(worker: WorkerNode, update: Record<string, unknown>) {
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

function workerScope(event: SessionEvent, update: Record<string, unknown>, rootId: string, workers?: ReadonlyMap<string, WorkerNode>): string | undefined {
  const scope = typeof event.session_id === 'string' && event.session_id !== '' ? event.session_id : undefined
  if (scope === undefined) return undefined
  if (update.sessionUpdate === 'subagent_update') {
    const id = typeof update.sessionId === 'string' ? update.sessionId : typeof update.subagentId === 'string' ? update.subagentId : undefined
    return id !== undefined && id !== '' ? id : undefined
  }
  if (update.sessionUpdate === 'session_message') {
    const parent = typeof update.parent_session_id === 'string' && update.parent_session_id !== '' ? update.parent_session_id : undefined
    const sender = typeof update.senderSessionId === 'string' ? update.senderSessionId : ''
    const recipient = typeof update.recipientSessionId === 'string' ? update.recipientSessionId : ''
    if (parent !== undefined) {
      if (sender === parent && recipient !== '' && recipient !== parent) return recipient
      if (recipient === parent && sender !== '' && sender !== parent) return sender
    }
    if (sender === rootId && recipient !== '' && recipient !== rootId) return recipient
    if (recipient === rootId && sender !== '' && sender !== rootId) return sender
    if (recipient !== '' && workers?.has(recipient) === true) return recipient
    if (sender !== '' && workers?.has(sender) === true) return sender
    return undefined
  }
  return scope === rootId ? undefined : scope
}

function applyPermissionEvent(workers: Map<string, WorkerNode>, event: SessionEvent, dirty?: Set<string>) {
  if (event.kind === 'permission_resolved') {
    if (typeof event.decision_id !== 'string') return
    for (const worker of workers.values()) {
      const next = worker.approvalIds.filter((id) => id !== event.decision_id)
      if (next.length !== worker.approvalIds.length) {
        worker.approvalIds = next
        dirty?.add(worker.id)
      }
    }
    return
  }
  if (event.kind !== 'permission_requested') return
  const card = record(event.card)
  const origin = typeof card?.origin === 'string' ? card.origin : ''
  const decisionId = typeof card?.decision_id === 'string' ? card.decision_id : typeof event.decision_id === 'string' ? event.decision_id : undefined
  if (origin === '' || decisionId === undefined) return
  for (const worker of workers.values()) {
    const tier = STRINGS.chat.workers.permissionTier(worker.tier)
    const named = [worker.name, worker.id, worker.title].some((part) => part !== '' && (origin === part || origin.endsWith(STRINGS.chat.workers.permissionOriginSuffix(part))))
    const scoped = tier === '' || origin === worker.id || origin.startsWith(STRINGS.chat.workers.permissionTierPrefix(tier))
    if (!named || !scoped || worker.approvalIds.includes(decisionId)) continue
    worker.approvalIds.push(decisionId)
    dirty?.add(worker.id)
  }
}

function applyWorkerEvent(workers: Map<string, WorkerNode>, event: SessionEvent, rootId: string, dirty?: Set<string>) {
  if (event.kind !== 'orchestration_update') {
    applyPermissionEvent(workers, event, dirty)
    return
  }
  const update = record(event.update)
  if (update === null) return
  const id = workerScope(event, update, rootId, workers)
  if (id === undefined || id === rootId) return
  const worker = workers.get(id) ?? emptyWorker(id, event.seq)
  workers.set(id, worker)
  dirty?.add(id)
  worker.lastSeq = event.seq
  metadata(worker, update)
  switch (update.sessionUpdate) {
    case 'subagent_update': {
      if (typeof update.title === 'string' && update.title !== '') worker.title = update.title
      const state = record(update.state)
      const previous = worker.status
      const stopReason = typeof state?.stopReason === 'string'
        ? state.stopReason
        : typeof update.stopReason === 'string'
          ? update.stopReason
          : undefined
      const stateName = typeof state?.state === 'string'
        ? state.state
        : typeof update.status === 'string'
          ? update.status
          : undefined
      worker.stopReason = stopReason
      worker.status = statusFrom(stateName, worker.stopReason)
      const terminal = worker.status === 'done' || worker.status === 'failed' || worker.status === 'cancelled'
      const wasTerminal = previous === 'done' || previous === 'failed' || previous === 'cancelled'
      if ((worker.status === 'running' || worker.status === 'waiting') && wasTerminal) {
        worker.endedAtMs = undefined
        worker.startedAtMs = restartObservation(id)
      }
      if (terminal) {
        worker.currentTool = undefined
        worker.currentToolId = undefined
        if (previous !== worker.status) worker.endedAtMs = observeEnd(id)
      }
      if (worker.summary === '' && worker.task !== '') worker.summary = firstLine(worker.task)
      break
    }
    case 'session_message':
      applySessionMessage(worker, update)
      break
    case 'agent_message':
    case 'agent_message_chunk':
      applyText(worker, 'output', update)
      break
    case 'agent_thought':
    case 'agent_thought_chunk':
      applyText(worker, 'thought', update)
      break
    case 'tool_call':
    case 'tool_call_update':
      applyTool(worker, update)
      break
    case 'plan_update':
      applyPlan(worker, update)
      break
    case 'usage_update':
      applyUsage(worker, update)
      break
    case 'current_model_update':
    case 'config_options_update':
    case 'config_option_update':
      applyControls(worker, update)
      break
    default:
      break
  }
}

function copyWorker(worker: WorkerNode): WorkerNode {
  return {
    ...worker,
    usage: { ...worker.usage },
    messages: [...worker.messages],
    activities: worker.activities.map((activity) => ({ ...activity })),
    approvalIds: [...worker.approvalIds],
  }
}

type WorkerProjectionCache = {
  logicalId: string
  firstEvent?: SessionEvent
  lastEvent?: SessionEvent
  count: number
  workers: Map<string, WorkerNode>
  copies: Map<string, WorkerNode>
  materialized: WorkerNode[]
  dirty: Set<string>
}

export function createWorkerProjector(): (events: ReadonlyArray<SessionEvent>) => WorkerNode[] {
  let cache: WorkerProjectionCache | undefined
  return (events) => {
    const logicalId = events[0]?.logical_session_id ?? ''
    const append = cache !== undefined
      && cache.logicalId === logicalId
      && cache.count > 0
      && cache.count <= events.length
      && events[0] === cache.firstEvent
      && events[cache.count - 1] === cache.lastEvent
    if (cache === undefined || !append) {
      cache = {
        logicalId,
        count: 0,
        workers: new Map(),
        copies: new Map(),
        materialized: [],
        dirty: new Set(),
      }
    }
    const current = cache
    for (let index = current.count; index < events.length; index += 1) {
      applyWorkerEvent(current.workers, events[index], logicalId, current.dirty)
    }
    current.count = events.length
    current.firstEvent = events[0]
    current.lastEvent = events[events.length - 1]
    if (current.dirty.size === 0) return current.materialized
    for (const id of current.dirty) {
      const worker = current.workers.get(id)
      if (worker !== undefined) current.copies.set(id, copyWorker(worker))
    }
    current.dirty.clear()
    current.materialized = [...current.workers.values()].map((worker) => current.copies.get(worker.id) ?? copyWorker(worker))
    return current.materialized
  }
}

export function workerTreeRows(workers: readonly WorkerNode[], rootId: string): WorkerTreeRow[] {
  const byId = new Map(workers.map((worker) => [worker.id, worker]))
  const children = new Map<string, WorkerNode[]>()
  for (const worker of workers) {
    const parent = worker.parentId
    const list = children.get(parent) ?? []
    list.push(worker)
    children.set(parent, list)
  }
  const sort = (items: WorkerNode[]) => items.sort((a, b) => a.spawnSeq - b.spawnSeq || a.firstSeq - b.firstSeq || a.id.localeCompare(b.id))
  const rows: WorkerTreeRow[] = []
  const visited = new Set<string>()
  const visit = (worker: WorkerNode, depth: number) => {
    if (visited.has(worker.id)) return
    visited.add(worker.id)
    rows.push({ id: worker.id, worker, depth })
    for (const child of sort(children.get(worker.id) ?? [])) visit(child, depth + 1)
  }
  for (const worker of sort(children.get(rootId) ?? [])) visit(worker, 0)
  for (const worker of sort(workers.filter((item) => !visited.has(item.id) && !byId.has(item.parentId)))) visit(worker, 0)
  for (const worker of sort(workers.filter((item) => !visited.has(item.id)))) visit(worker, 0)
  return rows
}

export function workerAttention(worker: WorkerNode): boolean {
  return worker.status === 'failed' || worker.status === 'cancelled' || worker.approvalIds.length > 0
}

export function workerActive(worker: WorkerNode): boolean {
  return worker.status === 'running' || worker.status === 'waiting'
}

export function latestWorkerActivity(worker: WorkerNode): string {
  if (worker.approvalIds.length > 0) return STRINGS.chat.workers.approvalRequired
  if ((worker.status === 'failed' || worker.status === 'cancelled') && worker.summary !== '') return firstLine(worker.summary, 120)
  if (worker.currentTool !== undefined) return worker.currentTool
  for (let index = worker.activities.length - 1; index >= 0; index -= 1) {
    const text = worker.activities[index].text
    if (text !== undefined && text.trim() !== '') return firstLine(text, 120)
  }
  return worker.summary !== '' ? worker.summary : firstLine(worker.task, 120)
}


export function workerElapsedLabel(worker: WorkerNode, now: number): string {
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
    parts.push(STRINGS.common.workers.costUsageLabel(worker.usage.partialCost, worker.usage.costAmount.toFixed(4), worker.usage.costCurrency))
  }
  return joinParts(parts)
}
