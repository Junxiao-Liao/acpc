import { STRINGS } from '../../../strings'
import { PanelPage } from '../../frame/SidePanel'
import type { SessionEvent } from '../types'
import type { WorkerTreeRow } from '../workers'
import { type Fact, Facts } from './Facts'
import { SessionUsage } from './SessionUsage'
import { WorkerList } from './WorkerList'

export function DetailsPanel({
  logicalId,
  facts,
  events,
  workerRows,
  onOpenWorker,
  onClose,
}: {
  logicalId: string
  facts: readonly Fact[]
  events: readonly SessionEvent[]
  workerRows: readonly WorkerTreeRow[]
  onOpenWorker: (workerId: string) => void
  onClose: () => void
}) {
  return (
    <PanelPage title={STRINGS.chat.details.title} onClose={onClose}>
      <div className="p-4">
        <Facts facts={facts} />
      </div>
      <SessionUsage events={events} logicalId={logicalId} />
      {workerRows.length > 0 && <WorkerList rows={workerRows} onOpenWorker={onOpenWorker} />}
    </PanelPage>
  )
}
