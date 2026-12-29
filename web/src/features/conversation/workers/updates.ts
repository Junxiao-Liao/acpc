import { clockTime } from '../../../interface/clockTime'
import { STRINGS } from '../../../strings'
import { shownTool } from '../steps/toolNames'
import { settled, toolStatus } from '../timeline/toolCall'
import { messageText, planOf } from '../timeline/updateText'
import { type Fields, firstNumber, firstText, identifier, record } from '../timeline/values'
import type { WorkerNode } from './types'
import { workerName } from './workerName'

const MAX_SAID_CHARS = 2048

const isWritten = (line: string): boolean => line.trim() !== ''

const shortened = (line = ''): string => [...line.trim()].slice(0, 160).join('')

export const firstLine = (text: string): string => shortened(text.split('\n').find(isWritten))

export const lastLine = (text: string): string => shortened(text.split('\n').findLast(isWritten))

export function waitsFor(state: Fields | null): string | undefined {
  const until = firstNumber(state?.until_ms)
  if (until !== undefined) return STRINGS.chat.workers.waitsUntil(clockTime(until), state?.reason)
  const atOnce = firstNumber(record(state?.limit)?.maxConcurrent)
  return atOnce === undefined ? undefined : STRINGS.chat.workers.waitsForPlace(atOnce)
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
    summary: '',
    runningTools: [],
    usage: { costCurrency: STRINGS.common.workers.defaultCostCurrency, partialCost: false },
    approvalIds: [],
    firstSeq: seq,
    turnBegan: false,
  }
}

export function metadata(worker: WorkerNode, update: Fields) {
  worker.parentId = identifier(update.parent_session_id) ?? worker.parentId
  if (typeof update.spawn_seq === 'number') worker.spawnSeq = update.spawn_seq
  worker.tier = identifier(update.tier) ?? worker.tier
  const name = identifier(update.worker_name)
  if (name !== null) {
    worker.name = name
    worker.title = workerName(name)
  }
  worker.cwd = firstText(update.cwd) ?? worker.cwd
  worker.harness = firstText(update.harness_id, update.harness) ?? worker.harness
  worker.model = firstText(update.model_id, update.model) ?? worker.model
  worker.effort = firstText(update.effort, update.thought_level) ?? worker.effort
}

export function applyTool(worker: WorkerNode, update: Fields) {
  const id = identifier(update.toolCallId ?? update.id)
  if (id === null) return
  const known = worker.runningTools.find((tool) => tool.id === id)
  const others = worker.runningTools.filter((tool) => tool.id !== id)
  const named = Object.hasOwn(update, 'status')
  const over =
    update.deleted === true ||
    update.status === 'deleted' ||
    (named && settled(toolStatus(update.status)))
  const title =
    firstText(update.title, update.name) ?? known?.title ?? STRINGS.chat.workers.toolCall
  worker.runningTools = over ? others : [...others, { id, title: shownTool(title) }]
}

export function applyText(worker: WorkerNode, update: Fields) {
  const kind = String(update.sessionUpdate)
  const whole = kind === 'agent_message' || kind === 'agent_thought'
  const text = messageText(whole, update.content)
  if (text === null || text === '') return
  const id = `${kind.replace('_chunk', '')}:${identifier(update.messageId) ?? ''}`
  const before = !whole && worker.said?.id === id ? worker.said.text : ''
  worker.said = { id, text: `${before}${text}`.slice(-MAX_SAID_CHARS) }
}

export function applyPlan(worker: WorkerNode, update: Fields) {
  const plan = planOf(update)
  const current = plan?.entries.find(({ status }) => status === 'working')
  if (current !== undefined) worker.said = { id: 'plan', text: current.text }
}

export function applyUsage(worker: WorkerNode, update: Fields) {
  if (typeof update.used === 'number') worker.usage.used = update.used
  if (typeof update.size === 'number') worker.usage.size = update.size
  if (update.cost === null) worker.usage.costAmount = undefined
  const cost = record(update.cost)
  if (typeof cost?.amount === 'number' && typeof cost.currency === 'string') {
    worker.usage.costAmount = cost.amount
    worker.usage.costCurrency = cost.currency
  }
  worker.usage.partialCost = update.partial_cost === true
}

const optionsIn = (update: Fields): readonly unknown[] =>
  [update.configOptions, update.config_options].find(Array.isArray) ?? [
    update.configOption ?? update.config_option,
  ]

export function applyControls(worker: WorkerNode, update: Fields) {
  worker.model =
    firstText(
      record(update.models)?.currentModelId,
      update.currentModelId,
      update.current_model_id,
      update.modelId,
    ) ?? worker.model
  for (const option of optionsIn(update).map(record)) {
    if (option?.category !== 'thought_level') continue
    const kind = record(option.kind)
    worker.effort =
      firstText(
        option.currentValue,
        option.current_value,
        kind?.current_value,
        kind?.currentValue,
      ) ?? worker.effort
  }
}

export function applySessionMessage(worker: WorkerNode, update: Fields) {
  const text = messageText(true, update.content) ?? ''
  if (text === '') return
  const received =
    update.recipientSessionId === worker.id &&
    (worker.parentId === '' || update.senderSessionId === worker.parentId)
  if (received) {
    worker.task = text
    worker.summary = ''
  } else if (update.senderSessionId === worker.id) worker.summary = firstLine(text)
}
