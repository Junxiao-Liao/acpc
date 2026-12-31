import {
  inResearch,
  newResearch,
  reportTurn,
  researchAfter,
  researchKey,
} from '../research/researchState'
import type { Research } from '../research/researchTypes'
import type { SessionEvent } from '../types'
import type { RowList } from './rowList'
import { type Terminal, terminalAfter, terminalId, toolCallWithTerminal } from './terminals'
import { type ToolCall, toolCallAfter, toolCallAfterChunk } from './toolCall'
import { messageText, noticeOf, planOf } from './updateText'
import { type Fields, firstText, identifier, record } from './values'
import { workerStatusIn } from './workerStatus'

export type ProjectionState = {
  binding: number
  turn: number
  unnamedMessage: string | null
}

type UpdateHandler = (event: SessionEvent, update: Fields) => void

export function createUpdateHandlers(
  list: RowList,
  state: ProjectionState,
): Record<string, UpdateHandler> {
  const terminals = new Map<string, Terminal>()
  const finishedWorkers = new Set<string>()
  const researchWorkers = new Set<string>()

  const beforeNewStep = (event: SessionEvent) => {
    list.endThought(event.receivedAt)
    state.unnamedMessage = null
  }

  const putCall = (event: SessionEvent, key: string, call: ToolCall) => {
    const terminal = call.terminals
      .map((id) => terminals.get(id))
      .find((item) => item !== undefined)
    list.put(key, event.seq, {
      kind: 'tool',
      call: terminal === undefined ? call : toolCallWithTerminal(call, terminal),
    })
  }

  const callKey = (update: Fields): string | null => {
    const id = identifier(update.toolCallId ?? update.tool_call_id ?? update.id)
    return id === null ? null : `tool:${state.binding}:${id}`
  }

  const onToolCall: UpdateHandler = (event, update) => {
    const key = callKey(update)
    if (key === null) return
    if (update.status === 'deleted' || update.deleted === true) {
      list.remove(key)
      return
    }
    const known = list.find('tool', key)?.call
    if (known === undefined) beforeNewStep(event)
    putCall(event, key, toolCallAfter(key, update, known, event.receivedAt))
  }

  const onToolChunk: UpdateHandler = (event, update) => {
    const row = list.find('tool', callKey(update) ?? '')
    if (row !== undefined) putCall(event, row.key, toolCallAfterChunk(row.call, update))
  }

  const onTerminal: UpdateHandler = (event, update) => {
    const id = terminalId(update)
    if (id === undefined) {
      onToolChunk(event, update)
      return
    }
    terminals.set(id, terminalAfter(terminals.get(id), update))
    list.forEach((row) => {
      if (row.kind === 'tool' && row.call.terminals.includes(id)) putCall(event, row.key, row.call)
    })
  }

  const messageKey = (event: SessionEvent, id: string | null): string =>
    id === null
      ? (state.unnamedMessage ?? `message:${state.binding}:unnamed:${event.seq}`)
      : `message:${state.binding}:${id}`

  const changeResearch = (
    event: SessionEvent,
    turnId: string,
    change: (research: Research) => Research,
  ) => {
    const key = researchKey(turnId)
    const known = list.find('research', key)?.research ?? newResearch(turnId)
    list.put(key, event.seq, { kind: 'research', research: change(known) })
  }

  const onResearch: UpdateHandler = (event, update) => {
    const turnId = identifier(update.turn_id)
    if (turnId !== null)
      changeResearch(event, turnId, (research) => researchAfter(research, update))
  }

  const onAnswer = (event: SessionEvent, update: Fields, id: string | null) => {
    const whole = update.sessionUpdate === 'agent_message'
    const text = messageText(whole, update.content)
    const key = messageKey(event, id)
    if (text === null) {
      if (whole && id !== null && update.content === null) list.remove(key)
      return
    }
    if (whole && id === null) return
    const known = list.find('message', key)
    beforeNewStep(event)
    if (id === null) state.unnamedMessage = key
    list.put(key, event.seq, {
      kind: 'message',
      text: whole ? text : (known?.text ?? '') + text,
      at: event.receivedAt,
    })
  }

  const onMessage: UpdateHandler = (event, update) => {
    const id = identifier(update.messageId)
    const reportOf = reportTurn(id)
    if (reportOf === undefined) {
      onAnswer(event, update, id)
      return
    }
    const text = messageText(true, update.content)
    if (text !== null) changeResearch(event, reportOf, (research) => ({ ...research, text }))
  }

  const onThought: UpdateHandler = (event, update) => {
    const whole = update.sessionUpdate === 'agent_thought'
    const text = messageText(whole, update.content)
    const id = identifier(update.messageId)
    const key =
      id === null
        ? (list.openThought() ?? `thought:${state.binding}:unnamed:${event.seq}`)
        : `thought:${state.binding}:${id}`
    if (text === null) {
      if (whole) list.remove(key)
      return
    }
    const known = list.find('thought', key)
    if (list.openThought() !== key) beforeNewStep(event)
    list.keepThoughtOpen(key)
    list.put(key, event.seq, {
      kind: 'thought',
      text: whole ? text : (known?.text ?? '') + text,
      startedAt: known === undefined ? event.receivedAt : known.startedAt,
      ended: false,
    })
  }

  const onPlan: UpdateHandler = (event, update) => {
    const plan = planOf(update)
    if (plan === null) return
    const key = `plan:${state.binding}:${state.turn}`
    if (list.find('plan', key) === undefined) beforeNewStep(event)
    list.put(key, event.seq, { kind: 'plan', ...plan })
  }

  const onNotice: UpdateHandler = (event, update) => {
    const text = noticeOf(update)
    const last = list.last()
    if (text === undefined || (last?.kind === 'notice' && last.text === text)) return
    list.add(event, { kind: 'notice', text })
  }

  const worksAgain = (workerId: string, update: Fields): boolean => {
    const now = firstText(record(update.state)?.state, update.status)
    const again = now === 'running' && finishedWorkers.has(workerId)
    if (now === 'idle') finishedWorkers.add(workerId)
    else if (now !== undefined) finishedWorkers.delete(workerId)
    return again
  }

  const worksForResearch = (workerId: string, update: Fields): boolean => {
    const parent = identifier(update.parent_session_id)
    if (inResearch(parent) || researchWorkers.has(parent ?? '')) researchWorkers.add(workerId)
    return researchWorkers.has(workerId)
  }

  const onWorker: UpdateHandler = (event, update) => {
    const workerId = identifier(update.sessionId ?? update.subagentId)
    if (workerId === null || worksForResearch(workerId, update)) return
    const known = list.latest('worker', (row) => row.workerId === workerId)
    const key = `worker:${state.turn}:${workerId}`
    const shown = worksAgain(workerId, update) ? key : (known?.key ?? key)
    if (list.find('worker', shown) === undefined) beforeNewStep(event)
    list.put(shown, event.seq, {
      kind: 'worker',
      workerId,
      title: firstText(update.title) ?? known?.title ?? '',
      status: workerStatusIn(update).status,
    })
  }

  const onWorkerMessage: UpdateHandler = (event, update) => {
    const workerId = identifier(update.senderSessionId)
    const text = messageText(true, update.content)?.trim() ?? ''
    if (workerId === null || text === '' || worksForResearch(workerId, update)) return
    const stopReason = firstText(update.terminalStopReason)
    list.add(event, {
      kind: 'worker_message',
      workerId,
      name: firstText(update.worker_name, update.title) ?? workerId,
      text,
      status: workerStatusIn({ state: { state: 'idle', stopReason } }).status,
    })
  }

  const onBoard: UpdateHandler = (event, update) => {
    const board = identifier(update.board)
    const key = `swarm:${board ?? ''}`
    if (board === null || list.find('swarm', key) !== undefined) return
    beforeNewStep(event)
    list.put(key, event.seq, { kind: 'swarm', board })
  }

  return {
    session_message: onWorkerMessage,
    tool_call: onToolCall,
    tool_call_update: onToolCall,
    tool_call_content_chunk: onToolChunk,
    terminal_update: onTerminal,
    terminal_output_chunk: onTerminal,
    agent_message: onMessage,
    agent_message_chunk: onMessage,
    agent_thought: onThought,
    agent_thought_chunk: onThought,
    plan: onPlan,
    plan_update: onPlan,
    notice: onNotice,
    session_notice: onNotice,
    subagent_update: onWorker,
    research_update: onResearch,
    board_update: onBoard,
    state_update: beforeNewStep,
  }
}
