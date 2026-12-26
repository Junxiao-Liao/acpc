import type { Dispatch, SetStateAction } from 'react'
import { isUnreadable, readEvents } from '../../../../features/conversation/timeline/historyPages'
import { STRINGS } from '../../../../strings'
import { fetchEvents, fetchNewestPage, HostedError } from '../../../catalog/api'
import type { Conversation, SessionEvent } from '../../../types'
import type { Ref } from '../conversationActionTypes'
import type { ConversationState } from '../useConversationState'
import { showEarlierHistory } from './earlierHistory'

type ConversationAttachOptions = {
  kind: Conversation['kind']
  id: string
  alive: () => boolean
  signal: AbortSignal
  state: ConversationState['streamState']
  catchingUp: Ref<boolean>
  setIdentity: (identity: null) => void
  markClosed: () => void
  applyBatch: (batch: SessionEvent[]) => 'applied' | 'stale' | 'gap'
  openStream: () => void
  openPreviewStream: () => void
  eventsArrived: () => void
  publish: (urgent?: boolean) => void
  scheduleRetry: () => void
}

const isMissing = (error: unknown): boolean =>
  error instanceof HostedError && (error.status === 404 || error.status === 410)

export function showReconnecting(setNotice: Dispatch<SetStateAction<string | null>>) {
  setNotice((current) => current ?? STRINGS.chat.conversation.reconnecting)
}

export function hideReconnecting(setNotice: Dispatch<SetStateAction<string | null>>) {
  setNotice((current) => (current === STRINGS.chat.conversation.reconnecting ? null : current))
}

async function openNewestPage(options: ConversationAttachOptions): Promise<boolean> {
  const { kind, id, signal, alive, state } = options
  if (kind === 'secret') return false
  const page = await fetchNewestPage(kind, id, signal).catch((error: unknown) => {
    if (isMissing(error)) return null
    throw error
  })
  if (page === null || !alive() || state.closedRef.current) return false
  if (page.head < state.cursorRef.current || !state.timeline.open(page))
    throw new Error(STRINGS.errors.hosted.requestFailed)
  state.syncTimeline()
  showEarlierHistory(state, kind, page)
  return true
}

async function openAfterGap(
  options: ConversationAttachOptions,
  batch: readonly SessionEvent[],
): Promise<boolean> {
  const { kind, state } = options
  const before = state.cursorRef.current
  if (kind !== 'work' || !isUnreadable(batch[0])) return false
  return (await openNewestPage(options)) && state.cursorRef.current > before
}

async function catchUp(options: ConversationAttachOptions): Promise<void> {
  const { kind, id, signal, alive, state, applyBatch } = options
  const { cursorRef, closedRef } = state
  const over = () => !alive() || closedRef.current
  for (;;) {
    const values = await fetchEvents({ kind, id }, cursorRef.current, signal)
    const batch = over() ? [] : readEvents(id, cursorRef.current, values)
    if (batch.length === 0) return
    if (await openAfterGap(options, batch)) continue
    if (over()) return
    if (applyBatch(batch) === 'gap') throw new Error(STRINGS.errors.hosted.requestFailed)
    if (batch.every(isUnreadable)) return
  }
}

function handleFailure(error: unknown, options: ConversationAttachOptions) {
  const { kind, state, setIdentity, markClosed, scheduleRetry } = options
  if (error instanceof HostedError && error.status === 401) setIdentity(null)
  else if (isMissing(error) && kind !== 'cloud') markClosed()
  else if (isMissing(error)) state.setNotice(STRINGS.chat.conversation.conversationUnavailable)
  else {
    showReconnecting(state.setNotice)
    scheduleRetry()
  }
}

export function createConversationAttach(options: ConversationAttachOptions): () => Promise<void> {
  const { alive, state, catchingUp, eventsArrived, publish } = options
  return async () => {
    catchingUp.current = true
    try {
      if (state.cursorRef.current > 0 || !(await openNewestPage(options))) await catchUp(options)
    } catch (error) {
      if (alive()) handleFailure(error, options)
      return
    } finally {
      catchingUp.current = false
    }
    if (!alive() || state.closedRef.current) return
    eventsArrived()
    publish(true)
    state.readyRef.current = true
    state.setReady(true)
    hideReconnecting(state.setNotice)
    options.openStream()
    options.openPreviewStream()
  }
}
