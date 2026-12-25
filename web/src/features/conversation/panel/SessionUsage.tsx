import { useMemo } from 'react'
import type { SessionEvent } from '../../../hosted/types'
import { STRINGS } from '../../../strings'
import { projectUsage } from './usageProjection'

const ROW = 'flex items-baseline justify-between gap-4'

function ContextMeter({ used, size }: { used: number; size?: number }) {
  return (
    <div>
      <div className={ROW}>
        <span className="text-text-tertiary">{STRINGS.chat.usage.context}</span>
        <span className="tabular-nums">{STRINGS.common.workers.contextUsageLabel(used, size)}</span>
      </div>
      {size !== undefined && size > 0 && (
        <div className="mt-1.5 h-1 overflow-hidden rounded-full bg-surface-selected">
          <div
            className="h-full rounded-full bg-accent"
            style={{ width: `${Math.min(100, (used / size) * 100)}%` }}
          />
        </div>
      )}
    </div>
  )
}

export function SessionUsage({
  events,
  logicalId,
}: {
  events: readonly SessionEvent[]
  logicalId: string
}) {
  const { context, cost, shares } = useMemo(
    () => projectUsage(events, logicalId),
    [events, logicalId],
  )
  if (context === null && cost === null) return null
  return (
    <section
      aria-label={STRINGS.chat.usage.sessionUsage}
      className="flex flex-col gap-2.5 border-t border-border p-4"
    >
      {context !== null && <ContextMeter {...context} />}
      {cost !== null && (
        <div className={ROW}>
          <span className="text-text-tertiary">{STRINGS.chat.usage.cost}</span>
          <span className="tabular-nums">{cost}</span>
        </div>
      )}
      {shares.map((share) => (
        <div key={share.label} className={`${ROW} pl-3 text-meta text-text-secondary`}>
          <span className="min-w-0 truncate">{share.label}</span>
          <span className="tabular-nums">{share.cost}</span>
        </div>
      ))}
    </section>
  )
}
