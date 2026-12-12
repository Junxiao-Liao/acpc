import { useEffect, useState } from 'react'

import type { SessionEvent } from './api'

export function useLocalEvents(id: string): { events: SessionEvent[]; failed: boolean } {
  const [events, setEvents] = useState<SessionEvent[]>([])
  const [failed, setFailed] = useState(false)

  useEffect(() => {
    let dead = false
    let timer: ReturnType<typeof setTimeout> | undefined
    let unsubscribe: (() => void) | undefined
    let cursor = 0
    const collected: SessionEvent[] = []

    const pushEvents = (batch: SessionEvent[]): boolean => {
      let advanced = false
      for (const event of batch) {
        if (event.logical_session_id !== id || event.seq !== cursor + 1) continue
        collected.push(event)
        cursor = event.seq
        advanced = true
      }
      if (advanced) setEvents([...collected])
      return advanced
    }

    const catchUp = async (): Promise<boolean> => {
      const api = window.acpcLocal
      if (api === undefined) return false
      while (!dead) {
        const reply = await api.events(id, cursor)
        if (dead) return false
        if (reply.status >= 200 && reply.status < 300 && Array.isArray(reply.data)) {
          const page = reply.data
          const advanced = pushEvents(page)
          setFailed(false)
          if (page.length < 256 || !advanced) return true
        } else {
          setFailed(true)
          return false
        }
      }
      return false
    }

    const scheduleReconnect = (delayMs: number) => {
      if (dead) return
      if (timer !== undefined) clearTimeout(timer)
      timer = setTimeout(() => void start(), delayMs)
    }

    const start = async () => {
      if (dead) return
      const api = window.acpcLocal
      if (api === undefined) return
      try {
        const ok = await catchUp()
        if (dead) return
        if (!ok) {
          scheduleReconnect(1000)
          return
        }
        if (typeof api.subscribeSession === 'function') {
          if (unsubscribe !== undefined) {
            unsubscribe()
            unsubscribe = undefined
          }
          unsubscribe = api.subscribeSession(
            id,
            cursor,
            (event) => {
              if (dead) return
              if (event.logical_session_id !== id) return
              if (event.seq === cursor + 1) {
                pushEvents([event])
                setFailed(false)
              } else if (event.seq > cursor + 1) {
                void catchUp()
              }
            },
            () => {
              if (dead) return
              unsubscribe = undefined
              scheduleReconnect(1200)
            },
          )
        } else {
          scheduleReconnect(600)
        }
      } catch {
        if (!dead) {
          setFailed(true)
          scheduleReconnect(1000)
        }
      }
    }

    void start()
    return () => {
      dead = true
      if (timer !== undefined) clearTimeout(timer)
      if (unsubscribe !== undefined) unsubscribe()
    }
  }, [id])

  return { events, failed }
}
