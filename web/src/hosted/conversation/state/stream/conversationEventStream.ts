import { STRINGS } from '../../../../strings'
import type { SessionEvent } from '../../../types'
import type { Ref } from '../conversationActionTypes'

export type StreamApplyResult = 'applied' | 'stale' | 'gap'

type EventStreamOptions = {
  endpoint: string
  afterSeq: number
  streamRef: Ref<EventSource | null>
  alive: () => boolean
  apply: (event: SessionEvent) => StreamApplyResult
  setReady: (ready: boolean) => void
  readyRef: Ref<boolean>
  setNotice: (updater: string | null | ((current: string | null) => string | null)) => void
  probe: () => void
  reattach: () => void
  scheduleReattach: () => void
}

export function openConversationEventStream({
  endpoint,
  afterSeq,
  streamRef,
  alive,
  apply,
  setReady,
  readyRef,
  setNotice,
  probe,
  reattach,
  scheduleReattach,
}: EventStreamOptions) {
  if (!alive()) return
  streamRef.current?.close()
  const stream = new EventSource(`${endpoint}/stream?after_seq=${afterSeq}`)
  streamRef.current = stream
  stream.addEventListener('session_event', (frame) => {
    if (!alive()) return
    let parsed: SessionEvent
    try {
      parsed = JSON.parse((frame as MessageEvent).data as string) as SessionEvent
    } catch {
      return
    }
    if (apply({ ...parsed, receivedAt: Date.now() }) === 'gap') {
      stream.close()
      if (streamRef.current === stream) streamRef.current = null
      readyRef.current = false
      setReady(false)
      reattach()
    }
  })
  stream.onopen = () => {
    if (!alive()) return
    setNotice((current) => (current === STRINGS.chat.conversation.reconnecting ? null : current))
  }
  stream.onerror = () => {
    if (!alive() || streamRef.current !== stream) return
    setNotice((current) =>
      current === null || current === STRINGS.chat.conversation.reconnecting
        ? STRINGS.chat.conversation.reconnecting
        : current,
    )
    probe()
    if (stream.readyState === EventSource.CLOSED) {
      if (streamRef.current === stream) streamRef.current = null
      scheduleReattach()
    }
  }
}

type PreviewStreamOptions = {
  endpoint: string
  enabled: boolean
  streamRef: Ref<EventSource | null>
  readyRef: Ref<boolean>
  alive: () => boolean
  acceptPreview: (value: unknown) => void
}

export function openConversationPreviewStream({
  endpoint,
  enabled,
  streamRef,
  readyRef,
  alive,
  acceptPreview,
}: PreviewStreamOptions) {
  if (!alive() || !enabled) return
  streamRef.current?.close()
  const stream = new EventSource(`${endpoint}/preview`)
  streamRef.current = stream
  stream.addEventListener('preview', (frame) => {
    try {
      acceptPreview(JSON.parse((frame as MessageEvent).data as string))
    } catch {
      return
    }
  })
  stream.onerror = () => {
    if (!alive() || streamRef.current !== stream) return
    if (stream.readyState === EventSource.CLOSED) {
      streamRef.current = null
      window.setTimeout(() => {
        if (alive() && readyRef.current && streamRef.current === null) {
          openConversationPreviewStream({
            endpoint,
            enabled,
            streamRef,
            readyRef,
            alive,
            acceptPreview,
          })
        }
      }, 2000)
    }
  }
}
