import { ArtifactPane } from '../../../hosted/artifacts/ArtifactPane'
import { STRINGS } from '../../../strings'
import { SidePanel } from '../../frame/SidePanel'
import type { SessionEvent } from '../types'
import type { WorkerNode, WorkerTreeRow } from '../workers'
import { DetailsPanel } from './DetailsPanel'
import type { Fact } from './Facts'
import type { ConversationPanelState, PanelContent } from './useConversationPanel'
import { WorkerPanel } from './WorkerPanel'

function panelLabel(content: PanelContent, worker: WorkerNode | undefined): string {
  if (content.kind === 'artifact') return STRINGS.chat.artifacts.previewTitle
  return worker === undefined
    ? STRINGS.chat.details.conversationDetails
    : STRINGS.chat.workerInspector.ariaLabel(worker.title)
}

export function ConversationPanel({
  panel,
  conversationId,
  facts,
  events,
  everyEvent,
  workers,
  workerRows,
}: {
  panel: ConversationPanelState
  conversationId: string
  facts: readonly Fact[]
  events: readonly SessionEvent[]
  everyEvent: readonly SessionEvent[]
  workers: readonly WorkerNode[]
  workerRows: readonly WorkerTreeRow[]
}) {
  const { content, close, openWorker, openDetails } = panel
  if (content === null) return null
  const worker =
    content.kind === 'worker' ? workers.find((item) => item.id === content.id) : undefined
  return (
    <SidePanel label={panelLabel(content, worker)} onClose={close}>
      {content.kind === 'artifact' ? (
        <ArtifactPane artifact={content.artifact} onClose={close} />
      ) : worker !== undefined ? (
        <WorkerPanel
          key={worker.id}
          rootId={conversationId}
          events={everyEvent}
          worker={worker}
          workers={workers}
          onOpenWorker={openWorker}
          onOpenDetails={openDetails}
          onClose={close}
        />
      ) : (
        <DetailsPanel
          logicalId={conversationId}
          facts={facts}
          events={events}
          workerRows={workerRows}
          onOpenWorker={openWorker}
          onClose={close}
        />
      )}
    </SidePanel>
  )
}
