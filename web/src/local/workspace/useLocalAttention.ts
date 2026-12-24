import { useCallback, useEffect, useState } from 'react'
import { STRINGS } from '../../strings'
import type { Summary } from '../api'

export type LocalAttentionItem = { type: string; kind?: string; id?: string; decision_id?: string }

type LocalAttentionOptions = {
  api: typeof window.acpcLocal
  sessions: Summary[] | null
  activeIds: ReadonlySet<string>
  selectedId: string | null
  selectSession: (id: string) => void
  closeNavigation: () => void
  setNotice: (value: string) => void
}

export function useLocalAttention({
  api,
  sessions,
  activeIds,
  selectedId,
  selectSession,
  closeNavigation,
  setNotice,
}: LocalAttentionOptions) {
  const [attentionCount, setAttentionCount] = useState(0)
  const [attentionItems, setAttentionItems] = useState<LocalAttentionItem[]>([])
  const [attentionChooserOpen, setAttentionChooserOpen] = useState(false)
  const [attentionFocus, setAttentionFocus] = useState<{
    sessionId: string
    decisionId: string
  } | null>(null)

  const refreshAttention = useCallback(async (): Promise<LocalAttentionItem[]> => {
    const attention = api?.attention
    if (attention === undefined) return []
    try {
      const reply = await attention()
      if (reply.status === 200 && Array.isArray(reply.data)) {
        setAttentionCount(reply.data.length)
        setAttentionItems(reply.data)
        return reply.data
      }
    } catch {}
    return []
  }, [api])

  const openAttention = useCallback(
    async (decisionId?: string) => {
      const items = await refreshAttention()
      const reachable = items.filter(
        (entry) =>
          typeof entry.id === 'string' && sessions?.some((session) => session.id === entry.id),
      )
      const item =
        decisionId === undefined
          ? reachable[0]
          : reachable.find((entry) => entry.decision_id === decisionId)
      if (item?.id !== undefined && typeof item.decision_id === 'string') {
        setAttentionFocus({ sessionId: item.id, decisionId: item.decision_id })
        selectSession(item.id)
        setAttentionChooserOpen(false)
        closeNavigation()
      } else setNotice(STRINGS.works.localWorkspace.requestNoLongerPending)
    },
    [closeNavigation, refreshAttention, selectSession, sessions, setNotice],
  )

  const openAttentionList = useCallback(async () => {
    const items = await refreshAttention()
    const reachable = items.filter(
      (entry) =>
        typeof entry.id === 'string' && sessions?.some((session) => session.id === entry.id),
    )
    if (reachable.length === 0) setNotice(STRINGS.works.localWorkspace.noPendingRequests)
    else if (reachable.length === 1) void openAttention(reachable[0].decision_id)
    else setAttentionChooserOpen(true)
  }, [refreshAttention, sessions, openAttention, setNotice])

  useEffect(() => {
    void refreshAttention()
  }, [refreshAttention])

  useEffect(() => {
    const update = () => void refreshAttention()
    const visible = () => {
      if (document.visibilityState === 'visible') update()
    }
    window.addEventListener('acpc-local-decisions', update)
    document.addEventListener('visibilitychange', visible)
    return () => {
      window.removeEventListener('acpc-local-decisions', update)
      document.removeEventListener('visibilitychange', visible)
    }
  }, [refreshAttention])

  useEffect(() => {
    if (api === undefined || typeof api.subscribeSession !== 'function') return
    const subscribeSession = api.subscribeSession
    let dead = false
    const subscriptions: Array<() => void> = []
    for (const id of activeIds) {
      if (id === selectedId) continue
      void api
        .history(id)
        .then((reply) => {
          if (dead || reply.status < 200 || reply.status >= 300 || reply.data === null) return
          const unsubscribe = subscribeSession(
            id,
            reply.data.head,
            () => void refreshAttention(),
            () => {},
          )
          if (dead) unsubscribe()
          else subscriptions.push(unsubscribe)
        })
        .catch(() => {})
    }
    return () => {
      dead = true
      for (const unsubscribe of subscriptions.splice(0)) unsubscribe()
    }
  }, [api, activeIds, refreshAttention, selectedId])

  return {
    attentionCount,
    attentionItems,
    attentionChooserOpen,
    setAttentionChooserOpen,
    attentionFocus,
    clearAttentionFocus: () => setAttentionFocus(null),
    openAttention,
    openAttentionList,
    refreshAttention,
  }
}
