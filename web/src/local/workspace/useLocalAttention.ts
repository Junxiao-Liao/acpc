import { useCallback, useEffect, useRef, useState } from 'react'

import type { ShowMessage } from '../../interface/overlays/Toast'
import { STRINGS } from '../../strings'
import type { LocalApi, Summary } from '../api'

export type LocalAttentionItem = { type: string; kind?: string; id?: string; decision_id?: string }

const TEXT = STRINGS.works.localConversation

function notifyOfNew(
  api: LocalApi,
  items: readonly LocalAttentionItem[],
  known: Set<string>,
): void {
  for (const { type, decision_id: decision } of items) {
    if (decision === undefined || known.has(decision)) continue
    known.add(decision)
    const title = type === 'form' ? TEXT.formNotificationTitle : TEXT.approvalNotificationTitle
    if (!document.hasFocus()) void api.notify(title, TEXT.notificationBody)
  }
}

export function useLocalAttention({
  api,
  sessions,
  openSession,
  report,
}: {
  api: LocalApi | undefined
  sessions: Summary[] | null
  openSession: (id: string) => void
  report: ShowMessage
}) {
  const [items, setItems] = useState<LocalAttentionItem[]>([])
  const [focus, setFocus] = useState<{ sessionId: string; decisionId: string } | null>(null)

  const notified = useRef(new Set<string>())

  const refreshAttention = useCallback(async (): Promise<LocalAttentionItem[]> => {
    const attention = api?.attention
    if (api === undefined || attention === undefined) return []
    try {
      const reply = await attention()
      if (reply.status === 200 && Array.isArray(reply.data)) {
        setItems(reply.data)
        notifyOfNew(api, reply.data, notified.current)
        return reply.data
      }
    } catch {}
    return []
  }, [api])

  const openAttention = useCallback(
    async (sessionId: string) => {
      const waiting = await refreshAttention()
      const known = sessions?.some(({ id }) => id === sessionId) === true
      const item = waiting.find(({ id }) => id === sessionId)
      if (known && typeof item?.decision_id === 'string')
        setFocus({ sessionId, decisionId: item.decision_id })
      else report(STRINGS.works.localWorkspace.requestNoLongerPending)
      openSession(sessionId)
    },
    [refreshAttention, openSession, sessions, report],
  )

  useEffect(() => {
    const update = () => void refreshAttention()
    const visible = () => {
      if (document.visibilityState === 'visible') update()
    }
    update()
    window.addEventListener('acpc-local-decisions', update)
    document.addEventListener('visibilitychange', visible)
    return () => {
      window.removeEventListener('acpc-local-decisions', update)
      document.removeEventListener('visibilitychange', visible)
    }
  }, [refreshAttention])

  return {
    items,
    focus,
    clearFocus: useCallback(() => setFocus(null), []),
    openAttention,
    refreshAttention,
  }
}
