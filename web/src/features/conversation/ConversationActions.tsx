import { PanelRight, Users } from 'lucide-react'

import { Button } from '../../interface/actions/Button'
import { IconButton } from '../../interface/actions/IconButton'
import { StatusDot } from '../../interface/feedback/StatusDot'
import { STRINGS } from '../../strings'
import type { SessionChanges } from './changes/sessionChanges'
import type { ConversationPanelState } from './panel/useConversationPanel'
import { LineCounts } from './steps/LineCounts'
import type { WorkerTreeRow } from './workers'
import { workerActive, workerAttention } from './workers'

export function ConversationActions({
  panel,
  workerRows,
  changes,
}: {
  panel: ConversationPanelState
  workerRows: readonly WorkerTreeRow[]
  changes: SessionChanges
}) {
  const { added, removed } = changes
  const active = workerRows.filter(({ worker }) => workerActive(worker)).length
  const waiting = workerRows.filter(({ worker }) => workerAttention(worker)).length
  return (
    <>
      {active + waiting > 0 && (
        <Button
          variant="ghost"
          size="small"
          icon={Users}
          aria-label={STRINGS.chat.crew.activeSummary(active, waiting)}
          onClick={panel.toggleDetails}
        >
          {Math.max(active, waiting)}
          <StatusDot state={waiting > 0 ? 'waiting' : 'working'} />
        </Button>
      )}
      {added + removed > 0 && (
        <Button
          variant="ghost"
          size="small"
          aria-pressed={panel.content?.kind === 'changes'}
          onClick={panel.toggleChanges}
        >
          <span className="sr-only">{STRINGS.chat.changes.title}</span>
          <LineCounts added={added} removed={removed} />
        </Button>
      )}
      <IconButton
        icon={PanelRight}
        label={STRINGS.chat.details.title}
        aria-pressed={panel.content !== null}
        onClick={panel.toggleDetails}
      />
    </>
  )
}
