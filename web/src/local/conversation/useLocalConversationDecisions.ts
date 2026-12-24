import { useEffect, useMemo, useRef, useState } from 'react'

import { pendingForms } from '../../hosted/projection/formProjection'
import { pendingPermissions } from '../../hosted/auth/permissions'
import type { SessionEvent } from '../api'
import { STRINGS } from '../../strings'

export function useLocalConversationDecisions(active: boolean, id: string, liveEvents: SessionEvent[]) {
  const notifiedIds = useRef<Set<string>>(new Set())
  const projectedApprovals = useMemo(() => active ? pendingPermissions(liveEvents) : [], [active, liveEvents])
  const projectedForms = useMemo(() => active ? pendingForms(liveEvents) : [], [active, liveEvents])
  const [liveDecisionIds, setLiveDecisionIds] = useState<ReadonlySet<string> | null>(null)

  const decisionKey = [...projectedApprovals.map((card) => `p:${card.id}`), ...projectedForms.map((form) => `f:${form.id}`)]
    .sort()
    .join('|')

  useEffect(() => {
    window.dispatchEvent(new Event('acpc-local-decisions'))
  }, [decisionKey])

  useEffect(() => {
    let cancelled = false
    if (!active || decisionKey === '') {
      setLiveDecisionIds(decisionKey === '' ? new Set() : null)
      return
    }
    const api = window.acpcLocal
    if (api === undefined) {
      setLiveDecisionIds(null)
      return
    }
    void (async () => {
      try {
        const reply = await api.decisions(id)
        if (cancelled) return
        if (reply.status !== 200 || reply.data === null) {
          setLiveDecisionIds(null)
          return
        }
        const ids = new Set<string>()
        for (const entry of reply.data) {
          const direct = entry.card?.decision_id
          const nested = entry.card?.card?.decision_id
          if (typeof direct === 'string') ids.add(direct)
          if (typeof nested === 'string') ids.add(nested)
        }
        setLiveDecisionIds(ids)
      } catch {
        if (!cancelled) setLiveDecisionIds(null)
      }
    })()
    return () => {
      cancelled = true
    }
  }, [active, decisionKey, id])

  const approvals = liveDecisionIds === null
    ? []
    : projectedApprovals.filter((card) => liveDecisionIds.has(card.id))
  const forms = liveDecisionIds === null
    ? []
    : projectedForms.filter((form) => liveDecisionIds.has(form.id))

  useEffect(() => {
    const api = window.acpcLocal
    if (api === undefined || !active) return
    for (const card of approvals) {
      if (!notifiedIds.current.has(card.id)) {
        notifiedIds.current.add(card.id)
        if (!document.hasFocus()) void api.notify(STRINGS.works.localConversation.approvalNotificationTitle, STRINGS.works.localConversation.notificationBody)
      }
    }
    for (const form of forms) {
      if (!notifiedIds.current.has(form.id)) {
        notifiedIds.current.add(form.id)
        if (!document.hasFocus()) void api.notify(STRINGS.works.localConversation.formNotificationTitle, STRINGS.works.localConversation.notificationBody)
      }
    }
  }, [active, approvals, forms])

  return { approvals, forms }
}
