import { ErrorNotice } from '../../../interface/feedback/ErrorNotice'
import { STRINGS } from '../../../strings'
import { QuietLine } from '../transcript/Lines'
import type { WorkerNode } from '../workers'

const TEXT = STRINGS.chat.workerInspector

const failureOf = ({ stopReason }: WorkerNode): string | undefined =>
  stopReason === undefined || stopReason === 'error' ? undefined : stopReason

export function WorkerEnd({ worker, active }: { worker: WorkerNode; active: boolean }) {
  if (worker.status === 'failed')
    return <ErrorNotice title={TEXT.failed} detail={failureOf(worker)} />
  if (worker.status === 'cancelled') return <QuietLine>{TEXT.stopped}</QuietLine>
  if (!active) return null
  if (worker.status === 'running')
    return (
      <p className="animate-shimmer text-text-tertiary">
        {STRINGS.chat.turnControls.replyInProgress}
      </p>
    )
  return (
    <p className="text-text-tertiary">
      {worker.awaitedSlot === undefined ? TEXT.waits : TEXT.waitsForRoom(worker.awaitedSlot)}
    </p>
  )
}
