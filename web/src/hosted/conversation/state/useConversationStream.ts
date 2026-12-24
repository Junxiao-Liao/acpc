import { useEffect } from 'react'

import {
  conversationPath,
  fetchCloudHistory,
  fetchEvents,
  HostedError,
} from '../../catalog/api'
import { openConversationEventStream, openConversationPreviewStream } from './conversationEventStream'
import { recoverConversationSnapshot } from './conversationSnapshotRecovery'
import { resetConversationStreamState } from './conversationStreamReset'
import { createConversationStreamProjection } from './conversationStreamProjection'
import { probeConversation } from './conversationProbe'
import type { ConversationState } from './useConversationState'
import { validHistoryPage } from '../../projection/conversationValidation'
import { projectionEvents } from '../../../features/conversation/timeline'
import type { Conversation, SessionEvent } from '../../types'
import { STRINGS } from '../../../strings'

type ConversationStreamOptions = {
  kind: Conversation['kind']
  id: string
  state: ConversationState
  setIdentity: (identity: null) => void
}

export function useConversationStream({ kind, id, state, setIdentity }: ConversationStreamOptions) {
  const { streamState } = state

  useEffect(() => {
    const controller = new AbortController()
    const {
      eventsRef,
      cursorRef,
      floorRef,
      readyRef,
      closedRef,
      streamRef,
      previewStreamRef,
      promptRequestRef,
      probeRef,
      previewReconcileRef,
      lifetimeRef,
      publishRef,
      timeline,
      syncTimeline,
      setEvents,
      setControlEvents,
      setWorkerEvents,
      setRows,
      setReady,
      setNotice,
      setClosed,
      setPreview,
      setEarlierHistoryUnavailable,
      setCanLoadOlder,
      setLoadingOlder,
      setAtLatest,
    } = streamState
    resetConversationStreamState(streamState, controller)
    let retryTimer: number | null = null
    let reattachTimer: number | null = null
    let frame: number | null = null
    const snapshotAttempted = { current: false }
    let attachActive = false
    let catchingUp = true

    const alive = () => !controller.signal.aborted

    const flush = () => {
      frame = null
      if (alive()) {
        const snapshot = timeline.snapshot()
        setEvents([...eventsRef.current])
        setRows(snapshot.rows)
        setControlEvents(snapshot.controlEvents)
        setWorkerEvents(projectionEvents(snapshot))
        setAtLatest(snapshot.atLatest)
      }
    }

    const publish = (urgent = false) => {
      if (!alive()) return
      if (urgent) {
        if (frame !== null) window.cancelAnimationFrame(frame)
        flush()
        return
      }
      if (frame === null) frame = window.requestAnimationFrame(flush)
    }
    publishRef.current = publish

    const { acceptPreview, applyBatch, apply } = createConversationStreamProjection({
      kind,
      id,
      signal: controller.signal,
      alive,
      state: streamState,
      publish,
      catchingUp: () => catchingUp,
    })

    const clearTimers = () => {
      if (retryTimer !== null) window.clearTimeout(retryTimer)
      if (reattachTimer !== null) window.clearTimeout(reattachTimer)
      if (frame !== null) window.cancelAnimationFrame(frame)
      retryTimer = null
      reattachTimer = null
      frame = null
    }

    const markClosed = () => {
      if (!alive()) return
      clearTimers()
      streamRef.current?.close()
      streamRef.current = null
      eventsRef.current = []
      setEvents([])
      setRows([])
      closedRef.current = true
      setClosed(true)
      setReady(false)
      readyRef.current = false
      setNotice(kind === 'work' ? STRINGS.errors.hosted.remoteWorkDisconnected : STRINGS.chat.conversation.secretChatClosed)
    }

    const failHistory = (message: string) => {
      if (!alive()) return
      readyRef.current = false
      setReady(false)
      setNotice(message)
    }

    const recoverSnapshot = () => recoverConversationSnapshot({
      kind,
      id,
      attempted: snapshotAttempted,
      signal: controller.signal,
      alive,
      state: streamState,
      publish,
      markClosed,
      failHistory,
      catchingUp: () => catchingUp,
    })

    const probe = () => probeConversation({
      kind,
      id,
      cursor: cursorRef.current,
      signal: controller.signal,
      alive,
      probeRef,
      setIdentity,
      markClosed,
    })

    const scheduleReattach = () => {
      if (reattachTimer !== null) window.clearTimeout(reattachTimer)
      reattachTimer = window.setTimeout(() => {
        reattachTimer = null
        if (alive()) void attach()
      }, 2000)
    }

    const endpoint = conversationPath({ kind, id })
    const openStream = () => openConversationEventStream({
      endpoint,
      afterSeq: cursorRef.current,
      streamRef,
      alive,
      apply,
      setReady,
      readyRef,
      setNotice,
      probe,
      reattach: () => void attach(),
      scheduleReattach,
    })
    const openPreviewStream = () => openConversationPreviewStream({
      endpoint,
      enabled: kind === 'cloud',
      streamRef: previewStreamRef,
      readyRef,
      alive,
      acceptPreview,
    })

    const attach = async (): Promise<void> => {
      if (!alive() || attachActive) return
      attachActive = true
      snapshotAttempted.current = false
      catchingUp = true
      try {
        if (kind === 'cloud') {
          let opened = false
          try {
            const page = await fetchCloudHistory(id, undefined, controller.signal)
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
              retryTimer = window.setTimeout(() => {
                retryTimer = null
                if (alive()) void attach()
              }, 2000)
              return
            }
          }
          if (opened) {
            catchingUp = false
            publish(true)
            readyRef.current = true
            setReady(true)
            setNotice(null)
            openStream()
            openPreviewStream()
            return
          }
        }
        for (;;) {
          let page: SessionEvent[]
          try {
            page = await fetchEvents({ kind, id }, cursorRef.current, controller.signal)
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
            retryTimer = window.setTimeout(() => {
              retryTimer = null
              if (alive()) void attach()
            }, 2000)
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
        catchingUp = false
        publish(true)
        readyRef.current = true
        setReady(true)
        setNotice(null)
        openStream()
        openPreviewStream()
      } finally {
        attachActive = false
      }
    }

    void attach()

    return () => {
      lifetimeRef.current = null
      publishRef.current = () => {}
      controller.abort()
      clearTimers()
      streamRef.current?.close()
      streamRef.current = null
      previewStreamRef.current?.close()
      previewStreamRef.current = null
    }
  }, [kind, id, setIdentity, streamState])
}
