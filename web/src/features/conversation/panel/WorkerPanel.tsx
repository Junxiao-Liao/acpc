import { ShieldAlert } from 'lucide-react'
import { useMemo } from 'react'

import { Button } from '../../../interface/actions/Button'
import { Icon } from '../../../interface/Icon'
import { MenuItem, MenuSeparator } from '../../../interface/overlays/Menu'
import { joinParts, STRINGS } from '../../../strings'
import { PanelPage } from '../../frame/SidePanel'
import { agentInHarness, effortName } from '../../models/agentNames'
import { useConversationContext } from '../ConversationContext'
import { shortPath } from '../steps/callDetails'
import { createWorkerConversation } from '../timeline/workerConversation'
import { Transcript } from '../transcript/Transcript'
import type { SessionEvent } from '../types'
import type { WorkerNode, WorkerTreeRow } from '../workers'
import { workerActive, workerAsks, workerStateLabel, workerUsageLabel } from '../workers'
import { ElapsedState, WorkerMark } from '../workers/WorkerRow'
import { WorkerEnd } from './WorkerEnd'

const TEXT = STRINGS.chat.workerInspector

function WorkerMenu({
  worker,
  rows,
  onOpenWorker,
  onOpenDetails,
}: {
  worker: WorkerNode
  rows: readonly WorkerTreeRow[]
  onOpenWorker: (workerId: string) => void
  onOpenDetails: () => void
}) {
  return (
    <>
      {rows.map(({ id, worker: other }) => (
        <MenuItem
          key={id}
          leading={<WorkerMark status={other.status} asks={workerAsks(other)} />}
          current={id === worker.id}
          detail={workerStateLabel(other)}
          onSelect={() => onOpenWorker(id)}
        >
          {other.title}
        </MenuItem>
      ))}
      <MenuSeparator />
      <MenuItem onSelect={onOpenDetails}>{STRINGS.chat.details.title}</MenuItem>
    </>
  )
}

export function WorkerPanel({
  rootId,
  events,
  worker,
  workerRows,
  onOpenWorker,
  onOpenDetails,
  onClose,
}: {
  rootId: string
  events: readonly SessionEvent[]
  worker: WorkerNode
  workerRows: readonly WorkerTreeRow[]
  onOpenWorker: (workerId: string) => void
  onOpenDetails: () => void
  onClose: () => void
}) {
  const { folder } = useConversationContext()
  const conversation = useMemo(
    () => createWorkerConversation(rootId, worker.id),
    [rootId, worker.id],
  )
  const rows = conversation(events)
  const ownFolder =
    worker.cwd === undefined || worker.cwd === folder ? '' : shortPath(worker.cwd, folder)
  return (
    <PanelPage
      title={worker.title}
      menu={
        <WorkerMenu
          worker={worker}
          rows={workerRows}
          onOpenWorker={onOpenWorker}
          onOpenDetails={onOpenDetails}
        />
      }
      detail={<ElapsedState worker={worker} />}
      onClose={onClose}
    >
      {workerAsks(worker) && (
        <div className="flex items-center gap-2.5 bg-warning-soft py-2 pr-2 pl-4 text-warning">
          <Icon icon={ShieldAlert} />
          <p className="min-w-0 flex-1 font-medium">{TEXT.waitsForYou}</p>
          <Button size="small" onClick={onClose}>
            {TEXT.showRequest}
          </Button>
        </div>
      )}
      <div className="flex flex-col gap-4 px-4 py-5">
        <p className="text-meta text-text-tertiary wrap-anywhere">
          {joinParts([
            agentInHarness(worker),
            worker.effort === undefined ? undefined : effortName(worker.effort),
            workerUsageLabel(worker),
            ownFolder,
          ])}
        </p>
        <Transcript
          label={TEXT.conversation}
          asker={TEXT.task}
          rows={rows}
          active={worker.status === 'running'}
        />
        <WorkerEnd worker={worker} rows={rows} active={workerActive(worker)} />
      </div>
    </PanelPage>
  )
}
