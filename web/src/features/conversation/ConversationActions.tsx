import { PanelRight, Users } from 'lucide-react'

import { Button } from '../../interface/actions/Button'
import { IconButton } from '../../interface/actions/IconButton'
import { StatusDot } from '../../interface/feedback/StatusDot'
import { STRINGS } from '../../strings'
import type { ConversationPanelState } from './panel/useConversationPanel'
import type { WorkerTreeRow } from './workers'
import { workerActive, workerAttention } from './workers'

export function ConversationActions({
  panel,
  workerRows,
}: {
  panel: ConversationPanelState
  workerRows: readonly WorkerTreeRow[]
}) {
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
      <IconButton
        icon={PanelRight}
        label={STRINGS.chat.details.title}
        aria-pressed={panel.content !== null}
        onClick={panel.toggleDetails}
      />
    </>
  )
}
