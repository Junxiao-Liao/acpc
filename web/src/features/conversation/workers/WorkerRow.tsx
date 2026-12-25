import { classNames } from '../../../interface/classNames'
import { type DotState, StatusDot } from '../../../interface/feedback/StatusDot'
import { ListRow } from '../../../interface/layout/ListRow'
import { joinParts } from '../../../strings'
import { useClock } from '../panel/useClock'
import type { WorkerStatus } from '../timeline/workerStatus'
import {
  type WorkerNode,
  workerActive,
  workerActivity,
  workerElapsedLabel,
  workerModel,
  workerStatusLabel,
} from '.'

const DOTS: Record<WorkerStatus, DotState> = {
  running: 'working',
  queued: 'offline',
  waiting: 'offline',
  done: 'online',
  failed: 'failed',
  cancelled: 'offline',
}

function WorkerState({ status, elapsed = '' }: { status: WorkerStatus; elapsed?: string }) {
  return (
    <span
      className={classNames(
        'min-w-16 shrink-0 text-meta tabular-nums',
        status === 'failed' ? 'text-danger' : 'text-text-tertiary',
      )}
    >
      {joinParts([workerStatusLabel(status), elapsed], ' ')}
    </span>
  )
}

function ElapsedState({ worker }: { worker: WorkerNode }) {
  const now = useClock(workerActive(worker))
  return <WorkerState status={worker.status} elapsed={workerElapsedLabel(worker, now)} />
}

export function WorkerWithoutConversation({
  title,
  status,
}: {
  title: string
  status: WorkerStatus
}) {
  return (
    <div className="flex min-h-9 items-center gap-3 px-2.5 py-1.5">
      <StatusDot state={DOTS[status]} />
      <span className="min-w-0 flex-1 truncate">{title}</span>
      <WorkerState status={status} />
    </div>
  )
}

export function WorkerRow({
  worker,
  detail,
  onOpen,
}: {
  worker: WorkerNode
  detail?: string
  onOpen: (workerId: string) => void
}) {
  return (
    <ListRow
      title={worker.title}
      detail={detail ?? workerActivity(worker)}
      leading={
        <StatusDot state={worker.approvalIds.length > 0 ? 'waiting' : DOTS[worker.status]} />
      }
      trailing={
        <>
          {detail === undefined && (
            <span className="max-w-2/5 truncate text-meta text-text-tertiary max-md:hidden">
              {workerModel(worker)}
            </span>
          )}
          <ElapsedState worker={worker} />
        </>
      }
      onSelect={() => onOpen(worker.id)}
    />
  )
}
