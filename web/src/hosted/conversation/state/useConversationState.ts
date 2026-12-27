import { useCallback, useMemo, useRef, useState } from 'react'
import type { ResearchRequest } from '../../../features/conversation/research/researchTypes'
import { createTimeline } from '../../../features/conversation/timeline/timeline'
import type { AttemptPreview, SessionControls, SessionEvent } from '../../types'
import type { SentMessage } from './cloudMessages'

export type PendingPrompt = { text: string; research?: ResearchRequest; id: string }

export function useConversationState(id: string) {
  const timeline = useMemo(() => createTimeline(id), [id])
  const [snapshot, setSnapshot] = useState(() => timeline.snapshot())
  const [ready, setReady] = useState(false)
  const [notice, setNotice] = useState<string | null>(null)
  const [closed, setClosed] = useState(false)
  const [sending, setSending] = useState(false)
  const [preview, setPreview] = useState<AttemptPreview | null>(null)
  const [secretControls, setSecretControls] = useState<SessionControls | null>(null)
  const [earlierHistoryUnavailable, setEarlierHistoryUnavailable] = useState(false)
  const [canLoadOlder, setCanLoadOlder] = useState(false)
  const [loadingOlder, setLoadingOlder] = useState(false)
  const eventsRef = useRef<readonly SessionEvent[]>([])
  const cursorRef = useRef(0)
  const floorRef = useRef(1)
  const readyRef = useRef(false)
  const closedRef = useRef(false)
  const sendingRef = useRef(false)
  const streamRef = useRef<EventSource | null>(null)
  const previewStreamRef = useRef<EventSource | null>(null)
  const promptRequestRef = useRef<PendingPrompt | null>(null)
  const probeRef = useRef({ at: 0, active: false })
  const lifetimeRef = useRef<AbortController | null>(null)
  const publishRef = useRef<(urgent?: boolean) => void>(() => {})
  const messageSentRef = useRef<(message: SentMessage) => void>(() => {})
  const syncTimeline = useCallback(() => {
    const current = timeline.snapshot()
    eventsRef.current = current.liveEvents
    cursorRef.current = timeline.cursor()
    floorRef.current = current.floor
  }, [timeline])
  const streamState = useMemo(
    () => ({
      eventsRef,
      cursorRef,
      floorRef,
      readyRef,
      closedRef,
      sendingRef,
      streamRef,
      previewStreamRef,
      promptRequestRef,
      probeRef,
      lifetimeRef,
      publishRef,
      messageSentRef,
      timeline,
      syncTimeline,
      setSnapshot,
      setReady,
      setNotice,
      setClosed,
      setSending,
      setPreview,
      setSecretControls,
      setEarlierHistoryUnavailable,
      setCanLoadOlder,
      setLoadingOlder,
    }),
    [timeline, syncTimeline],
  )

  return {
    snapshot,
    ready,
    notice,
    closed,
    sending,
    preview,
    secretControls,
    earlierHistoryUnavailable,
    canLoadOlder,
    loadingOlder,
    eventsRef,
    cursorRef,
    floorRef,
    readyRef,
    closedRef,
    sendingRef,
    streamRef,
    previewStreamRef,
    promptRequestRef,
    probeRef,
    lifetimeRef,
    publishRef,
    messageSentRef,
    timeline,
    syncTimeline,
    setSnapshot,
    setReady,
    setNotice,
    setClosed,
    setSending,
    setPreview,
    setSecretControls,
    setEarlierHistoryUnavailable,
    setCanLoadOlder,
    setLoadingOlder,
    streamState,
  }
}

export type ConversationState = ReturnType<typeof useConversationState>
