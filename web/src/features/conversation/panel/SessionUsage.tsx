import { useMemo } from 'react'

import { STRINGS } from '../../../strings'
import type { SessionEvent } from '../types'
import { FactRow } from './Facts'
import { projectUsage } from './usageProjection'

const TEXT = STRINGS.chat.usage

function ContextMeter({ used, size }: { used: number; size?: number }) {
  return (
    <div>
      <dl>
        <FactRow label={TEXT.context}>
          {STRINGS.common.workers.contextUsageLabel(used, size)}
        </FactRow>
      </dl>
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
  const { context, cost } = useMemo(() => projectUsage(events, logicalId), [events, logicalId])
  if (context === null && cost === null) return null
  return (
    <section
      aria-label={TEXT.sessionUsage}
      className="flex flex-col gap-2.5 border-t border-border p-4"
    >
      {context !== null && <ContextMeter {...context} />}
      {cost !== null && (
        <dl>
          <FactRow label={TEXT.cost}>{cost}</FactRow>
        </dl>
      )}
    </section>
  )
}
