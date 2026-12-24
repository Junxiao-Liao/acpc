import { record } from '../../../hosted/projection/activityProjection'
import type { SessionEvent } from '../types'
import { STRINGS } from '../../../strings'

import { firstLine } from './text'
import {
  applyControls,
  applyPlan,
  applySessionMessage,
  applyText,
  applyTool,
  applyUsage,
  emptyWorker,
  metadata,
  observeEnd,
  restartObservation,
  statusFrom,
} from './updates'
import type { WorkerNode } from './types'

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

export function applyWorkerEvent(workers: Map<string, WorkerNode>, event: SessionEvent, rootId: string, dirty?: Set<string>) {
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
