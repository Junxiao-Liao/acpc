import { PanelRight, Users } from 'lucide-react'

import { Button } from '../../interface/actions/Button'
import { IconButton } from '../../interface/actions/IconButton'
import { StatusDot } from '../../interface/feedback/StatusDot'
import { joinParts, STRINGS } from '../../strings'
import { harnessName, modelName } from '../models/agentNames'
import type { SessionChanges } from './changes/sessionChanges'
import type { ConversationPanelState } from './panel/useConversationPanel'
import { LineCounts } from './steps/LineCounts'
import type { WorkerNode, WorkerTreeRow } from './workers'
import { workerActive, workerAsks } from './workers'

const TEXT = STRINGS.chat.crew

function WorkersButton({
  workerRows,
  onOpen,
}: {
  workerRows: readonly WorkerTreeRow[]
  onOpen: () => void
}) {
  const count = (holds: (worker: WorkerNode) => boolean) =>
    workerRows.filter(({ worker }) => holds(worker)).length
  const running = count(({ status }) => status === 'running')
  const waiting = count(workerAsks)
  const failed = count(({ status }) => status === 'failed')
  if (count(workerActive) + waiting + failed === 0) return null
  const state = waiting > 0 ? 'waiting' : failed > 0 ? 'failed' : 'working'
  return (
    <Button
      variant="ghost"
      size="small"
      icon={Users}
      aria-label={joinParts(
        [
          TEXT.title,
          joinParts(
            [
              running > 0 && TEXT.running(running),
              waiting > 0 && TEXT.waiting(waiting),
              failed > 0 && TEXT.failed(failed),
            ],
            ', ',
          ),
        ],
        STRINGS.common.separators.colon,
      )}
      onClick={onOpen}
    >
      {running > 0 && running}
      <StatusDot state={state} />
    </Button>
  )
}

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
  return (
    <>
      <WorkersButton workerRows={workerRows} onOpen={panel.toggleDetails} />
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

export function TierBadge({
  harness,
  model,
  modelNameGiven,
  workerRows,
}: {
  harness?: string
  model?: string
  modelNameGiven?: string
  workerRows: readonly WorkerTreeRow[]
}) {
  const total = workerRows.length
  if (total === 0) return null
  const running = workerRows.filter(({ worker }) => worker.status === 'running').length
  const waiting = workerRows.filter(({ worker }) => workerAsks(worker)).length
  const failed = workerRows.filter(({ worker }) => worker.status === 'failed').length
  const state = waiting > 0 ? 'waiting' : failed > 0 ? 'failed' : running > 0 ? 'working' : 'idle'
  const label =
    running > 0
      ? STRINGS.chat.crew.leadWorkersRunning(total, running)
      : STRINGS.chat.crew.leadWorkers(total)
  const agent = [
    harness ? harnessName(harness) : undefined,
    model ? modelName(model, modelNameGiven) : undefined,
  ]
    .filter((part): part is string => typeof part === 'string' && part !== '')
    .join(' · ')
  const title = agent === '' ? label : `${agent} · ${label}`
  return (
    <span
      className="hidden max-w-[18rem] items-center gap-1.5 rounded-full border border-border bg-surface px-2.5 py-1 text-meta text-text-secondary sm:inline-flex"
      title={title}
    >
      <StatusDot state={state === 'idle' ? 'working' : state} />
      <span className="truncate">{label}</span>
    </span>
  )
}
