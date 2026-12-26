import type { RefObject } from 'react'

import { urgentEvent } from '../../features/conversation/timeline/historyPages'
import type { Timeline } from '../../features/conversation/timeline/timeline'
import type { SessionEvent } from '../api'

type LocalEventStreamRefs = {
  failedRef: RefObject<boolean>
  loadingRef: RefObject<boolean>
  readyRef: RefObject<boolean>
  queuedRef: RefObject<SessionEvent[]>
  frameRef: RefObject<number | null>
}

type LocalEventStreamOptions = LocalEventStreamRefs & {
  id: string
  timeline: Timeline
  setStatus: (next: {
    failed?: boolean
    loadingOlder?: boolean
    ready?: boolean
    storageProblem?: string | null
  }) => void
}

const problemOf = (event: SessionEvent) => (typeof event.error === 'string' ? event.error : null)

export function openLocalEventStream({
  id,
  timeline,
  setStatus,
  failedRef,
  loadingRef,
  readyRef,
  queuedRef,
  frameRef,
}: LocalEventStreamOptions): () => void {
  let dead = false
  let timer: ReturnType<typeof setTimeout> | undefined
  let unsubscribe: (() => void) | undefined
  failedRef.current = false
  loadingRef.current = false
  readyRef.current = false
  queuedRef.current = []
  setStatus({
    failed: failedRef.current,
    loadingOlder: loadingRef.current,
    ready: readyRef.current,
  })

  const flushQueued = () => {
    frameRef.current = null
    const batch = queuedRef.current
    queuedRef.current = []
    if (batch.length === 0) return
    if (!timeline.apply(batch)) {
      failedRef.current = true
      setStatus({
        failed: failedRef.current,
        loadingOlder: loadingRef.current,
        ready: readyRef.current,
      })
      closeStream()
      scheduleReconnect(1000)
    }
  }

  const queueLive = (event: SessionEvent) => {
    queuedRef.current.push({ ...event, receivedAt: Date.now() })
    if (urgentEvent(event)) {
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
      setStatus({
        failed: failedRef.current,
        loadingOlder: loadingRef.current,
        ready: readyRef.current,
      })
      return
    }
    closeStream()
    unsubscribe = api.subscribeSession(
      id,
      timeline.cursor(),
      (event) => {
        if (dead || event.logical_session_id !== id) return
        if (event.kind === 'storage_problem') return setStatus({ storageProblem: problemOf(event) })
        if (event.seq <= timeline.cursor()) return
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
        setStatus({ failed: true, ready: readyRef.current, storageProblem: null })
        scheduleReconnect(1200)
      },
    )
  }

  const open = async () => {
    const api = window.acpcLocal
    if (api === undefined) {
      failedRef.current = true
      setStatus({
        failed: failedRef.current,
        loadingOlder: loadingRef.current,
        ready: readyRef.current,
      })
      return
    }
    try {
      const reply = await api.history(id)
      if (dead) return
      if (
        reply.status < 200 ||
        reply.status >= 300 ||
        reply.data === null ||
        !timeline.open(reply.data)
      ) {
        failedRef.current = true
        setStatus({
          failed: failedRef.current,
          loadingOlder: loadingRef.current,
          ready: readyRef.current,
        })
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
        setStatus({
          failed: failedRef.current,
          loadingOlder: loadingRef.current,
          ready: readyRef.current,
        })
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
}
