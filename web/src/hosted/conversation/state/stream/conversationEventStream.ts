import type { Dispatch, SetStateAction } from 'react'
import {
  unreadableEvent,
  validEvent,
} from '../../../../features/conversation/timeline/historyPages'
import type { SessionEvent } from '../../../types'
import type { Ref } from '../conversationActionTypes'
import { hideReconnecting, showReconnecting } from './conversationAttach'

type StreamApplyResult = 'applied' | 'stale' | 'gap'

type EventStreamOptions = {
  id: string
  endpoint: string
  afterSeq: number
  streamRef: Ref<EventSource | null>
  alive: () => boolean
  apply: (event: SessionEvent) => StreamApplyResult
  setNotice: Dispatch<SetStateAction<string | null>>
  probe: () => void
  reattach: () => void
  scheduleReattach: () => void
}

function eventIn(id: string, { data, lastEventId }: MessageEvent<string>): SessionEvent {
  try {
    const event: unknown = JSON.parse(data)
    if (validEvent(id, event)) return { ...event, receivedAt: Date.now() }
  } catch {}
  return unreadableEvent(id, Number(lastEventId))
}

export function openConversationEventStream({
  id,
  endpoint,
  afterSeq,
  streamRef,
  alive,
  apply,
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
    if (apply(eventIn(id, frame as MessageEvent<string>)) !== 'gap') return
    stream.close()
    if (streamRef.current === stream) streamRef.current = null
    reattach()
  })
  stream.onopen = () => {
    if (alive()) hideReconnecting(setNotice)
  }
  stream.onerror = () => {
    if (!alive() || streamRef.current !== stream) return
    showReconnecting(setNotice)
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
