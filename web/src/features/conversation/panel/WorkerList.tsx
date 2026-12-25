import { StatusDot } from '../../../interface/feedback/StatusDot'
import { ListRow } from '../../../interface/layout/ListRow'
import { joinParts, STRINGS } from '../../../strings'
import type { WorkerNode, WorkerTreeRow } from '../workers'
import {
  workerActive,
  workerAttention,
  workerDetails,
  workerElapsedLabel,
  workerStatusLabel,
  workerUsageLabel,
} from '../workers'
import { useClock } from './useClock'

const INDENT_REM = 1.125

function workerDot(worker: WorkerNode) {
  if (workerAttention(worker)) return 'waiting'
  if (workerActive(worker)) return 'working'
  return worker.status === 'failed' ? 'failed' : 'offline'
}

export function WorkerList({
  rows,
  onOpenWorker,
}: {
  rows: readonly WorkerTreeRow[]
  onOpenWorker: (workerId: string) => void
}) {
  const now = useClock(rows.some((row) => workerActive(row.worker)))
  return (
    <section aria-label={STRINGS.chat.crew.label} className="border-t border-border px-1.5 py-3">
      <h3 className="px-2.5 pb-1 font-medium">{STRINGS.chat.crew.title}</h3>
      <ol>
        {rows.map(({ id, depth, worker }) => (
          <li key={id} style={{ paddingInlineStart: `${depth * INDENT_REM}rem` }}>
            <ListRow
              title={worker.title}
              detail={joinParts([
                workerStatusLabel(worker),
                workerDetails(worker),
                workerUsageLabel(worker),
              ])}
              leading={<StatusDot state={workerDot(worker)} />}
              trailing={
                <span className="text-meta text-text-tertiary tabular-nums">
                  {workerElapsedLabel(worker, now)}
                </span>
              }
              onSelect={() => onOpenWorker(worker.id)}
            />
          </li>
        ))}
      </ol>
    </section>
  )
}
