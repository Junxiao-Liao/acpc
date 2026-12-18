import { useCallback, useEffect, useMemo, useRef, useState } from 'react'

import {
  conversationPath,
  fetchCloudHistory,
  fetchEvents,
  fetchSecretControls,
  fetchWorkSnapshot,
  listCloudResearch,
  session,
  HostedError,
} from './api'
import type { PermissionDecision } from './permissions'
import { useHosted } from './store'
import { useConversationActions } from './useConversationActions'
import { urgentEvent, validBridgeSnapshot, validHistoryPage, validSessionEvent } from './conversationValidation'
import { createTimeline, projectionEvents } from '../features/conversation/timeline'
import type { TimelineRow } from '../features/conversation/timeline'
import type { AttemptPreview, BridgeSnapshot, Conversation, ModelSearchResult, ResearchDepth, ResearchEvidence, SessionControls, SessionEvent } from './types'

export type ConversationView = {
  events: SessionEvent[]
  liveEvents: SessionEvent[]
  workerEvents: readonly SessionEvent[]
  rows: readonly TimelineRow[]
  ready: boolean
  notice: string | null
  closed: boolean
  sending: boolean
  closing: boolean
  researchEvidence: ResearchEvidence[]
  preview: AttemptPreview | null
  earlierHistoryUnavailable: boolean
  canLoadOlder: boolean
  loadingOlder: boolean
  atLatest: boolean
  loadOlder: () => void
  returnToLatest: () => void
  send: (text: string) => Promise<boolean>
  closeChat: () => Promise<void>
  decidePermission: (decisionId: string, decision: PermissionDecision) => Promise<boolean>
  stopTurn: (turnId: string) => Promise<boolean>
  switchHarness: (harness: string) => Promise<boolean>
  runResearch: (topic: string, depth: ResearchDepth) => Promise<boolean>
  searchModels: (query: string) => Promise<ModelSearchResult>
  selectModel: (modelId: string) => Promise<boolean>
  selectMode: (modeId: string) => Promise<boolean>
  selectEffort: (thoughtLevel: string) => Promise<boolean>
  switchCloudTarget: (harness: string, model: string) => Promise<boolean>
  secretControls: SessionControls | null
}

export function useConversation(selection: Conversation, onClosed: (id: string) => void): ConversationView {
  const setIdentity = useHosted((state) => state.setIdentity)
  const [events, setEvents] = useState<SessionEvent[]>([])
  const [controlEvents, setControlEvents] = useState<readonly SessionEvent[]>([])
  const [workerEvents, setWorkerEvents] = useState<readonly SessionEvent[]>([])
  const [rows, setRows] = useState<readonly TimelineRow[]>([])
  const [ready, setReady] = useState(false)
  const [notice, setNotice] = useState<string | null>(null)
  const [closed, setClosed] = useState(false)
  const [sending, setSending] = useState(false)
  const [closing, setClosing] = useState(false)
  const [researchEvidence, setResearchEvidence] = useState<ResearchEvidence[]>([])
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
  const researchRequestRef = useRef<{ text: string; depth: ResearchDepth; id: string } | null>(null)
  const probeRef = useRef({ at: 0, active: false })
  const previewReconcileRef = useRef(new Set<string>())
  const lifetimeRef = useRef<AbortController | null>(null)
  const publishRef = useRef<(urgent?: boolean) => void>(() => {})
  const kind = selection.kind
  const id = selection.id
  const timeline = useMemo(() => createTimeline(id), [id])
  const syncTimeline = useCallback(() => {
    const snapshot = timeline.snapshot()
    eventsRef.current = snapshot.events
    cursorRef.current = timeline.cursor()
    floorRef.current = snapshot.floor
  }, [timeline])

  useEffect(() => {
    const controller = new AbortController()
    lifetimeRef.current = controller
    eventsRef.current = []
    cursorRef.current = 0
    floorRef.current = 1
    readyRef.current = false
    closedRef.current = false
    probeRef.current = { at: 0, active: false }
    previewReconcileRef.current.clear()
    setEvents([])
    setControlEvents([])
    setWorkerEvents([])
    setRows([])
    setReady(false)
    setNotice(null)
    setClosed(false)
    setResearchEvidence([])
    setPreview(null)
    promptRequestRef.current = null
    researchRequestRef.current = null
    setEarlierHistoryUnavailable(false)
    setCanLoadOlder(false)
    setLoadingOlder(false)
    let retryTimer: number | null = null
    let reattachTimer: number | null = null
    let frame: number | null = null
    let snapshotAttempted = false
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

    const canonicalHasTurn = (turnId: string | null | undefined): boolean =>
      turnId !== null && turnId !== undefined && eventsRef.current.some((event) => event.turn_id === turnId && (event.kind === 'prompt_finished' || event.kind === 'prompt_failed' || event.kind === 'prompt_cancelled'))

    const acceptPreview = (value: unknown) => {
      if (!alive() || typeof value !== 'object' || value === null) return
      const candidate = value as AttemptPreview
      if (typeof candidate.status !== 'string' || candidate.status === 'idle') return
      if (typeof candidate.head === 'number' && candidate.head < cursorRef.current && candidate.status !== 'saved') return
      if (canonicalHasTurn(candidate.turn_id)) {
        setPreview(null)
        return
      }
      if (candidate.status === 'saved' && typeof candidate.head === 'number' && candidate.head <= cursorRef.current) {
        setPreview(null)
        return
      }
      if (candidate.status === 'saved' && typeof candidate.head === 'number' && candidate.head > cursorRef.current) {
        const key = `${candidate.request_id ?? candidate.turn_id ?? 'saved'}:${candidate.head}`
        if (!previewReconcileRef.current.has(key)) {
          previewReconcileRef.current.add(key)
          void fetchEvents({ kind, id }, cursorRef.current, controller.signal)
            .then((batch) => {
              if (!controller.signal.aborted && Array.isArray(batch)) applyBatch(batch)
            })
            .catch(() => {})
            .finally(() => previewReconcileRef.current.delete(key))
        }
      }
      setPreview(candidate)
    }

    const applyBatch = (batch: SessionEvent[]): 'applied' | 'stale' | 'gap' => {
      if (batch.some((event) => !validSessionEvent(id, event))) return 'stale'
      if (batch.every((event) => event.seq <= cursorRef.current)) return 'stale'
      const before = cursorRef.current
      if (!timeline.apply(batch)) return 'gap'
      syncTimeline()
      const terminalTurns = new Set<string>()
      for (const event of batch) {
        if (typeof event.turn_id === 'string' && (event.kind === 'prompt_finished' || event.kind === 'prompt_failed' || event.kind === 'prompt_cancelled')) terminalTurns.add(event.turn_id)
      }
      if (terminalTurns.size > 0) {
        setPreview((current) => current !== null && typeof current.turn_id === 'string' && terminalTurns.has(current.turn_id as string) ? null : current)
      }
      if (!catchingUp && cursorRef.current !== before) publish(batch.some(urgentEvent))
      return 'applied'
    }

    const apply = (event: SessionEvent): 'applied' | 'stale' | 'gap' => applyBatch([event])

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
      setNotice(kind === 'work' ? 'Remote work disconnected.' : 'Secret chat closed.')
    }

    const failHistory = (message: string) => {
      if (!alive()) return
      readyRef.current = false
      setReady(false)
      setNotice(message)
    }

    const recoverSnapshot = async (): Promise<boolean> => {
      if (kind !== 'work' || snapshotAttempted) return false
      snapshotAttempted = true
      let snapshot: BridgeSnapshot
      try {
        snapshot = await fetchWorkSnapshot(id, controller.signal)
      } catch (error) {
        if (!alive()) return false
        if (closedRef.current) return false
        if (error instanceof HostedError && (error.status === 404 || error.status === 410)) {
          markClosed()
        } else {
          failHistory('Could not verify the remote work history.')
        }
        return false
      }
      if (!alive() || closedRef.current) return false
      if (!validBridgeSnapshot(snapshot, id) || snapshot.head < cursorRef.current) {
        failHistory('Could not verify the remote work history.')
        return false
      }
      const opened = timeline.open({
        version: snapshot.version,
        logical_session_id: snapshot.logical_session_id,
        head: snapshot.head,
        floor: snapshot.floor,
        before: null,
        state: snapshot.state,
        events: snapshot.events,
      })
      if (!opened) {
        failHistory('Could not verify the remote work history.')
        return false
      }
      syncTimeline()
      setEarlierHistoryUnavailable(snapshot.floor > 1)
      if (!catchingUp) publish(true)
      return true
    }

    const probe = () => {
      const now = Date.now()
      if (probeRef.current.active || now - probeRef.current.at < 1000) return
      probeRef.current = { at: now, active: true }
      const checks: Promise<unknown>[] = [
        session(controller.signal).catch((error: unknown) => {
          if (!alive()) return
          if (error instanceof HostedError && error.status === 401) setIdentity(null)
        }),
      ]
      if (kind === 'secret' || kind === 'work') {
        checks.push(
          fetchEvents({ kind, id }, cursorRef.current, controller.signal).catch((error: unknown) => {
            if (!alive()) return
            if (error instanceof HostedError && (error.status === 404 || error.status === 410)) markClosed()
          }),
        )
      }
      void Promise.allSettled(checks).finally(() => {
        if (alive()) probeRef.current.active = false
      })
    }

    const attach = async (): Promise<void> => {
      if (!alive() || attachActive) return
      attachActive = true
      snapshotAttempted = false
      catchingUp = true
      try {
        if (kind === 'cloud') {
          let opened = false
          try {
            const page = await fetchCloudHistory(id, undefined, controller.signal)
            if (!alive() || closedRef.current) return
            if (!validHistoryPage(page, id)) {
              failHistory('Could not verify the conversation history.')
              return
            }
            if (!timeline.open(page)) {
              failHistory('Could not verify the conversation history.')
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
              setNotice((current) => (current === null || current === 'Reconnecting' ? 'Reconnecting' : current))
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
            void listCloudResearch(id, controller.signal)
              .then((items) => {
                if (alive() && Array.isArray(items)) setResearchEvidence(items)
              })
              .catch(() => {})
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
              if (kind === 'secret' || kind === 'work') {
                markClosed()
              } else {
                setNotice('Conversation unavailable.')
              }
              return
            }
            setNotice((current) => (current === null || current === 'Reconnecting' ? 'Reconnecting' : current))
            retryTimer = window.setTimeout(() => {
              retryTimer = null
              if (alive()) void attach()
            }, 2000)
            return
          }
          if (!alive() || closedRef.current) return
          if (!Array.isArray(page)) {
            failHistory('Could not read the conversation.')
            return
          }
          const before = cursorRef.current
          const gap = applyBatch(page) === 'gap'
          if (gap) {
            if (await recoverSnapshot()) continue
            if (closedRef.current) return
            failHistory('Could not verify the conversation history.')
            return
          }
          if (page.length === 0) break
          if (before === cursorRef.current) {
            failHistory('Conversation history stopped advancing.')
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
        if (kind === 'cloud') {
          void listCloudResearch(id, controller.signal)
            .then((items) => {
              if (alive() && Array.isArray(items)) setResearchEvidence(items)
            })
            .catch(() => {})
        }
      } finally {
        attachActive = false
      }
    }

    const openPreviewStream = () => {
      if (!alive() || kind !== 'cloud') return
      previewStreamRef.current?.close()
      const stream = new EventSource(`${conversationPath({ kind, id })}/preview`)
      previewStreamRef.current = stream
      stream.addEventListener('preview', (frame) => {
        try {
          acceptPreview(JSON.parse((frame as MessageEvent).data as string))
        } catch {
          return
        }
      })
      stream.onerror = () => {
        if (!alive() || previewStreamRef.current !== stream) return
        if (stream.readyState === EventSource.CLOSED) {
          previewStreamRef.current = null
          window.setTimeout(() => {
            if (alive() && readyRef.current && previewStreamRef.current === null) openPreviewStream()
          }, 2000)
        }
      }
    }

    const openStream = () => {
      if (!alive()) return
      streamRef.current?.close()
      const stream = new EventSource(`${conversationPath({ kind, id })}/stream?after_seq=${cursorRef.current}`)
      streamRef.current = stream
      stream.addEventListener('session_event', (frame) => {
        if (!alive()) return
        let parsed: SessionEvent
        try {
          parsed = JSON.parse((frame as MessageEvent).data as string) as SessionEvent
        } catch {
          return
        }
        if (apply(parsed) === 'gap') {
          stream.close()
          if (streamRef.current === stream) streamRef.current = null
          readyRef.current = false
          setReady(false)
          void attach()
        }
      })
      stream.onopen = () => {
        if (!alive()) return
        setNotice((current) => (current === 'Reconnecting' ? null : current))
      }
      stream.onerror = () => {
        if (!alive() || streamRef.current !== stream) return
        setNotice((current) => (current === null || current === 'Reconnecting' ? 'Reconnecting' : current))
        probe()
        if (stream.readyState === EventSource.CLOSED) {
          if (streamRef.current === stream) streamRef.current = null
          if (reattachTimer !== null) window.clearTimeout(reattachTimer)
          reattachTimer = window.setTimeout(() => {
            reattachTimer = null
            if (alive()) void attach()
          }, 2000)
        }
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
  }, [kind, id, setIdentity, syncTimeline, timeline])

  const loadOlder = useCallback(() => {
    const signal = lifetimeRef.current?.signal
    const before = floorRef.current
    if (kind !== 'cloud' || before <= 1 || signal === undefined || signal.aborted) return
    setLoadingOlder(true)
    void (async () => {
      try {
        const page = await fetchCloudHistory(id, before, signal)
        if (signal.aborted) return
        if (!validHistoryPage(page, id) || page.before !== before || page.head !== before - 1) {
          setNotice('Could not verify older conversation history.')
          return
        }
        if (!timeline.prepend(page)) {
          setNotice('Could not verify older conversation history.')
          return
        }
        syncTimeline()
        setCanLoadOlder(page.floor > 1)
        publishRef.current(true)
      } catch (error) {
        if (signal.aborted) return
        if (error instanceof HostedError && error.status === 401) setIdentity(null)
        else setNotice('Could not load older history.')
      } finally {
        if (!signal.aborted) setLoadingOlder(false)
      }
    })()
  }, [id, kind, setIdentity, syncTimeline, timeline])

  const returnToLatest = useCallback(() => {
    timeline.showLatest()
    syncTimeline()
    setCanLoadOlder(timeline.snapshot().floor > 1)
    publishRef.current(true)
  }, [syncTimeline, timeline])

  const {
    send,
    closeChat,
    decidePermission,
    stopTurn,
    switchHarness,
    runResearch,
    searchModels,
    selectModel,
    selectEffort,
    selectMode,
    switchCloudTarget,
  } = useConversationActions({
    kind,
    id,
    closed,
    closing,
    previewStatus: preview?.status ?? null,
    lifetimeRef,
    readyRef,
    sendingRef,
    cursorRef,
    eventsRef,
    promptRequestRef,
    researchRequestRef,
    publishRef,
    timeline,
    setIdentity,
    setSending,
    setClosing,
    setNotice,
    setPreview,
    setResearchEvidence,
    onClosed,
  })

  useEffect(() => {
    if (kind !== 'secret') {
      setSecretControls(null)
      return
    }
    const controller = new AbortController()
    void fetchSecretControls(id, controller.signal).then(
      (controls) => {
        if (!controller.signal.aborted) setSecretControls(controls)
      },
      () => {},
    )
    return () => controller.abort()
  }, [kind, id])

  const liveEvents = useMemo(() => [...controlEvents, ...events], [controlEvents, events])

  return {
    events,
    liveEvents,
    workerEvents,
    rows,
    ready,
    notice,
    closed,
    sending,
    closing,
    researchEvidence,
    preview,
    earlierHistoryUnavailable,
    canLoadOlder,
    loadingOlder,
    atLatest,
    loadOlder,
    returnToLatest,
    send,
    closeChat,
    decidePermission,
    stopTurn,
    switchHarness,
    runResearch,
    searchModels,
    selectModel,
    selectEffort,
    selectMode,
    switchCloudTarget,
    secretControls,
  }
}
