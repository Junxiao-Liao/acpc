import { useCallback, useMemo, useRef, useState } from 'react'
import type { TimelineRow } from '../../../features/conversation/timeline'
import { createTimeline } from '../../../features/conversation/timeline'
import type { AttemptPreview, SessionControls, SessionEvent } from '../../types'

export function useConversationState(id: string) {
  const [events, setEvents] = useState<SessionEvent[]>([])
  const [controlEvents, setControlEvents] = useState<readonly SessionEvent[]>([])
  const [workerEvents, setWorkerEvents] = useState<readonly SessionEvent[]>([])
  const [rows, setRows] = useState<readonly TimelineRow[]>([])
  const [ready, setReady] = useState(false)
  const [notice, setNotice] = useState<string | null>(null)
  const [closed, setClosed] = useState(false)
  const [sending, setSending] = useState(false)
  const [closing, setClosing] = useState(false)
  const [preview, setPreview] = useState<AttemptPreview | null>(null)
  const [secretControls, setSecretControls] = useState<SessionControls | null>(null)
  const [earlierHistoryUnavailable, setEarlierHistoryUnavailable] = useState(false)
  const [canLoadOlder, setCanLoadOlder] = useState(false)
  const [loadingOlder, setLoadingOlder] = useState(false)
  const [atLatest, setAtLatest] = useState(true)
  const eventsRef = useRef<SessionEvent[]>([])
  const cursorRef = useRef(0)
  const floorRef = useRef(1)
  const readyRef = useRef(false)
  const closedRef = useRef(false)
  const sendingRef = useRef(false)
  const streamRef = useRef<EventSource | null>(null)
  const previewStreamRef = useRef<EventSource | null>(null)
  const promptRequestRef = useRef<{ text: string; id: string } | null>(null)
  const probeRef = useRef({ at: 0, active: false })
  const previewReconcileRef = useRef(new Set<string>())
  const lifetimeRef = useRef<AbortController | null>(null)
  const publishRef = useRef<(urgent?: boolean) => void>(() => {})
  const timeline = useMemo(() => createTimeline(id), [id])
  const syncTimeline = useCallback(() => {
    const snapshot = timeline.snapshot()
    eventsRef.current = snapshot.events
    cursorRef.current = timeline.cursor()
    floorRef.current = snapshot.floor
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
      setSending,
      setClosing,
      setPreview,
      setSecretControls,
      setEarlierHistoryUnavailable,
      setCanLoadOlder,
      setLoadingOlder,
      setAtLatest,
    }),
    [timeline, syncTimeline],
  )

  return {
    events,
    controlEvents,
    workerEvents,
    rows,
    ready,
    notice,
    closed,
    sending,
    closing,
    preview,
    secretControls,
    earlierHistoryUnavailable,
    canLoadOlder,
    loadingOlder,
    atLatest,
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
    setSending,
    setClosing,
    setPreview,
    setSecretControls,
    setEarlierHistoryUnavailable,
    setCanLoadOlder,
    setLoadingOlder,
    setAtLatest,
    streamState,
  }
}

export type ConversationState = ReturnType<typeof useConversationState>
