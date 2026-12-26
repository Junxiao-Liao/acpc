import { Check } from 'lucide-react'
import type { ReactNode } from 'react'

import { classNames } from '../../../interface/classNames'
import { type DotState, StatusDot } from '../../../interface/feedback/StatusDot'
import { Icon } from '../../../interface/Icon'
import { ListRow } from '../../../interface/layout/ListRow'
import { joinParts, STRINGS } from '../../../strings'
import { useClock } from '../panel/useClock'
import type { WorkerStatus } from '../timeline/workerStatus'
import {
  type WorkerNode,
  workerActive,
  workerActivity,
  workerAsks,
  workerElapsedLabel,
  workerModel,
  workerStateLabel,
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

const STATE_COLUMN = 'shrink-0 text-right @xl:min-w-28'

const stateStyle = (status: WorkerStatus, asks: boolean): string =>
  asks ? 'font-medium text-warning' : status === 'failed' ? 'text-danger' : 'text-text-tertiary'

export function ElapsedState({ worker }: { worker: WorkerNode }) {
  const now = useClock(workerActive(worker))
  const asks = workerAsks(worker)
  return (
    <span className={classNames('text-meta tabular-nums', stateStyle(worker.status, asks))}>
      {joinParts([workerStateLabel(worker), !asks && workerElapsedLabel(worker, now)], ' ')}
    </span>
  )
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
        <span className={classNames('text-meta', stateStyle(status, false))}>
          {STRINGS.common.status[status]}
        </span>
      </span>
    </div>
  )
}

export function WorkerRow({
  worker,
  detail,
  showsActivity = true,
  onOpen,
}: {
  worker: WorkerNode
  detail?: ReactNode
  showsActivity?: boolean
  onOpen: (workerId: string) => void
}) {
  return (
    <ListRow
      title={worker.title}
      detail={detail ?? ((showsActivity && workerActivity(worker)) || undefined)}
      leading={<WorkerMark status={worker.status} asks={workerAsks(worker)} />}
      trailing={
        <>
          {detail === undefined && showsActivity && (
            <span className="max-w-2/5 truncate text-meta text-text-tertiary @max-xl:hidden">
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
