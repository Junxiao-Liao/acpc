import { useEffect, useMemo, useState } from 'react'
import { pendingPermissions } from '../../features/decisions/approvals/permissions'
import { pendingForms } from '../../features/decisions/questions/questionFields'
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

export function useLocalConversationDecisions(
  active: boolean,
  id: string,
  liveEvents: readonly SessionEvent[],
) {
  const projectedApprovals = useMemo(
    () => (active ? pendingPermissions(liveEvents) : []),
    [active, liveEvents],
  )
  const projectedForms = useMemo(
    () => (active ? pendingForms(liveEvents) : []),
    [active, liveEvents],
  )
  const [live, setLive] = useState<{ key: string; ids: ReadonlySet<string> | null } | null>(null)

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
    const show = (ids: ReadonlySet<string> | null) => setLive({ key: decisionKey, ids })
    if (!active || decisionKey === '') {
      show(decisionKey === '' ? new Set() : null)
      return
    }
    const api = window.acpcLocal
    if (api === undefined) {
      show(null)
      return
    }
    const loadDecisions = async () => {
      try {
        const reply = await api.decisions(id)
        if (cancelled) return
        if (reply.status !== 200 || reply.data === null) {
          show(null)
          return
        }
        show(extractDecisionIds(reply.data))
      } catch {
        if (!cancelled) show(null)
      }
    }
    void loadDecisions()
    return () => {
      cancelled = true
    }
  }, [active, decisionKey, id])

  const ids = live?.ids
  const approvals = projectedApprovals.filter((card) => ids?.has(card.id))
  const forms = projectedForms.filter((form) => ids?.has(form.id))

  return { approvals, forms, decisionsKnown: live?.key === decisionKey }
}
