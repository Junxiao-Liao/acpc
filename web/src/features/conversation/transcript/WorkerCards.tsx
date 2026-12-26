import { memo, useState } from 'react'

import { Button } from '../../../interface/actions/Button'
import { STRINGS } from '../../../strings'
import { useConversationContext } from '../ConversationContext'
import type { RowOf } from '../timeline/rows'
import { sameRows } from '../timeline/sameRows'
import { workerActive, workerAttention, workerName } from '../workers'
import { WorkerRow, WorkerWithoutConversation } from '../workers/WorkerRow'
import { useWorker, useWorkers } from '../workers/WorkersContext'

const MAX_SHOWN = 6

type WorkerRows = { rows: readonly RowOf<'worker'>[] }

const sameRowsProps = (before: WorkerRows, after: WorkerRows) => sameRows(before.rows, after.rows)

function WorkerOfRow({ row }: { row: RowOf<'worker'> }) {
  const worker = useWorker(row.workerId)
  const { openWorker } = useConversationContext()
  return (
    <li>
      {worker === undefined || openWorker === undefined ? (
        <WorkerWithoutConversation
          title={workerName(row.title === '' ? row.workerId : row.title)}
          status={row.status}
        />
      ) : (
        <WorkerRow worker={worker} showsActivity={false} onOpen={openWorker} />
      )}
    </li>
  )
}

export const WorkerCards = memo(function WorkerCards({ rows }: WorkerRows) {
  const [showAll, setShowAll] = useState(false)
  const workers = useWorkers()
  const important = (row: RowOf<'worker'>): number => {
    const worker = workers.get(row.workerId)
    if (worker === undefined) return row.status === 'failed' ? 0 : 2
    if (workerAttention(worker)) return 0
    return workerActive(worker) ? 1 : 2
  }
  const crowded = rows.length > MAX_SHOWN && !showAll
  const shown = crowded
    ? rows.toSorted((a, b) => important(a) - important(b) || a.seq - b.seq).slice(0, MAX_SHOWN - 1)
    : rows
  return (
    <section
      aria-label={STRINGS.chat.crew.title}
      className="@container rounded-card border border-border bg-surface p-1.5"
    >
      <ol>
        {shown.map((row) => (
          <WorkerOfRow key={row.key} row={row} />
        ))}
      </ol>
      {crowded && (
        <Button variant="ghost" size="small" onClick={() => setShowAll(true)}>
          {STRINGS.chat.transcript.hiddenWorkers(rows.length - shown.length)}
        </Button>
      )}
    </section>
  )
}, sameRowsProps)
