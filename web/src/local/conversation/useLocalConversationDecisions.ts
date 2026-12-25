import { useEffect, useMemo, useRef, useState } from 'react'
import { pendingPermissions } from '../../features/decisions/permissions'
import { pendingForms } from '../../features/decisions/questionFields'
import { STRINGS } from '../../strings'
import type { SessionEvent } from '../api'

function extractDecisionIds(
  entries: ReadonlyArray<{ card?: { decision_id?: unknown; card?: { decision_id?: unknown } } }>,
): Set<string> {
  const ids = new Set<string>()
  for (const entry of entries) {
    const direct = entry.card?.decision_id
    const nested = entry.card?.card?.decision_id
    if (typeof direct === 'string') ids.add(direct)
    if (typeof nested === 'string') ids.add(nested)
  }
  return ids
}

function notifyPendingItems(
  api: NonNullable<typeof window.acpcLocal>,
  notifiedIds: Set<string>,
  items: ReadonlyArray<{ id: string }>,
  title: string,
) {
  for (const item of items) {
    if (notifiedIds.has(item.id)) continue
    notifiedIds.add(item.id)
    if (!document.hasFocus())
      void api.notify(title, STRINGS.works.localConversation.notificationBody)
  }
}

export function useLocalConversationDecisions(
  active: boolean,
  id: string,
  liveEvents: readonly SessionEvent[],
) {
  const notifiedIds = useRef<Set<string>>(new Set())
  const projectedApprovals = useMemo(
    () => (active ? pendingPermissions(liveEvents) : []),
    [active, liveEvents],
  )
  const projectedForms = useMemo(
    () => (active ? pendingForms(liveEvents) : []),
    [active, liveEvents],
  )
  const [liveDecisionIds, setLiveDecisionIds] = useState<ReadonlySet<string> | null>(null)

  const decisionKey = [
    ...projectedApprovals.map((card) => `p:${card.id}`),
    ...projectedForms.map((form) => `f:${form.id}`),
  ]
    .sort()
    .join('|')

  useEffect(() => {
    window.dispatchEvent(new CustomEvent('acpc-local-decisions', { detail: decisionKey }))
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
    const loadDecisions = async () => {
      try {
        const reply = await api.decisions(id)
        if (cancelled) return
        if (reply.status !== 200 || reply.data === null) {
          setLiveDecisionIds(null)
          return
        }
        setLiveDecisionIds(extractDecisionIds(reply.data))
      } catch {
        if (!cancelled) setLiveDecisionIds(null)
      }
    }
    void loadDecisions()
    return () => {
      cancelled = true
    }
  }, [active, decisionKey, id])

  const approvals =
    liveDecisionIds === null
      ? []
      : projectedApprovals.filter((card) => liveDecisionIds.has(card.id))
  const forms =
    liveDecisionIds === null ? [] : projectedForms.filter((form) => liveDecisionIds.has(form.id))

  useEffect(() => {
    const api = window.acpcLocal
    if (api === undefined || !active) return
    notifyPendingItems(
      api,
      notifiedIds.current,
      approvals,
      STRINGS.works.localConversation.approvalNotificationTitle,
    )
    notifyPendingItems(
      api,
      notifiedIds.current,
      forms,
      STRINGS.works.localConversation.formNotificationTitle,
    )
  }, [active, approvals, forms])

  return { approvals, forms }
}
