import type { Dispatch, SetStateAction } from 'react'
import type { createTimeline } from '../../../../features/conversation/transcript/timeline'
import { STRINGS } from '../../../../strings'
import { fetchCloudHistory, fetchEvents, HostedError } from '../../../catalog/api'
import { validHistoryPage } from '../../../projection/conversationValidation'
import type { Conversation, SessionEvent } from '../../../types'
import type { Ref } from '../conversationActionTypes'

type ConversationAttachOptions = {
  kind: Conversation['kind']
  id: string
  alive: () => boolean
  signal: AbortSignal
  closedRef: Ref<boolean>
  cursorRef: Ref<number>
  readyRef: Ref<boolean>
  timeline: ReturnType<typeof createTimeline>
  syncTimeline: () => void
  snapshotAttempted: Ref<boolean>
  catchingUp: Ref<boolean>
  setEarlierHistoryUnavailable: Dispatch<SetStateAction<boolean>>
  setCanLoadOlder: Dispatch<SetStateAction<boolean>>
  setReady: Dispatch<SetStateAction<boolean>>
  setNotice: Dispatch<SetStateAction<string | null>>
  setIdentity: (identity: null) => void
  failHistory: (message: string) => void
  markClosed: () => void
  recoverSnapshot: () => Promise<boolean>
  applyBatch: (batch: SessionEvent[]) => 'applied' | 'stale' | 'gap'
  openStream: () => void
  openPreviewStream: () => void
  publish: (urgent?: boolean) => void
  scheduleRetry: () => void
}

function setReconnectingNotice(setNotice: Dispatch<SetStateAction<string | null>>) {
  setNotice((current) =>
    current === null || current === STRINGS.chat.conversation.reconnecting
      ? STRINGS.chat.conversation.reconnecting
      : current,
  )
}

async function attachCloudHistory(
  options: ConversationAttachOptions,
): Promise<'opened' | 'fallback' | 'stop'> {
  try {
    const page = await fetchCloudHistory(options.id, undefined, options.signal)
    if (!options.alive() || options.closedRef.current) return 'stop'
    if (!validHistoryPage(page, options.id) || !options.timeline.open(page)) {
      options.failHistory(STRINGS.errors.hosted.verifyConversationHistory)
      return 'stop'
    }
    options.syncTimeline()
    options.setEarlierHistoryUnavailable(false)
    options.setCanLoadOlder(page.floor > 1)
    return 'opened'
  } catch (error) {
    if (!options.alive()) return 'stop'
    if (error instanceof HostedError && error.status === 404) return 'fallback'
    if (error instanceof HostedError && error.status === 401) {
      options.setIdentity(null)
      return 'stop'
    }
    setReconnectingNotice(options.setNotice)
    options.scheduleRetry()
    return 'stop'
  }
}

function handleEventsFetchError(error: unknown, options: ConversationAttachOptions) {
  if (error instanceof HostedError && error.status === 401) {
    options.setIdentity(null)
    return
  }
  if (error instanceof HostedError && (error.status === 404 || error.status === 410)) {
    if (options.kind === 'secret' || options.kind === 'work') options.markClosed()
    else options.setNotice(STRINGS.chat.conversation.conversationUnavailable)
    return
  }
  setReconnectingNotice(options.setNotice)
  options.scheduleRetry()
}

async function fetchEventsPage(options: ConversationAttachOptions): Promise<SessionEvent[] | null> {
  try {
    return await fetchEvents(
      { kind: options.kind, id: options.id },
      options.cursorRef.current,
      options.signal,
    )
  } catch (error) {
    if (options.alive()) handleEventsFetchError(error, options)
    return null
  }
}

async function processEventsPage(
  options: ConversationAttachOptions,
  page: SessionEvent[],
): Promise<'continue' | 'done' | 'stop'> {
  if (!Array.isArray(page)) {
    options.failHistory(STRINGS.errors.hosted.readConversation)
    return 'stop'
  }
  const before = options.cursorRef.current
  if (options.applyBatch(page) === 'gap') {
    if (await options.recoverSnapshot()) return 'continue'
    if (!options.closedRef.current)
      options.failHistory(STRINGS.errors.hosted.verifyConversationHistory)
    return 'stop'
  }
  if (page.length === 0) return 'done'
  if (before === options.cursorRef.current) {
    options.failHistory(STRINGS.chat.conversation.historyStoppedAdvancing)
    return 'stop'
  }
  return 'continue'
}

async function catchUpEvents(options: ConversationAttachOptions): Promise<boolean> {
  for (;;) {
    const page = await fetchEventsPage(options)
    if (page === null || !options.alive() || options.closedRef.current) return false
    const outcome = await processEventsPage(options, page)
    if (outcome !== 'continue') return outcome === 'done'
  }
}

export function createConversationAttach(options: ConversationAttachOptions): () => Promise<void> {
  const finish = () => {
    options.catchingUp.current = false
    options.publish(true)
    options.readyRef.current = true
    options.setReady(true)
    options.setNotice(null)
    options.openStream()
    options.openPreviewStream()
  }

  return async () => {
    options.snapshotAttempted.current = false
    options.catchingUp.current = true
    if (options.kind === 'cloud') {
      const outcome = await attachCloudHistory(options)
      if (outcome === 'stop') return
      if (outcome === 'opened') {
        finish()
        return
      }
    }
    if (await catchUpEvents(options)) finish()
  }
}
