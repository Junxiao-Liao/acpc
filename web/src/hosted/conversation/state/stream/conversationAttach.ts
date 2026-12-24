import type { Dispatch, SetStateAction } from 'react'

import { fetchCloudHistory, fetchEvents, HostedError } from '../../../catalog/api'
import type { Ref } from '../conversationActionTypes'
import type { createTimeline } from '../../../../features/conversation/timeline'
import { validHistoryPage } from '../../../projection/conversationValidation'
import type { Conversation, SessionEvent } from '../../../types'
import { STRINGS } from '../../../../strings'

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

export function createConversationAttach({
  kind,
  id,
  alive,
  signal,
  closedRef,
  cursorRef,
  readyRef,
  timeline,
  syncTimeline,
  snapshotAttempted,
  catchingUp,
  setEarlierHistoryUnavailable,
  setCanLoadOlder,
  setReady,
  setNotice,
  setIdentity,
  failHistory,
  markClosed,
  recoverSnapshot,
  applyBatch,
  openStream,
  openPreviewStream,
  publish,
  scheduleRetry,
}: ConversationAttachOptions): () => Promise<void> {
  const finish = () => {
    catchingUp.current = false
    publish(true)
    readyRef.current = true
    setReady(true)
    setNotice(null)
    openStream()
    openPreviewStream()
  }

  return async () => {
    snapshotAttempted.current = false
    catchingUp.current = true
    if (kind === 'cloud') {
      let opened = false
      try {
        const page = await fetchCloudHistory(id, undefined, signal)
        if (!alive() || closedRef.current) return
        if (!validHistoryPage(page, id) || !timeline.open(page)) {
          failHistory(STRINGS.errors.hosted.verifyConversationHistory)
          return
        }
        syncTimeline()
        setEarlierHistoryUnavailable(false)
        setCanLoadOlder(page.floor > 1)
        opened = true
      } catch (error) {
        if (!alive()) return
        if (!(error instanceof HostedError && error.status === 404)) {
          if (error instanceof HostedError && error.status === 401) {
            setIdentity(null)
            return
          }
          setNotice((current) => (current === null || current === STRINGS.chat.conversation.reconnecting ? STRINGS.chat.conversation.reconnecting : current))
          scheduleRetry()
          return
        }
      }
      if (opened) {
        finish()
        return
      }
    }
    for (;;) {
      let page: SessionEvent[]
      try {
        page = await fetchEvents({ kind, id }, cursorRef.current, signal)
      } catch (error) {
        if (!alive()) return
        if (error instanceof HostedError && error.status === 401) {
          setIdentity(null)
          return
        }
        if (error instanceof HostedError && (error.status === 404 || error.status === 410)) {
          if (kind === 'secret' || kind === 'work') markClosed()
          else setNotice(STRINGS.chat.conversation.conversationUnavailable)
          return
        }
        setNotice((current) => (current === null || current === STRINGS.chat.conversation.reconnecting ? STRINGS.chat.conversation.reconnecting : current))
        scheduleRetry()
        return
      }
      if (!alive() || closedRef.current) return
      if (!Array.isArray(page)) {
        failHistory(STRINGS.errors.hosted.readConversation)
        return
      }
      const before = cursorRef.current
      const gap = applyBatch(page) === 'gap'
      if (gap) {
        if (await recoverSnapshot()) continue
        if (closedRef.current) return
        failHistory(STRINGS.errors.hosted.verifyConversationHistory)
        return
      }
      if (page.length === 0) break
      if (before === cursorRef.current) {
        failHistory(STRINGS.chat.conversation.historyStoppedAdvancing)
        return
      }
    }
    if (!alive() || closedRef.current) return
    finish()
  }
}
