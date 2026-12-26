import { useCallback, useEffect, useMemo, useRef, useSyncExternalStore } from 'react'
import {
  createTimeline,
  type TimelineSnapshot,
} from '../../features/conversation/timeline/timeline'
import type { SessionEvent } from '../api'
import { openLocalEventStream } from './localEventStream'

type LocalEventsState = Omit<TimelineSnapshot, 'floor'> & {
  ready: boolean
  failed: boolean
  storageProblem: string | null
  canLoadOlder: boolean
  loadingOlder: boolean
  loadOlder: () => void
  returnToLatest: () => void
}

type LocalStatus = {
  failed: boolean
  loadingOlder: boolean
  ready: boolean
  storageProblem: string | null
}

type StatusStore = {
  subscribe: (listener: () => void) => () => void
  snapshot: () => LocalStatus
  set: (next: Partial<LocalStatus>) => void
}

function createStatusStore(): StatusStore {
  let current: LocalStatus = {
    failed: false,
    loadingOlder: false,
    ready: false,
    storageProblem: null,
  }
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

  const setStatus = useCallback(
    (next: Partial<LocalStatus>) => {
      if (next.failed !== undefined) failedRef.current = next.failed
      if (next.loadingOlder !== undefined) loadingRef.current = next.loadingOlder
      if (next.ready !== undefined) readyRef.current = next.ready
      statusStore.set(next)
    },
    [statusStore],
  )

  useEffect(
    () =>
      openLocalEventStream({
        id,
        timeline,
        setStatus,
        failedRef,
        loadingRef,
        readyRef,
        queuedRef,
        frameRef,
      }),
    [id, setStatus, timeline],
  )

  const loadOlder = useCallback(() => {
    const api = window.acpcLocal
    const before = timeline.snapshot().floor
    if (api === undefined || before <= 1 || loadingRef.current) return
    loadingRef.current = true
    setStatus({
      failed: failedRef.current,
      loadingOlder: loadingRef.current,
      ready: readyRef.current,
    })
    void (async () => {
      try {
        const reply = await api.history(id, before)
        if (
          reply.status >= 200 &&
          reply.status < 300 &&
          reply.data !== null &&
          reply.data.before === before &&
          timeline.prepend(reply.data)
        ) {
          failedRef.current = false
        } else {
          failedRef.current = true
        }
      } catch {
        failedRef.current = true
      } finally {
        loadingRef.current = false
        setStatus({
          failed: failedRef.current,
          loadingOlder: loadingRef.current,
          ready: readyRef.current,
        })
      }
    })()
  }, [id, setStatus, timeline])

  const returnToLatest = useCallback(() => {
    timeline.showLatest()
  }, [timeline])

  return {
    ...snapshot,
    ready: status.ready,
    failed: status.failed,
    storageProblem: status.storageProblem,
    canLoadOlder: snapshot.floor > 1,
    loadingOlder: status.loadingOlder,
    loadOlder,
    returnToLatest,
  }
}
