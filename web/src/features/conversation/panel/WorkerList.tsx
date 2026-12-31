import { joinParts, STRINGS } from '../../../strings'
import { BoardRow } from '../boards/BoardRow'
import { useBoards } from '../boards/BoardsContext'
import {
  type WorkerNode,
  type WorkerTreeRow,
  workerActivity,
  workerModel,
  workerUsageLabel,
} from '../workers'
import { WorkerRow } from '../workers/WorkerRow'

const INDENT_REM = 1.125

function WorkerFacts({ worker }: { worker: WorkerNode }) {
  const news = worker.failure ?? workerActivity(worker)
  return (
    <>
      {news !== '' && <span className="block truncate">{news}</span>}
      <span className="block truncate">
        {joinParts([workerModel(worker), workerUsageLabel(worker)])}
      </span>
    </>
  )
}

export function WorkerList({
  rows,
  onOpenWorker,
}: {
  rows: readonly WorkerTreeRow[]
  onOpenWorker: (workerId: string) => void
}) {
  const boards = useBoards()
  if (rows.length === 0 && boards.length === 0) return null
  return (
    <section aria-label={STRINGS.chat.crew.label} className="border-t border-border px-1.5 py-3">
      <h3 className="px-2.5 pb-1 font-medium">{STRINGS.chat.crew.title}</h3>
      {boards.map((board) => (
        <BoardRow key={board.name} board={board} />
      ))}
      <ol>
        {rows.map(({ id, depth, worker }) => (
          <li key={id} style={{ paddingInlineStart: `${depth * INDENT_REM}rem` }}>
            <WorkerRow
              worker={worker}
              detail={<WorkerFacts worker={worker} />}
              onOpen={onOpenWorker}
            />
          </li>
        ))}
      </ol>
    </section>
  )
}
