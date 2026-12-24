import { STRINGS } from '../../strings'
import type { SessionEvent } from '../types'
import type { Activity } from './activityProjection'
import {
  activityKey,
  formatActor,
  identifier,
  modelFromUpdate,
  record,
  rootOrchestrationUpdate,
  updateActivity,
} from './activityProjection'

type TranscriptRole = typeof STRINGS.chat.transcript.you | typeof STRINGS.chat.transcript.agent
export type Bubble = {
  id: number
  kind: 'message'
  role: TranscriptRole
  text: string
  actor?: string
}
export type TranscriptItem = Bubble | Activity

function textBlock(value: unknown): string | null {
  const block = record(value)
  return block?.type === 'text' && typeof block.text === 'string' ? block.text : null
}

type TranscriptProjectionState = {
  rows: TranscriptItem[]
  messages: Map<string, Bubble>
  activities: Map<string, number>
  anonymous: Bubble | undefined
  currentHarness: string | undefined
  currentModel: string | undefined
}

const BOUNDARY_KINDS = new Set([
  'prompt_submitted',
  'prompt_finished',
  'prompt_failed',
  'prompt_cancelled',
  'harness_bound',
])

function applyBoundaryEvent(state: TranscriptProjectionState, event: SessionEvent) {
  state.anonymous = undefined
  if (event.kind === 'harness_bound') {
    state.currentHarness = identifier(event.harness_id) ?? undefined
    state.currentModel = identifier(event.model_id) ?? undefined
    state.messages.clear()
    state.activities.clear()
  }
  if (event.kind === 'prompt_submitted' && typeof event.text === 'string') {
    state.rows.push({
      id: event.seq,
      kind: 'message',
      role: STRINGS.chat.transcript.you,
      text: event.text,
    })
  }
}

function applyActivityUpdate(
  state: TranscriptProjectionState,
  event: SessionEvent,
  update: Record<string, unknown>,
  key: string,
  actor: string | undefined,
) {
  const index = state.activities.get(key)
  if (index === undefined) {
    state.anonymous = undefined
    state.activities.set(key, state.rows.length)
    state.rows.push(updateActivity(event.seq, update, undefined, actor))
    return
  }
  const previous = state.rows[index]
  if (previous.kind !== 'message')
    state.rows[index] = updateActivity(event.seq, update, previous, actor)
}

function messageFragment(full: boolean, content: unknown): string | null {
  if (!full) return textBlock(content)
  if (content === null) return ''
  if (Array.isArray(content)) return content.map(textBlock).join('')
  return textBlock(content)
}

function applyAgentMessage(
  state: TranscriptProjectionState,
  event: SessionEvent,
  update: Record<string, unknown>,
  actor: string | undefined,
) {
  const full = update.sessionUpdate === 'agent_message'
  if (!full && update.sessionUpdate !== 'agent_message_chunk') return
  const id = identifier(update.messageId)
  if (full && id === null) return
  const fragment = messageFragment(full, update.content)
  if (fragment === null) return
  let bubble = id === null ? state.anonymous : state.messages.get(id)
  if (bubble === undefined) {
    bubble = {
      id: event.seq,
      kind: 'message',
      role: STRINGS.chat.transcript.agent,
      text: '',
      ...(actor !== undefined ? { actor } : {}),
    }
    state.rows.push(bubble)
    if (id === null) state.anonymous = bubble
    else state.messages.set(id, bubble)
  }
  if (id !== null) state.anonymous = undefined
  bubble.text = full ? fragment : bubble.text + fragment
}

function isVisibleTranscriptRow(row: TranscriptItem): boolean {
  return row.kind !== 'message' || row.role === STRINGS.chat.transcript.you || row.text !== ''
}

function projectUpdateEvent(state: TranscriptProjectionState, event: SessionEvent) {
  if (event.kind !== 'agent_update' && event.kind !== 'orchestration_update') return
  const update = record(event.update)
  if (update === null) return
  const isRoot = event.kind === 'agent_update' || rootOrchestrationUpdate(event)
  if (isRoot) {
    const model = modelFromUpdate(update)
    if (model !== undefined) state.currentModel = model
  }
  if (
    event.kind === 'orchestration_update' &&
    event.session_id !== event.logical_session_id &&
    update.sessionUpdate !== 'subagent_update'
  )
    return
  const actor = formatActor(state.currentHarness, state.currentModel)
  const key = activityKey(update, event.kind === 'orchestration_update' ? event.session_id : null)
  if (key !== null) {
    applyActivityUpdate(state, event, update, key, actor)
    return
  }
  if (isRoot) applyAgentMessage(state, event, update, actor)
}

export function projectTranscript(events: SessionEvent[]): TranscriptItem[] {
  const state: TranscriptProjectionState = {
    rows: [],
    messages: new Map(),
    activities: new Map(),
    anonymous: undefined,
    currentHarness: undefined,
    currentModel: undefined,
  }
  for (const event of events) {
    if (BOUNDARY_KINDS.has(event.kind)) applyBoundaryEvent(state, event)
    else projectUpdateEvent(state, event)
  }
  return state.rows.filter(isVisibleTranscriptRow)
}
