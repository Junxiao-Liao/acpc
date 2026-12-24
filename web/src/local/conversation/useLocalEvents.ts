import { useCallback, useEffect, useMemo, useRef, useSyncExternalStore } from 'react'

import { createTimeline, liveControlEvents, projectionEvents } from '../../features/conversation/timeline'
import type { TimelineRow } from '../../features/conversation/timeline'
import type { SessionEvent } from '../api'

type LocalEventsState = {
  events: SessionEvent[]
  liveEvents: SessionEvent[]
  workerEvents: readonly SessionEvent[]
  rows: readonly TimelineRow[]
  ready: boolean
  failed: boolean
  canLoadOlder: boolean
  loadingOlder: boolean
  atLatest: boolean
  loadOlder: () => void
  returnToLatest: () => void
}

function urgent(event: SessionEvent): boolean {
  return event.kind === 'permission_requested' || event.kind === 'elicitation_requested'
}

type LocalStatus = {
  failed: boolean
  loadingOlder: boolean
  ready: boolean
}

type StatusStore = {
  subscribe: (listener: () => void) => () => void
  snapshot: () => LocalStatus
  set: (next: Partial<LocalStatus>) => void
}

function createStatusStore(): StatusStore {
  let current: LocalStatus = { failed: false, loadingOlder: false, ready: false }
  const listeners = new Set<() => void>()
  return {
    subscribe(listener) {
      listeners.add(listener)
      return () => {
        listeners.delete(listener)
      }
    },
    snapshot() {
      return current
    },
    set(next) {
      current = { ...current, ...next }
      for (const listener of listeners) listener()
    },
  }
}

export function useLocalEvents(id: string): LocalEventsState {
  const timeline = useMemo(() => createTimeline(id), [id])
  const snapshot = useSyncExternalStore(
    useCallback((listener) => timeline.subscribe(listener), [timeline]),
    () => timeline.snapshot(),
  )
  const failedRef = useRef(false)
  const loadingRef = useRef(false)
  const readyRef = useRef(false)
  const queuedRef = useRef<SessionEvent[]>([])
  const frameRef = useRef<number | null>(null)
  const statusStore = useMemo(() => createStatusStore(), [])
  const status = useSyncExternalStore(statusStore.subscribe, statusStore.snapshot)

  const setStatus = useCallback((next: Partial<LocalStatus>) => {
    if (next.failed !== undefined) failedRef.current = next.failed
    if (next.loadingOlder !== undefined) loadingRef.current = next.loadingOlder
    if (next.ready !== undefined) readyRef.current = next.ready
    statusStore.set(next)
  }, [statusStore])

  useEffect(() => {
    let dead = false
    let timer: ReturnType<typeof setTimeout> | undefined
    let unsubscribe: (() => void) | undefined
    failedRef.current = false
    loadingRef.current = false
    readyRef.current = false
    queuedRef.current = []
    setStatus({ failed: failedRef.current, loadingOlder: loadingRef.current, ready: readyRef.current })

    const flushQueued = () => {
      frameRef.current = null
      const batch = queuedRef.current
      queuedRef.current = []
      if (batch.length === 0) return
      if (!timeline.apply(batch)) {
        failedRef.current = true
        setStatus({ failed: failedRef.current, loadingOlder: loadingRef.current, ready: readyRef.current })
        closeStream()
        scheduleReconnect(1000)
      }
    }

    const queueLive = (event: SessionEvent) => {
      queuedRef.current.push(event)
      if (urgent(event)) {
        if (frameRef.current !== null) window.cancelAnimationFrame(frameRef.current)
        flushQueued()
      } else if (frameRef.current === null) {
        frameRef.current = window.requestAnimationFrame(flushQueued)
      }
    }

    const scheduleReconnect = (delayMs: number) => {
      if (dead) return
      if (timer !== undefined) clearTimeout(timer)
      timer = setTimeout(() => startStream(), delayMs)
    }

    const closeStream = () => {
      if (unsubscribe !== undefined) {
        unsubscribe()
        unsubscribe = undefined
      }
    }

    const startStream = () => {
      if (dead) return
      const api = window.acpcLocal
      if (api === undefined || typeof api.subscribeSession !== 'function') {
        failedRef.current = true
        setStatus({ failed: failedRef.current, loadingOlder: loadingRef.current, ready: readyRef.current })
        return
      }
      closeStream()
      unsubscribe = api.subscribeSession(
        id,
        timeline.cursor(),
        (event) => {
          if (dead || event.logical_session_id !== id || event.seq <= timeline.cursor()) return
          if (failedRef.current) {
            failedRef.current = false
            setStatus({ failed: false, ready: readyRef.current })
          }
          queueLive(event)
        },
        () => {
          if (dead) return
          closeStream()
          if (frameRef.current !== null) window.cancelAnimationFrame(frameRef.current)
          flushQueued()
          failedRef.current = true
          setStatus({ failed: true, ready: readyRef.current })
          scheduleReconnect(1200)
        },
      )
    }

    const open = async () => {
      const api = window.acpcLocal
      if (api === undefined) {
        failedRef.current = true
        setStatus({ failed: failedRef.current, loadingOlder: loadingRef.current, ready: readyRef.current })
        return
      }
      try {
        const reply = await api.history(id)
        if (dead) return
        if (reply.status < 200 || reply.status >= 300 || reply.data === null || !timeline.open(reply.data)) {
          failedRef.current = true
          setStatus({ failed: failedRef.current, loadingOlder: loadingRef.current, ready: readyRef.current })
          timer = setTimeout(() => void open(), 1000)
          return
        }
        failedRef.current = false
        readyRef.current = true
        setStatus({ failed: false, ready: true })
        startStream()
      } catch {
        if (!dead) {
          failedRef.current = true
          setStatus({ failed: failedRef.current, loadingOlder: loadingRef.current, ready: readyRef.current })
          timer = setTimeout(() => void open(), 1000)
        }
      }
    }

    void open()
    return () => {
      dead = true
      if (timer !== undefined) clearTimeout(timer)
      if (frameRef.current !== null) window.cancelAnimationFrame(frameRef.current)
      closeStream()
    }
  }, [id, setStatus, timeline])

  const loadOlder = useCallback(() => {
    const api = window.acpcLocal
    const before = timeline.snapshot().floor
    if (api === undefined || before <= 1 || loadingRef.current) return
    loadingRef.current = true
    setStatus({ failed: failedRef.current, loadingOlder: loadingRef.current, ready: readyRef.current })
    void (async () => {
      try {
        const reply = await api.history(id, before)
        if (reply.status >= 200 && reply.status < 300 && reply.data !== null && reply.data.before === before && timeline.prepend(reply.data)) {
          failedRef.current = false
        } else {
          failedRef.current = true
        }
      } catch {
        failedRef.current = true
      } finally {
        loadingRef.current = false
        setStatus({ failed: failedRef.current, loadingOlder: loadingRef.current, ready: readyRef.current })
      }
    })()
  }, [id, setStatus, timeline])

  const returnToLatest = useCallback(() => {
    timeline.showLatest()
  }, [timeline])

  const liveEvents = useMemo(() => liveControlEvents(snapshot), [snapshot])
  const workerEvents = useMemo(() => projectionEvents(snapshot), [snapshot])

  return {
    events: snapshot.events,
    liveEvents,
    workerEvents,
    rows: snapshot.rows,
    ready: status.ready,
    failed: status.failed,
    canLoadOlder: snapshot.floor > 1,
    loadingOlder: status.loadingOlder,
    atLatest: snapshot.atLatest,
    loadOlder,
    returnToLatest,
  }
}
