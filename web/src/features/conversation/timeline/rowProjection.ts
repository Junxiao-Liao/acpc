import { STRINGS } from '../../../strings'
import { endedResearch, researchKey, startedResearch } from '../research/researchState'
import type { SessionEvent } from '../types'
import { createRowList } from './rowList'
import type { Answer, Decision, Row, RowBody, RowOf } from './rows'
import { settled } from './toolCall'
import { createUpdateHandlers, type ProjectionState } from './updateHandlers'
import { messageText } from './updateText'
import { type Fields, firstText, identifier, record } from './values'

type RowProjection = {
  apply: (event: SessionEvent) => void
  rows: () => readonly Row[]
}

const answersIn = (value: unknown): Answer[] =>
  (Array.isArray(value) ? value : []).map(record).flatMap((item) => {
    const answer = firstText(item?.answer_label, item?.answer)
    return answer === undefined ? [] : [{ question: firstText(item?.question) ?? '', answer }]
  })

function belongsTo(scopeId: string, event: SessionEvent, update: Fields): boolean {
  const isRoot = scopeId === event.logical_session_id
  if (event.kind === 'agent_update') return isRoot
  if (update.sessionUpdate === 'subagent_update')
    return isRoot || (identifier(update.parent_session_id) ?? event.session_id) === scopeId
  if (update.sessionUpdate === 'session_message' && isRoot)
    return update.recipientSessionId === scopeId
  if (update.sessionUpdate === 'session_message')
    return (
      update.parent_session_id !== scopeId &&
      (update.senderSessionId === scopeId || update.recipientSessionId === scopeId)
    )
  return event.session_id === scopeId
}

type Requested = { subject: string; origin?: string; webForResearch?: boolean }

const decided = (
  decision: Decision,
  { subject, origin, webForResearch = false }: Requested,
): Pick<RowOf<'decision'>, 'decision' | 'subject' | 'origin'> =>
  webForResearch && decision === 'always_this_session'
    ? { decision: 'web_for_research', subject: '' }
    : { decision, subject, origin }

export function createRowProjection(rootId: string, scopeId = rootId): RowProjection {
  const list = createRowList()
  const state: ProjectionState = { binding: 0, turn: 0, unnamedMessage: null }
  const updates = createUpdateHandlers(list, state)
  const requested = new Map<string, Requested>()
  let harness: string | undefined

  const add = (event: SessionEvent, body: RowBody) => {
    state.unnamedMessage = null
    list.add(event, body)
  }

  const onSessionMessage = (event: SessionEvent, update: Fields) => {
    const text = messageText(true, update.content)?.trim() ?? ''
    if (text === '') return
    if (update.recipientSessionId === scopeId) {
      state.turn += 1
      add(event, { kind: 'prompt', text, at: event.receivedAt })
    } else if (list.latest('message')?.text.trim() !== text)
      add(event, { kind: 'message', text, at: event.receivedAt })
  }

  const onUpdate = (event: SessionEvent) => {
    const update = record(event.update)
    if (update === null || !belongsTo(scopeId, event, update)) return
    if (update.sessionUpdate === 'session_message' && scopeId !== rootId)
      onSessionMessage(event, update)
    else updates[String(update.sessionUpdate)]?.(event, update)
  }

  const endResearch = (event: SessionEvent): boolean => {
    const row = list.find('research', researchKey(identifier(event.turn_id) ?? ''))
    if (row === undefined) return false
    list.put(row.key, row.seq, { ...row, research: endedResearch(row.research, event) })
    return true
  }

  const endTurn = (event: SessionEvent, body?: RowBody) => {
    const status = body === undefined ? 'done' : 'stopped'
    list.endThought(event.receivedAt)
    state.unnamedMessage = null
    list.forEach((row) => {
      if (row.kind === 'tool' && !settled(row.call.status))
        list.put(row.key, row.seq, {
          ...row,
          call: { ...row.call, status, endedAt: event.receivedAt },
        })
    })
    if (endResearch(event)) return
    if (body !== undefined) add(event, body)
    else if (list.last()?.kind === 'prompt') add(event, { kind: 'unanswered' })
  }

  const onHarness = (event: SessionEvent) => {
    const next = identifier(event.harness_id) ?? harness
    state.binding += 1
    state.unnamedMessage = null
    list.endThought(event.receivedAt)
    if (harness !== undefined && next !== undefined && next !== harness && list.last())
      add(event, { kind: 'harness', harness: next })
    harness = next
  }

  const keepResearchLast = (event: SessionEvent) => {
    const row = list.find('research', researchKey(identifier(event.turn_id) ?? ''))
    if (row === undefined) return
    list.remove(row.key)
    list.put(row.key, event.seq, row)
  }

  const onPrompt = (event: SessionEvent) => {
    state.turn += 1
    if (typeof event.text !== 'string') return
    add(event, {
      kind: 'prompt',
      text: event.text,
      turnId: identifier(event.turn_id) ?? undefined,
      at: event.receivedAt,
    })
    const research = startedResearch(event)
    if (research !== null)
      list.put(researchKey(research.turnId), event.seq, { kind: 'research', research })
    else keepResearchLast(event)
  }

  const onRequested = (event: SessionEvent) => {
    state.unnamedMessage = null
    const card = record(event.card)
    const id = identifier(card?.decision_id)
    const subject = firstText(card?.title, card?.message)
    if (id !== null && subject !== undefined)
      requested.set(id, {
        subject,
        origin: firstText(card?.origin),
        webForResearch: card?.web_for_research === true,
      })
  }

  const onPermission = (event: SessionEvent) => {
    const known = requested.get(identifier(event.decision_id) ?? '')
    if (known !== undefined && typeof event.decision === 'string')
      add(event, { kind: 'decision', ...decided(event.decision as Decision, known) })
  }

  const onAnswered = (event: SessionEvent) => {
    const known = requested.get(identifier(event.decision_id) ?? '')
    if (known !== undefined && typeof event.outcome === 'string')
      add(event, {
        kind: 'answers',
        outcome: event.outcome,
        question: known.subject,
        answers: answersIn(event.answers),
      })
  }

  const onUnreadable = (event: SessionEvent) => {
    const text = STRINGS.chat.conversation.partNotShown
    const last = list.last()
    if (last?.kind !== 'notice' || last.text !== text) add(event, { kind: 'notice', text })
  }

  const events: Record<string, (event: SessionEvent) => void> = {
    agent_update: onUpdate,
    orchestration_update: onUpdate,
    harness_bound: onHarness,
    prompt_submitted: onPrompt,
    prompt_finished: (event) => endTurn(event),
    prompt_cancelled: (event) => endTurn(event, { kind: 'stopped' }),
    prompt_failed: (event) =>
      endTurn(event, {
        kind: 'failed',
        reason: firstText(event.reason),
        turnId: identifier(event.turn_id) ?? undefined,
      }),
    permission_requested: onRequested,
    permission_resolved: onPermission,
    elicitation_requested: onRequested,
    elicitation_resolved: onAnswered,
    unreadable: onUnreadable,
  }

  return {
    apply: (event) => {
      if (scopeId === rootId || event.kind === 'orchestration_update') events[event.kind]?.(event)
    },
    rows: list.share,
  }
}
