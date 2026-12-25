import { joinParts, STRINGS } from '../../../strings'
import type { WorkerTreeRow } from '../workers'
import { workerActivity, workerModel, workerUsageLabel } from '../workers'
import { WorkerRow } from '../workers/WorkerRow'

const INDENT_REM = 1.125

export function WorkerList({
  rows,
  onOpenWorker,
}: {
  rows: readonly WorkerTreeRow[]
  onOpenWorker: (workerId: string) => void
}) {
  return (
    <section aria-label={STRINGS.chat.crew.label} className="border-t border-border px-1.5 py-3">
      <h3 className="px-2.5 pb-1 font-medium">{STRINGS.chat.crew.title}</h3>
      <ol>
        {rows.map(({ id, depth, worker }) => (
          <li key={id} style={{ paddingInlineStart: `${depth * INDENT_REM}rem` }}>
            <WorkerRow
              worker={worker}
              detail={joinParts([
                workerActivity(worker),
                workerModel(worker),
                workerUsageLabel(worker),
              ])}
              onOpen={onOpenWorker}
            />
          </li>
        ))}
      </ol>
    </section>
  )
}
