import { useEffect } from 'react'

import { useActivity } from '../../features/frame/activity'
import type { LocalApi, SessionEvent } from '../api'

const FINISHED = new Set(['prompt_finished', 'prompt_failed', 'prompt_cancelled'])

export function useBackgroundSessions({
  api,
  activeIds,
  selectedId,
  onEvent,
  onFinished,
}: {
  api: LocalApi | undefined
  activeIds: ReadonlySet<string>
  selectedId: string | null
  onEvent: () => void
  onFinished: () => void
}) {
  const setWorking = useActivity((state) => state.setWorking)
  const setUnread = useActivity((state) => state.setUnread)

  useEffect(() => {
    if (api === undefined || typeof api.subscribeSession !== 'function') return
    const subscribeSession = api.subscribeSession
    let dead = false
    const subscriptions: Array<() => void> = []
    const follow = (id: string) => (event: SessionEvent) => {
      onEvent()
      if (event.kind === 'prompt_submitted') setWorking(id, true)
      if (!FINISHED.has(event.kind)) return
      setWorking(id, false)
      setUnread(id, true)
      onFinished()
    }
    for (const id of activeIds) {
      if (id === selectedId) continue
      void api
        .history(id)
        .then((reply) => {
          if (dead || reply.status < 200 || reply.status >= 300 || reply.data === null) return
          const unsubscribe = subscribeSession(id, reply.data.head, follow(id), () => {})
          if (dead) unsubscribe()
          else subscriptions.push(unsubscribe)
        })
        .catch(() => {})
    }
    return () => {
      dead = true
      for (const unsubscribe of subscriptions.splice(0)) unsubscribe()
    }
  }, [api, activeIds, selectedId, onEvent, onFinished, setWorking, setUnread])
}
