import { STRINGS } from '../../../strings'
import { record } from '../timeline/values'
import type { SessionEvent } from '../types'

type SessionUsage = { context: { used: number; size?: number } | null; cost: string | null }

const UNKNOWN: SessionUsage = { context: null, cost: null }

function usageOf(
  { kind, session_id, update }: SessionEvent,
  logicalId: string,
): Record<string, unknown> | undefined {
  if (kind !== 'agent_update' && kind !== 'orchestration_update') return undefined
  const scope = typeof session_id === 'string' && session_id !== '' ? session_id : logicalId
  const usage = scope === logicalId ? record(update) : null
  return usage?.sessionUpdate === 'usage_update' ? usage : undefined
}

function contextAfter({ used, size }: Record<string, unknown>, before: SessionUsage['context']) {
  if (typeof used !== 'number') return before
  return { used, size: typeof size === 'number' ? size : undefined }
}

function costAfter(usage: Record<string, unknown>, before: string | null): string | null {
  if (!Object.hasOwn(usage, 'cost')) return before
  const cost = record(usage.cost)
  if (typeof cost?.amount !== 'number' || typeof cost.currency !== 'string')
    return usage.cost === null ? null : before
  return STRINGS.common.workers.costUsageLabel(
    usage.partial_cost === true,
    cost.amount.toFixed(4),
    cost.currency,
  )
}

export const projectUsage = (events: readonly SessionEvent[], logicalId: string): SessionUsage =>
  events.reduce((known, event) => {
    const usage = usageOf(event, logicalId)
    return usage === undefined
      ? known
      : {
          context: contextAfter(usage, known.context),
          cost: costAfter(usage, known.cost),
        }
  }, UNKNOWN)
