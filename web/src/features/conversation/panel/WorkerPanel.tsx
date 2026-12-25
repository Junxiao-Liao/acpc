import { Badge, type BadgeTone } from '../../../interface/feedback/Badge'
import { joinParts, STRINGS } from '../../../strings'
import { SidePanel } from '../../frame/SidePanel'
import type { WorkerNode } from '../workers'
import {
  workerActive,
  workerElapsedLabel,
  workerMark,
  workerStatusLabel,
  workerUsageLabel,
} from '../workers'
import { type Fact, Facts } from './Facts'
import { useClock } from './useClock'

const TONES: Record<string, BadgeTone> = {
  failed: 'danger',
  approval: 'warning',
  active: 'accent',
  running: 'accent',
}

function keyWorkerMessages(messages: WorkerNode['messages']) {
  const counts = new Map<string, number>()
  return messages.map((message) => {
    const base = `${message.direction}:${message.text.slice(0, 64)}`
    const count = (counts.get(base) ?? 0) + 1
    counts.set(base, count)
    return { key: `${base}:${count}`, message }
  })
}

const SECTION = 'border-t border-border px-4 py-4'
const SECTION_TITLE = 'mb-2 font-medium'

export function WorkerPanel({
  worker,
  workers,
  rootId,
  onOpenWorker,
  onClose,
}: {
  worker: WorkerNode
  workers: readonly WorkerNode[]
  rootId?: string
  onOpenWorker: (workerId: string) => void
  onClose: () => void
}) {
  const now = useClock(workerActive(worker))
  const elapsed = workerElapsedLabel(worker, now)
  const parent = workers.find((candidate) => candidate.id === worker.parentId)
  const parentTitle =
    parent?.title ??
    (rootId !== undefined && worker.parentId === rootId ? STRINGS.common.roles.lead : undefined)
  const state = joinParts([
    workerStatusLabel(worker),
    worker.approvalIds.length > 0 && STRINGS.chat.workers.approvalRequired,
    worker.status === 'failed' && worker.stopReason !== 'error' && worker.stopReason,
    worker.awaitedSlot,
  ])
  const facts: Fact[] = [
    { label: STRINGS.chat.details.model, value: joinParts([worker.harness, worker.model]) },
    { label: STRINGS.chat.modelSearch.effort, value: worker.effort },
    { label: STRINGS.chat.details.usage, value: workerUsageLabel(worker) },
    { label: STRINGS.chat.details.folder, value: worker.cwd, code: true },
  ]
  return (
    <SidePanel
      label={STRINGS.chat.workerInspector.ariaLabel(worker.title)}
      title={worker.title}
      detail={joinParts([STRINGS.chat.usage.tierLabel(worker.tier), elapsed])}
      onBack={
        worker.parentId === ''
          ? undefined
          : {
              label: STRINGS.chat.workerInspector.backToParent(parentTitle),
              go: () => (parent !== undefined ? onOpenWorker(parent.id) : onClose()),
            }
      }
      onClose={onClose}
    >
      <div className="flex flex-col items-start gap-4 p-4">
        <Badge tone={TONES[workerMark(worker).tone] ?? 'neutral'}>{state}</Badge>
        <Facts facts={facts} />
      </div>
      {keyWorkerMessages(worker.messages).map(({ key, message }) => {
        const heading =
          message.direction === 'dispatch'
            ? STRINGS.chat.workerInspector.task
            : STRINGS.chat.workerInspector.report
        return (
          <section key={key} aria-label={heading} className={SECTION}>
            <h3 className={SECTION_TITLE}>{heading}</h3>
            <p className="wrap-anywhere whitespace-pre-wrap">{message.text}</p>
          </section>
        )
      })}
      {worker.activities.length > 0 && (
        <section aria-label={STRINGS.chat.workerInspector.liveActivity} className={SECTION}>
          <h3 className={SECTION_TITLE}>{STRINGS.chat.workerInspector.liveActivity}</h3>
          <ol className="flex flex-col gap-3">
            {worker.activities.map((activity) => (
              <li key={activity.id}>
                <div className="flex items-baseline justify-between gap-3">
                  <span className="min-w-0 wrap-anywhere">{activity.title}</span>
                  {activity.status !== undefined && (
                    <span className="text-meta text-text-tertiary">{activity.status}</span>
                  )}
                </div>
                {activity.text !== undefined && activity.text.trim() !== '' && (
                  <pre className="mt-1.5 max-h-56 overflow-auto rounded-control border border-border bg-surface p-3 font-mono text-note whitespace-pre-wrap wrap-anywhere">
                    {activity.text}
                  </pre>
                )}
              </li>
            ))}
          </ol>
        </section>
      )}
    </SidePanel>
  )
}
