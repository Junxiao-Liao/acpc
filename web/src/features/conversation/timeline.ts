import { activityKey, formatActor, identifier, modelFromUpdate, record, rootOrchestrationUpdate, updateActivity } from '../../hosted/projection/activityProjection'
import type { Activity } from '../../hosted/projection/activityProjection'
import type { HistoryPage, SessionEvent } from './types'

export type TimelineRow =
  | { key: string; firstSeq: number; revision: number; kind: 'prompt'; text: string }
  | { key: string; firstSeq: number; revision: number; kind: 'message'; text: string; actor?: string }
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

function validEvent(id: string, event: SessionEvent): boolean {
  return event.logical_session_id === id && Number.isSafeInteger(event.seq) && event.seq > 0
}

function textBlock(value: unknown): string | null {
  const block = record(value)
  return block?.type === 'text' && typeof block.text === 'string' ? block.text : null
}

function validPage(page: HistoryPage, id: string): boolean {
  if (page.version !== 1 || page.logical_session_id !== id || page.floor < 1 || page.head < page.floor - 1) return false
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

class Timeline {
  private latestEvents: SessionEvent[] = []
  private olderPages: SessionEvent[][] = []
  private rows: TimelineRow[] = []
  private rowsFrozen = true
  private rowIndexes = new Map<string, number>()
  private anonymousKey: string | null = null
  private bindingEpoch = 0
  private currentHarness: string | undefined
  private currentModel: string | undefined
  private cursorValue = 0
  private floorValue = 1
  private liveFloorValue = 1
  private controlSeqsValue: readonly number[] = []
  private controlEventsValue: readonly SessionEvent[] = []
  private revision = 0
  private cached: TimelineSnapshot | null = null
  private listeners = new Set<() => void>()

  constructor(readonly id: string) {}

  cursor(): number {
    return this.cursorValue
  }

  subscribe(listener: () => void): () => void {
    this.listeners.add(listener)
    return () => this.listeners.delete(listener)
  }

  open(page: HistoryPage): boolean {
    if (!validPage(page, this.id)) return false
    const canonicalSeqs = new Set(page.events.map((event) => event.seq))
    const controlEvents = page.state.filter((event) => event.seq <= page.floor && !canonicalSeqs.has(event.seq))
    this.controlEventsValue = controlEvents
    this.controlSeqsValue = controlEvents.map((event) => event.seq)
    this.latestEvents = [...page.events]
    this.olderPages = []
    this.cursorValue = page.head
    this.floorValue = page.floor
    this.liveFloorValue = page.floor
    this.rebuildRows()
    return true
  }

  prepend(page: HistoryPage): boolean {
    if (!validPage(page, this.id) || page.head !== this.floorValue - 1) return false
    this.olderPages.unshift([...page.events])
    while (this.olderPages.length > 4) this.olderPages.pop()
    this.floorValue = page.floor
    this.rebuildRows()
    return true
  }

  apply(batch: SessionEvent[]): boolean {
    const accepted: SessionEvent[] = []
    let expected = this.cursorValue + 1
    for (const event of batch) {
      if (!validEvent(this.id, event) || event.seq <= this.cursorValue) continue
      if (event.seq !== expected) return false
      accepted.push(event)
      expected += 1
    }
    if (accepted.length === 0) return true
    for (const event of accepted) this.cursorValue = event.seq
    this.latestEvents.push(...accepted)
    if (this.olderPages.length < 4) {
      for (const event of accepted) this.applyRow(event)
      this.invalidate()
    } else {
      this.invalidate()
    }
    return true
  }

  snapshot(): TimelineSnapshot {
    if (this.cached !== null) return this.cached
    const displayEvents = this.displayEvents()
    this.cached = {
      id: this.id,
      cursor: this.cursorValue,
      floor: this.floorValue,
      liveFloor: this.liveFloorValue,
      controlSeqs: this.controlSeqsValue,
      controlEvents: this.controlEventsValue,
      events: [...this.latestEvents],
      displayEvents,
      allEvents: this.olderPages.length >= 4 ? this.allEvents() : displayEvents,
      rows: this.rows,
      olderPages: this.olderPages.length,
      atLatest: this.olderPages.length < 4,
    }
    return this.cached
  }

  showLatest() {
    if (this.olderPages.length === 0) return
    this.olderPages = []
    this.floorValue = this.liveFloorValue
    this.rebuildRows()
  }

  private displayEvents(): SessionEvent[] {
    const older = this.olderPages.flat()
    if (this.olderPages.length >= 4) return older
    return [...older, ...this.latestEvents]
  }

  private allEvents(): SessionEvent[] {
    return [...this.olderPages.flat(), ...this.latestEvents]
  }

  private invalidate() {
    this.revision += 1
    this.rowsFrozen = true
    this.cached = null
    for (const listener of this.listeners) listener()
  }

  private mutableRows(): TimelineRow[] {
    if (this.rowsFrozen) {
      this.rows = [...this.rows]
      this.rowsFrozen = false
    }
    return this.rows
  }

  private appendRow(row: TimelineRow) {
    this.mutableRows().push(row)
  }

  private replace(index: number, row: TimelineRow) {
    this.mutableRows()[index] = row
  }

  private remove(index: number) {
    this.mutableRows().splice(index, 1)
    this.rowIndexes.clear()
    this.rows.forEach((item, itemIndex) => this.rowIndexes.set(item.key, itemIndex))
  }

  private applyActorEvent(event: SessionEvent) {
    if (event.kind === 'harness_bound') {
      this.currentHarness = identifier(event.harness_id) ?? undefined
      this.currentModel = identifier(event.model_id) ?? undefined
      return
    }
    if (event.kind !== 'agent_update' && !rootOrchestrationUpdate(event)) return
    const update = record(event.update)
    if (update === null) return
    const model = modelFromUpdate(update)
    if (model !== undefined) this.currentModel = model
  }

  private currentActor(): string | undefined {
    return formatActor(this.currentHarness, this.currentModel)
  }

  private applyRow(event: SessionEvent) {
    this.applyActorEvent(event)
    if (event.kind === 'harness_bound') {
      this.bindingEpoch += 1
      this.anonymousKey = null
      this.rowIndexes.clear()
      this.rows.forEach((row, index) => {
        if (row.kind === 'prompt') this.rowIndexes.set(row.key, index)
      })
      return
    }
    if (event.kind === 'prompt_submitted') {
      this.anonymousKey = null
      if (typeof event.text !== 'string') return
      const key = `prompt:${event.seq}`
      this.rowIndexes.set(key, this.rows.length)
      this.appendRow({ key, firstSeq: event.seq, revision: this.revision, kind: 'prompt', text: event.text })
      return
    }
    if (event.kind === 'prompt_finished' || event.kind === 'prompt_failed' || event.kind === 'prompt_cancelled') {
      this.anonymousKey = null
      return
    }
    if (event.kind !== 'agent_update' && event.kind !== 'orchestration_update') return
    const update = record(event.update)
    if (update === null) return
    if (event.kind === 'orchestration_update' && event.session_id !== event.logical_session_id && update.sessionUpdate !== 'subagent_update') return
    const scoped = activityKey(update, event.kind === 'orchestration_update' ? event.session_id : null)
    if (scoped !== null) {
      const key = `activity:${this.bindingEpoch}:${scoped}`
      const index = this.rowIndexes.get(key)
      const activity = updateActivity(
        event.seq,
        update,
        index === undefined ? undefined : (this.rows[index] as Extract<TimelineRow, { kind: 'activity' }>).activity,
        this.currentActor(),
      )
      if (index === undefined) {
        this.rowIndexes.set(key, this.rows.length)
        this.appendRow({ key, firstSeq: event.seq, revision: this.revision, kind: 'activity', activity })
      } else {
        const row = this.rows[index]
        if (row.kind === 'activity') this.replace(index, { key: row.key, firstSeq: row.firstSeq, revision: this.revision, kind: 'activity', activity })
      }
      this.anonymousKey = null
      return
    }
    if (event.kind !== 'agent_update' && !rootOrchestrationUpdate(event)) return
    const full = update.sessionUpdate === 'agent_message'
    if (!full && update.sessionUpdate !== 'agent_message_chunk') return
    const messageId = identifier(update.messageId)
    if (full && messageId === null) return
    const fragment = full
      ? update.content === null
        ? null
        : Array.isArray(update.content)
          ? update.content.map(textBlock).join('')
          : textBlock(update.content)
      : textBlock(update.content)
    if (fragment === null && update.content !== null) return
    const key = messageId === null
      ? (this.anonymousKey ?? `message:${this.bindingEpoch}:anonymous:${event.seq}`)
      : `message:${this.bindingEpoch}:${messageId}`
    let index = this.rowIndexes.get(key)
    if (index === undefined) {
      if (full && fragment === null) return
      this.anonymousKey = messageId === null ? key : null
      this.rowIndexes.set(key, this.rows.length)
      const actor = this.currentActor()
      this.appendRow({ key, firstSeq: event.seq, revision: this.revision, kind: 'message', text: fragment ?? '', ...(actor !== undefined ? { actor } : {}) })
      return
    }
    if (full && fragment === null) {
      this.remove(index)
      return
    }
    const row = this.rows[index]
    if (row.kind !== 'message') return
    this.replace(index, { ...row, revision: this.revision, text: full ? fragment ?? '' : row.text + (fragment ?? '') })
  }

  private rebuildRows() {
    const events = this.displayEvents()
    this.rows = []
    this.rowsFrozen = false
    this.rowIndexes.clear()
    this.anonymousKey = null
    this.bindingEpoch = 0
    this.currentHarness = undefined
    this.currentModel = undefined
    for (const event of this.controlEventsValue) this.applyActorEvent(event)
    for (const event of events) this.applyRow(event)
    this.invalidate()
  }
}

export function createTimeline(id: string): Timeline {
  return new Timeline(id)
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
