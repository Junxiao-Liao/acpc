import { useEffect, useRef } from 'react'

import { useActivity } from '../../features/frame/activity'
import type { LocalApi, SessionEvent } from '../api'
import { requireData, requireSuccess } from '../api'

const FOLLOW_AGAIN_MS = 1000
const FINISHED = new Set(['prompt_finished', 'prompt_failed', 'prompt_cancelled'])
const TURN = new Set(['prompt_submitted', ...FINISHED])
const DECISIONS = new Set([
  'permission_requested',
  'permission_resolved',
  'permission_withdrawn',
  'elicitation_requested',
  'elicitation_resolved',
])

function followSession({
  api,
  id,
  subscribe,
  onOpened,
  onEvent,
}: {
  api: LocalApi
  id: string
  subscribe: NonNullable<LocalApi['subscribeSession']>
  onOpened: (events: readonly SessionEvent[]) => void
  onEvent: (event: SessionEvent) => void
}): () => void {
  let stopped = false
  let seen: number | null = null
  let timer: ReturnType<typeof setTimeout> | undefined
  let unsubscribe = () => {}
  const followAgain = () => {
    if (!stopped) timer = setTimeout(() => void follow(), FOLLOW_AGAIN_MS)
  }
  const follow = async () => {
    try {
      if (seen === null) {
        const { head, events } = requireData(requireSuccess(await api.history(id)))
        if (stopped) return
        seen = head
        onOpened(events)
      }
    } catch {
      return followAgain()
    }
    const receive = (event: SessionEvent) => {
      if (stopped || event.seq <= (seen ?? 0)) return
      seen = event.seq
      onEvent(event)
    }
    unsubscribe = subscribe(id, seen, receive, () => {
      unsubscribe()
      followAgain()
    })
  }
  void follow()
  return () => {
    stopped = true
    clearTimeout(timer)
    unsubscribe()
  }
}

export function useBackgroundSessions({
  api,
  activeIds,
  selectedId,
  onDecision,
  onFinished,
}: {
  api: LocalApi | undefined
  activeIds: ReadonlySet<string>
  selectedId: string | null
  onDecision: () => void
  onFinished: () => void
}) {
  const setWorking = useActivity((state) => state.setWorking)
  const setUnread = useActivity((state) => state.setUnread)
  const followed = useRef(new Map<string, () => void>())

  useEffect(() => {
    const subscribe = api?.subscribeSession
    if (api === undefined || typeof subscribe !== 'function') return
    const inBackground = new Set([...activeIds].filter((id) => id !== selectedId))
    const showTurn = (id: string, events: readonly SessionEvent[]) => {
      const kind = events.map((event) => event.kind).findLast((known) => TURN.has(known))
      if (kind !== undefined) setWorking(id, !FINISHED.has(kind))
    }
    const follow = (id: string) =>
      followSession({
        api,
        id,
        subscribe,
        onOpened: (events) => showTurn(id, events),
        onEvent: (event) => {
          const { kind } = event
          showTurn(id, [event])
          if (DECISIONS.has(kind)) onDecision()
          if (!FINISHED.has(kind)) return
          setUnread(id, true)
          onDecision()
          onFinished()
        },
      })
    for (const [id, stop] of followed.current) {
      if (inBackground.has(id)) continue
      stop()
      followed.current.delete(id)
    }
    for (const id of inBackground)
      if (!followed.current.has(id)) followed.current.set(id, follow(id))
  }, [api, activeIds, selectedId, onDecision, onFinished, setWorking, setUnread])

  useEffect(() => {
    const all = followed.current
    return () => {
      for (const stop of all.values()) stop()
      all.clear()
    }
  }, [])
}
