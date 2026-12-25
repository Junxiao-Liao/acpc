import type { Activity } from '../../../hosted/projection/activityProjection'
import {
  identifier,
  modelFromUpdate,
  record,
  rootOrchestrationUpdate,
} from '../../../hosted/projection/activityProjection'
import type { HistoryPage, SessionEvent } from '../types'

export type TimelineRow =
  | { key: string; firstSeq: number; revision: number; kind: 'prompt'; text: string }
  | {
      key: string
      firstSeq: number
      revision: number
      kind: 'message'
      text: string
      actor?: string
    }
  | { key: string; firstSeq: number; revision: number; kind: 'activity'; activity: Activity }

export type TimelineSnapshot = {
  id: string
  cursor: number
  floor: number
  liveFloor: number
  controlSeqs: readonly number[]
  controlEvents: readonly SessionEvent[]
  events: SessionEvent[]
  displayEvents: SessionEvent[]
  allEvents: SessionEvent[]
  rows: readonly TimelineRow[]
  olderPages: number
  atLatest: boolean
}

export function validEvent(id: string, event: SessionEvent): boolean {
  return event.logical_session_id === id && Number.isSafeInteger(event.seq) && event.seq > 0
}

export function textBlock(value: unknown): string | null {
  const block = record(value)
  return block?.type === 'text' && typeof block.text === 'string' ? block.text : null
}

export function messageFragment(full: boolean, content: unknown): string | null {
  if (!full) return textBlock(content)
  if (content === null) return null
  if (Array.isArray(content)) return content.map(textBlock).join('')
  return textBlock(content)
}

export function nextActorState(
  event: SessionEvent,
  currentHarness: string | undefined,
  currentModel: string | undefined,
): { harness: string | undefined; model: string | undefined } {
  if (event.kind === 'harness_bound') {
    return {
      harness: identifier(event.harness_id) ?? undefined,
      model: identifier(event.model_id) ?? undefined,
    }
  }
  if (event.kind !== 'agent_update' && !rootOrchestrationUpdate(event)) {
    return { harness: currentHarness, model: currentModel }
  }
  const update = record(event.update)
  if (update === null) return { harness: currentHarness, model: currentModel }
  const model = modelFromUpdate(update)
  return { harness: currentHarness, model: model ?? currentModel }
}

export function validPage(page: HistoryPage, id: string): boolean {
  if (
    page.version !== 1 ||
    page.logical_session_id !== id ||
    page.floor < 1 ||
    page.head < page.floor - 1
  )
    return false
  let previous = 0
  for (const event of page.state) {
    if (!validEvent(id, event) || event.seq <= previous || event.seq > page.floor) return false
    previous = event.seq
  }
  for (const [index, event] of page.events.entries()) {
    if (!validEvent(id, event) || event.seq !== page.floor + index) return false
  }
  if (page.events.length === 0) return page.head === page.floor - 1
  return page.events[page.events.length - 1].seq === page.head
}

export function liveControlEvents(snapshot: TimelineSnapshot): SessionEvent[] {
  return [...snapshot.controlEvents, ...snapshot.events]
}

export function projectionEvents(snapshot: TimelineSnapshot): SessionEvent[] {
  const merged: SessionEvent[] = []
  let controlIndex = 0
  let eventIndex = 0
  const controls = snapshot.controlEvents
  const events = snapshot.allEvents
  while (controlIndex < controls.length || eventIndex < events.length) {
    const control = controls[controlIndex]
    const event = events[eventIndex]
    if (control === undefined) {
      merged.push(event)
      eventIndex += 1
    } else if (event === undefined || control.seq < event.seq) {
      merged.push(control)
      controlIndex += 1
    } else if (control.seq === event.seq) {
      merged.push(control)
      controlIndex += 1
      eventIndex += 1
    } else {
      merged.push(event)
      eventIndex += 1
    }
  }
  return merged
}
