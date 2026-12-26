import { readEvents } from '../../../../features/conversation/timeline/historyPages'
import { conversationPath, fetchEvents } from '../../../catalog/api'
import type { Conversation } from '../../../types'
import { takeFirstMessage } from '../cloudMessages'
import type { ConversationState } from '../useConversationState'
import { createConversationAttach } from './conversationAttach'
import { createConversationAttemptFollower } from './conversationAttemptFollower'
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
    streamRef,
    previewStreamRef,
    lifetimeRef,
    publishRef,
    messageSentRef,
    setNotice,
  } = state
  resetConversationStreamState(state, controller)
  let retryTimer: number | null = null
  let reattachTimer: number | null = null
  const catchingUp = { current: true }
  let attachActive = false
  const alive = () => !controller.signal.aborted
  const { publish, clearFrame } = createConversationStreamPublisher({ alive, state })
  publishRef.current = publish
  const endpoint = conversationPath({ kind, id })
  const loadEvents = async () => {
    if (!readyRef.current) return
    const batch = await fetchEvents({ kind, id }, cursorRef.current, controller.signal).catch(
      () => null,
    )
    if (alive() && batch !== null) applyBatch(readEvents(id, cursorRef.current, batch))
  }
  const openPreviewStream = () =>
    openConversationPreviewStream({
      endpoint,
      enabled: kind === 'cloud',
      streamRef: previewStreamRef,
      readyRef,
      alive,
      acceptPreview: follower.accept,
    })
  const follower = createConversationAttemptFollower({
    id,
    signal: controller.signal,
    state,
    loadEvents,
    openPreviewStream,
    setIdentity,
  })
  const { applyBatch, apply } = createConversationStreamProjection({
    state,
    publish,
    catchingUp: () => catchingUp.current,
    eventsArrived: follower.eventsArrived,
  })
  messageSentRef.current = follower.sent
  const firstMessage = takeFirstMessage(id)
  if (firstMessage !== undefined) follower.sent(firstMessage)
  const clearTimers = () => {
    if (retryTimer !== null) window.clearTimeout(retryTimer)
    if (reattachTimer !== null) window.clearTimeout(reattachTimer)
    retryTimer = null
    reattachTimer = null
    follower.stop()
    clearFrame()
  }
  const { markClosed, probe } = createConversationStreamRecovery({
    kind,
    id,
    state,
    signal: controller.signal,
    alive,
    clearTimers,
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
  const openStream = () =>
    openConversationEventStream({
      id,
      endpoint,
      afterSeq: cursorRef.current,
      streamRef,
      alive,
      apply,
      setNotice,
      probe,
      reattach: () => void attach(),
      scheduleReattach,
    })
  const attachImpl = createConversationAttach({
    kind,
    id,
    alive,
    signal: controller.signal,
    state,
    catchingUp,
    setIdentity,
    markClosed,
    applyBatch,
    eventsArrived: follower.eventsArrived,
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
    messageSentRef.current = () => {}
    controller.abort()
    clearTimers()
    streamRef.current?.close()
    streamRef.current = null
    previewStreamRef.current?.close()
    previewStreamRef.current = null
  }
}
