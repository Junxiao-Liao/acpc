import { conversationPath } from '../../../catalog/api'
import type { Conversation } from '../../../types'
import type { ConversationState } from '../useConversationState'
import { createConversationAttach } from './conversationAttach'
import {
  openConversationEventStream,
  openConversationPreviewStream,
} from './conversationEventStream'
import { createConversationStreamProjection } from './conversationStreamProjection'
import { createConversationStreamPublisher } from './conversationStreamPublisher'
import { createConversationStreamRecovery } from './conversationStreamRecovery'
import { resetConversationStreamState } from './conversationStreamReset'

type ConversationStreamRuntimeOptions = {
  kind: Conversation['kind']
  id: string
  state: ConversationState['streamState']
  setIdentity: (identity: null) => void
  controller: AbortController
}

export function startConversationStreamRuntime({
  kind,
  id,
  state,
  setIdentity,
  controller,
}: ConversationStreamRuntimeOptions): () => void {
  const {
    cursorRef,
    readyRef,
    closedRef,
    streamRef,
    previewStreamRef,
    lifetimeRef,
    publishRef,
    timeline,
    syncTimeline,
    setReady,
    setNotice,
    setEarlierHistoryUnavailable,
    setCanLoadOlder,
  } = state
  resetConversationStreamState(state, controller)
  let retryTimer: number | null = null
  let reattachTimer: number | null = null
  const snapshotAttempted = { current: false }
  const catchingUp = { current: true }
  let attachActive = false
  const alive = () => !controller.signal.aborted
  const { publish, clearFrame } = createConversationStreamPublisher({ alive, state })
  publishRef.current = publish
  const { acceptPreview, applyBatch, apply } = createConversationStreamProjection({
    kind,
    id,
    signal: controller.signal,
    alive,
    state,
    publish,
    catchingUp: () => catchingUp.current,
  })
  const clearTimers = () => {
    if (retryTimer !== null) window.clearTimeout(retryTimer)
    if (reattachTimer !== null) window.clearTimeout(reattachTimer)
    retryTimer = null
    reattachTimer = null
    clearFrame()
  }
  const { markClosed, failHistory, recoverSnapshot, probe } = createConversationStreamRecovery({
    kind,
    id,
    state,
    signal: controller.signal,
    alive,
    clearTimers,
    publish,
    snapshotAttempted,
    catchingUp,
    setIdentity,
  })
  let attach: () => Promise<void> = async () => {}
  const scheduleRetry = () => {
    retryTimer = window.setTimeout(() => {
      retryTimer = null
      if (alive()) void attach()
    }, 2000)
  }
  const scheduleReattach = () => {
    if (reattachTimer !== null) window.clearTimeout(reattachTimer)
    reattachTimer = window.setTimeout(() => {
      reattachTimer = null
      if (alive()) void attach()
    }, 2000)
  }
  const endpoint = conversationPath({ kind, id })
  const openStream = () =>
    openConversationEventStream({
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
  const openPreviewStream = () =>
    openConversationPreviewStream({
      endpoint,
      enabled: kind === 'cloud',
      streamRef: previewStreamRef,
      readyRef,
      alive,
      acceptPreview,
    })
  const attachImpl = createConversationAttach({
    kind,
    id,
    alive,
    signal: controller.signal,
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
  })
  attach = async () => {
    if (!alive() || attachActive) return
    attachActive = true
    try {
      await attachImpl()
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
}
