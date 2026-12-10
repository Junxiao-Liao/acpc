import { useMemo } from 'react'

import type { SessionEvent } from './types'

type UsageSummary = {
  contextText: string | null
  costText: string | null
}

function projectUsage(events: SessionEvent[]): UsageSummary {
  const perSessionContext = new Map<string, { used: number; size?: number }>()
  const perSessionCost = new Map<string, { amount: number; currency: string }>()
  for (const event of events) {
    if (event.kind !== 'agent_update' && event.kind !== 'orchestration_update') continue
    if (typeof event.update !== 'object' || event.update === null) continue
    const update = event.update as Record<string, unknown>
    if (update.sessionUpdate !== 'usage_update') continue
    const scope = typeof event.session_id === 'string' && event.session_id !== '' ? event.session_id : 'root'
    if (typeof update.used === 'number') {
      perSessionContext.set(scope, {
        used: update.used,
        size: typeof update.size === 'number' ? update.size : undefined,
      })
    }
    if (typeof update.cost === 'object' && update.cost !== null) {
      const cost = update.cost as Record<string, unknown>
      if (typeof cost.amount === 'number' && typeof cost.currency === 'string') {
        perSessionCost.set(scope, { amount: cost.amount, currency: cost.currency })
      }
    }
  }
  const rootContext = perSessionContext.get('root') ?? Array.from(perSessionContext.values())[0]
  const contextText =
    rootContext !== undefined
      ? rootContext.size !== undefined
        ? `ctx ${rootContext.used}/${rootContext.size}`
        : `ctx ${rootContext.used}`
      : null
  let costText: string | null = null
  const costs = Array.from(perSessionCost.values())
  if (costs.length > 0 && costs.every((entry) => entry.currency === costs[0].currency)) {
    const total = costs.reduce((sum, entry) => sum + entry.amount, 0)
    costText = `${total.toFixed(4)} ${costs[0].currency}`
  }
  return { contextText, costText }
}

export function UsageBadge({ events }: { events: SessionEvent[] }) {
  const summary = useMemo(() => projectUsage(events), [events])
  if (summary.contextText === null && summary.costText === null) return null
  return (
    <span className="usage-chip" aria-label="Session usage">
      {[summary.contextText, summary.costText].filter((item): item is string => item !== null).join(' · ')}
    </span>
  )
}
