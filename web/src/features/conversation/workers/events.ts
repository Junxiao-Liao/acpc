import { closesPermission } from '../../../hosted/auth/permissions'
import { record } from '../../../hosted/projection/activityProjection'
import { STRINGS } from '../../../strings'
import type { SessionEvent } from '../types'

import { firstLine } from './text'
import { endTurn, openTurn, startTurn } from './turns'
import type { WorkerNode } from './types'
import {
  applyControls,
  applyPlan,
  applySessionMessage,
  applyText,
  applyTool,
  applyUsage,
  awaitedSlot,
  emptyWorker,
  metadata,
  statusFrom,
} from './updates'

function nonEmptyText(value: unknown): string | undefined {
  return typeof value === 'string' && value !== '' ? value : undefined
}

function firstText(...values: unknown[]): string | undefined {
  return values.find((value): value is string => typeof value === 'string')
}

function pairPeer(a: string, b: string, target: string | undefined): string | undefined {
  if (target === undefined) return undefined
  if (a === target && b !== '' && b !== target) return b
  if (b === target && a !== '' && a !== target) return a
  return undefined
}

function sessionMessageScope(
  update: Record<string, unknown>,
  rootId: string,
  workers?: ReadonlyMap<string, WorkerNode>,
): string | undefined {
  const parent = nonEmptyText(update.parent_session_id)
  const sender = typeof update.senderSessionId === 'string' ? update.senderSessionId : ''
  const recipient = typeof update.recipientSessionId === 'string' ? update.recipientSessionId : ''
  const peer = pairPeer(sender, recipient, parent) ?? pairPeer(sender, recipient, rootId)
  if (peer !== undefined) return peer
  if (recipient !== '' && workers?.has(recipient) === true) return recipient
  if (sender !== '' && workers?.has(sender) === true) return sender
  return undefined
}

function workerScope(
  event: SessionEvent,
  update: Record<string, unknown>,
  rootId: string,
  workers?: ReadonlyMap<string, WorkerNode>,
): string | undefined {
  const scope = nonEmptyText(event.session_id)
  if (scope === undefined) return undefined
  if (update.sessionUpdate === 'subagent_update') {
    return nonEmptyText(update.sessionId) ?? nonEmptyText(update.subagentId)
  }
  if (update.sessionUpdate === 'session_message') {
    return sessionMessageScope(update, rootId, workers)
  }
  return scope === rootId ? undefined : scope
}

function resolveWorkerPermission(
  workers: Map<string, WorkerNode>,
  decisionId: unknown,
  dirty?: Set<string>,
) {
  if (typeof decisionId !== 'string') return
  for (const worker of workers.values()) {
    const next = worker.approvalIds.filter((id) => id !== decisionId)
    if (next.length !== worker.approvalIds.length) {
      worker.approvalIds = next
      dirty?.add(worker.id)
    }
  }
}

function matchesWorkerOrigin(worker: WorkerNode, origin: string): boolean {
  const tier = STRINGS.chat.workers.permissionTier(worker.tier)
  const named = [worker.name, worker.id, worker.title].some(
    (part) =>
      part !== '' &&
      (origin === part || origin.endsWith(STRINGS.chat.workers.permissionOriginSuffix(part))),
  )
  const scoped =
    tier === '' ||
    origin === worker.id ||
    origin.startsWith(STRINGS.chat.workers.permissionTierPrefix(tier))
  return named && scoped
}

function applyPermissionEvent(
  workers: Map<string, WorkerNode>,
  event: SessionEvent,
  dirty?: Set<string>,
) {
  if (closesPermission(event)) {
    resolveWorkerPermission(workers, event.decision_id, dirty)
    return
  }
  if (event.kind !== 'permission_requested') return
  const card = record(event.card)
  const origin = typeof card?.origin === 'string' ? card.origin : ''
  const decisionId =
    typeof card?.decision_id === 'string'
      ? card.decision_id
      : typeof event.decision_id === 'string'
        ? event.decision_id
        : undefined
  if (origin === '' || decisionId === undefined) return
  for (const worker of workers.values()) {
    if (!matchesWorkerOrigin(worker, origin) || worker.approvalIds.includes(decisionId)) continue
    worker.approvalIds.push(decisionId)
    dirty?.add(worker.id)
  }
}

function isTerminalStatus(status: WorkerNode['status']): boolean {
  return status === 'done' || status === 'failed' || status === 'cancelled'
}

function applySubagentUpdate(worker: WorkerNode, update: Record<string, unknown>) {
  const title = nonEmptyText(update.title)
  if (title !== undefined) worker.title = title
  const state = record(update.state)
  const previous = worker.status
  worker.stopReason = firstText(state?.stopReason, update.stopReason)
  const stateName = firstText(state?.state, update.status)
  worker.status = statusFrom(stateName, worker.stopReason)
  worker.awaitedSlot = worker.status === 'queued' ? awaitedSlot(state) : undefined
  if (isTerminalStatus(previous) && !isTerminalStatus(worker.status)) openTurn(worker)
  if (worker.status === 'running' || worker.status === 'waiting') startTurn(worker)
  if (isTerminalStatus(worker.status)) {
    worker.currentTool = undefined
    worker.currentToolId = undefined
    if (previous !== worker.status) endTurn(worker)
  }
  if (worker.summary === '' && worker.task !== '') worker.summary = firstLine(worker.task)
}

export function applyWorkerEvent(
  workers: Map<string, WorkerNode>,
  event: SessionEvent,
  rootId: string,
  dirty?: Set<string>,
) {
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
    case 'subagent_update':
      applySubagentUpdate(worker, update)
      break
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
