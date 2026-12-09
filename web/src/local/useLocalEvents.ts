import { useEffect, useState } from 'react'

import type { SessionEvent } from './api'

export function useLocalEvents(id: string): { events: SessionEvent[]; failed: boolean } {
  const [events, setEvents] = useState<SessionEvent[]>([])
  const [failed, setFailed] = useState(false)

  useEffect(() => {
    let dead = false
    let timer: ReturnType<typeof setTimeout> | undefined
    let cursor = 0
    const collected: SessionEvent[] = []

    const poll = async () => {
      if (dead) return
      const api = window.acpcLocal
      if (api === undefined) return
      try {
        const reply = await api.events(id, cursor)
        if (dead) return
        if (reply.status >= 200 && reply.status < 300 && Array.isArray(reply.data)) {
          const page = reply.data
          let advanced = false
          for (const event of page) {
            if (event.logical_session_id !== id || event.seq !== cursor + 1) continue
            collected.push(event)
            cursor = event.seq
            advanced = true
          }
          if (advanced) setEvents([...collected])
          setFailed(false)
          if (page.length === 256 && advanced) {
            void poll()
            return
          }
        } else {
          setFailed(true)
        }
      } catch {
        if (!dead) setFailed(true)
      }
      if (!dead) timer = setTimeout(() => void poll(), 600)
    }

    void poll()
    return () => {
      dead = true
      if (timer !== undefined) clearTimeout(timer)
    }
  }, [id])

  return { events, failed }
}
