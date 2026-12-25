import { ArtifactPane } from '../../../hosted/artifacts/ArtifactPane'
import type { SessionEvent } from '../types'
import type { WorkerNode, WorkerTreeRow } from '../workers'
import { DetailsPanel } from './DetailsPanel'
import type { Fact } from './Facts'
import type { ConversationPanelState } from './useConversationPanel'
import { WorkerPanel } from './WorkerPanel'

export function ConversationPanel({
  panel,
  conversationId,
  facts,
  events,
  workers,
  workerRows,
}: {
  panel: ConversationPanelState
  conversationId: string
  facts: readonly Fact[]
  events: SessionEvent[]
  workers: readonly WorkerNode[]
  workerRows: readonly WorkerTreeRow[]
}) {
  const { content, close, openWorker } = panel
  if (content === null) return null
  if (content.kind === 'artifact')
    return <ArtifactPane artifact={content.artifact} onClose={close} />
  const worker =
    content.kind === 'worker' ? workers.find((item) => item.id === content.id) : undefined
  if (worker !== undefined)
    return (
      <WorkerPanel
        worker={worker}
        workers={workers}
        rootId={conversationId}
        onOpenWorker={openWorker}
        onClose={close}
      />
    )
  return (
    <DetailsPanel
      logicalId={conversationId}
      facts={facts}
      events={events}
      workerRows={workerRows}
      onOpenWorker={openWorker}
      onClose={close}
    />
  )
}
