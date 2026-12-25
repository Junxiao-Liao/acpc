import { useMemo } from 'react'

import { Button } from '../../../interface/actions/Button'
import { ErrorNotice } from '../../../interface/feedback/ErrorNotice'
import { STRINGS } from '../../../strings'
import { callFailed } from '../steps/StepRows'
import type { Row, RowOf } from '../timeline/rows'
import { QuietLine } from '../transcript/Lines'
import type { WorkerNode } from '../workers'

const TEXT = STRINGS.chat.workerInspector

const isFailedStep = (row: Row): row is RowOf<'tool'> => row.kind === 'tool' && callFailed(row.call)

const lastLine = (text: string): string | undefined =>
  text.trimEnd().split('\n').at(-1)?.trim() || undefined

const failureOf = ({ stopReason }: WorkerNode): string | undefined =>
  stopReason === undefined || stopReason === 'error' ? undefined : stopReason

function showStep(id: string) {
  const step = document.querySelector<HTMLElement>(
    `[data-step="${CSS.escape(id)}"] button[aria-expanded]`,
  )
  if (step?.getAttribute('aria-expanded') === 'false') step.click()
  step?.scrollIntoView({ block: 'center' })
  step?.focus({ preventScroll: true })
}

function FailedWorker({ worker, rows }: { worker: WorkerNode; rows: readonly Row[] }) {
  const step = useMemo(() => rows.findLast(isFailedStep)?.call, [rows])
  return (
    <ErrorNotice
      title={TEXT.failed}
      detail={failureOf(worker) ?? lastLine(step?.output ?? '')}
      actions={
        step !== undefined && (
          <Button size="small" onClick={() => showStep(step.id)}>
            {TEXT.showFailedStep}
          </Button>
        )
      }
    />
  )
}

export function WorkerEnd({
  worker,
  rows,
  active,
}: {
  worker: WorkerNode
  rows: readonly Row[]
  active: boolean
}) {
  if (worker.status === 'failed') return <FailedWorker worker={worker} rows={rows} />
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
      {worker.atOnce === undefined ? TEXT.waits : STRINGS.chat.workers.waitsForPlace(worker.atOnce)}
    </p>
  )
}
