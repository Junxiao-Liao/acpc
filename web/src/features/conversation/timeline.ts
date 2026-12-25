import {
  activityKey,
  formatActor,
  identifier,
  record,
  rootOrchestrationUpdate,
  updateActivity,
} from '../../hosted/projection/activityProjection'
import type { TimelineRow, TimelineSnapshot } from './timelineHelpers'
import { messageFragment, nextActorState, validEvent, validPage } from './timelineHelpers'
import type { HistoryPage, SessionEvent } from './types'

export type { TimelineRow, TimelineSnapshot } from './timelineHelpers'
export { liveControlEvents, projectionEvents } from './timelineHelpers'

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
    const controlEvents = page.state.filter(
      (event) => event.seq <= page.floor && !canonicalSeqs.has(event.seq),
    )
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
    for (const [itemIndex, item] of this.rows.entries()) this.rowIndexes.set(item.key, itemIndex)
  }

  private applyActorEvent(event: SessionEvent) {
    const next = nextActorState(event, this.currentHarness, this.currentModel)
    this.currentHarness = next.harness
    this.currentModel = next.model
  }

  private currentActor(): string | undefined {
    return formatActor(this.currentHarness, this.currentModel)
  }

  private applyHarnessBound() {
    this.bindingEpoch += 1
    this.anonymousKey = null
    this.rowIndexes.clear()
    for (const [index, row] of this.rows.entries()) {
      if (row.kind === 'prompt') this.rowIndexes.set(row.key, index)
    }
  }

  private applyPromptSubmitted(event: SessionEvent) {
    this.anonymousKey = null
    if (typeof event.text !== 'string') return
    const key = `prompt:${event.seq}`
    this.rowIndexes.set(key, this.rows.length)
    this.appendRow({
      key,
      firstSeq: event.seq,
      revision: this.revision,
      kind: 'prompt',
      text: event.text,
    })
  }

  private applyScopedActivity(
    event: SessionEvent,
    update: Record<string, unknown>,
    scoped: string,
  ) {
    const key = `activity:${this.bindingEpoch}:${scoped}`
    const index = this.rowIndexes.get(key)
    const previous =
      index === undefined
        ? undefined
        : (this.rows[index] as Extract<TimelineRow, { kind: 'activity' }>).activity
    const activity = updateActivity(event.seq, update, previous, this.currentActor())
    if (index === undefined) {
      this.rowIndexes.set(key, this.rows.length)
      this.appendRow({
        key,
        firstSeq: event.seq,
        revision: this.revision,
        kind: 'activity',
        activity,
      })
    } else {
      const row = this.rows[index]
      if (row.kind === 'activity')
        this.replace(index, {
          key: row.key,
          firstSeq: row.firstSeq,
          revision: this.revision,
          kind: 'activity',
          activity,
        })
    }
    this.anonymousKey = null
  }

  private resolveMessageKey(messageId: string | null, seq: number): string {
    return messageId === null
      ? (this.anonymousKey ?? `message:${this.bindingEpoch}:anonymous:${seq}`)
      : `message:${this.bindingEpoch}:${messageId}`
  }

  private upsertMessageRow(
    event: SessionEvent,
    full: boolean,
    messageId: string | null,
    fragment: string | null,
  ) {
    const key = this.resolveMessageKey(messageId, event.seq)
    const index = this.rowIndexes.get(key)
    if (index === undefined) {
      if (full && fragment === null) return
      this.anonymousKey = messageId === null ? key : null
      this.rowIndexes.set(key, this.rows.length)
      const actor = this.currentActor()
      this.appendRow({
        key,
        firstSeq: event.seq,
        revision: this.revision,
        kind: 'message',
        text: fragment ?? '',
        ...(actor !== undefined ? { actor } : {}),
      })
      return
    }
    if (full && fragment === null) {
      this.remove(index)
      return
    }
    const row = this.rows[index]
    if (row.kind !== 'message') return
    this.replace(index, {
      ...row,
      revision: this.revision,
      text: full ? (fragment ?? '') : row.text + (fragment ?? ''),
    })
  }

  private applyMessageUpdate(event: SessionEvent, update: Record<string, unknown>) {
    const full = update.sessionUpdate === 'agent_message'
    if (!full && update.sessionUpdate !== 'agent_message_chunk') return
    const messageId = identifier(update.messageId)
    if (full && messageId === null) return
    const fragment = messageFragment(full, update.content)
    if (fragment === null && update.content !== null) return
    this.upsertMessageRow(event, full, messageId, fragment)
  }

  private applyRow(event: SessionEvent) {
    this.applyActorEvent(event)
    if (event.kind === 'harness_bound') {
      this.applyHarnessBound()
      return
    }
    if (event.kind === 'prompt_submitted') {
      this.applyPromptSubmitted(event)
      return
    }
    if (
      event.kind === 'prompt_finished' ||
      event.kind === 'prompt_failed' ||
      event.kind === 'prompt_cancelled' ||
      event.kind === 'permission_requested' ||
      event.kind === 'elicitation_requested'
    ) {
      this.anonymousKey = null
      return
    }
    if (event.kind !== 'agent_update' && event.kind !== 'orchestration_update') return
    const update = record(event.update)
    if (update === null) return
    if (
      event.kind === 'orchestration_update' &&
      event.session_id !== event.logical_session_id &&
      update.sessionUpdate !== 'subagent_update'
    )
      return
    const scoped = activityKey(
      update,
      event.kind === 'orchestration_update' ? event.session_id : null,
    )
    if (scoped !== null) {
      this.applyScopedActivity(event, update, scoped)
      return
    }
    if (event.kind !== 'agent_update' && !rootOrchestrationUpdate(event)) return
    if (update.sessionUpdate === 'state_update') {
      this.anonymousKey = null
      return
    }
    this.applyMessageUpdate(event, update)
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
