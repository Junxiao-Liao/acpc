import { activityKey, formatActor, identifier, modelFromUpdate, record, rootOrchestrationUpdate, updateActivity } from './activityProjection'
import type { Activity } from './activityProjection'
import type { SessionEvent } from '../types'
import { STRINGS } from '../../strings'

type TranscriptRole = typeof STRINGS.chat.transcript.you | typeof STRINGS.chat.transcript.agent
export type Bubble = { id: number; kind: 'message'; role: TranscriptRole; text: string; actor?: string }
export type TranscriptItem = Bubble | Activity

function textBlock(value: unknown): string | null {
  const block = record(value)
  return block?.type === 'text' && typeof block.text === 'string' ? block.text : null
}

export function projectTranscript(events: SessionEvent[]): TranscriptItem[] {
  const rows: TranscriptItem[] = []
  const messages = new Map<string, Bubble>()
  const activities = new Map<string, number>()
  let anonymous: Bubble | undefined
  let currentHarness: string | undefined
  let currentModel: string | undefined
  for (const event of events) {
    if (
      event.kind === 'prompt_submitted' ||
      event.kind === 'prompt_finished' ||
      event.kind === 'prompt_failed' ||
      event.kind === 'prompt_cancelled' ||
      event.kind === 'harness_bound'
    ) {
      anonymous = undefined
      if (event.kind === 'harness_bound') {
        currentHarness = identifier(event.harness_id) ?? undefined
        currentModel = identifier(event.model_id) ?? undefined
        messages.clear()
        activities.clear()
      }
      if (event.kind === 'prompt_submitted' && typeof event.text === 'string') {
        rows.push({ id: event.seq, kind: 'message', role: STRINGS.chat.transcript.you, text: event.text })
      }
      continue
    }
    if (event.kind !== 'agent_update' && event.kind !== 'orchestration_update') continue
    const update = record(event.update)
    if (update === null) continue
    if (event.kind === 'agent_update' || rootOrchestrationUpdate(event)) {
      const model = modelFromUpdate(update)
      if (model !== undefined) currentModel = model
    }
    if (event.kind === 'orchestration_update' && event.session_id !== event.logical_session_id && update.sessionUpdate !== 'subagent_update') continue
    const actor = formatActor(currentHarness, currentModel)
    const key = activityKey(update, event.kind === 'orchestration_update' ? event.session_id : null)
    if (key !== null) {
      const index = activities.get(key)
      if (index === undefined) {
        anonymous = undefined
        activities.set(key, rows.length)
        rows.push(updateActivity(event.seq, update, undefined, actor))
      } else {
        const previous = rows[index]
        if (previous.kind !== 'message') rows[index] = updateActivity(event.seq, update, previous, actor)
      }
      continue
    }
    if (event.kind !== 'agent_update' && !rootOrchestrationUpdate(event)) continue
    const full = update.sessionUpdate === 'agent_message'
    if (!full && update.sessionUpdate !== 'agent_message_chunk') continue
    const id = identifier(update.messageId)
    if (full && id === null) continue
    const fragment = full
      ? update.content === null
        ? ''
        : Array.isArray(update.content)
          ? update.content.map(textBlock).join('')
          : textBlock(update.content)
      : textBlock(update.content)
    if (fragment === null) continue
    let bubble = id === null ? anonymous : messages.get(id)
    if (bubble === undefined) {
      bubble = { id: event.seq, kind: 'message', role: STRINGS.chat.transcript.agent, text: '', ...(actor !== undefined ? { actor } : {}) }
      rows.push(bubble)
      if (id === null) anonymous = bubble
      else messages.set(id, bubble)
    }
    if (id !== null) anonymous = undefined
    bubble.text = full ? fragment : bubble.text + fragment
  }
  return rows.filter((row) => row.kind !== 'message' || row.role === STRINGS.chat.transcript.you || row.text !== '')
}
