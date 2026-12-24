import { useMemo } from 'react'
import { STRINGS } from '../../strings'
import { record } from '../projection/activityProjection'
import type { SessionEvent } from '../types'

type UsageCost = { amount: number; currency: string }
type ScopeUsage = {
  scope: string
  root: boolean
  context?: { used: number; size?: number }
  cost?: UsageCost
  partialCost: boolean
  tier: string
  workerName?: string
  spawnSeq: number
}
type UsageSummary = {
  contextText: string | null
  costText: string | null
  breakdown: ScopeUsage[]
}

function costLabel(cost: UsageCost, partial: boolean): string {
  return STRINGS.common.workers.costUsageLabel(partial, cost.amount.toFixed(4), cost.currency)
}

function tierRank(tier: string): number {
  if (tier === 'lead') return 0
  if (tier === 'middle') return 1
  if (tier === 'worker') return 2
  return 3
}

function applyUsageEvent(scopes: Map<string, ScopeUsage>, event: SessionEvent, logicalId?: string) {
  if (event.kind !== 'agent_update' && event.kind !== 'orchestration_update') return
  const update = record(event.update)
  if (update?.sessionUpdate !== 'usage_update') return
  const rootScope = logicalId ?? event.logical_session_id
  const scope =
    typeof event.session_id === 'string' && event.session_id !== '' ? event.session_id : rootScope
  const current = scopes.get(scope) ?? {
    scope,
    root: scope === rootScope,
    partialCost: false,
    tier: scope === rootScope ? 'lead' : 'worker',
    spawnSeq: 0,
  }
  applyContextUsage(current, update)
  applyCostUsage(current, update)
  current.partialCost = update.partial_cost === true
  if (typeof update.tier === 'string' && update.tier !== '') current.tier = update.tier
  if (typeof update.worker_name === 'string' && update.worker_name !== '')
    current.workerName = update.worker_name
  if (typeof update.spawn_seq === 'number') current.spawnSeq = update.spawn_seq
  scopes.set(scope, current)
}

function applyContextUsage(current: ScopeUsage, update: Record<string, unknown>) {
  if (typeof update.used !== 'number') return
  current.context = {
    used: update.used,
    size: typeof update.size === 'number' ? update.size : undefined,
  }
}

function applyCostUsage(current: ScopeUsage, update: Record<string, unknown>) {
  if (!Object.hasOwn(update, 'cost')) return
  if (update.cost === null) {
    current.cost = undefined
    return
  }
  const cost = record(update.cost)
  if (typeof cost?.amount === 'number' && typeof cost.currency === 'string') {
    current.cost = { amount: cost.amount, currency: cost.currency }
  }
}

function formatContextText(root: ScopeUsage | undefined): string | null {
  if (root?.context === undefined) return null
  return root.context.size !== undefined
    ? STRINGS.common.workers.contextUsageLabel(root.context.used, root.context.size)
    : STRINGS.common.workers.contextUsageLabel(root.context.used)
}

function projectUsage(events: SessionEvent[], logicalId?: string): UsageSummary {
  const scopes = new Map<string, ScopeUsage>()
  for (const event of events) applyUsageEvent(scopes, event, logicalId)
  const root = [...scopes.values()].find((scope) => scope.root)
  const contextText = formatContextText(root)
  const costText = root?.cost !== undefined ? costLabel(root.cost, root.partialCost) : null
  const breakdown = [...scopes.values()]
    .filter((scope) => scope.cost !== undefined)
    .sort(
      (a, b) =>
        tierRank(a.tier) - tierRank(b.tier) ||
        a.spawnSeq - b.spawnSeq ||
        a.scope.localeCompare(b.scope),
    )
  return { contextText, costText, breakdown }
}

function scopeLabel(scope: ScopeUsage): string {
  const tier = STRINGS.chat.usage.tierLabel(scope.tier)
  return scope.workerName !== undefined && scope.tier !== 'lead'
    ? STRINGS.chat.usage.workerScopeLabel(tier, scope.workerName)
    : tier
}

export function UsageBadge({ events, logicalId }: { events: SessionEvent[]; logicalId?: string }) {
  const summary = useMemo(() => projectUsage(events, logicalId), [events, logicalId])
  if (summary.contextText === null && summary.costText === null) return null
  return (
    <fieldset className="usage-chip" aria-label={STRINGS.chat.usage.sessionUsage}>
      <span className="usage-summary">
        {[summary.contextText, summary.costText]
          .filter((item): item is string => item !== null)
          .join(STRINGS.common.separators.middleDot)}
      </span>
      {summary.breakdown.length > 1 && (
        <details className="usage-details">
          <summary>{STRINGS.chat.usage.usageByTier}</summary>
          <span className="usage-breakdown-list">
            {summary.breakdown.map((scope) => (
              <span key={scope.scope} className="usage-breakdown-row">
                <span>{scopeLabel(scope)}</span>
                <span>
                  {scope.cost !== undefined ? costLabel(scope.cost, scope.partialCost) : ''}
                </span>
              </span>
            ))}
          </span>
        </details>
      )}
    </fieldset>
  )
}
