import type { ReactNode } from 'react'
import { STRINGS } from '../../../strings'
import { ARTIFACT_PARTS, ArtifactPane } from '../../artifacts/ArtifactPane'
import { SidePanel } from '../../frame/SidePanel'
import { useLoadAhead } from '../../navigation/loadAhead'
import { BoardPanel } from '../boards/BoardPanel'
import type { BoardsState } from '../boards/BoardsContext'
import { boardTitle } from '../boards/boardText'
import { ChangesPanel } from '../changes/ChangesPanel'
import type { SessionChanges } from '../changes/sessionChanges'
import { ResearchPanel } from '../research/ResearchPanel'
import { researchIn } from '../research/researchRows'
import type { Row } from '../timeline/rows'
import type { SessionEvent } from '../types'
import type { WorkerNode, WorkerTreeRow } from '../workers'
import { DetailsPanel } from './DetailsPanel'
import type { Fact } from './Facts'
import type { ConversationPanelState } from './useConversationPanel'
import { WorkerPanel } from './WorkerPanel'

type ConversationPanelProps = {
  panel: ConversationPanelState
  conversationId: string
  facts: readonly Fact[]
  events: readonly SessionEvent[]
  everyEvent: readonly SessionEvent[]
  rows: readonly Row[]
  changes: SessionChanges
  boards: BoardsState
  complete: boolean
  workers: readonly WorkerNode[]
  workerRows: readonly WorkerTreeRow[]
}

function shownPanel(props: ConversationPanelProps): { label: string; page: ReactNode } | null {
  const { panel, conversationId, everyEvent, rows, changes, workers } = props
  const { content, close } = panel
  switch (content?.kind) {
    case undefined:
      return null
    case 'artifact':
      return {
        label: STRINGS.chat.artifacts.panel(content.artifact.label),
        page: <ArtifactPane artifact={content.artifact} onClose={close} />,
      }
    case 'changes':
      return {
        label: STRINGS.chat.changes.title,
        page: <ChangesPanel changes={changes} complete={props.complete} onClose={close} />,
      }
    case 'research': {
      const research = researchIn(rows, content.turnId)
      return research === undefined
        ? null
        : {
            label: STRINGS.research.name,
            page: <ResearchPanel key={content.turnId} research={research} onClose={close} />,
          }
    }
    case 'board': {
      const board = props.boards.boards.find(({ name }) => name === content.name)
      if (board === undefined) break
      return {
        label: boardTitle(board.name),
        page: (
          <BoardPanel
            key={board.name}
            board={board}
            workerRows={props.workerRows}
            onOpenWorker={panel.openWorker}
            onOpenDetails={panel.openDetails}
            onClose={close}
          />
        ),
      }
    }
    case 'worker': {
      const worker = workers.find(({ id }) => id === content.id)
      if (worker === undefined) break
      return {
        label: STRINGS.chat.workerInspector.ariaLabel(worker.title),
        page: (
          <WorkerPanel
            key={worker.id}
            rootId={conversationId}
            events={everyEvent}
            worker={worker}
            workerRows={props.workerRows}
            onOpenWorker={panel.openWorker}
            onOpenDetails={panel.openDetails}
            onClose={close}
          />
        ),
      }
    }
  }
  return {
    label: STRINGS.chat.details.conversationDetails,
    page: (
      <DetailsPanel
        logicalId={conversationId}
        facts={props.facts}
        events={props.events}
        workerRows={props.workerRows}
        onOpenWorker={panel.openWorker}
        onClose={close}
      />
    ),
  }
}

export function ConversationPanel(props: ConversationPanelProps) {
  useLoadAhead(ARTIFACT_PARTS)
  const shown = shownPanel(props)
  if (shown === null) return null
  return (
    <SidePanel label={shown.label} onClose={props.panel.close}>
      {shown.page}
    </SidePanel>
  )
}
