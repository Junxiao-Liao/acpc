import { Check } from 'lucide-react'

import { classNames } from '../../../interface/classNames'
import { type DotState, StatusDot } from '../../../interface/feedback/StatusDot'
import { Icon } from '../../../interface/Icon'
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

const DOTS: Record<Exclude<WorkerStatus, 'done'>, DotState> = {
  running: 'working',
  queued: 'offline',
  waiting: 'offline',
  failed: 'failed',
  cancelled: 'offline',
}

export function WorkerMark({ status, asks = false }: { status: WorkerStatus; asks?: boolean }) {
  return (
    <span className="grid w-4 shrink-0 place-items-center">
      {asks ? (
        <StatusDot state="waiting" />
      ) : status === 'done' ? (
        <Icon icon={Check} className="text-success" />
      ) : (
        <StatusDot state={DOTS[status]} />
      )}
    </span>
  )
}

const STATE_COLUMN = 'shrink-0 text-right md:min-w-28'

function WorkerState({ status, elapsed = '' }: { status: WorkerStatus; elapsed?: string }) {
  return (
    <span
      className={classNames(
        'text-meta tabular-nums',
        status === 'failed' ? 'text-danger' : 'text-text-tertiary',
      )}
    >
      {joinParts([workerStatusLabel(status), elapsed], ' ')}
    </span>
  )
}

export function ElapsedState({ worker }: { worker: WorkerNode }) {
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
      <WorkerMark status={status} />
      <span className="min-w-0 flex-1 truncate">{title}</span>
      <span className={STATE_COLUMN}>
        <WorkerState status={status} />
      </span>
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
      leading={<WorkerMark status={worker.status} asks={worker.approvalIds.length > 0} />}
      trailing={
        <>
          {detail === undefined && (
            <span className="max-w-2/5 truncate text-meta text-text-tertiary max-md:hidden">
              {workerModel(worker)}
            </span>
          )}
          <span className={STATE_COLUMN}>
            <ElapsedState worker={worker} />
          </span>
        </>
      }
      onSelect={() => onOpen(worker.id)}
    />
  )
}
