import { useMemo } from 'react'

import { joinParts, STRINGS } from '../../../strings'
import { PanelPage } from '../../frame/SidePanel'
import { createWorkerConversation } from '../timeline/workerConversation'
import { Transcript } from '../transcript/Transcript'
import type { SessionEvent } from '../types'
import type { WorkerNode } from '../workers'
import {
  workerActive,
  workerElapsedLabel,
  workerModel,
  workerStatusLabel,
  workerUsageLabel,
} from '../workers'
import { type Fact, Facts } from './Facts'
import { useClock } from './useClock'

const stateOf = (worker: WorkerNode, now: number): string =>
  joinParts([
    joinParts([workerStatusLabel(worker.status), workerElapsedLabel(worker, now)], ' '),
    worker.approvalIds.length > 0 && STRINGS.chat.workers.approvalRequired,
    worker.status === 'failed' && worker.stopReason !== 'error' && worker.stopReason,
    worker.awaitedSlot,
  ])

export function WorkerPanel({
  rootId,
  events,
  worker,
  workers,
  onOpenWorker,
  onOpenDetails,
  onClose,
}: {
  rootId: string
  events: readonly SessionEvent[]
  worker: WorkerNode
  workers: readonly WorkerNode[]
  onOpenWorker: (workerId: string) => void
  onOpenDetails: () => void
  onClose: () => void
}) {
  const now = useClock(workerActive(worker))
  const conversation = useMemo(
    () => createWorkerConversation(rootId, worker.id),
    [rootId, worker.id],
  )
  const parent = workers.find((candidate) => candidate.id === worker.parentId)
  const facts: Fact[] = [
    { label: STRINGS.chat.details.model, value: workerModel(worker) },
    { label: STRINGS.chat.modelSearch.effort, value: worker.effort },
    { label: STRINGS.chat.details.usage, value: workerUsageLabel(worker) },
    { label: STRINGS.chat.details.folder, value: worker.cwd, code: true },
  ]
  return (
    <PanelPage
      title={worker.title}
      detail={joinParts([STRINGS.chat.usage.tierLabel(worker.tier), stateOf(worker, now)])}
      onBack={{
        label: STRINGS.chat.workerInspector.backTo(parent?.title ?? STRINGS.chat.details.title),
        go: () => (parent === undefined ? onOpenDetails() : onOpenWorker(parent.id)),
      }}
      onClose={onClose}
    >
      <div className="border-b border-border p-4">
        <Facts facts={facts} />
      </div>
      <div className="px-4 py-5">
        <Transcript
          label={STRINGS.chat.workerInspector.conversation}
          rows={conversation(events)}
          active={worker.status === 'running'}
        />
      </div>
    </PanelPage>
  )
}
